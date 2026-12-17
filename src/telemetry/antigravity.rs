//! Telemetria pasiva de Antigravity en dos capas:
//! - Capa 1 (Principal): File watcher (`notify`) sobre logs/sesiones locales JSON/JSONL/log.
//! - Capa 2 (Respaldo): Inspeccion no intrusiva del stream PTY para detectar resumenes de tokens.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;
use eframe::egui;
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use regex::Regex;
use serde_json::Value;

use crate::db::metrics::NewTokenUsage;
use crate::db::Database;

const MAX_LOG_FILE_BYTES: u64 = 16 * 1024 * 1024;
const WATCHER_DEBOUNCE: Duration = Duration::from_millis(350);

/// Descripcion minima de un proyecto para emparejar rutas de workspace de Antigravity.
#[derive(Debug, Clone)]
pub struct ProjectTarget {
    pub id: i64,
    pub root_path: PathBuf,
}

#[derive(Debug)]
struct SharedTelemetryContext {
    projects: Vec<ProjectTarget>,
    active_project_id: Option<i64>,
    watch_paths: Vec<PathBuf>,
    paths_dirty: bool,
    watched_count: usize,
}

/// Evento parseado antes de resolver el `project_id` final.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTokenEvent {
    pub model_name: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub recorded_at: String,
    pub workspace_hint: Option<String>,
    pub source_hash: String,
}

/// Monitor en segundo plano que coordina Capa 1 (`notify`) y Capa 2 (PTY stream).
pub struct AntigravityMonitor {
    shared: Arc<Mutex<SharedTelemetryContext>>,
    stop_flag: Arc<AtomicBool>,
    pty_tx: mpsc::Sender<(i64, Vec<u8>)>,
    events_rx: mpsc::Receiver<NewTokenUsage>,
    worker: Option<JoinHandle<()>>,
}

impl AntigravityMonitor {
    /// Arranca los hilos de vigilancia y parseo de telemetria sin bloquear la UI.
    pub fn spawn(
        db_path: Option<PathBuf>,
        initial_watch_paths: Vec<PathBuf>,
        initial_projects: Vec<ProjectTarget>,
        active_project_id: Option<i64>,
        repaint_ctx: Option<egui::Context>,
    ) -> Self {
        let shared = Arc::new(Mutex::new(SharedTelemetryContext {
            projects: initial_projects,
            active_project_id,
            watch_paths: initial_watch_paths,
            paths_dirty: true,
            watched_count: 0,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (pty_tx, pty_rx) = mpsc::channel::<(i64, Vec<u8>)>();
        let (events_tx, events_rx) = mpsc::channel::<NewTokenUsage>();

        let shared_ref = Arc::clone(&shared);
        let stop_ref = Arc::clone(&stop_flag);

        let worker = thread::Builder::new()
            .name("antigravity-telemetry".to_string())
            .spawn(move || {
                run_telemetry_loop(
                    db_path,
                    shared_ref,
                    stop_ref,
                    pty_rx,
                    events_tx,
                    repaint_ctx,
                );
            })
            .expect("No se pudo lanzar el hilo antigravity-telemetry");

        Self {
            shared,
            stop_flag,
            pty_tx,
            events_rx,
            worker: Some(worker),
        }
    }

    /// Sender para conectar nuevos `PtySession` a la Capa 2.
    pub fn pty_sender(&self) -> mpsc::Sender<(i64, Vec<u8>)> {
        self.pty_tx.clone()
    }

    /// Actualiza la lista de proyectos y el proyecto activo para asignacion de tokens.
    pub fn update_context(&self, projects: Vec<ProjectTarget>, active_project_id: Option<i64>) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.projects = projects;
            guard.active_project_id = active_project_id;
        }
    }

    /// Reconfigura en caliente las carpetas vigiladas por `notify`.
    pub fn update_watch_paths(&self, watch_paths: Vec<PathBuf>) {
        if let Ok(mut guard) = self.shared.lock() {
            if guard.watch_paths != watch_paths {
                guard.watch_paths = watch_paths;
                guard.paths_dirty = true;
            }
        }
    }

    /// Numero de rutas existentes que estan siendo observadas actualmente.
    pub fn active_watched_count(&self) -> usize {
        self.shared.lock().map(|g| g.watched_count).unwrap_or(0)
    }

    /// Drena eventos listos si se trabaja sin `db_path` (ej. tests en memoria).
    pub fn drain_pending_events(&self) -> Vec<NewTokenUsage> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// Detiene ordenadamente el monitor al cerrar la aplicacion.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AntigravityMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_telemetry_loop(
    db_path: Option<PathBuf>,
    shared: Arc<Mutex<SharedTelemetryContext>>,
    stop_flag: Arc<AtomicBool>,
    pty_rx: mpsc::Receiver<(i64, Vec<u8>)>,
    events_tx: mpsc::Sender<NewTokenUsage>,
    repaint_ctx: Option<egui::Context>,
) {
    let mut bg_db = db_path.as_deref().and_then(|p| Database::open(p).ok());
    let (fs_tx, fs_rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher: Option<RecommendedWatcher> = None;
    let mut pending_files: HashMap<PathBuf, Instant> = HashMap::new();
    let mut pty_parser = PtyStreamTokenParser::new();

    while !stop_flag.load(Ordering::Acquire) {
        // 1) Reconfigurar watcher si cambiaron las rutas en Ajustes o al iniciar.
        let paths_to_watch: Option<Vec<PathBuf>> = {
            let mut guard = match shared.lock() {
                Ok(g) => g,
                Err(_) => break,
            };
            if guard.paths_dirty {
                guard.paths_dirty = false;
                Some(guard.watch_paths.clone())
            } else {
                None
            }
        };

        if let Some(paths) = paths_to_watch {
            let (new_watcher, active_count, initial_files) = setup_watcher(&paths, fs_tx.clone());
            watcher = new_watcher;
            if let Ok(mut guard) = shared.lock() {
                guard.watched_count = active_count;
            }
            let now = Instant::now() - WATCHER_DEBOUNCE;
            for file in initial_files {
                pending_files.insert(file, now);
            }
        }

        // 2) Recoger eventos del sistema de archivos (`notify`).
        while let Ok(res) = fs_rx.try_recv() {
            if let Ok(ev) = res {
                for path in ev.paths {
                    if is_candidate_log_file(&path) {
                        pending_files.insert(path, Instant::now());
                    }
                }
            }
        }

        // 3) Procesar archivos cuyo debounce ya expiro.
        let ready_files: Vec<PathBuf> = pending_files
            .iter()
            .filter_map(|(p, ts)| (ts.elapsed() >= WATCHER_DEBOUNCE).then(|| p.clone()))
            .collect();

        let mut inserted_any = false;
        if !ready_files.is_empty() {
            let (projects, active_proj) = snapshot_context(&shared);
            for path in ready_files {
                pending_files.remove(&path);
                let parsed = parse_antigravity_file(&path);
                for ev in parsed {
                    if let Some(proj_id) =
                        resolve_project_id(ev.workspace_hint.as_deref(), &projects, active_proj)
                    {
                        let record = NewTokenUsage {
                            project_id: proj_id,
                            model_name: ev.model_name,
                            input_tokens: ev.input_tokens,
                            output_tokens: ev.output_tokens,
                            recorded_at: ev.recorded_at,
                            source_hash: ev.source_hash,
                        };
                        if persist_token_event(&mut bg_db, &db_path, &events_tx, record) {
                            inserted_any = true;
                        }
                    }
                }
            }
        }

        // 4) Capa 2: procesar chunks pendientes del stream PTY.
        while let Ok((proj_id, bytes)) = pty_rx.try_recv() {
            for record in pty_parser.feed(proj_id, &bytes) {
                if persist_token_event(&mut bg_db, &db_path, &events_tx, record) {
                    inserted_any = true;
                }
            }
        }

        if inserted_any {
            if let Some(ctx) = &repaint_ctx {
                ctx.request_repaint();
            }
        }

        // Mantener `watcher` vivo hasta el final del ciclo.
        let _keep_alive = &watcher;
        thread::sleep(Duration::from_millis(200));
    }
}

fn snapshot_context(shared: &Arc<Mutex<SharedTelemetryContext>>) -> (Vec<ProjectTarget>, Option<i64>) {
    shared
        .lock()
        .map(|g| (g.projects.clone(), g.active_project_id))
        .unwrap_or_default()
}

fn persist_token_event(
    bg_db: &mut Option<Database>,
    db_path: &Option<PathBuf>,
    events_tx: &mpsc::Sender<NewTokenUsage>,
    record: NewTokenUsage,
) -> bool {
    if bg_db.is_none() {
        if let Some(path) = db_path {
            *bg_db = Database::open(path).ok();
        }
    }

    if let Some(db) = bg_db.as_ref() {
        if let Ok(inserted) = db.insert_token_usage_dedup(&record) {
            return inserted;
        }
    }

    events_tx.send(record).is_ok()
}

fn setup_watcher(
    paths: &[PathBuf],
    fs_tx: mpsc::Sender<notify::Result<Event>>,
) -> (Option<RecommendedWatcher>, usize, Vec<PathBuf>) {
    let Ok(mut watcher) = RecommendedWatcher::new(fs_tx, Config::default()) else {
        return (None, 0, Vec::new());
    };

    let mut active_count = 0_usize;
    let mut initial_files = Vec::new();
    let mut seen_dirs = HashSet::new();

    for path in paths {
        if !path.exists() {
            continue;
        }
        let canon = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        if !seen_dirs.insert(canon.clone()) {
            continue;
        }
        let mode = if canon.is_dir() {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        if watcher.watch(&canon, mode).is_ok() {
            active_count += 1;
            collect_recent_files(&canon, 0, &mut initial_files);
        }
    }

    (Some(watcher), active_count, initial_files)
}

fn collect_recent_files(path: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 || out.len() >= 120 {
        return;
    }
    if path.is_file() {
        if is_candidate_log_file(path) {
            out.push(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        if child.is_dir() {
            let name = child
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            // Evitar recorrer caches binarios pesados de Electron/Chromium
            if matches!(
                name.as_str(),
                "cache" | "code cache" | "gpucache" | "dawngraphitecache" | "dawnwebgpucache" | "blob_storage"
            ) {
                continue;
            }
            collect_recent_files(&child, depth + 1, out);
        } else if is_candidate_log_file(&child) {
            out.push(child);
        }
    }
}

fn is_candidate_log_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let ok_ext = matches!(
        ext.to_ascii_lowercase().as_str(),
        "json" | "jsonl" | "ndjson" | "log" | "txt"
    );
    if !ok_ext {
        return false;
    }
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 0 && m.len() <= MAX_LOG_FILE_BYTES)
        .unwrap_or(false)
}

/// Empareja un evento de telemetria contra la carpeta raiz de los proyectos registrados.
pub fn resolve_project_id(
    workspace_hint: Option<&str>,
    projects: &[ProjectTarget],
    fallback_active_id: Option<i64>,
) -> Option<i64> {
    if let Some(hint) = workspace_hint.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_hint = normalize_win_path(hint);
        let best = projects
            .iter()
            .filter_map(|p| {
                let norm_root = normalize_win_path(&p.root_path.to_string_lossy());
                if norm_root.is_empty() {
                    return None;
                }
                if norm_hint == norm_root || norm_hint.starts_with(&format!("{norm_root}\\")) {
                    Some((norm_root.len(), p.id))
                } else {
                    None
                }
            })
            .max_by_key(|(len, _)| *len);
        if let Some((_, id)) = best {
            return Some(id);
        }
    }
    fallback_active_id
}

fn normalize_win_path(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    trimmed
}

/// Parsea un archivo de sesion/log de Antigravity (JSON, JSONL o texto `.log`).
pub fn parse_antigravity_file(path: &Path) -> Vec<ParsedTokenEvent> {
    let Ok(meta) = fs::metadata(path) else {
        return Vec::new();
    };
    if meta.len() > MAX_LOG_FILE_BYTES {
        return Vec::new();
    }

    let canonical_id = fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_ascii_lowercase();

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let Ok(file) = File::open(path) else {
        return Vec::new();
    };

    if matches!(ext.as_str(), "jsonl" | "ndjson") {
        let reader = BufReader::new(file);
        let mut out = Vec::new();
        for (line_idx, line_res) in reader.lines().enumerate() {
            let Ok(line) = line_res else {
                continue;
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                extract_json_value_events(
                    &val,
                    &format!("{canonical_id}#L{line_idx}"),
                    None,
                    None,
                    &mut out,
                );
            } else if let Some(ev) = parse_log_line(trimmed, &format!("{canonical_id}#L{line_idx}")) {
                out.push(ev);
            }
        }
        return out;
    }

    let mut content = String::new();
    if BufReader::new(file).read_to_string(&mut content).is_err() {
        return Vec::new();
    }

    if ext == "json" {
        if let Ok(val) = serde_json::from_str::<Value>(&content) {
            let mut out = Vec::new();
            extract_json_value_events(&val, &canonical_id, None, None, &mut out);
            return out;
        }
    }

    // Respaldo linea a linea (`.log`, `.txt` o JSONL guardado con extension `.log`)
    let mut out = Vec::new();
    for (line_idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('{') {
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                extract_json_value_events(
                    &val,
                    &format!("{canonical_id}#L{line_idx}"),
                    None,
                    None,
                    &mut out,
                );
                continue;
            }
        }
        if let Some(ev) = parse_log_line(trimmed, &format!("{canonical_id}#L{line_idx}")) {
            out.push(ev);
        }
    }
    out
}

fn extract_json_value_events(
    value: &Value,
    path_key: &str,
    inherited_model: Option<&str>,
    inherited_workspace: Option<&str>,
    out: &mut Vec<ParsedTokenEvent>,
) {
    match value {
        Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                extract_json_value_events(
                    item,
                    &format!("{path_key}[{idx}]"),
                    inherited_model,
                    inherited_workspace,
                    out,
                );
            }
        }
        Value::Object(map) => {
            let local_model = pick_string(
                map,
                &["model_name", "modelName", "modelId", "model", "engine"],
            )
            .or(inherited_model);

            let local_workspace = pick_string(
                map,
                &[
                    "workspace",
                    "workspacePath",
                    "rootPath",
                    "root_path",
                    "project_path",
                    "projectPath",
                    "cwd",
                    "workingDirectory",
                ],
            )
            .or(inherited_workspace);

            let local_ts = pick_string(
                map,
                &["recorded_at", "timestamp", "created_at", "createdAt", "time"],
            );

            // Buscar metricas directas o anidadas bajo `usage` / `usageMetadata` / `token_usage` / `tokens`
            let direct_tokens = extract_token_pair(map);
            let nested_tokens = ["usage", "usageMetadata", "token_usage", "tokens", "metrics"]
                .iter()
                .find_map(|k| map.get(*k).and_then(Value::as_object).and_then(extract_token_pair));

            if let Some((input_tokens, output_tokens)) = direct_tokens.or(nested_tokens) {
                if let Some(model_name) = local_model {
                    let recorded_at = local_ts
                        .map(str::to_string)
                        .unwrap_or_else(|| Utc::now().to_rfc3339());
                    let fingerprint = format!(
                        "{path_key}|{model_name}|{input_tokens}|{output_tokens}|{}",
                        local_ts.unwrap_or("")
                    );
                    out.push(ParsedTokenEvent {
                        model_name: model_name.to_string(),
                        input_tokens,
                        output_tokens,
                        recorded_at,
                        workspace_hint: local_workspace.map(str::to_string),
                        source_hash: fnv1a_128_hex(&fingerprint),
                    });
                    // Si este objeto ya emitio un evento consolidado, no re-emitir su subobjeto `usage`
                    // pero si recorrer arrays hijos como `messages` o `turns` si existieran.
                    for key in ["messages", "turns", "events", "items", "sessions"] {
                        if let Some(child) = map.get(key) {
                            extract_json_value_events(
                                child,
                                &format!("{path_key}.{key}"),
                                Some(model_name),
                                local_workspace,
                                out,
                            );
                        }
                    }
                    return;
                }
            }

            for (key, child) in map {
                if matches!(key.as_str(), "usage" | "usageMetadata" | "token_usage" | "tokens" | "metrics") {
                    continue;
                }
                if child.is_object() || child.is_array() {
                    extract_json_value_events(
                        child,
                        &format!("{path_key}.{key}"),
                        local_model,
                        local_workspace,
                        out,
                    );
                }
            }
        }
        _ => {}
    }
}

fn pick_string<'a>(map: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = map.get(*k).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn pick_i64(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<i64> {
    for k in keys {
        if let Some(val) = map.get(*k) {
            if let Some(n) = val.as_i64() {
                return Some(n);
            }
            if let Some(u) = val.as_u64() {
                return i64::try_from(u).ok();
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().replace([',', '_'], "").parse::<i64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn extract_token_pair(map: &serde_json::Map<String, Value>) -> Option<(i64, i64)> {
    let input = pick_i64(
        map,
        &[
            "input_tokens",
            "inputTokens",
            "prompt_tokens",
            "promptTokens",
            "promptTokenCount",
            "input",
        ],
    );
    let output = pick_i64(
        map,
        &[
            "output_tokens",
            "outputTokens",
            "completion_tokens",
            "completionTokens",
            "candidatesTokenCount",
            "outputTokenCount",
            "output",
        ],
    );
    match (input, output) {
        (Some(i), Some(o)) if i > 0 || o > 0 => Some((i.max(0), o.max(0))),
        _ => None,
    }
}

fn parse_log_line(line: &str, key_prefix: &str) -> Option<ParsedTokenEvent> {
    let model_re = Regex::new(
        r"(?i)(?:model(?:_name|_id)?\s*[:=]\s*|(?:\b(gemini-[a-z0-9._-]+|claude-[a-z0-9._-]+|gpt-[a-z0-9._-]+|o[134]-[a-z0-9._-]+)))",
    )
    .ok()?;
    let in_re = Regex::new(
        r"(?i)(?:input[_ ]?tokens|prompt[_ ]?tokens|promptTokenCount)\s*[:=]\s*([0-9][0-9,]*)",
    )
    .ok()?;
    let out_re = Regex::new(
        r"(?i)(?:output[_ ]?tokens|completion[_ ]?tokens|candidatesTokenCount)\s*[:=]\s*([0-9][0-9,]*)",
    )
    .ok()?;

    let caps_in = in_re.captures(line)?;
    let caps_out = out_re.captures(line)?;
    let input_tokens = caps_in.get(1)?.as_str().replace(',', "").parse::<i64>().ok()?;
    let output_tokens = caps_out.get(1)?.as_str().replace(',', "").parse::<i64>().ok()?;
    if input_tokens == 0 && output_tokens == 0 {
        return None;
    }

    let model_name = if let Some(caps) = model_re.captures(line) {
        caps.get(1)
            .map(|m| m.as_str().to_string())
            .or_else(|| {
                Regex::new(r"(?i)model(?:_name|_id)?\s*[:=]\s*([A-Za-z0-9._/-]+)")
                    .ok()
                    .and_then(|r| r.captures(line))
                    .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
            })?
    } else {
        return None;
    };

    Some(ParsedTokenEvent {
        model_name: model_name.clone(),
        input_tokens,
        output_tokens,
        recorded_at: Utc::now().to_rfc3339(),
        workspace_hint: None,
        source_hash: fnv1a_128_hex(&format!(
            "{key_prefix}|{model_name}|{input_tokens}|{output_tokens}|{line}"
        )),
    })
}

/// Capa 2: parser no intrusivo de stream PTY por proyecto.
struct PtyStreamTokenParser {
    line_buffers: HashMap<i64, String>,
    last_model_by_project: HashMap<i64, String>,
    seen_session_hashes: HashSet<String>,
    ansi_re: Regex,
    model_hint_re: Regex,
    tokens_re: Regex,
}

impl PtyStreamTokenParser {
    fn new() -> Self {
        Self {
            line_buffers: HashMap::new(),
            last_model_by_project: HashMap::new(),
            seen_session_hashes: HashSet::new(),
            ansi_re: Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)")
                .expect("valid ansi regex"),
            model_hint_re: Regex::new(
                r"(?i)\b((?:gemini|claude|gpt|o[134])[ -][a-z0-9. -]{2,32}|(?:gemini|claude|gpt)-[a-z0-9._-]+)\b",
            )
            .expect("valid model hint regex"),
            tokens_re: Regex::new(
                r"(?i)(?:input|prompt)\s*[:=]?\s*([0-9][0-9,]*)\s*(?:tokens?)?[\s,|/·]+(?:output|completion)\s*[:=]?\s*([0-9][0-9,]*)",
            )
            .expect("valid tokens regex"),
        }
    }

    fn feed(&mut self, project_id: i64, bytes: &[u8]) -> Vec<NewTokenUsage> {
        let text = String::from_utf8_lossy(bytes);
        let clean = self.ansi_re.replace_all(&text, "");
        let mut ready_lines = Vec::new();
        {
            let buf = self.line_buffers.entry(project_id).or_default();
            buf.push_str(&clean);

            while let Some(pos) = buf.find(['\n', '\r']) {
                let line = buf[..pos].trim().to_string();
                buf.drain(..=pos);
                if !line.is_empty() {
                    ready_lines.push(line);
                }
            }
            if buf.len() > 8192 {
                buf.clear();
            }
        }

        let mut emitted = Vec::new();
        for line in ready_lines {
            if let Some(usage) = self.inspect_line(project_id, &line) {
                emitted.push(usage);
            }
        }
        emitted
    }

    fn inspect_line(&mut self, project_id: i64, line: &str) -> Option<NewTokenUsage> {
        if let Some(caps) = self.model_hint_re.captures(line) {
            if let Some(m) = caps.get(1) {
                let normalized_model = m.as_str().trim().replace(' ', "-").to_ascii_lowercase();
                if !normalized_model.is_empty() {
                    self.last_model_by_project
                        .insert(project_id, normalized_model);
                }
            }
        }

        let caps = self.tokens_re.captures(line)?;
        let input_tokens = caps.get(1)?.as_str().replace(',', "").parse::<i64>().ok()?;
        let output_tokens = caps.get(2)?.as_str().replace(',', "").parse::<i64>().ok()?;
        if input_tokens == 0 && output_tokens == 0 {
            return None;
        }

        let model_name = self
            .last_model_by_project
            .get(&project_id)
            .cloned()
            .unwrap_or_else(|| "antigravity-cli".to_string());

        let minute_bucket = Utc::now().format("%Y-%m-%dT%H:%M").to_string();
        let hash = fnv1a_128_hex(&format!(
            "pty:{project_id}:{minute_bucket}:{model_name}:{input_tokens}:{output_tokens}"
        ));
        if !self.seen_session_hashes.insert(hash.clone()) {
            return None;
        }

        Some(NewTokenUsage {
            project_id,
            model_name,
            input_tokens,
            output_tokens,
            recorded_at: Utc::now().to_rfc3339(),
            source_hash: hash,
        })
    }
}

/// Hash determinista FNV-1a de 128 bits (estable entre reinicios y plataformas).
fn fnv1a_128_hex(input: &str) -> String {
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    for byte in input.as_bytes() {
        hash ^= *byte as u128;
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:032x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonl_and_json_antigravity_logs_parse_and_deduplicate() {
        let dir = std::env::temp_dir().join("cli_rust_telemetry_test");
        let _ = fs::create_dir_all(&dir);
        let file_path = dir.join("session_sample.jsonl");
        let content = concat!(
            r#"{"timestamp":"2026-12-15T09:00:00Z","workspace":"D:\\Proyectos\\MiApp","model":"gemini-2.5-pro","usage":{"input_tokens":1200,"output_tokens":450}}"#,
            "\n",
            r#"{"timestamp":"2026-12-15T09:01:00Z","cwd":"D:\\Proyectos\\Otro","modelName":"claude-sonnet-4","usageMetadata":{"promptTokenCount":800,"candidatesTokenCount":300}}"#,
            "\n"
        );
        fs::write(&file_path, content).expect("write sample jsonl");

        let parsed_a = parse_antigravity_file(&file_path);
        let parsed_b = parse_antigravity_file(&file_path);
        assert_eq!(parsed_a.len(), 2);
        assert_eq!(parsed_a[0].model_name, "gemini-2.5-pro");
        assert_eq!(parsed_a[0].input_tokens, 1200);
        assert_eq!(parsed_a[0].output_tokens, 450);
        assert_eq!(
            parsed_a[0].workspace_hint.as_deref(),
            Some(r"D:\Proyectos\MiApp")
        );
        // Hash determinista entre lecturas repetidas
        assert_eq!(parsed_a[0].source_hash, parsed_b[0].source_hash);
        assert_eq!(parsed_a[1].model_name, "claude-sonnet-4");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_matcher_selects_matching_project_or_fallback() {
        let targets = vec![
            ProjectTarget {
                id: 10,
                root_path: PathBuf::from(r"D:\Rynaldo\Proyectos"),
            },
            ProjectTarget {
                id: 20,
                root_path: PathBuf::from(r"D:\Rynaldo\Proyectos\Terminal"),
            },
        ];
        assert_eq!(
            resolve_project_id(Some(r"d:/rynaldo/proyectos/terminal/src"), &targets, Some(10)),
            Some(20)
        );
        assert_eq!(
            resolve_project_id(Some(r"C:\Desconocido"), &targets, Some(10)),
            Some(10)
        );
    }

    #[test]
    fn pty_stream_parser_captures_tokens_with_ansi_and_deduplicates() {
        let mut pty = PtyStreamTokenParser::new();
        let chunk = b"\x1b[36mGemini 4 Neon\x1b[0m \r\nTokens -> input: 1,500 | output: 420\r\n";
        let first = pty.feed(1, chunk);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].input_tokens, 1500);
        assert_eq!(first[0].output_tokens, 420);
        assert_eq!(first[0].model_name, "gemini-4-neon");

        // Misma linea en redraw dentro del mismo minuto no debe duplicarse
        let second = pty.feed(1, chunk);
        assert!(second.is_empty());
    }
}
