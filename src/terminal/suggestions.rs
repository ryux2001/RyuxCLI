//! Motor de sugerencias y autocompletado para la barra de comandos `cmd.exe`.
//!
//! Combina de forma no bloqueante:
//! 1. Historial reciente de la terminal (prioridad maxima).
//! 2. Catalogo curado de comandos internos de `cmd.exe` y CLIs habituales (`git`, `cargo`, `npm`, `python`, `docker`, `agy`, etc.).
//! 3. Ejecutables descubiertos en `PATH` (`.exe`, `.cmd`, `.bat`) escaneados una vez en segundo plano.
//! 4. Rutas locales (carpetas y archivos) del directorio actual (`cwd`) o subruta escrita, consultadas en segundo plano con cache TTL.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;

const DIR_CACHE_TTL: Duration = Duration::from_secs(2);
const MAX_SUGGESTIONS: usize = 8;

/// Origen de una sugerencia para mostrar etiqueta y color en el popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    History,
    Builtin,
    CliTool,
    PathExec,
    LocalDir,
    LocalFile,
}

impl SuggestionKind {
    pub fn badge(self) -> &'static str {
        match self {
            SuggestionKind::History => "reciente",
            SuggestionKind::Builtin => "cmd",
            SuggestionKind::CliTool => "cli",
            SuggestionKind::PathExec => "path",
            SuggestionKind::LocalDir => "carpeta",
            SuggestionKind::LocalFile => "archivo",
        }
    }
}

/// Sugerencia lista para mostrar en el popup y completar al pulsar `Tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSuggestion {
    /// Texto completo que reemplaza el input al aceptar la sugerencia.
    pub insert_text: String,
    /// Etiqueta principal mostrada en el popup.
    pub display_label: String,
    /// Descripcion breve de ayuda.
    pub description: String,
    pub kind: SuggestionKind,
}

#[derive(Debug, Clone, Copy)]
struct CatalogEntry {
    command: &'static str,
    description: &'static str,
    kind: SuggestionKind,
}

const COMMAND_CATALOG: &[CatalogEntry] = &[
    // Internos y utilidades estandar de Windows / cmd.exe
    CatalogEntry { command: "cls", description: "Limpia la pantalla de la terminal.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "dir", description: "Lista archivos y carpetas del directorio actual.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "cd", description: "Muestra o cambia el directorio de trabajo actual.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "cd ..", description: "Sube al directorio padre.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "mkdir", description: "Crea una carpeta nueva.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "md", description: "Alias de mkdir: crea una carpeta nueva.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "rmdir", description: "Elimina un directorio (usa /s /q si no esta vacio).", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "rd", description: "Alias de rmdir: elimina un directorio.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "copy", description: "Copia uno o mas archivos a otra ubicacion.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "xcopy", description: "Copia archivos y arboles de directorios.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "robocopy", description: "Copia robusta de archivos y carpetas en Windows.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "move", description: "Mueve o renombra archivos y carpetas.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "del", description: "Elimina uno o mas archivos.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "erase", description: "Alias de del: elimina uno o mas archivos.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "ren", description: "Renombra un archivo o carpeta.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "rename", description: "Alias de ren: renombra un archivo o carpeta.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "type", description: "Muestra el contenido de un archivo de texto.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "more", description: "Muestra la salida paginada pantalla por pantalla.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "echo", description: "Muestra texto o variables en consola.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "set", description: "Muestra o define variables de entorno de sesion.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "path", description: "Muestra o modifica la ruta de busqueda de ejecutables.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "where", description: "Busca la ruta de ejecutables en PATH.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "whoami", description: "Muestra el usuario y dominio actual.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "tree", description: "Muestra la estructura de carpetas en arbol.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "findstr", description: "Busca patrones de texto dentro de archivos o stdin.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "find", description: "Busca una cadena de texto en archivos.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "sort", description: "Ordena lineas de entrada o de un archivo.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "fc", description: "Compara dos archivos y muestra sus diferencias.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "attrib", description: "Muestra o cambia atributos de archivos.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "pushd", description: "Guarda el directorio actual y cambia a otro.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "popd", description: "Vuelve al directorio guardado por pushd.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "tasklist", description: "Lista los procesos en ejecucion en Windows.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "taskkill /IM", description: "Termina procesos por nombre de ejecutable.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "ipconfig", description: "Muestra la configuracion de red IPv4/IPv6.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "ping", description: "Comprueba conectividad ICMP contra un host.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "tracert", description: "Traza la ruta de red hasta un destino.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "nslookup", description: "Consulta registros DNS de un dominio o IP.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "netstat -ano", description: "Muestra puertos y conexiones activas con PID.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "systeminfo", description: "Muestra informacion detallada del sistema Windows.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "start .", description: "Abre la carpeta actual en el Explorador.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "chcp 65001", description: "Activa codificacion UTF-8 en cmd.exe.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "ver", description: "Muestra la version de Windows.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "vol", description: "Muestra la etiqueta y numero de serie del volumen.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "title", description: "Cambia el titulo de la ventana de cmd.exe.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "color", description: "Cambia los colores de consola en cmd.exe.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "mklink", description: "Crea un enlace simbolico o junction.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "timeout /t", description: "Espera N segundos en consola.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "help", description: "Muestra la ayuda de comandos internos de cmd.exe.", kind: SuggestionKind::Builtin },
    CatalogEntry { command: "exit", description: "Cierra la sesion actual de cmd.exe.", kind: SuggestionKind::Builtin },

    // Git
    CatalogEntry { command: "git status", description: "Muestra archivos modificados, staged y rama actual.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git add .", description: "Agrega todos los cambios del directorio al stage.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git commit -m \"\"", description: "Crea un commit con mensaje.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git push", description: "Sube los commits locales al repositorio remoto.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git pull", description: "Descarga e integra cambios del remoto.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git switch", description: "Cambia de rama o crea una nueva con -c.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git checkout", description: "Cambia de rama o restaura archivos.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git branch", description: "Lista, crea o elimina ramas Git.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git log --oneline -n 10", description: "Muestra los ultimos 10 commits compactos.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git diff", description: "Muestra diferencias no confirmadas.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git stash", description: "Guarda temporalmente cambios sin confirmar.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git fetch", description: "Descarga referencias remotas sin fusionar.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git init", description: "Inicializa un nuevo repositorio Git.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "git clone", description: "Clona un repositorio remoto.", kind: SuggestionKind::CliTool },

    // Rust / Cargo
    CatalogEntry { command: "cargo run", description: "Compila y ejecuta el binario del proyecto Rust.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo check", description: "Verifica errores de compilacion sin enlazar.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo test", description: "Ejecuta la suite de pruebas unitarias e integracion.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo build", description: "Compila el proyecto en modo debug.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo build --release", description: "Compila el proyecto optimizado para release.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo clippy", description: "Analiza el codigo con el linter de Rust.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo fmt", description: "Formatea el codigo fuente con rustfmt.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo clean", description: "Limpia la carpeta target de compilacion.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "cargo add", description: "Anade una dependencia a Cargo.toml.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "rustup update", description: "Actualiza toolchains instalados de Rust.", kind: SuggestionKind::CliTool },

    // Node / JS / Python / Docker / Antigravity / Windows CLIs
    CatalogEntry { command: "npm install", description: "Instala dependencias definidas en package.json.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "npm run dev", description: "Ejecuta el script de desarrollo.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "npm run build", description: "Genera el build de produccion.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "npm test", description: "Ejecuta los tests configurados en npm.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "npx", description: "Ejecuta paquetes binarios de Node sin instalarlos globalmente.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "node", description: "Ejecuta un script o REPL de Node.js.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "python", description: "Ejecuta un script o interprete de Python.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "pip install", description: "Instala paquetes de Python.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "pip list", description: "Lista paquetes Python instalados.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "docker ps", description: "Lista contenedores Docker en ejecucion.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "docker compose up -d", description: "Levanta servicios Compose en segundo plano.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "docker compose down", description: "Detiene y elimina contenedores Compose.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "docker images", description: "Lista imagenes Docker locales.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "agy", description: "Lanza la CLI interactiva de Antigravity.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "code .", description: "Abre el directorio actual en VS Code.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "winget search", description: "Busca paquetes en Windows Package Manager.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "winget install", description: "Instala un paquete con winget.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "powershell", description: "Inicia una sesion o comando en Windows PowerShell.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "ssh", description: "Conecta a un servidor remoto por SSH.", kind: SuggestionKind::CliTool },
    CatalogEntry { command: "curl", description: "Realiza peticiones HTTP desde linea de comandos.", kind: SuggestionKind::CliTool },
];

/// Entrada cacheada de un directorio local consultado en segundo plano.
#[derive(Debug, Clone)]
pub struct LocalFsEntry {
    pub name: String,
    pub is_dir: bool,
}

struct DirCacheEntry {
    entries: Vec<LocalFsEntry>,
    updated_at: Instant,
    in_flight: bool,
}

enum WorkerResult {
    PathExecutables(Vec<String>),
    DirEntries(PathBuf, Vec<LocalFsEntry>),
}

/// Servicio no bloqueante que indexa ejecutables de `PATH` una vez y lee carpetas bajo demanda.
pub struct CommandSuggester {
    dir_tx: Option<mpsc::Sender<PathBuf>>,
    result_rx: mpsc::Receiver<WorkerResult>,
    path_executables: Vec<String>,
    dir_cache: HashMap<PathBuf, DirCacheEntry>,
    _worker: Option<JoinHandle<()>>,
}

impl CommandSuggester {
    /// Arranca el hilo secundario para indexar `PATH` y listar carpetas sin bloquear la UI.
    pub fn new(repaint_ctx: Option<egui::Context>) -> Self {
        let (dir_tx, dir_rx) = mpsc::channel::<PathBuf>();
        let (result_tx, result_rx) = mpsc::channel::<WorkerResult>();

        let worker = thread::Builder::new()
            .name("cmd-suggester".to_string())
            .spawn(move || {
                let executables = scan_path_executables();
                let _ = result_tx.send(WorkerResult::PathExecutables(executables));
                if let Some(ctx) = &repaint_ctx {
                    ctx.request_repaint();
                }

                while let Ok(dir) = dir_rx.recv() {
                    let entries = read_dir_entries(&dir);
                    if result_tx.send(WorkerResult::DirEntries(dir, entries)).is_err() {
                        break;
                    }
                    if let Some(ctx) = &repaint_ctx {
                        ctx.request_repaint();
                    }
                }
            })
            .ok();

        Self {
            dir_tx: Some(dir_tx),
            result_rx,
            path_executables: Vec::new(),
            dir_cache: HashMap::new(),
            _worker: worker,
        }
    }

    /// Recoge resultados listos desde el hilo worker (llamar al inicio de `update()`).
    pub fn poll_results(&mut self) {
        while let Ok(msg) = self.result_rx.try_recv() {
            match msg {
                WorkerResult::PathExecutables(execs) => {
                    self.path_executables = execs;
                }
                WorkerResult::DirEntries(dir, entries) => {
                    self.dir_cache.insert(
                        dir,
                        DirCacheEntry {
                            entries,
                            updated_at: Instant::now(),
                            in_flight: false,
                        },
                    );
                }
            }
        }
    }

    /// Marca una carpeta para refrescarla tras ejecutar un comando.
    pub fn invalidate_dir(&mut self, dir: &Path) {
        if let Some(entry) = self.dir_cache.get_mut(dir) {
            entry.updated_at = Instant::now() - DIR_CACHE_TTL;
        }
    }

    /// Devuelve entradas cacheadas de `dir` y programa refresco asincrono si caducaron.
    fn entries_for_dir(&mut self, dir: &Path) -> &[LocalFsEntry] {
        let key = dir.to_path_buf();
        let needs_refresh = match self.dir_cache.get(&key) {
            Some(entry) => !entry.in_flight && entry.updated_at.elapsed() >= DIR_CACHE_TTL,
            None => true,
        };

        if needs_refresh {
            if let Some(tx) = &self.dir_tx {
                let entry = self.dir_cache.entry(key.clone()).or_insert_with(|| DirCacheEntry {
                    entries: Vec::new(),
                    updated_at: Instant::now() - DIR_CACHE_TTL,
                    in_flight: false,
                });
                entry.in_flight = true;
                let _ = tx.send(key);
            }
        }

        self.dir_cache
            .get(dir)
            .map(|e| e.entries.as_slice())
            .unwrap_or(&[])
    }

    /// Calcula las mejores sugerencias para `input` usando historial, catalogo, `PATH` y archivos en `cwd`.
    pub fn suggest(
        &mut self,
        input: &str,
        cwd: &Path,
        history: &[String],
        allow_empty: bool,
    ) -> Vec<CommandSuggestion> {
        let trimmed_start = input.trim_start();
        if trimmed_start.is_empty() {
            if !allow_empty {
                return Vec::new();
            }
            return build_empty_suggestions(history);
        }

        let path_ctx = parse_path_completion_context(input, cwd);
        let dir_entries: Vec<LocalFsEntry> = match &path_ctx {
            Some(ctx) => self.entries_for_dir(&ctx.lookup_dir).to_vec(),
            None => self.entries_for_dir(cwd).to_vec(),
        };

        rank_suggestions(
            input,
            history,
            &self.path_executables,
            path_ctx.as_ref(),
            &dir_entries,
        )
    }
}

impl Drop for CommandSuggester {
    fn drop(&mut self) {
        self.dir_tx.take();
    }
}

/// Contexto extraido del ultimo token cuando el usuario escribe un argumento o ruta.
#[derive(Debug, Clone)]
pub struct PathCompletionContext {
    /// Parte del input antes del token de ruta (conserva comando y espacios).
    pub prefix_before_token: String,
    /// Prefijo de carpeta escrito por el usuario dentro del token (ej. `src\` o `.\`).
    pub typed_dir_prefix: String,
    /// Prefijo de nombre de archivo/carpeta que se esta filtrando.
    pub name_filter: String,
    /// Carpeta real que debe listarse en disco.
    pub lookup_dir: PathBuf,
    /// Comando principal (en minusculas) para priorizar carpetas si es `cd`, `rmdir`, etc.
    pub command_head: String,
    /// Indica si el token iba entrecomillado al abrir.
    pub opened_quote: bool,
}

fn build_empty_suggestions(history: &[String]) -> Vec<CommandSuggestion> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for cmd in history.iter().rev() {
        let key = cmd.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(CommandSuggestion {
                insert_text: cmd.clone(),
                display_label: cmd.clone(),
                description: "Del historial reciente".to_string(),
                kind: SuggestionKind::History,
            });
            if out.len() >= MAX_SUGGESTIONS {
                return out;
            }
        }
    }

    for entry in COMMAND_CATALOG.iter().take(MAX_SUGGESTIONS) {
        let key = entry.command.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(CommandSuggestion {
                insert_text: entry.command.to_string(),
                display_label: entry.command.to_string(),
                description: entry.description.to_string(),
                kind: entry.kind,
            });
            if out.len() >= MAX_SUGGESTIONS {
                break;
            }
        }
    }

    out
}

fn parse_path_completion_context(input: &str, cwd: &Path) -> Option<PathCompletionContext> {
    let trimmed = input.trim_start();
    if trimmed.is_empty() {
        return None;
    }

    // Buscar inicio del ultimo argumento respetando comillas dobles abiertas.
    let mut in_quotes = false;
    let mut last_split = 0_usize;
    for (idx, ch) in input.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                last_split = idx + c.len_utf8();
            }
            _ => {}
        }
    }

    let has_whitespace = last_split > 0;
    let raw_token = &input[last_split..];
    let looks_like_direct_path = raw_token.starts_with(".\\")
        || raw_token.starts_with("./")
        || raw_token.starts_with("..\\")
        || raw_token.starts_with("../")
        || raw_token.contains('\\')
        || raw_token.contains('/')
        || (raw_token.len() >= 2
            && raw_token.as_bytes()[0].is_ascii_alphabetic()
            && raw_token.as_bytes()[1] == b':');

    if !has_whitespace && !looks_like_direct_path {
        return None;
    }

    let opened_quote = raw_token.starts_with('"');
    let token_unquoted = raw_token.strip_prefix('"').unwrap_or(raw_token);

    // No sugerir rutas si el token parece una flag (`-` o `/`) tras un comando salvo `./` o `/` inicial.
    if has_whitespace
        && (token_unquoted.starts_with('-')
            || (token_unquoted.starts_with('/') && !token_unquoted.starts_with("//")))
    {
        return None;
    }

    let last_sep = token_unquoted.rfind(['\\', '/']);
    let (typed_dir_prefix, name_filter) = match last_sep {
        Some(pos) => (
            token_unquoted[..=pos].to_string(),
            token_unquoted[pos + 1..].to_string(),
        ),
        None => (String::new(), token_unquoted.to_string()),
    };

    let lookup_dir = if typed_dir_prefix.is_empty() {
        cwd.to_path_buf()
    } else {
        let candidate = Path::new(&typed_dir_prefix);
        if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            cwd.join(candidate)
        }
    };

    let command_head = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    Some(PathCompletionContext {
        prefix_before_token: input[..last_split].to_string(),
        typed_dir_prefix,
        name_filter,
        lookup_dir,
        command_head,
        opened_quote,
    })
}

/// Motor puro de puntuacion y ordenamiento (testeable sin hilos ni disco).
pub fn rank_suggestions(
    input: &str,
    history: &[String],
    path_executables: &[String],
    path_ctx: Option<&PathCompletionContext>,
    dir_entries: &[LocalFsEntry],
) -> Vec<CommandSuggestion> {
    let query = input.trim_start();
    if query.is_empty() {
        return Vec::new();
    }
    let query_lower = query.to_ascii_lowercase();
    let single_word = !query.contains(char::is_whitespace);

    #[derive(Clone)]
    struct Scored {
        score: i32,
        secondary_rank: usize,
        suggestion: CommandSuggestion,
    }

    let mut candidates: Vec<Scored> = Vec::new();

    // 1) Historial reciente (de mas reciente a mas antiguo)
    for (rev_idx, cmd) in history.iter().rev().enumerate() {
        let cmd_lower = cmd.to_ascii_lowercase();
        let score = if cmd_lower == query_lower {
            1100
        } else if cmd_lower.starts_with(&query_lower) {
            1000
        } else if cmd_lower
            .split_whitespace()
            .any(|w| w.starts_with(&query_lower))
        {
            680
        } else {
            continue;
        };
        candidates.push(Scored {
            score,
            secondary_rank: rev_idx,
            suggestion: CommandSuggestion {
                insert_text: cmd.clone(),
                display_label: cmd.clone(),
                description: "Del historial reciente".to_string(),
                kind: SuggestionKind::History,
            },
        });
    }

    // 2) Catalogo de comandos cmd.exe y CLIs (ordenado por prioridad practica dentro del catalogo)
    for (cat_idx, entry) in COMMAND_CATALOG.iter().enumerate() {
        let cmd_lower = entry.command.to_ascii_lowercase();
        let score = if cmd_lower == query_lower {
            960
        } else if cmd_lower.starts_with(&query_lower) {
            if single_word && !entry.command.contains(' ') {
                900
            } else {
                840
            }
        } else if cmd_lower
            .split_whitespace()
            .any(|w| w.starts_with(&query_lower))
        {
            560
        } else {
            continue;
        };

        candidates.push(Scored {
            score,
            secondary_rank: cat_idx,
            suggestion: CommandSuggestion {
                insert_text: entry.command.to_string(),
                display_label: entry.command.to_string(),
                description: entry.description.to_string(),
                kind: entry.kind,
            },
        });
    }

    // 3) Ejecutables en PATH (solo coincidencia por prefijo para evitar ruido como `verclsid` al escribir `cls`)
    if single_word && path_ctx.is_none() {
        for exe in path_executables {
            let exe_lower = exe.to_ascii_lowercase();
            let score = if exe_lower == query_lower {
                820
            } else if exe_lower.starts_with(&query_lower) {
                720
            } else {
                continue;
            };
            candidates.push(Scored {
                score,
                secondary_rank: exe.len(),
                suggestion: CommandSuggestion {
                    insert_text: exe.clone(),
                    display_label: exe.clone(),
                    description: "Ejecutable encontrado en PATH".to_string(),
                    kind: SuggestionKind::PathExec,
                },
            });
        }
    }

    // 4) Rutas locales (carpetas/archivos en cwd o subcarpeta escrita)
    if let Some(ctx) = path_ctx {
        let filter_lower = ctx.name_filter.to_ascii_lowercase();
        let dir_only_priority = matches!(
            ctx.command_head.as_str(),
            "cd" | "chdir" | "rmdir" | "rd" | "pushd" | "tree"
        );

        for entry in dir_entries {
            let name_lower = entry.name.to_ascii_lowercase();
            let matches = if filter_lower.is_empty() {
                true
            } else if name_lower.starts_with(&filter_lower) {
                true
            } else {
                filter_lower.len() >= 2 && name_lower.contains(&filter_lower)
            };
            if !matches {
                continue;
            }

            let is_prefix = filter_lower.is_empty() || name_lower.starts_with(&filter_lower);
            let mut score = if is_prefix { 760 } else { 490 };
            if entry.is_dir {
                score += if dir_only_priority { 120 } else { 30 };
            } else if dir_only_priority {
                score -= 220;
            }

            let needs_quotes = ctx.opened_quote || entry.name.contains(' ');
            let suffix = if entry.is_dir { "\\" } else { "" };
            let relative_part = format!("{}{}{}", ctx.typed_dir_prefix, entry.name, suffix);
            let formatted_token = if needs_quotes {
                if entry.is_dir {
                    format!("\"{relative_part}")
                } else {
                    format!("\"{relative_part}\"")
                }
            } else {
                relative_part.clone()
            };

            let insert_text = format!("{}{}", ctx.prefix_before_token, formatted_token);
            let display_label = format!("{}{}", entry.name, suffix);
            let description = if entry.is_dir {
                "Carpeta local".to_string()
            } else {
                "Archivo local".to_string()
            };

            candidates.push(Scored {
                score,
                secondary_rank: entry.name.len(),
                suggestion: CommandSuggestion {
                    insert_text,
                    display_label,
                    description,
                    kind: if entry.is_dir {
                        SuggestionKind::LocalDir
                    } else {
                        SuggestionKind::LocalFile
                    },
                },
            });
        }
    } else if single_word && query.len() >= 2 {
        // Si escribe nombre de un script/ejecutable local en cwd sin `.\`
        for entry in dir_entries {
            if entry.is_dir {
                continue;
            }
            let lower = entry.name.to_ascii_lowercase();
            let is_runnable = lower.ends_with(".exe")
                || lower.ends_with(".bat")
                || lower.ends_with(".cmd")
                || lower.ends_with(".ps1");
            if is_runnable && lower.starts_with(&query_lower) {
                candidates.push(Scored {
                    score: 680,
                    secondary_rank: entry.name.len(),
                    suggestion: CommandSuggestion {
                        insert_text: format!(".\\{}", entry.name),
                        display_label: format!(".\\{}", entry.name),
                        description: "Script/ejecutable en el directorio actual".to_string(),
                        kind: SuggestionKind::LocalFile,
                    },
                });
            }
        }
    }

    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.secondary_rank.cmp(&b.secondary_rank))
            .then_with(|| {
                a.suggestion
                    .insert_text
                    .to_ascii_lowercase()
                    .cmp(&b.suggestion.insert_text.to_ascii_lowercase())
            })
    });

    let mut out = Vec::with_capacity(MAX_SUGGESTIONS);
    let mut seen = HashSet::new();
    for item in candidates {
        let key = item.suggestion.insert_text.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(item.suggestion);
            if out.len() >= MAX_SUGGESTIONS {
                break;
            }
        }
    }
    out
}

fn scan_path_executables() -> Vec<String> {
    let Some(path_var) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut names = Vec::new();

    for dir in std::env::split_paths(&path_var) {
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            let lower = name_str.to_ascii_lowercase();
            let stem = if let Some(s) = lower.strip_suffix(".exe") {
                &name_str[..s.len()]
            } else if let Some(s) = lower.strip_suffix(".cmd") {
                &name_str[..s.len()]
            } else if let Some(s) = lower.strip_suffix(".bat") {
                &name_str[..s.len()]
            } else {
                continue;
            };

            if stem.is_empty() {
                continue;
            }
            let key = stem.to_ascii_lowercase();
            if seen.insert(key) {
                names.push(stem.to_string());
            }
        }
    }

    names.sort_by_key(|s| s.to_ascii_lowercase());
    names
}

fn read_dir_entries(dir: &Path) -> Vec<LocalFsEntry> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let Some(name) = item.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
        entries.push(LocalFsEntry { name, is_dir });
        if entries.len() >= 400 {
            break;
        }
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prioritizes_recent_history_and_deduplicates_catalog() {
        let history = vec![
            "cargo check".to_string(),
            "cargo run --release".to_string(),
        ];
        let results = rank_suggestions("cargo", &history, &[], None, &[]);
        assert!(!results.is_empty());
        assert_eq!(results[0].insert_text, "cargo run --release");
        assert_eq!(results[0].kind, SuggestionKind::History);
        assert_eq!(results[1].insert_text, "cargo check");
        assert_eq!(results[1].kind, SuggestionKind::History);
        // No duplicado de `cargo check` del catalogo
        assert_eq!(
            results
                .iter()
                .filter(|s| s.insert_text == "cargo check")
                .count(),
            1
        );
    }

    #[test]
    fn suggests_builtins_cli_tools_and_path_executables() {
        let path_execs = vec![
            "ffmpeg".to_string(),
            "rustc".to_string(),
            "cacls".to_string(),
            "icacls".to_string(),
            "verclsid".to_string(),
            "clip".to_string(),
        ];
        let git_res = rank_suggestions("gi", &[], &path_execs, None, &[]);
        assert!(git_res.iter().any(|s| s.insert_text == "git status"));

        let ff_res = rank_suggestions("ffm", &[], &path_execs, None, &[]);
        assert_eq!(ff_res.first().map(|s| s.insert_text.as_str()), Some("ffmpeg"));
        assert_eq!(ff_res[0].kind, SuggestionKind::PathExec);

        // `cls` debe detectarse como comando cmd y no arrastrar ruido de subcadenas PATH (`verclsid`)
        let cls_res = rank_suggestions("cls", &[], &path_execs, None, &[]);
        assert_eq!(cls_res.first().map(|s| s.insert_text.as_str()), Some("cls"));
        assert_eq!(cls_res[0].kind, SuggestionKind::Builtin);
        assert!(!cls_res.iter().any(|s| s.insert_text == "verclsid"));

        let cl_res = rank_suggestions("cl", &[], &path_execs, None, &[]);
        assert_eq!(cl_res.first().map(|s| s.insert_text.as_str()), Some("cls"));
    }

    #[test]
    fn path_completion_prioritizes_directories_for_cd() {
        let cwd = Path::new(r"D:\Proyecto");
        let ctx = parse_path_completion_context("cd s", cwd).expect("path context");
        let entries = vec![
            LocalFsEntry {
                name: "setup.ps1".to_string(),
                is_dir: false,
            },
            LocalFsEntry {
                name: "src".to_string(),
                is_dir: true,
            },
        ];

        let results = rank_suggestions("cd s", &[], &[], Some(&ctx), &entries);
        assert_eq!(results[0].insert_text, r"cd src\");
        assert_eq!(results[0].kind, SuggestionKind::LocalDir);
    }
}
