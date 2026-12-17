//! Estado global (`AppState`) y bucle principal de interfaz (`eframe::App`).
//!
//! Coordina:
//! - Persistencia en SQLite (`projects`, `terminal_tabs`).
//! - Sesiones concurrentes de `cmd.exe` por proyecto (vivas en segundo plano).
//! - Deteccion asincrona de rama Git (`GitInfoWorker`) y redibujo reactivo (`ctx.request_repaint()`).
//! - Alternancia entre `Vista Terminal` y `Vista Datos` + modal de Ajustes Globales.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::db::metrics::{GlobalSettings, ModelRateRecord, ProjectTokenSummary};
use crate::db::tasks::TaskRecord;
use crate::db::Database;
use crate::telemetry::antigravity::{AntigravityMonitor, ProjectTarget};
use crate::telemetry::time_tracker::TimeTracker;
use crate::terminal::git_info::GitInfoWorker;
use crate::terminal::pty_session::PtySession;
use crate::terminal::suggestions::CommandSuggester;
use crate::ui::data_view::{DataMetricsContext, DataViewActions, DataViewState};
use crate::ui::settings_modal::{SettingsModalState, SettingsProjectItem};
use crate::ui::sidebar::{SidebarProjectItem, SidebarState, SidebarTerminalItem};
use crate::ui::terminal_view::{TerminalPaneContext, TerminalViewState};
use crate::ui::{data_view, settings_modal, sidebar, theme};

const MAX_VISIBLE_PANES: usize = 3;
const METRICS_CACHE_TTL: Duration = Duration::from_secs(2);

/// Vista activa en el area principal de la aplicacion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainView {
    #[default]
    Terminal,
    Data,
}

struct ProjectEntry {
    id: i64,
    name: String,
    root_path: PathBuf,
    expanded: bool,
    terminals: Vec<TerminalTab>,
    tasks: Vec<TaskRecord>,
}

struct TerminalTab {
    id: i64,
    session: PtySession,
    view_state: TerminalViewState,
}

/// Estado raiz de la aplicacion `cli-rust`.
pub struct AppState {
    db: Database,
    projects: Vec<ProjectEntry>,
    active_project: usize,
    active_terminal: usize,
    visible_panes: Vec<i64>,
    focused_pane: usize,
    current_view: MainView,
    sidebar_state: SidebarState,
    data_view_state: DataViewState,
    settings_state: SettingsModalState,
    model_rates: Vec<ModelRateRecord>,
    global_settings: GlobalSettings,
    cached_metrics: HashMap<i64, (ProjectTokenSummary, Instant)>,
    time_tracker: TimeTracker,
    antigravity_monitor: AntigravityMonitor,
    last_synced_active_project_id: Option<i64>,
    git_worker: GitInfoWorker,
    suggester: CommandSuggester,
    startup_error: Option<String>,
}

impl AppState {
    /// Inicializa SQLite, carga proyectos y levanta sus terminales guardadas.
    pub fn new(ctx: &egui::Context) -> Self {
        theme::apply_theme(ctx);

        let mut startup_error = None;
        let default_db_path = Database::default_path();
        let (db, bg_db_path) = match Database::open(&default_db_path) {
            Ok(db) => (db, Some(default_db_path)),
            Err(err) => {
                startup_error = Some(err);
                (
                    Database::open_in_memory()
                        .expect("No se pudo abrir SQLite ni siquiera en memoria"),
                    None,
                )
            }
        };

        let global_settings = db.load_global_settings();
        let model_rates = db.list_model_rates().unwrap_or_default();
        let mut settings_state = SettingsModalState::default();
        settings_state.load_global_settings(&global_settings);

        let mut project_records = db.list_projects().unwrap_or_default();

        // Primer arranque: crear proyecto inicial con el directorio actual y una terminal.
        if project_records.is_empty() {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let default_name = cwd
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Proyecto 1")
                .to_string();

            match db.create_project(&default_name, &cwd) {
                Ok(created) => {
                    let _ = db.create_terminal_tab(created.id, "cmd.exe");
                    project_records.push(created);
                }
                Err(err) => {
                    startup_error = Some(err);
                }
            }
        }

        let mut projects = Vec::with_capacity(project_records.len());
        for (idx, rec) in project_records.into_iter().enumerate() {
            let tabs_records = db.list_terminal_tabs(rec.id).unwrap_or_default();
            let mut terminals = Vec::with_capacity(tabs_records.len());

            for tab_rec in tabs_records {
                match PtySession::spawn(
                    tab_rec.title,
                    rec.root_path.clone(),
                    28,
                    100,
                    Some(ctx.clone()),
                ) {
                    Ok(session) => {
                        terminals.push(TerminalTab {
                            id: tab_rec.id,
                            session,
                            view_state: TerminalViewState::default(),
                        });
                    }
                    Err(err) => {
                        startup_error = Some(err);
                    }
                }
            }

            let tasks = db.list_tasks(rec.id).unwrap_or_default();
            projects.push(ProjectEntry {
                id: rec.id,
                name: rec.name,
                root_path: rec.root_path,
                expanded: idx == 0,
                terminals,
                tasks,
            });
        }

        let initial_panes = projects
            .first()
            .and_then(|p| p.terminals.first())
            .map(|t| vec![t.id])
            .unwrap_or_default();

        let project_targets: Vec<ProjectTarget> = projects
            .iter()
            .map(|p| ProjectTarget {
                id: p.id,
                root_path: p.root_path.clone(),
            })
            .collect();
        let active_proj_id = projects.first().map(|p| p.id);

        let time_tracker = TimeTracker::spawn(
            bg_db_path.clone(),
            global_settings.inactivity_minutes,
            Some(ctx.clone()),
        );
        let antigravity_monitor = AntigravityMonitor::spawn(
            bg_db_path,
            global_settings.watch_paths.clone(),
            project_targets,
            active_proj_id,
            Some(ctx.clone()),
        );

        let pty_tap = antigravity_monitor.pty_sender();
        for project in &projects {
            for tab in &project.terminals {
                tab.session.set_telemetry_tap(project.id, pty_tap.clone());
            }
        }

        Self {
            db,
            projects,
            active_project: 0,
            active_terminal: 0,
            visible_panes: initial_panes,
            focused_pane: 0,
            current_view: MainView::Terminal,
            sidebar_state: SidebarState::default(),
            data_view_state: DataViewState::default(),
            settings_state,
            model_rates,
            global_settings,
            cached_metrics: HashMap::new(),
            time_tracker,
            antigravity_monitor,
            last_synced_active_project_id: active_proj_id,
            git_worker: GitInfoWorker::new(Some(ctx.clone())),
            suggester: CommandSuggester::new(Some(ctx.clone())),
            startup_error,
        }
    }

    fn open_new_terminal(&mut self, ctx: &egui::Context, proj_idx: usize) {
        let Some(project) = self.projects.get_mut(proj_idx) else {
            return;
        };

        let next_num = project.terminals.len() + 1;
        let title = if project.terminals.is_empty() {
            "cmd.exe".to_string()
        } else {
            format!("Terminal {next_num}")
        };

        let tab_rec = match self.db.create_terminal_tab(project.id, &title) {
            Ok(rec) => rec,
            Err(err) => {
                self.startup_error = Some(err);
                return;
            }
        };

        match PtySession::spawn(
            tab_rec.title,
            project.root_path.clone(),
            28,
            100,
            Some(ctx.clone()),
        ) {
            Ok(session) => {
                session.set_telemetry_tap(project.id, self.antigravity_monitor.pty_sender());
                let new_tab_id = tab_rec.id;
                project.terminals.push(TerminalTab {
                    id: new_tab_id,
                    session,
                    view_state: TerminalViewState::default(),
                });
                project.expanded = true;
                let term_idx = project.terminals.len() - 1;
                self.startup_error = None;
                self.show_tab_after_create(proj_idx, term_idx, new_tab_id);
            }
            Err(err) => {
                let _ = self.db.delete_terminal_tab(tab_rec.id);
                self.startup_error = Some(err);
            }
        }
    }

    fn rename_terminal(&mut self, proj_idx: usize, term_idx: usize, new_title: String) {
        let Some(tab) = self
            .projects
            .get_mut(proj_idx)
            .and_then(|p| p.terminals.get_mut(term_idx))
        else {
            return;
        };

        if let Err(err) = self.db.rename_terminal_tab(tab.id, &new_title) {
            self.startup_error = Some(err);
            return;
        }
        tab.session.set_title(new_title);
    }

    fn close_terminal(&mut self, proj_idx: usize, term_idx: usize) {
        let Some(project) = self.projects.get_mut(proj_idx) else {
            return;
        };
        if term_idx >= project.terminals.len() {
            return;
        }

        let mut removed = project.terminals.remove(term_idx);
        removed.session.close();
        if let Err(err) = self.db.delete_terminal_tab(removed.id) {
            self.startup_error = Some(err);
        }

        if proj_idx == self.active_project {
            if project.terminals.is_empty() {
                self.active_terminal = 0;
            } else if self.active_terminal >= project.terminals.len() {
                self.active_terminal = project.terminals.len() - 1;
            } else if term_idx < self.active_terminal {
                self.active_terminal -= 1;
            }
        }
        self.sync_visible_panes();
    }

    fn restart_terminal_at(&mut self, ctx: &egui::Context, proj_idx: usize, term_idx: usize) {
        let Some(project) = self.projects.get_mut(proj_idx) else {
            return;
        };
        let project_id = project.id;
        let root_path = project.root_path.clone();

        if let Some(tab) = project.terminals.get_mut(term_idx) {
            let title = tab.session.title().to_string();
            match PtySession::spawn(title, root_path, 28, 100, Some(ctx.clone())) {
                Ok(new_session) => {
                    new_session.set_telemetry_tap(project_id, self.antigravity_monitor.pty_sender());
                    tab.session.close();
                    tab.session = new_session;
                    tab.view_state.request_focus();
                    self.startup_error = None;
                }
                Err(err) => {
                    self.startup_error = Some(err);
                }
            }
        } else {
            self.open_new_terminal(ctx, proj_idx);
        }
    }

    fn create_project(&mut self, ctx: &egui::Context, name: String, path: PathBuf) {
        let rec = match self.db.create_project(&name, &path) {
            Ok(rec) => rec,
            Err(err) => {
                self.settings_state.set_error(err);
                return;
            }
        };

        let mut terminals = Vec::new();
        if let Ok(tab_rec) = self.db.create_terminal_tab(rec.id, "cmd.exe") {
            match PtySession::spawn(
                tab_rec.title,
                rec.root_path.clone(),
                28,
                100,
                Some(ctx.clone()),
            ) {
                Ok(session) => {
                    session.set_telemetry_tap(rec.id, self.antigravity_monitor.pty_sender());
                    terminals.push(TerminalTab {
                        id: tab_rec.id,
                        session,
                        view_state: TerminalViewState::default(),
                    });
                }
                Err(err) => {
                    self.settings_state.set_error(err);
                }
            }
        }

        let first_tab_id = terminals.first().map(|t| t.id);
        self.projects.push(ProjectEntry {
            id: rec.id,
            name: rec.name,
            root_path: rec.root_path,
            expanded: true,
            terminals,
            tasks: Vec::new(),
        });

        let proj_idx = self.projects.len() - 1;
        if let Some(tab_id) = first_tab_id {
            self.show_tab_after_create(proj_idx, 0, tab_id);
        } else {
            self.active_project = proj_idx;
            self.active_terminal = 0;
            self.current_view = MainView::Terminal;
        }
        self.settings_state.new_name.clear();
        self.settings_state.set_success("Proyecto creado y guardado.");
        self.sync_telemetry_projects();
    }

    fn update_project(&mut self, id: i64, name: String, path: PathBuf) {
        let normalized = match self.db.update_project(id, &name, &path) {
            Ok(p) => p,
            Err(err) => {
                self.settings_state.set_error(err);
                return;
            }
        };

        if let Some(proj) = self.projects.iter_mut().find(|p| p.id == id) {
            proj.name = name.trim().to_string();
            proj.root_path = normalized;
        }
        self.settings_state.editing_id = None;
        self.settings_state
            .set_success("Proyecto actualizado correctamente.");
        self.sync_telemetry_projects();
    }

    fn delete_project(&mut self, id: i64) {
        let Some(idx) = self.projects.iter().position(|p| p.id == id) else {
            return;
        };

        if let Err(err) = self.db.delete_project(id) {
            self.settings_state.set_error(err);
            return;
        }

        let mut removed = self.projects.remove(idx);
        for tab in &mut removed.terminals {
            tab.session.close();
        }

        if self.projects.is_empty() {
            self.active_project = 0;
            self.active_terminal = 0;
        } else {
            if self.active_project >= self.projects.len() {
                self.active_project = self.projects.len() - 1;
            } else if idx < self.active_project {
                self.active_project -= 1;
            }
            self.active_terminal = 0;
        }

        self.settings_state.editing_id = None;
        self.settings_state.set_success("Proyecto eliminado.");
        self.sync_visible_panes();
        self.sync_telemetry_projects();
    }

    fn sync_telemetry_projects(&self) {
        let targets: Vec<ProjectTarget> = self
            .projects
            .iter()
            .map(|p| ProjectTarget {
                id: p.id,
                root_path: p.root_path.clone(),
            })
            .collect();
        let active_id = self.projects.get(self.active_project).map(|p| p.id);
        self.antigravity_monitor.update_context(targets, active_id);
    }

    fn metrics_for_project(&mut self, project_id: i64) -> ProjectTokenSummary {
        let needs_refresh = self
            .cached_metrics
            .get(&project_id)
            .map(|(_, ts)| ts.elapsed() >= METRICS_CACHE_TTL)
            .unwrap_or(true);
        if needs_refresh {
            let summary = self
                .db
                .project_token_summary(project_id)
                .unwrap_or_default();
            self.cached_metrics
                .insert(project_id, (summary, Instant::now()));
        }
        self.cached_metrics
            .get(&project_id)
            .map(|(s, _)| s.clone())
            .unwrap_or_default()
    }

    fn flush_memory_telemetry_if_needed(&mut self) {
        for block in self.time_tracker.drain_pending_blocks() {
            let _ = self.db.record_time_session(
                block.project_id,
                &block.started_at,
                &block.ended_at,
                block.duration_seconds,
            );
            self.cached_metrics.remove(&block.project_id);
        }
        for ev in self.antigravity_monitor.drain_pending_events() {
            let proj_id = ev.project_id;
            if self.db.insert_token_usage_dedup(&ev).unwrap_or(false) {
                self.cached_metrics.remove(&proj_id);
            }
        }
    }

    fn find_tab_indices(&self, tab_id: i64) -> Option<(usize, usize)> {
        for (p_idx, project) in self.projects.iter().enumerate() {
            if let Some(t_idx) = project.terminals.iter().position(|t| t.id == tab_id) {
                return Some((p_idx, t_idx));
            }
        }
        None
    }

    fn tab_id_at(&self, proj_idx: usize, term_idx: usize) -> Option<i64> {
        self.projects
            .get(proj_idx)
            .and_then(|p| p.terminals.get(term_idx))
            .map(|t| t.id)
    }

    fn focus_pane_index(&mut self, pane_idx: usize) {
        if pane_idx >= self.visible_panes.len() {
            return;
        }
        self.focused_pane = pane_idx;
        let tab_id = self.visible_panes[pane_idx];
        if let Some((p_idx, t_idx)) = self.find_tab_indices(tab_id) {
            self.active_project = p_idx;
            self.active_terminal = t_idx;
            if let Some(tab) = self
                .projects
                .get_mut(p_idx)
                .and_then(|p| p.terminals.get_mut(t_idx))
            {
                tab.view_state.request_focus();
            }
        }
    }

    fn sync_visible_panes(&mut self) {
        let projects = &self.projects;
        self.visible_panes.retain(|tab_id| {
            projects
                .iter()
                .any(|p| p.terminals.iter().any(|t| t.id == *tab_id))
        });

        if self.visible_panes.is_empty() {
            if let Some(id) = self.tab_id_at(self.active_project, self.active_terminal) {
                self.visible_panes.push(id);
            } else if let Some(id) = self
                .projects
                .iter()
                .flat_map(|p| p.terminals.iter())
                .next()
                .map(|t| t.id)
            {
                self.visible_panes.push(id);
            }
        }

        if self.visible_panes.is_empty() {
            self.focused_pane = 0;
            return;
        }
        if self.focused_pane >= self.visible_panes.len() {
            self.focused_pane = self.visible_panes.len() - 1;
        }
        let focused_id = self.visible_panes[self.focused_pane];
        if let Some((p_idx, t_idx)) = self.find_tab_indices(focused_id) {
            self.active_project = p_idx;
            self.active_terminal = t_idx;
        }
    }

    fn show_tab_after_create(&mut self, proj_idx: usize, term_idx: usize, tab_id: i64) {
        if self.visible_panes.is_empty()
            || (self.visible_panes.len() > 1 && self.visible_panes.len() < MAX_VISIBLE_PANES)
        {
            self.visible_panes.push(tab_id);
            self.focused_pane = self.visible_panes.len() - 1;
        } else {
            let slot = self.focused_pane.min(self.visible_panes.len() - 1);
            self.visible_panes[slot] = tab_id;
            self.focused_pane = slot;
        }
        self.active_project = proj_idx;
        self.active_terminal = term_idx;
        self.current_view = MainView::Terminal;
    }

    fn select_terminal_normal(&mut self, proj_idx: usize, term_idx: usize) {
        let Some(tab_id) = self.tab_id_at(proj_idx, term_idx) else {
            return;
        };
        if let Some(existing_pos) = self.visible_panes.iter().position(|&id| id == tab_id) {
            self.focused_pane = existing_pos;
        } else if self.visible_panes.is_empty() {
            self.visible_panes.push(tab_id);
            self.focused_pane = 0;
        } else {
            let slot = self.focused_pane.min(self.visible_panes.len() - 1);
            self.visible_panes[slot] = tab_id;
            self.focused_pane = slot;
        }
        self.current_view = MainView::Terminal;
        self.focus_pane_index(self.focused_pane);
    }

    fn open_terminal_in_split(&mut self, proj_idx: usize, term_idx: usize) {
        let Some(tab_id) = self.tab_id_at(proj_idx, term_idx) else {
            return;
        };
        if let Some(existing_pos) = self.visible_panes.iter().position(|&id| id == tab_id) {
            self.focused_pane = existing_pos;
        } else if self.visible_panes.len() < MAX_VISIBLE_PANES {
            self.visible_panes.push(tab_id);
            self.focused_pane = self.visible_panes.len() - 1;
        } else {
            let slot = self.focused_pane.min(self.visible_panes.len() - 1);
            self.visible_panes[slot] = tab_id;
            self.focused_pane = slot;
        }
        self.current_view = MainView::Terminal;
        self.focus_pane_index(self.focused_pane);
    }

    fn close_split_pane(&mut self, pane_idx: usize) {
        if self.visible_panes.len() <= 1 || pane_idx >= self.visible_panes.len() {
            return;
        }
        self.visible_panes.remove(pane_idx);
        if self.focused_pane >= self.visible_panes.len() {
            self.focused_pane = self.visible_panes.len() - 1;
        } else if pane_idx < self.focused_pane {
            self.focused_pane -= 1;
        }
        self.sync_visible_panes();
        self.focus_pane_index(self.focused_pane);
    }

    fn refresh_project_tasks(&mut self, project_id: i64) {
        if let Some(proj) = self.projects.iter_mut().find(|p| p.id == project_id) {
            if let Ok(tasks) = self.db.list_tasks(project_id) {
                proj.tasks = tasks;
            }
        }
    }

    fn handle_data_actions(&mut self, project_id: i64, actions: DataViewActions) {
        if let Some(new_task) = actions.create_task {
            match self.db.create_task(&new_task) {
                Ok(created) => {
                    self.refresh_project_tasks(project_id);
                    self.data_view_state.push_feedback_block(
                        project_id,
                        "/Crear tareas",
                        &format!(
                            "✓ Tarea #{} creada: \"{}\" [{}]",
                            created.id,
                            created.title,
                            created.priority.label()
                        ),
                        false,
                    );
                }
                Err(err) => {
                    self.data_view_state
                        .push_feedback_block(project_id, "/Crear tareas", &err, true);
                }
            }
        }

        if let Some(update) = actions.update_task {
            match self.db.update_task(&update) {
                Ok(updated) => {
                    self.refresh_project_tasks(project_id);
                    self.data_view_state.push_feedback_block(
                        project_id,
                        "/Editar tareas",
                        &format!(
                            "✓ Tarea #{} actualizada: \"{}\" [{} · {}]",
                            updated.id,
                            updated.title,
                            updated.priority.label(),
                            updated.status.label()
                        ),
                        false,
                    );
                }
                Err(err) => {
                    self.data_view_state
                        .push_feedback_block(project_id, "/Editar tareas", &err, true);
                }
            }
        }

        if let Some(updates) = actions.batch_complete {
            if updates.is_empty() {
                self.data_view_state.push_feedback_block(
                    project_id,
                    "/Completar tareas",
                    "Sin cambios en el estado de las tareas.",
                    false,
                );
            } else {
                match self.db.set_tasks_completed_batch(&updates) {
                    Ok(changed) => {
                        self.refresh_project_tasks(project_id);
                        self.data_view_state.push_feedback_block(
                            project_id,
                            "/Completar tareas",
                            &format!("✓ Se actualizaron {changed} tarea(s)."),
                            false,
                        );
                    }
                    Err(err) => {
                        self.data_view_state.push_feedback_block(
                            project_id,
                            "/Completar tareas",
                            &err,
                            true,
                        );
                    }
                }
            }
        }

        if let Some(task_id) = actions.delete_task_id {
            match self.db.delete_task(task_id) {
                Ok(true) => {
                    self.refresh_project_tasks(project_id);
                    self.data_view_state.push_feedback_block(
                        project_id,
                        "/Eliminar tareas",
                        &format!("✓ Tarea #{task_id} eliminada."),
                        false,
                    );
                }
                Ok(false) => {
                    self.data_view_state.push_feedback_block(
                        project_id,
                        "/Eliminar tareas",
                        &format!("La tarea #{task_id} ya no existia."),
                        true,
                    );
                }
                Err(err) => {
                    self.data_view_state.push_feedback_block(
                        project_id,
                        "/Eliminar tareas",
                        &err,
                        true,
                    );
                }
            }
        }
    }
}

impl eframe::App for AppState {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Recoger resultados listos del worker Git, sugerencias y buffers pendientes de telemetria.
        self.git_worker.poll_results();
        self.suggester.poll_results();
        self.flush_memory_telemetry_if_needed();

        let active_proj_id = self.projects.get(self.active_project).map(|p| p.id);
        let (window_focused, had_user_input) =
            ctx.input(|i| (i.focused, !i.events.is_empty()));
        let active_has_output = self
            .projects
            .get(self.active_project)
            .map(|p| {
                p.terminals
                    .iter()
                    .any(|t| t.session.has_recent_output(Duration::from_secs(4)))
            })
            .unwrap_or(false);
        self.time_tracker.update_activity(
            active_proj_id,
            window_focused,
            had_user_input,
            active_has_output,
        );
        if active_proj_id != self.last_synced_active_project_id {
            self.last_synced_active_project_id = active_proj_id;
            self.sync_telemetry_projects();
        }

        // 1) Sidebar izquierdo
        let sidebar_items: Vec<SidebarProjectItem<'_>> = self
            .projects
            .iter()
            .enumerate()
            .map(|(p_idx, project)| {
                let is_active_project = p_idx == self.active_project;
                let is_running = project.terminals.iter().any(|t| t.session.is_alive());
                let has_recent_activity = project
                    .terminals
                    .iter()
                    .any(|t| t.session.has_recent_output(Duration::from_secs(4)));

                let terminals = project
                    .terminals
                    .iter()
                    .enumerate()
                    .map(|(t_idx, tab)| SidebarTerminalItem {
                        id: tab.id,
                        title: tab.session.title(),
                        is_selected: is_active_project && t_idx == self.active_terminal,
                        is_visible_in_split: self.visible_panes.len() > 1
                            && self.visible_panes.contains(&tab.id),
                        is_alive: tab.session.is_alive(),
                    })
                    .collect();

                SidebarProjectItem {
                    id: project.id,
                    name: &project.name,
                    expanded: project.expanded,
                    is_active_project,
                    is_running,
                    has_recent_activity,
                    terminals,
                }
            })
            .collect();

        let sidebar_actions = sidebar::show(
            ctx,
            &mut self.sidebar_state,
            &sidebar_items,
            self.current_view,
        );

        if let Some(proj_idx) = sidebar_actions.toggle_project_expand {
            if let Some(project) = self.projects.get_mut(proj_idx) {
                project.expanded = !project.expanded;
            }
        }
        if let Some(proj_idx) = sidebar_actions.select_project {
            if proj_idx != self.active_project && proj_idx < self.projects.len() {
                self.active_project = proj_idx;
                self.active_terminal = 0;
            }
        }
        if let Some(proj_idx) = sidebar_actions.new_terminal_in_project {
            self.open_new_terminal(ctx, proj_idx);
        }
        if let Some((proj_idx, term_idx)) = sidebar_actions.select_terminal {
            self.select_terminal_normal(proj_idx, term_idx);
        }
        if let Some((proj_idx, term_idx)) = sidebar_actions.open_terminal_split {
            self.open_terminal_in_split(proj_idx, term_idx);
        }
        if let Some((proj_idx, term_idx, new_title)) = sidebar_actions.rename_terminal {
            self.rename_terminal(proj_idx, term_idx, new_title);
        }
        if let Some((proj_idx, term_idx)) = sidebar_actions.close_terminal {
            self.close_terminal(proj_idx, term_idx);
        }
        if sidebar_actions.open_new_project_modal {
            self.settings_state.open_for_new_project();
        }
        if sidebar_actions.select_data_view {
            self.current_view = MainView::Data;
        }
        if sidebar_actions.open_settings {
            self.settings_state.open = !self.settings_state.open;
            self.settings_state.feedback = None;
        }

        // 2) Area principal: Vista Terminal o Vista Datos
        match self.current_view {
            MainView::Terminal => {
                self.sync_visible_panes();
                let pane_targets: Vec<(usize, usize, i64)> = self
                    .visible_panes
                    .iter()
                    .filter_map(|&tab_id| {
                        self.find_tab_indices(tab_id)
                            .map(|(p_idx, t_idx)| (p_idx, t_idx, tab_id))
                    })
                    .collect();

                if pane_targets.is_empty() {
                    let has_project = self.projects.get(self.active_project).is_some();
                    let err_msg = self
                        .startup_error
                        .as_deref()
                        .unwrap_or("No hay ninguna terminal abierta en este proyecto.");
                    let mut open_requested = false;
                    egui::CentralPanel::default()
                        .frame(egui::Frame::none().fill(theme::BG_APP).inner_margin(24.0))
                        .show(ctx, |ui| {
                            ui.label(
                                egui::RichText::new(err_msg)
                                    .color(theme::TEXT_SECONDARY)
                                    .size(14.0),
                            );
                            ui.add_space(10.0);
                            if has_project && ui.button("Abrir terminal cmd.exe").clicked() {
                                open_requested = true;
                            }
                        });
                    if open_requested {
                        self.open_new_terminal(ctx, self.active_project);
                    }
                } else {
                    let pane_count = pane_targets.len();
                    let mut new_focus: Option<usize> = None;
                    let mut pane_to_close: Option<usize> = None;
                    let mut restart_target: Option<(usize, usize)> = None;
                    let mut invalidated_cwds: Vec<PathBuf> = Vec::new();

                    egui::CentralPanel::default()
                        .frame(egui::Frame::none().fill(theme::BG_APP))
                        .show(ctx, |ui| {
                            let full_rect = ui.max_rect();
                            let col_width = (full_rect.width() / pane_count as f32).max(160.0);

                            for (pane_idx, (p_idx, t_idx, tab_id)) in
                                pane_targets.iter().enumerate()
                            {
                                let left = full_rect.left() + pane_idx as f32 * col_width;
                                let right = if pane_idx + 1 == pane_count {
                                    full_rect.right()
                                } else {
                                    left + col_width
                                };

                                // Separador vertical fino entre columnas
                                if pane_idx > 0 {
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(left, full_rect.top()),
                                            egui::pos2(left, full_rect.bottom()),
                                        ],
                                        egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                    );
                                }

                                let inner_left = if pane_idx > 0 { left + 1.0 } else { left };
                                let inner_rect = egui::Rect::from_min_max(
                                    egui::pos2(inner_left, full_rect.top()),
                                    egui::pos2(right, full_rect.bottom()),
                                );

                                let branch = self
                                    .projects
                                    .get(*p_idx)
                                    .and_then(|p| p.terminals.get(*t_idx))
                                    .and_then(|t| {
                                        self.git_worker
                                            .branch_for(t.session.cwd())
                                            .map(str::to_string)
                                    });

                                if let Some(project) = self.projects.get_mut(*p_idx) {
                                    let project_name = project.name.clone();
                                    if let Some(tab) = project.terminals.get_mut(*t_idx) {
                                        let pane_ctx = TerminalPaneContext {
                                            tab_id: *tab_id,
                                            project_name: &project_name,
                                            git_branch: branch.as_deref(),
                                            is_focused: pane_idx == self.focused_pane,
                                            show_close_pane: pane_count > 1,
                                        };
                                        let mut col_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .id_salt(("split_pane", *tab_id))
                                                .max_rect(inner_rect),
                                        );
                                        let actions = tab.view_state.show_in_ui(
                                            ctx,
                                            &mut col_ui,
                                            &mut tab.session,
                                            &pane_ctx,
                                            &mut self.suggester,
                                        );
                                        if actions.focus_requested {
                                            new_focus = Some(pane_idx);
                                        }
                                        if actions.close_pane_requested {
                                            pane_to_close = Some(pane_idx);
                                        }
                                        if actions.restart_requested {
                                            restart_target = Some((*p_idx, *t_idx));
                                        }
                                        if actions.command_submitted {
                                            invalidated_cwds.push(tab.session.cwd().to_path_buf());
                                        }
                                    }
                                }
                            }
                        });

                    for dir in invalidated_cwds {
                        self.git_worker.invalidate(&dir);
                        self.suggester.invalidate_dir(&dir);
                    }
                    if let Some(pane_idx) = new_focus {
                        self.focus_pane_index(pane_idx);
                    }
                    if let Some(pane_idx) = pane_to_close {
                        self.close_split_pane(pane_idx);
                    }
                    if let Some((p_idx, t_idx)) = restart_target {
                        self.restart_terminal_at(ctx, p_idx, t_idx);
                    }
                }
            }
            MainView::Data => {
                let active_id = self.projects.get(self.active_project).map(|p| p.id);
                let summary = active_id
                    .map(|id| self.metrics_for_project(id))
                    .unwrap_or_default();
                let live_status = self.time_tracker.live_status();
                let live_unsaved = if live_status.project_id == active_id {
                    live_status.unsaved_seconds
                } else {
                    0
                };
                let metrics_ctx = DataMetricsContext {
                    summary: &summary,
                    live_unsaved_seconds: live_unsaved,
                    tracker_running: live_status.is_running && live_status.project_id == active_id,
                    watched_dirs: self.antigravity_monitor.active_watched_count(),
                };

                let empty_tasks: [TaskRecord; 0] = [];
                let (active_name, tasks_slice): (&str, &[TaskRecord]) =
                    match self.projects.get(self.active_project) {
                        Some(proj) => (proj.name.as_str(), proj.tasks.as_slice()),
                        None => ("Proyecto", &empty_tasks),
                    };

                let actions = data_view::show(
                    ctx,
                    &mut self.data_view_state,
                    active_id,
                    active_name,
                    tasks_slice,
                    &metrics_ctx,
                );

                if let Some(proj_id) = active_id {
                    self.handle_data_actions(proj_id, actions);
                }
            }
        }

        // 3) Modal de Ajustes Globales (proyectos, tarifas por 1M, rutas Antigravity e inactividad)
        let settings_projects: Vec<SettingsProjectItem<'_>> = self
            .projects
            .iter()
            .map(|p| SettingsProjectItem {
                id: p.id,
                name: &p.name,
                root_path: p.root_path.to_str().unwrap_or(""),
            })
            .collect();

        let watched_count = self.antigravity_monitor.active_watched_count();
        let settings_actions = settings_modal::show(
            ctx,
            &mut self.settings_state,
            &settings_projects,
            &self.model_rates,
            watched_count,
        );

        if let Some((name, path)) = settings_actions.create_project {
            self.create_project(ctx, name, path);
        }
        if let Some((id, name, path)) = settings_actions.update_project {
            self.update_project(id, name, path);
        }
        if let Some(id) = settings_actions.delete_project {
            self.delete_project(id);
        }
        if let Some((model, in_cost, out_cost)) = settings_actions.upsert_rate {
            match self.db.upsert_model_rate(&model, in_cost, out_cost) {
                Ok(_) => {
                    self.model_rates = self.db.list_model_rates().unwrap_or_default();
                    self.cached_metrics.clear();
                    self.settings_state.rate_model_name.clear();
                    self.settings_state
                        .set_success(format!("Tarifa guardada para {}.", model.trim()));
                }
                Err(err) => {
                    self.settings_state.set_error(err);
                }
            }
        }
        if let Some(model) = settings_actions.delete_rate {
            match self.db.delete_model_rate(&model) {
                Ok(_) => {
                    self.model_rates = self.db.list_model_rates().unwrap_or_default();
                    self.cached_metrics.clear();
                    self.settings_state
                        .set_success(format!("Tarifa eliminada: {model}."));
                }
                Err(err) => {
                    self.settings_state.set_error(err);
                }
            }
        }
        if settings_actions.restore_default_rates {
            match self.db.seed_missing_default_rates() {
                Ok(added) => {
                    self.model_rates = self.db.list_model_rates().unwrap_or_default();
                    self.cached_metrics.clear();
                    self.settings_state.set_success(format!(
                        "Catalogo sincronizado ({added} tarifas nuevas agregadas)."
                    ));
                }
                Err(err) => {
                    self.settings_state.set_error(err);
                }
            }
        }
        if let Some(new_settings) = settings_actions.save_global_settings {
            match self.db.save_global_settings(&new_settings) {
                Ok(()) => {
                    self.time_tracker
                        .set_inactivity_minutes(new_settings.inactivity_minutes);
                    self.antigravity_monitor
                        .update_watch_paths(new_settings.watch_paths.clone());
                    self.global_settings = new_settings;
                    self.settings_state
                        .set_success("Configuracion de cronometro y rutas guardada.");
                }
                Err(err) => {
                    self.settings_state.set_error(err);
                }
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for block in self.time_tracker.stop() {
            let _ = self.db.record_time_session(
                block.project_id,
                &block.started_at,
                &block.ended_at,
                block.duration_seconds,
            );
        }
        self.antigravity_monitor.stop();
        for ev in self.antigravity_monitor.drain_pending_events() {
            let _ = self.db.insert_token_usage_dedup(&ev);
        }
        for project in &mut self.projects {
            for tab in &mut project.terminals {
                tab.session.close();
            }
        }
    }
}
