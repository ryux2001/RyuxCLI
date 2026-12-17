//! Wrapper de `portable-pty` (`cmd.exe` en Windows ConPTY) + hilo lector
//! dedicado + parser ANSI con `vt100`.
//!
//! Disenado para no bloquear nunca el hilo de UI (`egui`) y garantizar el
//! cierre limpio de procesos hijos al cerrar una pestana o salir de la app.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

const SCROLLBACK_LIMIT: usize = 2000;
const MIN_ROWS: u16 = 6;
const MAX_ROWS: u16 = 200;
const MIN_COLS: u16 = 24;
const MAX_COLS: u16 = 400;

/// Estilo de un fragmento contiguo de texto ANSI en una linea de terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanStyle {
    pub fg: vt100::Color,
    pub bg: vt100::Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self {
            fg: vt100::Color::Default,
            bg: vt100::Color::Default,
            bold: false,
            italic: false,
            underline: false,
            inverse: false,
        }
    }
}

/// Segmento de texto con atributos ANSI homogeneos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalSpan {
    pub text: String,
    pub style: SpanStyle,
}

/// Linea ya agrupada en segmentos de estilo, lista para pintar en `egui`.
#[derive(Debug, Clone, Default)]
pub struct TerminalLine {
    pub spans: Vec<TerminalSpan>,
}

/// Modos de terminal activos reportados por `vt100` (pantalla alterna, teclado, pegado).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScreenModes {
    pub alternate_screen: bool,
    pub application_cursor: bool,
    pub bracketed_paste: bool,
}

/// Instantanea inmutable del buffer visible + scrollback de una sesion PTY.
#[derive(Debug, Clone, Default)]
pub struct ScreenSnapshot {
    pub revision: u64,
    pub lines: Vec<TerminalLine>,
    /// Posicion `(fila_en_lines, columna)` del cursor cuando es visible.
    pub cursor: Option<(usize, usize)>,
}

/// Sesion interactiva de `cmd.exe` respaldada por Windows ConPTY y `vt100`.
pub struct PtySession {
    title: String,
    cwd: PathBuf,
    master: Box<dyn MasterPty + Send>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    parser: Arc<Mutex<vt100::Parser>>,
    input_tx: Option<mpsc::Sender<Vec<u8>>>,
    alive: Arc<AtomicBool>,
    revision: Arc<AtomicU64>,
    last_output: Arc<Mutex<Instant>>,
    output_tap: Arc<Mutex<Option<(i64, mpsc::Sender<(i64, Vec<u8>)>)>>>,
    rows: u16,
    cols: u16,
    _reader_thread: Option<JoinHandle<()>>,
    _writer_thread: Option<JoinHandle<()>>,
}

impl PtySession {
    /// Crea una nueva sesion de `cmd.exe` en `working_dir` con UTF-8 (`chcp 65001`).
    pub fn spawn(
        title: impl Into<String>,
        working_dir: PathBuf,
        rows: u16,
        cols: u16,
        repaint_ctx: Option<egui::Context>,
    ) -> Result<Self, String> {
        let rows = rows.clamp(MIN_ROWS, MAX_ROWS);
        let cols = cols.clamp(MIN_COLS, MAX_COLS);

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("No se pudo abrir ConPTY: {e}"))?;

        let effective_dir = if working_dir.is_dir() {
            working_dir
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        };

        let mut cmd = CommandBuilder::new("cmd.exe");
        // /K ejecuta `chcp 65001 >nul` al inicio para habilitar UTF-8 sin ruido visual.
        cmd.arg("/K");
        cmd.arg("chcp 65001 >nul");
        cmd.cwd(&effective_dir);

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("No se pudo iniciar cmd.exe: {e}"))?;
        // Liberar el extremo slave en el proceso padre tras el spawn.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("No se pudo clonar lector PTY: {e}"))?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("No se pudo obtener escritor PTY: {e}"))?;

        let parser = Arc::new(Mutex::new(vt100::Parser::new(rows, cols, SCROLLBACK_LIMIT)));
        let alive = Arc::new(AtomicBool::new(true));
        let revision = Arc::new(AtomicU64::new(1));
        let last_output = Arc::new(Mutex::new(Instant::now()));
        let output_tap: Arc<Mutex<Option<(i64, mpsc::Sender<(i64, Vec<u8>)>)>>> =
            Arc::new(Mutex::new(None));

        // Hilo dedicado de lectura del PTY -> alimenta vt100 y despierta egui.
        let reader_parser = Arc::clone(&parser);
        let reader_alive = Arc::clone(&alive);
        let reader_rev = Arc::clone(&revision);
        let reader_last_output = Arc::clone(&last_output);
        let reader_tap = Arc::clone(&output_tap);
        let reader_ctx = repaint_ctx.clone();

        let reader_thread = thread::Builder::new()
            .name("pty-reader".to_string())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if let Ok(mut guard) = reader_parser.lock() {
                                guard.process(&buf[..n]);
                            }
                            if let Ok(mut ts) = reader_last_output.lock() {
                                *ts = Instant::now();
                            }
                            if let Ok(guard) = reader_tap.lock() {
                                if let Some((proj_id, tx)) = guard.as_ref() {
                                    let _ = tx.send((*proj_id, buf[..n].to_vec()));
                                }
                            }
                            reader_rev.fetch_add(1, Ordering::Release);
                            if let Some(ctx) = &reader_ctx {
                                ctx.request_repaint();
                            }
                        }
                        Err(_) => break,
                    }
                }
                reader_alive.store(false, Ordering::Release);
                reader_rev.fetch_add(1, Ordering::Release);
                if let Some(ctx) = &reader_ctx {
                    ctx.request_repaint();
                }
            })
            .map_err(|e| format!("No se pudo lanzar hilo lector PTY: {e}"))?;

        // Hilo dedicado de escritura para evitar cualquier bloqueo en la UI.
        let (input_tx, input_rx) = mpsc::channel::<Vec<u8>>();
        let writer_thread = thread::Builder::new()
            .name("pty-writer".to_string())
            .spawn(move || {
                while let Ok(bytes) = input_rx.recv() {
                    if writer.write_all(&bytes).is_err() {
                        break;
                    }
                    if writer.flush().is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("No se pudo lanzar hilo escritor PTY: {e}"))?;

        Ok(Self {
            title: title.into(),
            cwd: effective_dir,
            master: pair.master,
            child: Arc::new(Mutex::new(child)),
            parser,
            input_tx: Some(input_tx),
            alive,
            revision,
            last_output,
            output_tap,
            rows,
            cols,
            _reader_thread: Some(reader_thread),
            _writer_thread: Some(writer_thread),
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Conecta un canal no bloqueante para inspeccion pasiva de telemetria sobre el stream PTY.
    pub fn set_telemetry_tap(&self, project_id: i64, tx: mpsc::Sender<(i64, Vec<u8>)>) {
        if let Ok(mut guard) = self.output_tap.lock() {
            *guard = Some((project_id, tx));
        }
    }

    /// Indica si la terminal produjo salida recientemente (util para el indicador visual).
    pub fn has_recent_output(&self, window: Duration) -> bool {
        self.last_output
            .lock()
            .map(|ts| ts.elapsed() <= window)
            .unwrap_or(false)
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Envia bytes crudos al proceso `cmd.exe` sin bloquear la UI.
    pub fn send_bytes(&self, bytes: Vec<u8>) {
        if let Some(tx) = &self.input_tx {
            let _ = tx.send(bytes);
        }
    }

    /// Envia un comando seguido de `\r\n` y actualiza `cwd` de forma optimista ante `cd`.
    pub fn send_command(&mut self, command: &str) {
        self.try_track_cwd(command);
        let mut payload = Vec::with_capacity(command.len() + 2);
        payload.extend_from_slice(command.as_bytes());
        payload.extend_from_slice(b"\r\n");
        self.send_bytes(payload);
    }

    /// Envia bytes arbitrarios en crudo al hilo escritor del PTY (uso directo TUI / REPL).
    pub fn send_raw_bytes(&self, bytes: Vec<u8>) {
        self.send_bytes(bytes);
    }

    /// Envia texto pegado respetando `bracketed_paste` si el programa activo lo solicito.
    pub fn send_paste(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.screen_modes().bracketed_paste {
            let mut payload = Vec::with_capacity(normalized.len() + 12);
            payload.extend_from_slice(b"\x1b[200~");
            payload.extend_from_slice(normalized.as_bytes());
            payload.extend_from_slice(b"\x1b[201~");
            self.send_bytes(payload);
        } else {
            self.send_bytes(normalized.into_bytes());
        }
    }

    /// Devuelve los modos activos del parser `vt100` (pantalla alterna, DECCKM, bracketed paste).
    pub fn screen_modes(&self) -> ScreenModes {
        self.parser
            .lock()
            .map(|guard| {
                let s = guard.screen();
                ScreenModes {
                    alternate_screen: s.alternate_screen(),
                    application_cursor: s.application_cursor(),
                    bracketed_paste: s.bracketed_paste(),
                }
            })
            .unwrap_or_default()
    }

    /// Envia `Ctrl+C` (ETX `0x03`) al PTY activo.
    pub fn send_ctrl_c(&self) {
        self.send_bytes(vec![0x03]);
    }

    /// Limpia el buffer visual (`vt100`) y envia `cls` al `cmd.exe` para redibujar el prompt.
    pub fn clear_screen(&mut self) {
        if let Ok(mut guard) = self.parser.lock() {
            *guard = vt100::Parser::new(self.rows, self.cols, SCROLLBACK_LIMIT);
        }
        self.revision.fetch_add(1, Ordering::Release);
        self.send_bytes(b"cls\r\n".to_vec());
    }

    /// Redimensiona ConPTY y el parser `vt100` solo cuando cambian las dimensiones.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let rows = rows.clamp(MIN_ROWS, MAX_ROWS);
        let cols = cols.clamp(MIN_COLS, MAX_COLS);
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;

        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
        if let Ok(mut guard) = self.parser.lock() {
            guard.set_size(rows, cols);
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Construye una instantanea renderizable (scrollback + pantalla activa) desde `vt100`.
    pub fn snapshot(&self) -> ScreenSnapshot {
        let rev = self.revision();
        let Ok(mut guard) = self.parser.lock() else {
            return ScreenSnapshot::default();
        };

        let (rows, cols) = guard.screen().size();
        let in_alt_screen = guard.screen().alternate_screen();

        let mut lines = Vec::new();

        // Extraer scrollback solo en pantalla principal (en modo alterno no aplica scrollback).
        if !in_alt_screen {
            guard.set_scrollback(usize::MAX);
            let max_sb = guard.screen().scrollback();

            if max_sb > 0 && rows > 0 {
                let rows_usize = rows as usize;
                let mut remaining = max_sb;
                while remaining > 0 {
                    guard.set_scrollback(remaining);
                    let take = remaining.min(rows_usize);
                    for r in 0..take {
                        lines.push(extract_row(guard.screen(), r as u16, cols));
                    }
                    remaining -= take;
                }
            }

            guard.set_scrollback(0);
        }

        let scrollback_len = lines.len();
        let (cursor_row, cursor_col) = guard.screen().cursor_position();
        let cursor_visible = !guard.screen().hide_cursor();

        // Pantalla visible actual.
        let mut active_lines = Vec::with_capacity(rows as usize);
        for r in 0..rows {
            active_lines.push(extract_row(guard.screen(), r, cols));
        }

        // Recortar lineas vacias por debajo del cursor para un aspecto limpio estilo Warp.
        let mut last_non_empty = cursor_row as usize;
        for (idx, line) in active_lines.iter().enumerate() {
            if !line.spans.is_empty() && idx > last_non_empty {
                last_non_empty = idx;
            }
        }
        let visible_len = (last_non_empty + 1).min(active_lines.len());
        active_lines.truncate(visible_len);

        lines.extend(active_lines);

        let cursor = if cursor_visible {
            let line_idx = scrollback_len + (cursor_row as usize);
            if line_idx < lines.len() {
                Some((line_idx, cursor_col as usize))
            } else {
                None
            }
        } else {
            None
        };

        ScreenSnapshot {
            revision: rev,
            lines,
            cursor,
        }
    }

    /// Termina limpiamente el proceso hijo `cmd.exe` y sus canales.
    pub fn close(&mut self) {
        self.input_tx.take();
        self.alive.store(false, Ordering::Release);
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.try_wait();
        }
    }

    /// Seguimiento ligero de `cd` / cambio de unidad para reflejar el directorio en la barra inferior.
    fn try_track_cwd(&mut self, command: &str) {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return;
        }

        // Cambio de unidad en Windows: ej. `D:` o `c:`
        if trimmed.len() == 2 && trimmed.ends_with(':') {
            let drive = format!("{}\\", trimmed.to_ascii_uppercase());
            let candidate = PathBuf::from(drive);
            if candidate.is_dir() {
                self.cwd = candidate;
            }
            return;
        }

        let lower = trimmed.to_ascii_lowercase();
        let rest = if lower == "cd" || lower == "chdir" {
            return;
        } else if lower.starts_with("cd ") {
            trimmed[3..].trim()
        } else if lower.starts_with("cd\\") || lower.starts_with("cd/") || lower.starts_with("cd..")
        {
            trimmed[2..].trim()
        } else if lower.starts_with("chdir ") {
            trimmed[6..].trim()
        } else {
            return;
        };

        // Ignorar modificador /d de cmd.exe (`cd /d D:\Ruta`).
        let target_raw = if rest.to_ascii_lowercase().starts_with("/d ") {
            rest[3..].trim()
        } else {
            rest
        };
        let target_clean = target_raw.trim_matches('"');
        if target_clean.is_empty() {
            return;
        }

        let candidate = if Path::new(target_clean).is_absolute() {
            PathBuf::from(target_clean)
        } else {
            self.cwd.join(target_clean)
        };

        if let Ok(canonical) = std::fs::canonicalize(&candidate) {
            if canonical.is_dir() {
                self.cwd = strip_windows_verbatim_prefix(canonical);
            }
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.close();
    }
}

/// Extrae una fila del `vt100::Screen` agrupando celdas contiguas con el mismo estilo ANSI.
fn extract_row(screen: &vt100::Screen, row: u16, cols: u16) -> TerminalLine {
    // Determinar la ultima columna con contenido o con fondo/inverso visible.
    let mut last_used_col: Option<u16> = None;
    for c in 0..cols {
        if let Some(cell) = screen.cell(row, c) {
            if cell.has_contents()
                || cell.bgcolor() != vt100::Color::Default
                || cell.inverse()
                || cell.underline()
            {
                last_used_col = Some(c);
            }
        }
    }

    let Some(end_col) = last_used_col else {
        return TerminalLine::default();
    };

    let mut spans: Vec<TerminalSpan> = Vec::new();
    let mut current_style: Option<SpanStyle> = None;
    let mut current_text = String::new();

    for c in 0..=end_col {
        let Some(cell) = screen.cell(row, c) else {
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }

        let style = SpanStyle {
            fg: cell.fgcolor(),
            bg: cell.bgcolor(),
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
            inverse: cell.inverse(),
        };

        let ch_text = if cell.has_contents() {
            cell.contents()
        } else {
            " ".to_string()
        };

        if current_style == Some(style) {
            current_text.push_str(&ch_text);
        } else {
            if let Some(prev_style) = current_style.take() {
                spans.push(TerminalSpan {
                    text: std::mem::take(&mut current_text),
                    style: prev_style,
                });
            }
            current_style = Some(style);
            current_text.push_str(&ch_text);
        }
    }

    if let Some(last_style) = current_style {
        if !current_text.is_empty() {
            spans.push(TerminalSpan {
                text: current_text,
                style: last_style,
            });
        }
    }

    TerminalLine { spans }
}

/// Elimina el prefijo `\\?\` que `std::fs::canonicalize` agrega en Windows para mostrar rutas limpias.
fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vt100_ansi_extracts_colored_spans() {
        let mut parser = vt100::Parser::new(10, 40, 100);
        parser.process(b"\x1b[32mOK\x1b[0m hola");
        let line = extract_row(parser.screen(), 0, 40);
        assert_eq!(line.spans.len(), 2);
        assert_eq!(line.spans[0].text, "OK");
        assert_eq!(line.spans[0].style.fg, vt100::Color::Idx(2));
        assert_eq!(line.spans[1].text, " hola");
        assert_eq!(line.spans[1].style.fg, vt100::Color::Default);
    }

    #[test]
    fn strip_verbatim_prefix_works() {
        let p = PathBuf::from(r"\\?\D:\Rynaldo\Proyectos\Terminal");
        assert_eq!(
            strip_windows_verbatim_prefix(p),
            PathBuf::from(r"D:\Rynaldo\Proyectos\Terminal")
        );
    }

    #[test]
    fn pty_session_spawns_runs_echo_and_closes_cleanly() {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut session =
            PtySession::spawn("Test", dir, 24, 80, None).expect("debe abrir cmd.exe en ConPTY");

        session.send_command("echo CLI_RUST_PHASE1_OK");

        let deadline = Instant::now() + Duration::from_secs(6);
        let mut found = false;
        while Instant::now() < deadline {
            let snap = session.snapshot();
            let full_text: String = snap
                .lines
                .iter()
                .map(|l| {
                    l.spans
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n");
            if full_text.contains("CLI_RUST_PHASE1_OK") {
                found = true;
                break;
            }
            thread::sleep(Duration::from_millis(80));
        }

        session.close();
        assert!(
            found,
            "La salida de cmd.exe debia contener CLI_RUST_PHASE1_OK"
        );
    }
}
