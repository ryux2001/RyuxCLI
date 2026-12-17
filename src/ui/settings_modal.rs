//! Modal de Ajustes Globales:
//! - Pestana `Proyectos`: crear, editar y eliminar proyectos.
//! - Pestana `Tarifas`: tabla editable de costes referenciales por 1M de tokens (`model_rates`).
//! - Pestana `Antigravity`: rutas de logs/sesiones vigiladas y tiempo de inactividad del cronometro.

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use eframe::egui::{self, Align, Layout, RichText, Rounding, Stroke, Vec2};

use crate::db::metrics::{default_antigravity_watch_paths, GlobalSettings, ModelRateRecord};
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderPickerTarget {
    NewProject,
    EditProject,
    WatchPath,
}

/// Pestanas disponibles dentro del modal de Ajustes Globales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Projects,
    Rates,
    Telemetry,
}

/// Vista resumida de un proyecto existente para el modal de ajustes.
pub struct SettingsProjectItem<'a> {
    pub id: i64,
    pub name: &'a str,
    pub root_path: &'a str,
}

/// Estado local del formulario dentro del modal de Ajustes Globales.
pub struct SettingsModalState {
    pub open: bool,
    pub active_tab: SettingsTab,
    // Proyectos
    pub new_name: String,
    pub new_path: String,
    pub editing_id: Option<i64>,
    pub edit_name: String,
    pub edit_path: String,
    pub confirm_delete_id: Option<i64>,
    // Tarifas por 1M de tokens
    pub rate_model_name: String,
    pub rate_input_str: String,
    pub rate_output_str: String,
    pub editing_rate_model: Option<String>,
    pub edit_rate_input: String,
    pub edit_rate_output: String,
    // Telemetria y cronometro
    pub inactivity_minutes: u32,
    pub watch_paths: Vec<PathBuf>,
    pub new_watch_path: String,
    // Mensaje de estado
    pub feedback: Option<(String, bool)>,
    // Dialogo nativo de seleccion de carpeta en hilo de fondo (sin bloquear UI)
    picker_rx: Option<mpsc::Receiver<(FolderPickerTarget, Option<PathBuf>)>>,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        let defaults = GlobalSettings::default();
        Self {
            open: false,
            active_tab: SettingsTab::Projects,
            new_name: String::new(),
            new_path: String::new(),
            editing_id: None,
            edit_name: String::new(),
            edit_path: String::new(),
            confirm_delete_id: None,
            rate_model_name: String::new(),
            rate_input_str: "1.00".to_string(),
            rate_output_str: "5.00".to_string(),
            editing_rate_model: None,
            edit_rate_input: String::new(),
            edit_rate_output: String::new(),
            inactivity_minutes: defaults.inactivity_minutes,
            watch_paths: defaults.watch_paths,
            new_watch_path: String::new(),
            feedback: None,
            picker_rx: None,
        }
    }
}

impl SettingsModalState {
    fn is_picker_open(&self) -> bool {
        self.picker_rx.is_some()
    }

    fn poll_folder_picker(&mut self) {
        let Some(rx) = &self.picker_rx else {
            return;
        };
        match rx.try_recv() {
            Ok((target, picked)) => {
                self.picker_rx = None;
                if let Some(folder) = picked {
                    let path_str = folder.to_string_lossy().to_string();
                    match target {
                        FolderPickerTarget::NewProject => {
                            self.new_path = path_str;
                            if self.new_name.trim().is_empty() {
                                if let Some(name) = folder.file_name().and_then(|n| n.to_str()) {
                                    self.new_name = name.to_string();
                                }
                            }
                        }
                        FolderPickerTarget::EditProject => {
                            self.edit_path = path_str;
                        }
                        FolderPickerTarget::WatchPath => {
                            if !self.watch_paths.contains(&folder) {
                                self.watch_paths.push(folder);
                            }
                        }
                    }
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.picker_rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn open_folder_picker(
        &mut self,
        ctx: &egui::Context,
        target: FolderPickerTarget,
        initial_dir: &str,
    ) {
        if self.picker_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker_rx = Some(rx);

        let start_dir = PathBuf::from(initial_dir.trim());
        let repaint_ctx = ctx.clone();

        let _ = thread::Builder::new()
            .name("folder-picker".to_string())
            .spawn(move || {
                let mut dialog = rfd::FileDialog::new().set_title("Seleccionar carpeta");
                if start_dir.is_dir() {
                    dialog = dialog.set_directory(&start_dir);
                }
                let picked = dialog.pick_folder();
                let _ = tx.send((target, picked));
                repaint_ctx.request_repaint();
            });
    }
    pub fn load_global_settings(&mut self, settings: &GlobalSettings) {
        self.inactivity_minutes = settings.inactivity_minutes;
        self.watch_paths = settings.watch_paths.clone();
    }

    pub fn open_for_new_project(&mut self) {
        self.open = true;
        self.active_tab = SettingsTab::Projects;
        self.feedback = None;
        if self.new_path.is_empty() {
            if let Ok(cwd) = std::env::current_dir() {
                self.new_path = cwd.to_string_lossy().to_string();
            }
        }
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.feedback = Some((msg.into(), true));
    }

    pub fn set_success(&mut self, msg: impl Into<String>) {
        self.feedback = Some((msg.into(), false));
    }
}

/// Acciones solicitadas desde el modal de Ajustes Globales.
#[derive(Debug, Default)]
pub struct SettingsActions {
    pub create_project: Option<(String, PathBuf)>,
    pub update_project: Option<(i64, String, PathBuf)>,
    pub delete_project: Option<i64>,
    pub upsert_rate: Option<(String, f64, f64)>,
    pub delete_rate: Option<String>,
    pub restore_default_rates: bool,
    pub save_global_settings: Option<GlobalSettings>,
}

/// Renderiza el modal de Ajustes Globales.
pub fn show(
    ctx: &egui::Context,
    state: &mut SettingsModalState,
    projects: &[SettingsProjectItem<'_>],
    rates: &[ModelRateRecord],
    active_watched_dirs: usize,
) -> SettingsActions {
    let mut actions = SettingsActions::default();
    state.poll_folder_picker();
    if !state.open {
        return actions;
    }

    let mut open = state.open;
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }

    egui::Window::new("Ajustes Globales")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .min_width(580.0)
        .max_width(580.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(theme::BG_CARD)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_ACTIVE))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(16.0)),
        )
        .show(ctx, |ui| {
            // Barra de pestanas del modal
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (SettingsTab::Projects, "Proyectos"),
                    (SettingsTab::Rates, "Tarifas (USD/1M)"),
                    (SettingsTab::Telemetry, "Antigravity y Tiempo"),
                ] {
                    let selected = state.active_tab == tab;
                    let btn = egui::Button::new(
                        RichText::new(label).size(12.5).color(if selected {
                            theme::TEXT_PRIMARY
                        } else {
                            theme::TEXT_SECONDARY
                        }),
                    )
                    .fill(if selected {
                        theme::BG_CARD_ACTIVE
                    } else {
                        theme::BG_CARD
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if selected {
                            theme::ACCENT_BLUE
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ))
                    .rounding(Rounding::same(6.0));

                    if ui.add(btn).clicked() {
                        state.active_tab = tab;
                        state.feedback = None;
                        state.editing_id = None;
                        state.confirm_delete_id = None;
                        state.editing_rate_model = None;
                    }
                }
            });

            ui.add_space(10.0);

            match state.active_tab {
                SettingsTab::Projects => render_projects_tab(ctx, ui, state, projects, &mut actions),
                SettingsTab::Rates => render_rates_tab(ui, state, rates, &mut actions),
                SettingsTab::Telemetry => {
                    render_telemetry_tab(ctx, ui, state, active_watched_dirs, &mut actions);
                }
            }

            if let Some((msg, is_err)) = &state.feedback {
                ui.add_space(8.0);
                let color = if *is_err {
                    theme::ACCENT_RED
                } else {
                    theme::ACCENT_GREEN
                };
                ui.label(RichText::new(msg).size(12.0).color(color));
            }
        });

    state.open = open;
    actions
}

fn render_projects_tab(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    projects: &[SettingsProjectItem<'_>],
    actions: &mut SettingsActions,
) {
    ui.label(
        RichText::new("Nuevo Proyecto")
            .size(14.0)
            .strong()
            .color(theme::TEXT_PRIMARY),
    );
    ui.add_space(6.0);

    egui::Frame::none()
        .fill(theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Nombre:")
                        .size(12.5)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_name)
                        .hint_text("Ej. Backend API")
                        .desired_width(ui.available_width()),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Carpeta:")
                        .size(12.5)
                        .color(theme::TEXT_SECONDARY),
                );
                let picker_busy = state.is_picker_open();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(!picker_busy, egui::Button::new("Examinar..."))
                        .clicked()
                    {
                        let initial = state.new_path.clone();
                        state.open_folder_picker(ctx, FolderPickerTarget::NewProject, &initial);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut state.new_path)
                            .hint_text(r"Ej. D:\Proyectos\mi-app")
                            .desired_width(f32::INFINITY),
                    );
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Crear proyecto")
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .fill(theme::BG_CARD_ACTIVE)
                            .stroke(Stroke::new(1.0_f32, theme::ACCENT_BLUE))
                            .rounding(Rounding::same(6.0)),
                        )
                        .clicked()
                    {
                        actions.create_project = Some((
                            state.new_name.clone(),
                            PathBuf::from(state.new_path.trim()),
                        ));
                    }
                });
            });
        });

    ui.add_space(12.0);
    ui.label(
        RichText::new("Proyectos Registrados")
            .size(14.0)
            .strong()
            .color(theme::TEXT_PRIMARY),
    );
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_projects_scroll")
        .max_height(175.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for proj in projects {
                let is_editing = state.editing_id == Some(proj.id);
                let is_confirming_del = state.confirm_delete_id == Some(proj.id);

                egui::Frame::none()
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        if is_editing {
                            ui.horizontal(|ui| {
                                ui.label("Nombre:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.edit_name)
                                        .desired_width(ui.available_width()),
                                );
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label("Carpeta:");
                                let picker_busy = state.is_picker_open();
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled(!picker_busy, egui::Button::new("Examinar..."))
                                        .clicked()
                                    {
                                        let initial = state.edit_path.clone();
                                        state.open_folder_picker(
                                            ctx,
                                            FolderPickerTarget::EditProject,
                                            &initial,
                                        );
                                    }
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.edit_path)
                                            .desired_width(f32::INFINITY),
                                    );
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if ui.button("Guardar").clicked() {
                                    actions.update_project = Some((
                                        proj.id,
                                        state.edit_name.clone(),
                                        PathBuf::from(state.edit_path.trim()),
                                    ));
                                }
                                if ui.button("Cancelar").clicked() {
                                    state.editing_id = None;
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(proj.name)
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                    ui.label(
                                        RichText::new(proj.root_path)
                                            .size(11.5)
                                            .color(theme::TEXT_MUTED),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if is_confirming_del {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Confirmar")
                                                        .size(11.5)
                                                        .color(theme::TEXT_PRIMARY),
                                                )
                                                .fill(theme::ACCENT_RED)
                                                .min_size(Vec2::new(64.0, 24.0)),
                                            )
                                            .clicked()
                                        {
                                            actions.delete_project = Some(proj.id);
                                            state.confirm_delete_id = None;
                                        }
                                        if ui.button("No").clicked() {
                                            state.confirm_delete_id = None;
                                        }
                                    } else {
                                        if ui.button("Eliminar").clicked() {
                                            state.confirm_delete_id = Some(proj.id);
                                        }
                                        if ui.button("Editar").clicked() {
                                            state.editing_id = Some(proj.id);
                                            state.edit_name = proj.name.to_string();
                                            state.edit_path = proj.root_path.to_string();
                                            state.confirm_delete_id = None;
                                        }
                                    }
                                });
                            });
                        }
                    });
                ui.add_space(6.0);
            }
        });
}

fn render_rates_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    rates: &[ModelRateRecord],
    actions: &mut SettingsActions,
) {
    ui.label(
        RichText::new("Tarifas Referenciales por 1M de Tokens (USD)")
            .size(14.0)
            .strong()
            .color(theme::TEXT_PRIMARY),
    );
    ui.label(
        RichText::new("Calculo estrictamente referencial para `/Uso de tokens` y `/Uso de modelos`.")
            .size(11.5)
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(8.0);

    // Agregar o actualizar tarifa
    egui::Frame::none()
        .fill(theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Modelo:").size(12.0).color(theme::TEXT_SECONDARY));
                ui.add(
                    egui::TextEdit::singleline(&mut state.rate_model_name)
                        .hint_text("ej. gemini-4-neon")
                        .desired_width(170.0),
                );
                ui.label(RichText::new("In $/1M:").size(12.0).color(theme::TEXT_SECONDARY));
                ui.add(
                    egui::TextEdit::singleline(&mut state.rate_input_str)
                        .desired_width(62.0),
                );
                ui.label(RichText::new("Out $/1M:").size(12.0).color(theme::TEXT_SECONDARY));
                ui.add(
                    egui::TextEdit::singleline(&mut state.rate_output_str)
                        .desired_width(62.0),
                );

                if ui
                    .button(RichText::new("Guardar").color(theme::ACCENT_GREEN))
                    .clicked()
                {
                    match (
                        state.rate_input_str.trim().replace(',', ".").parse::<f64>(),
                        state.rate_output_str.trim().replace(',', ".").parse::<f64>(),
                    ) {
                        (Ok(in_cost), Ok(out_cost)) => {
                            actions.upsert_rate =
                                Some((state.rate_model_name.clone(), in_cost, out_cost));
                        }
                        _ => {
                            state.set_error("Introduce valores numericos validos para Input/Output.");
                        }
                    }
                }
            });
        });

    ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_rates_scroll")
        .max_height(200.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if rates.is_empty() {
                ui.label(
                    RichText::new("No hay tarifas registradas todavia.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                return;
            }

            for rate in rates {
                let is_editing = state
                    .editing_rate_model
                    .as_deref()
                    .is_some_and(|m| m == rate.model_name);

                egui::Frame::none()
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&rate.model_name)
                                    .font(egui::FontId::monospace(12.5))
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if is_editing {
                                    if ui.button("Cancelar").clicked() {
                                        state.editing_rate_model = None;
                                    }
                                    if ui
                                        .button(RichText::new("Guardar").color(theme::ACCENT_GREEN))
                                        .clicked()
                                    {
                                        match (
                                            state.edit_rate_input.trim().replace(',', ".").parse::<f64>(),
                                            state.edit_rate_output.trim().replace(',', ".").parse::<f64>(),
                                        ) {
                                            (Ok(in_c), Ok(out_c)) => {
                                                actions.upsert_rate = Some((
                                                    rate.model_name.clone(),
                                                    in_c,
                                                    out_c,
                                                ));
                                                state.editing_rate_model = None;
                                            }
                                            _ => {
                                                state.set_error("Tarifas invalidas al editar.");
                                            }
                                        }
                                    }
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.edit_rate_output)
                                            .desired_width(60.0),
                                    );
                                    ui.label("Out:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.edit_rate_input)
                                            .desired_width(60.0),
                                    );
                                    ui.label("In:");
                                } else {
                                    if ui
                                        .small_button(RichText::new("×").color(theme::ACCENT_RED))
                                        .on_hover_text("Eliminar tarifa")
                                        .clicked()
                                    {
                                        actions.delete_rate = Some(rate.model_name.clone());
                                    }
                                    if ui.small_button("Editar").clicked() {
                                        state.editing_rate_model = Some(rate.model_name.clone());
                                        state.edit_rate_input =
                                            format!("{:.2}", rate.input_cost_per_million);
                                        state.edit_rate_output =
                                            format!("{:.2}", rate.output_cost_per_million);
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "In ${:.2} / Out ${:.2}",
                                            rate.input_cost_per_million,
                                            rate.output_cost_per_million
                                        ))
                                        .font(egui::FontId::monospace(12.0))
                                        .color(theme::ACCENT_BLUE),
                                    );
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui
            .button("Cargar tarifas por defecto (Gemini / Claude / GPT)")
            .clicked()
        {
            actions.restore_default_rates = true;
        }
    });
}

fn render_telemetry_tab(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    active_watched_dirs: usize,
    actions: &mut SettingsActions,
) {
    ui.label(
        RichText::new("Cronometro y Rutas de Antigravity")
            .size(14.0)
            .strong()
            .color(theme::TEXT_PRIMARY),
    );
    ui.add_space(8.0);

    // Tiempo de inactividad
    egui::Frame::none()
        .fill(theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Pausar cronometro tras inactividad:")
                        .size(12.5)
                        .color(theme::TEXT_SECONDARY),
                );
                if ui.small_button("-").clicked() && state.inactivity_minutes > 1 {
                    state.inactivity_minutes -= 1;
                }
                ui.label(
                    RichText::new(format!("{} min", state.inactivity_minutes))
                        .font(egui::FontId::monospace(13.0))
                        .strong()
                        .color(theme::ACCENT_BLUE),
                );
                if ui.small_button("+").clicked() && state.inactivity_minutes < 120 {
                    state.inactivity_minutes += 1;
                }
            });
            ui.label(
                RichText::new(
                    "Cuenta tiempo mientras la ventana tenga foco e interaccion reciente o alguna terminal del proyecto genere output.",
                )
                .size(11.0)
                .color(theme::TEXT_MUTED),
            );
        });

    ui.add_space(10.0);

    // Rutas vigiladas de Antigravity
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Carpetas de logs / sesiones de Antigravity")
                .size(13.0)
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{active_watched_dirs} activas"))
                    .size(11.5)
                    .color(if active_watched_dirs > 0 {
                        theme::ACCENT_GREEN
                    } else {
                        theme::ACCENT_AMBER
                    }),
            );
        });
    });
    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_watch_paths_scroll")
        .max_height(135.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut remove_idx: Option<usize> = None;
            for (idx, path) in state.watch_paths.iter().enumerate() {
                let exists = path.exists();
                ui.horizontal(|ui| {
                    let dot_color = if exists {
                        theme::ACCENT_GREEN
                    } else {
                        theme::TEXT_MUTED
                    };
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, dot_color);

                    ui.label(
                        RichText::new(path.to_string_lossy().as_ref())
                            .font(egui::FontId::monospace(11.5))
                            .color(if exists {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_MUTED
                            }),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Quitar ruta").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                });
            }
            if let Some(idx) = remove_idx {
                state.watch_paths.remove(idx);
            }
        });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let picker_busy = state.is_picker_open();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Agregar").clicked() {
                let trimmed = state.new_watch_path.trim();
                if !trimmed.is_empty() {
                    let pb = PathBuf::from(trimmed);
                    if !state.watch_paths.contains(&pb) {
                        state.watch_paths.push(pb);
                    }
                    state.new_watch_path.clear();
                }
            }
            if ui
                .add_enabled(!picker_busy, egui::Button::new("Examinar..."))
                .clicked()
            {
                let initial = state.new_watch_path.clone();
                state.open_folder_picker(ctx, FolderPickerTarget::WatchPath, &initial);
            }
            ui.add(
                egui::TextEdit::singleline(&mut state.new_watch_path)
                    .hint_text(r"Agregar carpeta (ej. C:\Users\...\.antigravity)")
                    .desired_width(f32::INFINITY),
            );
        });
    });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui.button("Restaurar autodetectadas").clicked() {
            state.watch_paths = default_antigravity_watch_paths();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Guardar configuracion")
                            .size(12.5)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(theme::BG_CARD_ACTIVE)
                    .stroke(Stroke::new(1.0_f32, theme::ACCENT_BLUE))
                    .rounding(Rounding::same(6.0)),
                )
                .clicked()
            {
                actions.save_global_settings = Some(GlobalSettings {
                    inactivity_minutes: state.inactivity_minutes,
                    watch_paths: state.watch_paths.clone(),
                });
            }
        });
    });
}
