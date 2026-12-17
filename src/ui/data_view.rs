//! Vista `Datos`: bloques de salida estilo terminal, barra `/` con autocompletado y mini-formularios.

use std::collections::BTreeMap;

use chrono::Local;
use eframe::egui::{
    self, Color32, FontFamily, FontId, Key, Modifiers, Pos2, RichText, Rounding, Stroke,
    TextFormat,
};

use crate::db::metrics::ProjectTokenSummary;
use crate::db::tasks::{NewTask, TaskRecord, UpdateTask};

use super::task_forms::{ActiveTaskForm, TaskFormActions};
use super::theme;

/// Identificador canonico de cada comando `/` soportado por `Datos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashCommandKind {
    Help,
    ModelUsage,
    TokenUsage,
    ListTasks,
    CreateTask,
    EditTask,
    CompleteTasks,
    DeleteTask,
}

/// Definicion de metadatos de un slash command para autocompletado y `/help`.
#[derive(Debug, Clone, Copy)]
pub struct SlashCommandSpec {
    pub kind: SlashCommandKind,
    pub command: &'static str,
    pub category: &'static str,
    pub description: &'static str,
}

/// Catalogo ordenado de todos los slash commands disponibles.
pub const SLASH_COMMANDS: &[SlashCommandSpec] = &[
    SlashCommandSpec {
        kind: SlashCommandKind::Help,
        command: "/help",
        category: "Consulta",
        description: "Lista todos los comandos disponibles y su descripcion.",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::ModelUsage,
        command: "/Uso de modelos",
        category: "Consulta",
        description: "Tabla de modelos usados, llamadas, tokens totales y porcentaje.",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::TokenUsage,
        command: "/Uso de tokens",
        category: "Consulta",
        description: "Desglose Input/Output, coste referencial USD y tiempo total.",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::ListTasks,
        command: "/Tareas",
        category: "Consulta",
        description: "Listado de tareas del proyecto (ID, estado, prioridad, fecha).",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::CreateTask,
        command: "/Crear tareas",
        category: "Accion",
        description: "Abre un mini-formulario para crear una tarea nueva.",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::EditTask,
        command: "/Editar tareas",
        category: "Accion",
        description: "Selector de tareas y mini-formulario para editar campos.",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::CompleteTasks,
        command: "/Completar tareas",
        category: "Accion",
        description: "Selector con checkboxes para marcar tareas completadas.",
    },
    SlashCommandSpec {
        kind: SlashCommandKind::DeleteTask,
        command: "/Eliminar tareas",
        category: "Accion",
        description: "Selector con confirmacion para eliminar una tarea.",
    },
];

/// Segmento estilizado dentro de un bloque de salida estilo terminal.
#[derive(Debug, Clone)]
pub struct StyledSpan {
    pub text: String,
    pub color: Color32,
    pub bold: bool,
}

impl StyledSpan {
    pub fn colored(text: impl Into<String>, color: Color32, bold: bool) -> Self {
        Self {
            text: text.into(),
            color,
            bold,
        }
    }
}

/// Bloque renderizado en el area de resultados de la vista `Datos`.
#[derive(Debug, Clone)]
pub struct OutputBlock {
    pub command: String,
    pub timestamp: String,
    pub lines: Vec<Vec<StyledSpan>>,
    pub is_error: bool,
}

/// Estado por proyecto en la vista `Datos` (historial de bloques, input y formulario activo).
#[derive(Debug, Default)]
struct ProjectDataBuffer {
    blocks: Vec<OutputBlock>,
    input: String,
    selected_suggestion: usize,
    popup_dismissed: bool,
    active_form: ActiveTaskForm,
    focus_input: bool,
    scroll_to_bottom: bool,
}

/// Estado persistente de la vista `Datos` mientras la app esta abierta.
#[derive(Debug, Default)]
pub struct DataViewState {
    per_project: BTreeMap<i64, ProjectDataBuffer>,
}

/// Acciones solicitadas por la vista `Datos` hacia `AppState` / SQLite.
#[derive(Debug, Default)]
pub struct DataViewActions {
    pub create_task: Option<NewTask>,
    pub update_task: Option<UpdateTask>,
    pub batch_complete: Option<Vec<(i64, bool)>>,
    pub delete_task_id: Option<i64>,
}

impl DataViewState {
    fn buffer_mut(&mut self, project_id: i64, project_name: &str) -> &mut ProjectDataBuffer {
        self.per_project.entry(project_id).or_insert_with(|| {
            let mut buf = ProjectDataBuffer {
                focus_input: true,
                ..Default::default()
            };
            buf.blocks.push(build_welcome_block(project_name));
            buf
        })
    }

    /// Registra un bloque de confirmacion o error tras ejecutar una operacion en SQLite.
    pub fn push_feedback_block(
        &mut self,
        project_id: i64,
        command: &str,
        message: &str,
        is_error: bool,
    ) {
        if let Some(buf) = self.per_project.get_mut(&project_id) {
            let color = if is_error {
                theme::ACCENT_RED
            } else {
                theme::ACCENT_GREEN
            };
            buf.blocks.push(OutputBlock {
                command: command.to_string(),
                timestamp: current_hms(),
                lines: vec![vec![StyledSpan::colored(message, color, !is_error)]],
                is_error,
            });
            buf.scroll_to_bottom = true;
            buf.focus_input = true;
        }
    }
}

/// Contexto de telemetria y tiempo en vivo mostrado en `Datos`.
pub struct DataMetricsContext<'a> {
    pub summary: &'a ProjectTokenSummary,
    pub live_unsaved_seconds: i64,
    pub tracker_running: bool,
    pub watched_dirs: usize,
}

/// Renderiza la vista `Datos` para el proyecto activo.
pub fn show(
    ctx: &egui::Context,
    state: &mut DataViewState,
    project_id: Option<i64>,
    project_name: &str,
    tasks: &[TaskRecord],
    metrics: &DataMetricsContext<'_>,
) -> DataViewActions {
    let mut actions = DataViewActions::default();

    let Some(project_id) = project_id else {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::BG_APP).inner_margin(24.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Crea o selecciona un proyecto para consultar sus datos.")
                        .size(14.0)
                        .color(theme::TEXT_SECONDARY),
                );
            });
        return actions;
    };

    let buf = state.buffer_mut(project_id, project_name);

    // 1) Barra inferior fija: mini-formulario (si esta abierto) + barra de comandos `/`
    let mut input_rect: Option<egui::Rect> = None;
    let mut submitted_command: Option<String> = None;
    let mut open_popup = false;
    let mut suggestions: Vec<&'static SlashCommandSpec> = Vec::new();

    let bar_frame = egui::Frame::none()
        .fill(theme::BG_INPUT)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .inner_margin(egui::Margin::symmetric(16.0, 10.0));

    egui::TopBottomPanel::bottom("data_command_bar")
        .frame(bar_frame)
        .show_separator_line(false)
        .show(ctx, |ui| {
            // Mini-formulario interactivo si esta desplegado
            if buf.active_form.is_open() {
                let form_actions: TaskFormActions = buf.active_form.show(ui, project_id, tasks);
                if form_actions.create_task.is_some() {
                    actions.create_task = form_actions.create_task;
                }
                if form_actions.update_task.is_some() {
                    actions.update_task = form_actions.update_task;
                }
                if form_actions.batch_complete.is_some() {
                    actions.batch_complete = form_actions.batch_complete;
                }
                if form_actions.delete_task_id.is_some() {
                    actions.delete_task_id = form_actions.delete_task_id;
                }
                if form_actions.closed {
                    buf.focus_input = true;
                }
                ui.add_space(8.0);
            }

            // Calculo de autocompletado antes de leer teclado
            let query = buf.input.trim_start();
            let show_candidates =
                !buf.active_form.is_open() && query.starts_with('/') && !buf.popup_dismissed;
            if show_candidates {
                suggestions = matching_commands(query);
                if !suggestions.is_empty() && buf.selected_suggestion >= suggestions.len() {
                    buf.selected_suggestion = suggestions.len() - 1;
                }
                open_popup = !suggestions.is_empty();
            }

            // Atajos de teclado en el popup antes del TextEdit para que no muevan cursor
            let mut key_up = false;
            let mut key_down = false;
            let mut key_tab = false;
            let mut key_enter = false;
            let mut key_esc = false;

            if !buf.active_form.is_open() {
                if open_popup {
                    ctx.input_mut(|i| {
                        key_up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
                        key_down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
                        key_tab = i.consume_key(Modifiers::NONE, Key::Tab);
                        key_esc = i.consume_key(Modifiers::NONE, Key::Escape);
                    });
                }
                key_enter = ctx.input(|i| i.key_pressed(Key::Enter));

                // Si ningun widget tiene foco y el usuario teclea `/`, enfocar barra
                if ctx.memory(|m| m.focused().is_none())
                    && ctx.input(|i| i.key_pressed(Key::Slash))
                {
                    buf.focus_input = true;
                }
            }

            if key_up && !suggestions.is_empty() {
                if buf.selected_suggestion == 0 {
                    buf.selected_suggestion = suggestions.len() - 1;
                } else {
                    buf.selected_suggestion -= 1;
                }
            }
            if key_down && !suggestions.is_empty() {
                buf.selected_suggestion = (buf.selected_suggestion + 1) % suggestions.len();
            }
            if key_tab && !suggestions.is_empty() {
                buf.input = suggestions[buf.selected_suggestion].command.to_string();
                buf.focus_input = true;
            }
            if key_esc && open_popup {
                buf.popup_dismissed = true;
                open_popup = false;
            }

            // Fila de contexto sobre el input
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Comandos /")
                        .size(11.5)
                        .color(theme::ACCENT_BLUE),
                );
                ui.label(
                    RichText::new("Escribe / para abrir sugerencias · ↑↓ navegar · Tab completar · Enter ejecutar")
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
            });
            ui.add_space(4.0);

            // Input `/` estilo terminal
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(">")
                        .font(FontId::new(15.0, FontFamily::Monospace))
                        .strong()
                        .color(theme::ACCENT_GREEN),
                );

                let prev_len = buf.input.len();
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut buf.input)
                        .id(egui::Id::new(("data_slash_input", project_id)))
                        .font(FontId::new(13.5, FontFamily::Monospace))
                        .frame(false)
                        .desired_width(f32::INFINITY)
                        .hint_text("Escribe /help, /Tareas, /Crear tareas..."),
                );
                input_rect = Some(resp.rect);

                if buf.input.len() != prev_len {
                    buf.popup_dismissed = false;
                    buf.selected_suggestion = 0;
                }

                if buf.focus_input {
                    resp.request_focus();
                    buf.focus_input = false;
                }

                if key_enter && (resp.has_focus() || resp.lost_focus()) && !buf.input.trim().is_empty()
                {
                    if let Some(exact) = find_exact_command(&buf.input) {
                        submitted_command = Some(exact.command.to_string());
                    } else if open_popup && !suggestions.is_empty() {
                        submitted_command =
                            Some(suggestions[buf.selected_suggestion].command.to_string());
                    } else {
                        submitted_command = Some(buf.input.trim().to_string());
                    }
                }
            });
        });

    // Popup flotante de autocompletado encima del input `/`
    if open_popup {
        if let Some(rect) = input_rect {
            let row_height = 30.0_f32;
            let popup_height = (suggestions.len() as f32 * row_height + 16.0).min(270.0);
            let popup_width = (rect.width() + 24.0).clamp(420.0, 680.0);
            let popup_pos = Pos2::new((rect.left() - 20.0).max(16.0), rect.top() - popup_height - 14.0);

            egui::Area::new(egui::Id::new(("slash_popup", project_id)))
                .order(egui::Order::Foreground)
                .fixed_pos(popup_pos)
                .show(ctx, |ui| {
                    egui::Frame::none()
                        .fill(theme::BG_CARD)
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_ACTIVE))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::same(8.0))
                        .show(ui, |ui| {
                            ui.set_width(popup_width);
                            for (idx, spec) in suggestions.iter().enumerate() {
                                let selected = idx == buf.selected_suggestion;
                                let bg = if selected {
                                    theme::BG_CARD_ACTIVE
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let resp = egui::Frame::none()
                                    .fill(bg)
                                    .rounding(Rounding::same(5.0))
                                    .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.set_min_width(popup_width - 16.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(spec.command)
                                                    .font(FontId::new(12.5, FontFamily::Monospace))
                                                    .strong()
                                                    .color(if selected {
                                                        theme::ACCENT_BLUE
                                                    } else {
                                                        theme::TEXT_PRIMARY
                                                    }),
                                            );
                                            ui.label(
                                                RichText::new(format!("[{}]", spec.category))
                                                    .size(11.0)
                                                    .color(if spec.category == "Accion" {
                                                        theme::ACCENT_AMBER
                                                    } else {
                                                        theme::ACCENT_GREEN
                                                    }),
                                            );
                                            ui.label(
                                                RichText::new(spec.description)
                                                    .size(11.5)
                                                    .color(theme::TEXT_SECONDARY),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());

                                if resp.hovered() {
                                    buf.selected_suggestion = idx;
                                }
                                if resp.clicked() {
                                    submitted_command = Some(spec.command.to_string());
                                }
                            }
                        });
                });
        }
    }

    // Ejecutar comando si el usuario confirmo por Enter o clic
    if let Some(raw_cmd) = submitted_command {
        execute_slash_command(buf, &raw_cmd, project_name, tasks, metrics);
        buf.input.clear();
        buf.selected_suggestion = 0;
        buf.popup_dismissed = false;
        buf.scroll_to_bottom = true;
        if !buf.active_form.is_open() {
            buf.focus_input = true;
        }
    }

    // 2) Panel central: encabezado del proyecto + bloques de resultados estilo terminal
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(theme::BG_APP)
                .inner_margin(egui::Margin::symmetric(20.0, 16.0)),
        )
        .show(ctx, |ui| {
            let pending_count = tasks.iter().filter(|t| !t.status.is_completed()).count();
            let completed_count = tasks.len().saturating_sub(pending_count);
            let total_time = metrics.summary.total_time_seconds + metrics.live_unsaved_seconds;

            // Encabezado del proyecto (responsive en ventanas estrechas)
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(project_name)
                        .size(20.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                render_pill(
                    ui,
                    &format!("{pending_count} pendientes · {completed_count} completadas"),
                    theme::TEXT_SECONDARY,
                );
                render_pill(
                    ui,
                    &format!(
                        "{} · {}",
                        format_duration(total_time),
                        if metrics.tracker_running {
                            "activo"
                        } else {
                            "pausa"
                        }
                    ),
                    if metrics.tracker_running {
                        theme::ACCENT_GREEN
                    } else {
                        theme::TEXT_MUTED
                    },
                );
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button(RichText::new("/help").color(theme::ACCENT_GREEN))
                    .clicked()
                {
                    execute_slash_command(buf, "/help", project_name, tasks, metrics);
                    buf.scroll_to_bottom = true;
                }
                if ui
                    .small_button(RichText::new("/Tareas").color(theme::ACCENT_BLUE))
                    .clicked()
                {
                    execute_slash_command(buf, "/Tareas", project_name, tasks, metrics);
                    buf.scroll_to_bottom = true;
                }
                if ui
                    .small_button(RichText::new("/Uso de tokens").color(theme::ACCENT_AMBER))
                    .clicked()
                {
                    execute_slash_command(buf, "/Uso de tokens", project_name, tasks, metrics);
                    buf.scroll_to_bottom = true;
                }
                if ui
                    .small_button(RichText::new("/Uso de modelos").color(theme::ACCENT_AMBER))
                    .clicked()
                {
                    execute_slash_command(buf, "/Uso de modelos", project_name, tasks, metrics);
                    buf.scroll_to_bottom = true;
                }
                if ui
                    .small_button(RichText::new("Limpiar").color(theme::TEXT_SECONDARY))
                    .clicked()
                {
                    buf.blocks.clear();
                    buf.blocks.push(build_welcome_block(project_name));
                }
            });

            ui.add_space(10.0);

            // Area de bloques de resultados
            let scroll = egui::ScrollArea::vertical()
                .id_salt(("data_blocks_scroll", project_id))
                .auto_shrink([false, false])
                .stick_to_bottom(true);

            scroll.show(ui, |ui| {
                for block in &buf.blocks {
                    render_output_block(ui, block);
                    ui.add_space(10.0);
                }
                if buf.scroll_to_bottom {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    buf.scroll_to_bottom = false;
                }
            });
        });

    actions
}

fn render_pill(ui: &mut egui::Ui, label: &str, color: Color32) {
    egui::Frame::none()
        .fill(theme::BG_BADGE)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).color(color));
        });
}

fn render_output_block(ui: &mut egui::Ui, block: &OutputBlock) {
    let border_color = if block.is_error {
        theme::ACCENT_RED
    } else {
        theme::BORDER_SUBTLE
    };

    egui::Frame::none()
        .fill(theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, border_color))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            // Cabecera del bloque: comando ejecutado + hora
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("$ {}", block.command))
                        .font(FontId::new(12.5, FontFamily::Monospace))
                        .strong()
                        .color(if block.is_error {
                            theme::ACCENT_RED
                        } else {
                            theme::ACCENT_BLUE
                        }),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(&block.timestamp)
                            .font(FontId::new(11.0, FontFamily::Monospace))
                            .color(theme::TEXT_MUTED),
                    );
                });
            });

            ui.add_space(6.0);

            // Cuerpo estilo terminal con texto seleccionable
            let mono = FontId::new(12.5, FontFamily::Monospace);
            let mut job = egui::text::LayoutJob::default();
            for (line_idx, spans) in block.lines.iter().enumerate() {
                if line_idx > 0 {
                    job.append("\n", 0.0, TextFormat::simple(mono.clone(), theme::TEXT_PRIMARY));
                }
                for span in spans {
                    let mut fmt = TextFormat::simple(mono.clone(), span.color);
                    if span.bold {
                        // Resalta cabeceras usando un leve contraste visual en monospace
                        fmt.color = span.color;
                    }
                    job.append(&span.text, 0.0, fmt);
                }
            }
            ui.add(egui::Label::new(job).selectable(true));
        });
}

fn execute_slash_command(
    buf: &mut ProjectDataBuffer,
    raw_cmd: &str,
    project_name: &str,
    tasks: &[TaskRecord],
    metrics: &DataMetricsContext<'_>,
) {
    let trimmed = raw_cmd.trim();
    let Some(spec) = find_exact_command(trimmed) else {
        buf.blocks.push(OutputBlock {
            command: trimmed.to_string(),
            timestamp: current_hms(),
            lines: vec![vec![StyledSpan::colored(
                format!("Comando no reconocido: \"{trimmed}\". Escribe /help para ver la lista."),
                theme::ACCENT_RED,
                false,
            )]],
            is_error: true,
        });
        return;
    };

    match spec.kind {
        SlashCommandKind::Help => {
            buf.blocks.push(build_help_block());
        }
        SlashCommandKind::ListTasks => {
            buf.blocks.push(build_tasks_block(project_name, tasks));
        }
        SlashCommandKind::ModelUsage => {
            buf.blocks.push(build_model_usage_block(project_name, metrics));
        }
        SlashCommandKind::TokenUsage => {
            buf.blocks.push(build_token_usage_block(project_name, metrics));
        }
        SlashCommandKind::CreateTask => {
            buf.active_form.open_create();
        }
        SlashCommandKind::EditTask => {
            buf.active_form.open_edit(tasks);
        }
        SlashCommandKind::CompleteTasks => {
            buf.active_form.open_complete(tasks);
        }
        SlashCommandKind::DeleteTask => {
            buf.active_form.open_delete(tasks);
        }
    }
}

/// Filtra los slash commands compatibles con el texto actual (empezando por `/`).
pub fn matching_commands(query: &str) -> Vec<&'static SlashCommandSpec> {
    let needle = query.trim().trim_start_matches('/').to_ascii_lowercase();
    if needle.is_empty() {
        return SLASH_COMMANDS.iter().collect();
    }

    let mut prefix_matches = Vec::new();
    let mut contains_matches = Vec::new();
    for spec in SLASH_COMMANDS {
        let cmd_body = spec.command.trim_start_matches('/').to_ascii_lowercase();
        if cmd_body.starts_with(&needle) {
            prefix_matches.push(spec);
        } else if cmd_body.contains(&needle)
            || spec.description.to_ascii_lowercase().contains(&needle)
        {
            contains_matches.push(spec);
        }
    }
    prefix_matches.extend(contains_matches);
    prefix_matches
}

/// Busca un comando por coincidencia exacta (insensible a mayusculas/minusculas).
pub fn find_exact_command(input: &str) -> Option<&'static SlashCommandSpec> {
    let normalized = input.trim().to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .find(|spec| spec.command.to_ascii_lowercase() == normalized)
}

fn build_welcome_block(project_name: &str) -> OutputBlock {
    OutputBlock {
        command: format!("Datos · {project_name}"),
        timestamp: current_hms(),
        lines: vec![
            vec![StyledSpan::colored(
                format!("Panel de datos activo para \"{project_name}\"."),
                theme::TEXT_PRIMARY,
                true,
            )],
            vec![StyledSpan::colored(
                "Usa la barra inferior con `/` para consultar metricas o gestionar tareas (ej. /help, /Tareas, /Crear tareas).",
                theme::TEXT_SECONDARY,
                false,
            )],
        ],
        is_error: false,
    }
}

fn build_help_block() -> OutputBlock {
    let headers = ["Comando", "Tipo", "Descripcion"];
    let rows: Vec<[String; 3]> = SLASH_COMMANDS
        .iter()
        .map(|s| [s.command.to_string(), s.category.to_string(), s.description.to_string()])
        .collect();

    let mut lines = format_ascii_table(&headers, &rows, theme::ACCENT_BLUE);
    lines.push(vec![StyledSpan::colored(
        "Atajos: ↑/↓ elegir sugerencia · Tab autocompletar · Enter ejecutar · Esc cerrar",
        theme::TEXT_MUTED,
        false,
    )]);

    OutputBlock {
        command: "/help".to_string(),
        timestamp: current_hms(),
        lines,
        is_error: false,
    }
}

fn build_tasks_block(project_name: &str, tasks: &[TaskRecord]) -> OutputBlock {
    if tasks.is_empty() {
        return OutputBlock {
            command: "/Tareas".to_string(),
            timestamp: current_hms(),
            lines: vec![vec![StyledSpan::colored(
                format!("No hay tareas registradas en \"{project_name}\". Usa /Crear tareas para agregar la primera."),
                theme::TEXT_SECONDARY,
                false,
            )]],
            is_error: false,
        };
    }

    let headers = ["ID", "Est", "Prioridad", "Titulo", "Fecha"];
    let rows: Vec<[String; 5]> = tasks
        .iter()
        .map(|t| {
            let status_mark = if t.status.is_completed() { "[x]" } else { "[ ]" };
            let short_date = t.created_at.get(..10).unwrap_or(&t.created_at).to_string();
            [
                format!("#{}", t.id),
                status_mark.to_string(),
                t.priority.label().to_string(),
                t.title.clone(),
                short_date,
            ]
        })
        .collect();

    let mut lines = format_ascii_table(&headers, &rows, theme::ACCENT_GREEN);

    let with_desc: Vec<&TaskRecord> = tasks
        .iter()
        .filter(|t| t.description.as_deref().is_some_and(|d| !d.is_empty()))
        .collect();
    if !with_desc.is_empty() {
        lines.push(vec![StyledSpan::colored(
            "Notas de tareas:",
            theme::TEXT_SECONDARY,
            true,
        )]);
        for t in with_desc {
            if let Some(desc) = &t.description {
                lines.push(vec![
                    StyledSpan::colored(format!("  #{} ", t.id), theme::ACCENT_BLUE, false),
                    StyledSpan::colored(desc.replace('\n', " · "), theme::TEXT_SECONDARY, false),
                ]);
            }
        }
    }

    let pending = tasks.iter().filter(|t| !t.status.is_completed()).count();
    let done = tasks.len().saturating_sub(pending);
    lines.push(vec![StyledSpan::colored(
        format!("Resumen: {} total · {} pendientes · {} completadas", tasks.len(), pending, done),
        theme::TEXT_MUTED,
        false,
    )]);

    OutputBlock {
        command: "/Tareas".to_string(),
        timestamp: current_hms(),
        lines,
        is_error: false,
    }
}

fn build_model_usage_block(project_name: &str, metrics: &DataMetricsContext<'_>) -> OutputBlock {
    let summary = metrics.summary;
    if summary.by_model.is_empty() {
        return OutputBlock {
            command: "/Uso de modelos".to_string(),
            timestamp: current_hms(),
            lines: vec![
                vec![StyledSpan::colored(
                    format!("Aun no hay llamadas de modelos registradas en \"{project_name}\"."),
                    theme::TEXT_SECONDARY,
                    false,
                )],
                vec![StyledSpan::colored(
                    format!(
                        "Monitorizando {} carpeta(s) de Antigravity + stream PTY. Configuralo en Ajustes > Antigravity y Tiempo.",
                        metrics.watched_dirs
                    ),
                    theme::TEXT_MUTED,
                    false,
                )],
            ],
            is_error: false,
        };
    }

    let headers = ["Modelo", "Llamadas", "Input", "Output", "Total", "% Uso", "Coste Ref."];
    let rows: Vec<[String; 7]> = summary
        .by_model
        .iter()
        .map(|m| {
            let cost_cell = if m.has_rate {
                format_usd(m.estimated_cost_usd)
            } else {
                "sin tarifa".to_string()
            };
            [
                m.model_name.clone(),
                format_int(m.calls),
                format_int(m.input_tokens),
                format_int(m.output_tokens),
                format_int(m.total_tokens),
                format!("{:.1}%", m.percent_of_total),
                cost_cell,
            ]
        })
        .collect();

    let mut lines = format_ascii_table(&headers, &rows, theme::ACCENT_BLUE);
    let total_cost_label = format_summary_cost(summary);
    lines.push(vec![StyledSpan::colored(
        format!(
            "Totales: {} llamadas · {} tokens · Coste ref. {}",
            format_int(summary.total_calls),
            format_int(summary.total_tokens),
            total_cost_label
        ),
        theme::TEXT_MUTED,
        false,
    )]);

    OutputBlock {
        command: "/Uso de modelos".to_string(),
        timestamp: current_hms(),
        lines,
        is_error: false,
    }
}

fn build_token_usage_block(project_name: &str, metrics: &DataMetricsContext<'_>) -> OutputBlock {
    let summary = metrics.summary;
    let total_time = summary.total_time_seconds + metrics.live_unsaved_seconds;
    let today_time = summary.today_time_seconds + metrics.live_unsaved_seconds;
    let tracker_label = if metrics.tracker_running {
        "Activo"
    } else {
        "En pausa"
    };

    let headers = ["Metrica", "Valor"];
    let rows = vec![
        ["Proyecto".to_string(), project_name.to_string()],
        [
            "Tiempo hoy".to_string(),
            format!("{} ({})", format_duration(today_time), tracker_label),
        ],
        [
            "Tiempo total registrado".to_string(),
            format_duration(total_time),
        ],
        [
            "Llamadas Antigravity".to_string(),
            format_int(summary.total_calls),
        ],
        [
            "Tokens Input".to_string(),
            format_int(summary.total_input_tokens),
        ],
        [
            "Tokens Output".to_string(),
            format_int(summary.total_output_tokens),
        ],
        [
            "Tokens Totales".to_string(),
            format_int(summary.total_tokens),
        ],
        [
            "Coste Referencial (USD)".to_string(),
            format_summary_cost(summary),
        ],
    ];

    let mut lines = format_ascii_table(&headers, &rows, theme::ACCENT_GREEN);

    if !summary.by_model.is_empty() {
        lines.push(vec![StyledSpan::colored(
            "Desglose rapido por modelo:",
            theme::TEXT_SECONDARY,
            true,
        )]);
        for m in &summary.by_model {
            let cost_str = if m.has_rate {
                format_usd(m.estimated_cost_usd)
            } else {
                "sin tarifa".to_string()
            };
            lines.push(vec![
                StyledSpan::colored(format!("  {} ", m.model_name), theme::ACCENT_BLUE, false),
                StyledSpan::colored(
                    format!(
                        "{} in / {} out ({:.1}% · {})",
                        format_int(m.input_tokens),
                        format_int(m.output_tokens),
                        m.percent_of_total,
                        cost_str
                    ),
                    theme::TEXT_SECONDARY,
                    false,
                ),
            ]);
        }
    }

    lines.push(vec![StyledSpan::colored(
        "Nota: el coste USD es estrictamente referencial segun las tarifas por 1M de tokens configuradas en Ajustes.",
        theme::TEXT_MUTED,
        false,
    )]);

    OutputBlock {
        command: "/Uso de tokens".to_string(),
        timestamp: current_hms(),
        lines,
        is_error: false,
    }
}

fn format_int(n: i64) -> String {
    let neg = n < 0;
    let digits = n.abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

fn format_summary_cost(summary: &ProjectTokenSummary) -> String {
    if summary.by_model.is_empty() {
        return "$0.00".to_string();
    }
    let all_unrated = summary.by_model.iter().all(|m| !m.has_rate);
    if all_unrated {
        "sin tarifa".to_string()
    } else if summary.unrated_models_count > 0 {
        format!(
            "{} (+{} sin tarifa)",
            format_usd(summary.estimated_cost_usd),
            summary.unrated_models_count
        )
    } else {
        format_usd(summary.estimated_cost_usd)
    }
}

fn format_usd(amount: f64) -> String {
    if amount > 0.0 && amount < 0.01 {
        format!("${amount:.4}")
    } else {
        format!("${amount:.2}")
    }
}

fn format_duration(total_seconds: i64) -> String {
    let secs = total_seconds.max(0);
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if hours > 0 {
        format!("{hours}h {mins:02}m {rem:02}s")
    } else if mins > 0 {
        format!("{mins}m {rem:02}s")
    } else {
        format!("{rem}s")
    }
}

/// Formatea una tabla Unicode alineada por ancho de caracteres.
fn format_ascii_table<const N: usize>(
    headers: &[&str; N],
    rows: &[[String; N]],
    header_color: Color32,
) -> Vec<Vec<StyledSpan>> {
    let mut widths = [0_usize; N];
    for (i, h) in headers.iter().enumerate() {
        widths[i] = h.chars().count();
    }
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell.chars().count());
        }
    }

    let format_row = |cells: &[String; N]| -> String {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                out.push_str("  │  ");
            }
            let len = cell.chars().count();
            out.push_str(cell);
            for _ in len..widths[i] {
                out.push(' ');
            }
        }
        out
    };

    let header_arr: [String; N] = std::array::from_fn(|i| headers[i].to_string());
    let header_line = format_row(&header_arr);
    let separator_len = header_line.chars().count();
    let separator_line = "─".repeat(separator_len);

    let mut lines = Vec::with_capacity(rows.len() + 2);
    lines.push(vec![StyledSpan::colored(header_line, header_color, true)]);
    lines.push(vec![StyledSpan::colored(separator_line, theme::BORDER_ACTIVE, false)]);

    for row in rows {
        let row_line = format_row(row);
        let row_color = if row.get(1).is_some_and(|s| s == "[x]") {
            theme::TEXT_MUTED
        } else {
            theme::TEXT_PRIMARY
        };
        lines.push(vec![StyledSpan::colored(row_line, row_color, false)]);
    }

    lines
}

fn current_hms() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

#[cfg(test)]
mod tests {
    use crate::db::tasks::{TaskPriority, TaskStatus};

    use super::*;

    #[test]
    fn slash_autocomplete_filters_by_prefix_and_keyword() {
        assert_eq!(matching_commands("/").len(), SLASH_COMMANDS.len());

        let t_matches = matching_commands("/tar");
        assert_eq!(t_matches[0].command, "/Tareas");

        let edit_matches = matching_commands("/editar");
        assert_eq!(edit_matches.len(), 1);
        assert_eq!(edit_matches[0].kind, SlashCommandKind::EditTask);

        assert!(find_exact_command("/USO DE TOKENS").is_some());
        assert!(find_exact_command("/desconocido").is_none());
    }

    #[test]
    fn tasks_table_renders_status_and_priority_columns() {
        let sample = vec![TaskRecord {
            id: 7,
            project_id: 1,
            title: "Probar vista Datos".to_string(),
            description: Some("Verificar tabla".to_string()),
            priority: TaskPriority::Alta,
            status: TaskStatus::Pending,
            created_at: "2026-12-15T07:30:00Z".to_string(),
            completed_at: None,
        }];
        let block = build_tasks_block("Proyecto 1", &sample);
        let joined: String = block
            .lines
            .iter()
            .map(|spans| {
                spans
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>()
                    .join("")
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(joined.contains("#7"));
        assert!(joined.contains("[ ]"));
        assert!(joined.contains("Alta"));
        assert!(joined.contains("Probar vista Datos"));
        assert!(joined.contains("2026-12-15"));
        assert!(joined.contains("Verificar tabla"));
    }

    #[test]
    fn metrics_blocks_render_models_tokens_and_referential_cost() {
        use crate::db::metrics::ModelUsageSummary;

        let summary = ProjectTokenSummary {
            total_calls: 4,
            total_input_tokens: 1_200_000,
            total_output_tokens: 300_000,
            total_tokens: 1_500_000,
            estimated_cost_usd: 4.5,
            unrated_models_count: 1,
            total_time_seconds: 3720,
            today_time_seconds: 620,
            by_model: vec![
                ModelUsageSummary {
                    model_name: "gemini-2.5-pro".to_string(),
                    calls: 3,
                    input_tokens: 1_000_000,
                    output_tokens: 200_000,
                    total_tokens: 1_200_000,
                    percent_of_total: 80.0,
                    estimated_cost_usd: 4.5,
                    has_rate: true,
                },
                ModelUsageSummary {
                    model_name: "modelo-custom".to_string(),
                    calls: 1,
                    input_tokens: 200_000,
                    output_tokens: 100_000,
                    total_tokens: 300_000,
                    percent_of_total: 20.0,
                    estimated_cost_usd: 0.0,
                    has_rate: false,
                },
            ],
        };
        let m_ctx = DataMetricsContext {
            summary: &summary,
            live_unsaved_seconds: 5,
            tracker_running: true,
            watched_dirs: 2,
        };

        let models_block = build_model_usage_block("Proyecto 1", &m_ctx);
        let models_text: String = models_block
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(models_text.contains("gemini-2.5-pro"));
        assert!(models_text.contains("1,500,000"));
        assert!(models_text.contains("80.0%"));
        assert!(models_text.contains("$4.50"));
        assert!(models_text.contains("sin tarifa"));

        let tokens_block = build_token_usage_block("Proyecto 1", &m_ctx);
        let tokens_text: String = tokens_block
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(tokens_text.contains("1h 02m 05s"));
        assert!(tokens_text.contains("10m 25s"));
        assert!(tokens_text.contains("$4.50 (+1 sin tarifa)"));
    }
}
