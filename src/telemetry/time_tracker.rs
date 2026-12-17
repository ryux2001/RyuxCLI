//! Cronometro automatico por proyecto con pausa por inactividad y persistencia periodica.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Local;
use eframe::egui;

use crate::db::Database;

const FLUSH_INTERVAL_SECS: i64 = 30;
const ACTIVE_OUTPUT_WINDOW: Duration = Duration::from_secs(10);

/// Bloque de tiempo listo para persistirse en `time_sessions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTimeBlock {
    pub project_id: i64,
    pub started_at: String,
    pub ended_at: String,
    pub duration_seconds: i64,
}

/// Instantanea en vivo del estado del cronometro para mostrar en UI / `Datos`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TimeTrackerStatus {
    pub project_id: Option<i64>,
    pub is_running: bool,
    pub unsaved_seconds: i64,
}

#[derive(Debug)]
struct SharedInputState {
    active_project_id: Option<i64>,
    window_focused: bool,
    last_user_interaction: Instant,
    last_terminal_output: Instant,
    inactivity_limit: Duration,
    live_status: TimeTrackerStatus,
}

#[derive(Debug, Clone)]
struct OpenBlock {
    project_id: i64,
    started_at: String,
    seconds: i64,
}

/// Motor puro del cronometro (permite pruebas unitarias deterministicas).
#[derive(Debug, Default)]
struct TimeAccumulator {
    current: Option<OpenBlock>,
}

impl TimeAccumulator {
    fn step(
        &mut self,
        active_project_id: Option<i64>,
        is_active: bool,
        now_rfc3339: &str,
    ) -> Vec<PendingTimeBlock> {
        let mut flushed = Vec::new();

        if !is_active || active_project_id.is_none() {
            if let Some(block) = self.current.take() {
                if block.seconds > 0 {
                    flushed.push(PendingTimeBlock {
                        project_id: block.project_id,
                        started_at: block.started_at,
                        ended_at: now_rfc3339.to_string(),
                        duration_seconds: block.seconds,
                    });
                }
            }
            return flushed;
        }

        let target_proj = active_project_id.expect("checked is_some");

        // Si cambio el proyecto activo, cerrar y volcar el bloque previo.
        if let Some(prev) = self.current.as_ref() {
            if prev.project_id != target_proj {
                if let Some(block) = self.current.take() {
                    if block.seconds > 0 {
                        flushed.push(PendingTimeBlock {
                            project_id: block.project_id,
                            started_at: block.started_at,
                            ended_at: now_rfc3339.to_string(),
                            duration_seconds: block.seconds,
                        });
                    }
                }
            }
        }

        let block = self.current.get_or_insert_with(|| OpenBlock {
            project_id: target_proj,
            started_at: now_rfc3339.to_string(),
            seconds: 0,
        });
        block.seconds += 1;

        if block.seconds >= FLUSH_INTERVAL_SECS {
            let done = self.current.take().expect("current exists");
            flushed.push(PendingTimeBlock {
                project_id: done.project_id,
                started_at: done.started_at,
                ended_at: now_rfc3339.to_string(),
                duration_seconds: done.seconds,
            });
        }

        flushed
    }

    fn flush_remaining(&mut self, now_rfc3339: &str) -> Option<PendingTimeBlock> {
        let block = self.current.take()?;
        if block.seconds <= 0 {
            return None;
        }
        Some(PendingTimeBlock {
            project_id: block.project_id,
            started_at: block.started_at,
            ended_at: now_rfc3339.to_string(),
            duration_seconds: block.seconds,
        })
    }

    fn unsaved_seconds_for(&self, project_id: Option<i64>) -> i64 {
        match (&self.current, project_id) {
            (Some(b), Some(pid)) if b.project_id == pid => b.seconds,
            _ => 0,
        }
    }
}

/// Evalua si el proyecto debe contar tiempo en el instante actual.
fn should_count_time(
    window_focused: bool,
    since_interaction: Duration,
    since_output: Duration,
    inactivity_limit: Duration,
) -> bool {
    let active_focus = window_focused && since_interaction <= inactivity_limit;
    let active_output = since_output <= ACTIVE_OUTPUT_WINDOW.min(inactivity_limit);
    active_focus || active_output
}

/// Servicio en segundo plano que registra sesiones de tiempo por proyecto.
pub struct TimeTracker {
    shared: Arc<Mutex<SharedInputState>>,
    stop_flag: Arc<AtomicBool>,
    pending_rx: mpsc::Receiver<PendingTimeBlock>,
    worker: Option<JoinHandle<()>>,
}

impl TimeTracker {
    /// Arranca el hilo de cronometro (`1s` por tick).
    /// Si `db_path` es `Some`, persiste directamente en SQLite en el hilo de fondo.
    pub fn spawn(
        db_path: Option<PathBuf>,
        inactivity_minutes: u32,
        repaint_ctx: Option<egui::Context>,
    ) -> Self {
        let now = Instant::now();
        let mins = inactivity_minutes.clamp(1, 120) as u64;
        let shared = Arc::new(Mutex::new(SharedInputState {
            active_project_id: None,
            window_focused: true,
            last_user_interaction: now,
            last_terminal_output: now - Duration::from_secs(600),
            inactivity_limit: Duration::from_secs(mins * 60),
            live_status: TimeTrackerStatus::default(),
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (pending_tx, pending_rx) = mpsc::channel::<PendingTimeBlock>();

        let shared_ref = Arc::clone(&shared);
        let stop_ref = Arc::clone(&stop_flag);

        let worker = thread::Builder::new()
            .name("time-tracker".to_string())
            .spawn(move || {
                let mut acc = TimeAccumulator::default();
                let mut bg_db = db_path.as_deref().and_then(|p| Database::open(p).ok());

                while !stop_ref.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_secs(1));
                    if stop_ref.load(Ordering::Acquire) {
                        break;
                    }

                    let (proj_id, is_active) = {
                        let Ok(guard) = shared_ref.lock() else {
                            continue;
                        };
                        let active = guard.active_project_id.is_some()
                            && should_count_time(
                                guard.window_focused,
                                guard.last_user_interaction.elapsed(),
                                guard.last_terminal_output.elapsed(),
                                guard.inactivity_limit,
                            );
                        (guard.active_project_id, active)
                    };

                    let now_str = Local::now().to_rfc3339();
                    let flushed = acc.step(proj_id, is_active, &now_str);
                    let unsaved = acc.unsaved_seconds_for(proj_id);

                    if let Ok(mut guard) = shared_ref.lock() {
                        guard.live_status = TimeTrackerStatus {
                            project_id: proj_id,
                            is_running: is_active,
                            unsaved_seconds: unsaved,
                        };
                    }

                    if !flushed.is_empty() {
                        persist_or_forward(&mut bg_db, &db_path, &pending_tx, flushed);
                        if let Some(ctx) = &repaint_ctx {
                            ctx.request_repaint();
                        }
                    }
                }

                let now_str = Local::now().to_rfc3339();
                if let Some(last) = acc.flush_remaining(&now_str) {
                    persist_or_forward(&mut bg_db, &db_path, &pending_tx, vec![last]);
                }
            })
            .expect("No se pudo iniciar el hilo time-tracker");

        Self {
            shared,
            stop_flag,
            pending_rx,
            worker: Some(worker),
        }
    }

    /// Actualiza señales ligeras desde el hilo UI (sin bloquear ni escribir en SQLite).
    pub fn update_activity(
        &self,
        active_project_id: Option<i64>,
        window_focused: bool,
        had_user_input: bool,
        has_recent_terminal_output: bool,
    ) {
        if let Ok(mut guard) = self.shared.lock() {
            let now = Instant::now();
            guard.active_project_id = active_project_id;
            guard.window_focused = window_focused;
            if had_user_input && window_focused {
                guard.last_user_interaction = now;
            }
            if has_recent_terminal_output {
                guard.last_terminal_output = now;
            }
        }
    }

    /// Cambia en caliente el tiempo de inactividad antes de pausar.
    pub fn set_inactivity_minutes(&self, minutes: u32) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.inactivity_limit = Duration::from_secs(minutes.clamp(1, 120) as u64 * 60);
        }
    }

    /// Estado en vivo (segundos aun no volcados del bloque actual).
    pub fn live_status(&self) -> TimeTrackerStatus {
        self.shared
            .lock()
            .map(|g| g.live_status)
            .unwrap_or_default()
    }

    /// Drena bloques pendientes en caso de modo sin `db_path` (ej. BD en memoria).
    pub fn drain_pending_blocks(&self) -> Vec<PendingTimeBlock> {
        let mut out = Vec::new();
        while let Ok(b) = self.pending_rx.try_recv() {
            out.push(b);
        }
        out
    }

    /// Detiene el hilo y espera su volcado final al cerrar la app.
    pub fn stop(&mut self) -> Vec<PendingTimeBlock> {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        self.drain_pending_blocks()
    }
}

impl Drop for TimeTracker {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn persist_or_forward(
    bg_db: &mut Option<Database>,
    db_path: &Option<PathBuf>,
    pending_tx: &mpsc::Sender<PendingTimeBlock>,
    blocks: Vec<PendingTimeBlock>,
) {
    if bg_db.is_none() {
        if let Some(path) = db_path {
            *bg_db = Database::open(path).ok();
        }
    }

    for block in blocks {
        if let Some(db) = bg_db.as_ref() {
            if db
                .record_time_session(
                    block.project_id,
                    &block.started_at,
                    &block.ended_at,
                    block.duration_seconds,
                )
                .is_ok()
            {
                continue;
            }
        }
        let _ = pending_tx.send(block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_rule_respects_focus_and_output_timeouts() {
        let limit = Duration::from_secs(180);
        assert!(should_count_time(
            true,
            Duration::from_secs(10),
            Duration::from_secs(90),
            limit
        ));
        // Sin foco ni output reciente -> pausa
        assert!(!should_count_time(
            false,
            Duration::from_secs(1),
            Duration::from_secs(40),
            limit
        ));
        // Sin foco pero con output activo en terminal -> sigue contando
        assert!(should_count_time(
            false,
            Duration::from_secs(500),
            Duration::from_secs(2),
            limit
        ));
        // Con foco pero sin interaccion pasada la ventana de inactividad ni output -> pausa
        assert!(!should_count_time(
            true,
            Duration::from_secs(181),
            Duration::from_secs(30),
            limit
        ));
    }

    #[test]
    fn accumulator_flushes_on_interval_project_switch_and_pause() {
        let mut acc = TimeAccumulator::default();
        for _ in 0..29 {
            assert!(acc.step(Some(1), true, "2026-12-15T10:00:00Z").is_empty());
        }
        assert_eq!(acc.unsaved_seconds_for(Some(1)), 29);

        // El segundo 30 dispara flush automatico
        let flushed = acc.step(Some(1), true, "2026-12-15T10:00:30Z");
        assert_eq!(flushed.len(), 1);
        assert_eq!(flushed[0].project_id, 1);
        assert_eq!(flushed[0].duration_seconds, 30);

        // Acumula 4s en proyecto 1 y cambia a proyecto 2 -> vuelca los 4s
        for _ in 0..4 {
            assert!(acc.step(Some(1), true, "2026-12-15T10:01:00Z").is_empty());
        }
        let on_switch = acc.step(Some(2), true, "2026-12-15T10:01:05Z");
        assert_eq!(on_switch.len(), 1);
        assert_eq!(on_switch[0].project_id, 1);
        assert_eq!(on_switch[0].duration_seconds, 4);
        assert_eq!(acc.unsaved_seconds_for(Some(2)), 1);

        // Pausa por inactividad -> vuelca el segundo pendiente del proyecto 2
        let on_pause = acc.step(Some(2), false, "2026-12-15T10:04:05Z");
        assert_eq!(on_pause.len(), 1);
        assert_eq!(on_pause[0].project_id, 2);
        assert_eq!(on_pause[0].duration_seconds, 1);
    }
}
