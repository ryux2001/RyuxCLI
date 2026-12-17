//! Vista de Terminal estilo Warp:
//! - Area superior de salida ANSI renderizada desde `vt100`.
//! - Barra de entrada fija inferior con directorio actual, pill de rama Git,
//!   historial de comandos (`↑`/`↓`), `Ctrl+C` y `Ctrl+L`.

use std::time::{Duration, Instant};

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, Color32, Event, FontFamily, FontId, Key, Layout, Modifiers, RichText, Rounding,
    Stroke, Vec2,
};

use crate::terminal::pty_session::{PtySession, ScreenModes, ScreenSnapshot, TerminalLine};
use crate::terminal::suggestions::{CommandSuggester, CommandSuggestion, SuggestionKind};
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DirectModeState {
    #[default]
    Off,
    /// Activado automaticamente al detectar TUI o lanzar una CLI interactiva (ej. `agy`).
    Auto { launched_at: Instant },
    /// Activado manualmente por el usuario (`Directo: ON` o `Ctrl+Shift+D`).
    Manual,
}

/// Estado de interfaz asociado a la vista de terminal (input, historial y cache de snapshot).
pub struct TerminalViewState {
    pub input: String,
    history: Vec<String>,
    history_cursor: Option<usize>,
    draft_before_history: String,
    cached_snapshot: ScreenSnapshot,
    focus_input_next_frame: bool,
    move_cursor_to_end_next_frame: bool,
    selected_suggestion: usize,
    suggest_dismissed: bool,
    force_suggest_empty: bool,
    direct_mode: DirectModeState,
}

impl Default for TerminalViewState {
    fn default() -> Self {
        Self {
            input: String::new(),
            history: Vec::new(),
            history_cursor: None,
            draft_before_history: String::new(),
            cached_snapshot: ScreenSnapshot::default(),
            focus_input_next_frame: true,
            move_cursor_to_end_next_frame: false,
            selected_suggestion: 0,
            suggest_dismissed: false,
            force_suggest_empty: false,
            direct_mode: DirectModeState::Off,
        }
    }
}

/// Contexto de columna para renderizar una terminal dentro de un panel o vista dividida.
pub struct TerminalPaneContext<'a> {
    pub tab_id: i64,
    pub project_name: &'a str,
    pub git_branch: Option<&'a str>,
    pub is_focused: bool,
    pub show_close_pane: bool,
}

/// Eventos de la vista de terminal que `AppState` puede necesitar atender.
#[derive(Debug, Default)]
pub struct TerminalViewActions {
    pub restart_requested: bool,
    pub command_submitted: bool,
    pub focus_requested: bool,
    pub close_pane_requested: bool,
}

impl TerminalViewState {
    /// Solicita enfocar el input de esta terminal en el proximo frame.
    pub fn request_focus(&mut self) {
        self.focus_input_next_frame = true;
    }

    /// Renderiza la terminal dentro de un contenedor `Ui` (columna unica o dividida).
    pub fn show_in_ui(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        session: &mut PtySession,
        pane: &TerminalPaneContext<'_>,
        suggester: &mut CommandSuggester,
    ) -> TerminalViewActions {
        let mut actions = TerminalViewActions::default();

        // Detectar clic en cualquier punto de esta columna para darle el foco.
        let pane_rect = ui.max_rect();
        if !pane.is_focused && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if pane_rect.contains(pos) {
                    actions.focus_requested = true;
                    self.focus_input_next_frame = true;
                }
            }
        }

        // 1) Cabecera superior de columna: `Proyecto | Terminal` + cerrar columna
        self.show_pane_header(ui, session, pane, &mut actions);

        // 2) Barra inferior fija estilo Warp (declarada antes del CentralPanel interno).
        self.show_bottom_input_bar(ctx, ui, session, pane, suggester, &mut actions);

        // 3) Area central de salida ANSI ocupando el resto de la columna.
        self.show_output_area(ui, session, pane);

        actions
    }

    fn show_pane_header(
        &self,
        ui: &mut egui::Ui,
        session: &PtySession,
        pane: &TerminalPaneContext<'_>,
        actions: &mut TerminalViewActions,
    ) {
        let header_bg = if pane.is_focused {
            theme::BG_PANE_HEADER_ACTIVE
        } else {
            theme::BG_SIDEBAR
        };
        let border_color = if pane.is_focused {
            theme::ACCENT_BLUE
        } else {
            theme::BORDER_SUBTLE
        };

        let header_frame = egui::Frame::none()
            .fill(header_bg)
            .inner_margin(egui::Margin::symmetric(12.0, 6.0));

        egui::TopBottomPanel::top(egui::Id::new(("term_pane_header", pane.tab_id)))
            .frame(header_frame)
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = if !session.is_alive() {
                        theme::ACCENT_RED
                    } else if pane.is_focused {
                        theme::ACCENT_GREEN
                    } else {
                        theme::TEXT_MUTED
                    };
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 3.5, dot_color);

                    let title_text = format!("{}  |  {}", pane.project_name, session.title());
                    ui.add(
                        egui::Label::new(
                            RichText::new(title_text)
                                .size(12.5)
                                .strong()
                                .color(if pane.is_focused {
                                    theme::TEXT_PRIMARY
                                } else {
                                    theme::TEXT_SECONDARY
                                }),
                        )
                        .truncate(),
                    );

                    if pane.show_close_pane {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close_btn = egui::Button::new(
                                RichText::new("×")
                                    .size(13.0)
                                    .color(theme::TEXT_SECONDARY),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(20.0, 18.0));

                            let resp = ui
                                .add(close_btn)
                                .on_hover_text("Quitar columna de la vista dividida");
                            if resp.clicked() {
                                resp.surrender_focus();
                                actions.close_pane_requested = true;
                            }
                        });
                    }
                });

                // Linea inferior de la cabecera resaltando la columna activa
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left(), rect.bottom()),
                        egui::pos2(rect.right(), rect.bottom()),
                    ],
                    Stroke::new(if pane.is_focused { 1.5_f32 } else { 1.0_f32 }, border_color),
                );
            });
    }

    fn show_bottom_input_bar(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        session: &mut PtySession,
        pane: &TerminalPaneContext<'_>,
        suggester: &mut CommandSuggester,
        actions: &mut TerminalViewActions,
    ) {
        let current_rev = session.revision();
        if self.cached_snapshot.revision != current_rev {
            self.cached_snapshot = session.snapshot();
        }

        let modes = session.screen_modes();
        let tui_modes_active =
            modes.alternate_screen || modes.application_cursor || modes.bracketed_paste;

        // Atajo Ctrl+Shift+D solo sobre la columna enfocada.
        let toggle_direct_shortcut = if pane.is_focused
            && (!ctx.wants_keyboard_input() || matches!(self.direct_mode, DirectModeState::Off))
        {
            ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::D))
        } else {
            false
        };
        if toggle_direct_shortcut {
            self.direct_mode = match self.direct_mode {
                DirectModeState::Off => DirectModeState::Manual,
                DirectModeState::Auto { .. } | DirectModeState::Manual => {
                    self.focus_input_next_frame = true;
                    DirectModeState::Off
                }
            };
        }

        // Si el programa activo solicito modos TUI y estabamos en Off, pasar a Auto.
        if tui_modes_active && matches!(self.direct_mode, DirectModeState::Off) {
            self.direct_mode = DirectModeState::Auto {
                launched_at: Instant::now(),
            };
        }

        // Si estabamos en Auto y ya regreso el prompt de cmd.exe sin modos TUI, volver a Off.
        if let DirectModeState::Auto { launched_at } = self.direct_mode {
            if !tui_modes_active
                && launched_at.elapsed() > Duration::from_millis(900)
                && snapshot_ends_with_cmd_prompt(&self.cached_snapshot)
            {
                self.direct_mode = DirectModeState::Off;
                if pane.is_focused {
                    self.focus_input_next_frame = true;
                }
            }
        }

        let raw_mode =
            session.is_alive() && (tui_modes_active || !matches!(self.direct_mode, DirectModeState::Off));

        let bar_frame = egui::Frame::none()
            .fill(theme::BG_INPUT)
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .inner_margin(egui::Margin::symmetric(12.0, 8.0));

        let bar_out = egui::TopBottomPanel::bottom(egui::Id::new(("terminal_input_bar", pane.tab_id)))
            .frame(bar_frame)
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                let avail_w = ui.available_width();
                let compact_width = avail_w < 460.0;
                let narrow_pane = avail_w < 260.0;

                // Fila superior de contexto: ruta actual (si hay ancho) + badge Git + boton Directo
                ui.horizontal(|ui| {
                    let cwd_str = session.cwd().to_string_lossy();
                    if !narrow_pane {
                        let max_cwd_w = (ui.available_width() * 0.44).max(70.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(max_cwd_w, 18.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(cwd_str.as_ref())
                                            .font(FontId::new(11.5, FontFamily::Monospace))
                                            .color(theme::ACCENT_BLUE),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(cwd_str.as_ref());
                            },
                        );
                    }

                    // Badge/pill de rama Git
                    let (branch_label, branch_color) = match pane.git_branch {
                        Some(b) if !b.is_empty() => (format!("branch: {b}"), theme::ACCENT_GREEN),
                        _ => ("sin git".to_string(), theme::TEXT_MUTED),
                    };
                    let badge_resp = egui::Frame::none()
                        .fill(theme::BG_BADGE)
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(branch_label)
                                    .font(FontId::new(11.0, FontFamily::Monospace))
                                    .color(branch_color),
                            );
                        })
                        .response;
                    if narrow_pane {
                        badge_resp.on_hover_text(cwd_str.as_ref());
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !session.is_alive() {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Reiniciar")
                                            .size(11.0)
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .fill(theme::BG_CARD_ACTIVE)
                                    .rounding(Rounding::same(6.0)),
                                )
                                .clicked()
                            {
                                actions.restart_requested = true;
                            }
                            ui.label(
                                RichText::new("Cerrada")
                                    .size(11.0)
                                    .color(theme::ACCENT_RED),
                            );
                        } else {
                            let btn_text = if tui_modes_active {
                                "TUI"
                            } else {
                                match self.direct_mode {
                                    DirectModeState::Auto { .. } => "Directo: AUTO",
                                    DirectModeState::Manual => "Directo: ON",
                                    DirectModeState::Off => "Directo: OFF",
                                }
                            };
                            let btn_color = if raw_mode {
                                theme::ACCENT_GREEN
                            } else {
                                theme::TEXT_SECONDARY
                            };
                            let resp = ui.add_enabled(
                                !tui_modes_active,
                                egui::Button::new(RichText::new(btn_text).size(10.5).color(btn_color))
                                    .fill(if raw_mode {
                                        theme::BG_CARD_ACTIVE
                                    } else {
                                        theme::BG_BADGE
                                    })
                                    .rounding(Rounding::same(6.0)),
                            );
                            if resp.clicked() {
                                resp.surrender_focus();
                                actions.focus_requested = true;
                                self.direct_mode = match self.direct_mode {
                                    DirectModeState::Off => DirectModeState::Manual,
                                    DirectModeState::Auto { .. } | DirectModeState::Manual => {
                                        self.focus_input_next_frame = true;
                                        DirectModeState::Off
                                    }
                                };
                            }
                            resp.on_hover_text(
                                "Ctrl+Shift+D: envia teclas directas (/, flechas, Tab, Esc) al programa activo (ej. agy)",
                            );

                            if !compact_width {
                                ui.label(
                                    RichText::new("Tab completar · ↑↓ historial/sugerencias · Ctrl+C")
                                        .size(10.5)
                                        .color(theme::TEXT_MUTED),
                                );
                            }
                        }
                    });
                });

                ui.add_space(6.0);

                let mut popup_data: Option<Vec<CommandSuggestion>> = None;
                if raw_mode {
                    self.show_direct_tui_bar(ctx, ui, session, modes, pane.is_focused, compact_width);
                } else {
                    popup_data = self.show_line_input_bar(ui, session, pane, suggester, actions);
                }

                // Separador inferior horizontal limpio debajo del input
                ui.add_space(4.0);
                let line_rect = ui.available_rect_before_wrap();
                ui.painter().line_segment(
                    [
                        egui::pos2(line_rect.left(), line_rect.top()),
                        egui::pos2(line_rect.right(), line_rect.top()),
                    ],
                    Stroke::new(
                        1.0_f32,
                        if pane.is_focused {
                            theme::BORDER_ACTIVE
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ),
                );

                popup_data
            });

        let bar_rect = bar_out.response.rect;
        if let Some(suggestions) = bar_out.inner {
            self.show_suggestions_popup(ctx, pane, bar_rect, &suggestions);
        }
    }

    fn apply_suggestion(&mut self, sug: &CommandSuggestion) {
        self.input = sug.insert_text.clone();
        self.history_cursor = None;
        self.selected_suggestion = 0;
        self.force_suggest_empty = false;
        self.suggest_dismissed = !sug.insert_text.ends_with('\\');
        self.focus_input_next_frame = true;
        self.move_cursor_to_end_next_frame = true;
    }

    fn show_line_input_bar(
        &mut self,
        ui: &mut egui::Ui,
        session: &mut PtySession,
        pane: &TerminalPaneContext<'_>,
        suggester: &mut CommandSuggester,
        actions: &mut TerminalViewActions,
    ) -> Option<Vec<CommandSuggestion>> {
        let input_id = egui::Id::new(("terminal_command_input", pane.tab_id));
        let mut submitted = false;
        let mut popup_result: Option<Vec<CommandSuggestion>> = None;

        // TextEdit::singleline libera el foco al pulsar Enter, por eso comprobamos
        // tanto `was_focused` antes del widget como `lost_focus()` despues.
        let was_focused = ui.memory(|m| m.has_focus(input_id));
        let input_active = pane.is_focused && (was_focused || self.focus_input_next_frame);

        if pane.is_focused && ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Space)) {
            self.suggest_dismissed = false;
            if self.input.trim().is_empty() {
                self.force_suggest_empty = !self.force_suggest_empty;
            }
            self.focus_input_next_frame = true;
        }

        let suggestions = if input_active && !self.suggest_dismissed {
            suggester.suggest(
                &self.input,
                session.cwd(),
                &self.history,
                self.force_suggest_empty,
            )
        } else {
            Vec::new()
        };

        if !suggestions.is_empty() && self.selected_suggestion >= suggestions.len() {
            self.selected_suggestion = suggestions.len() - 1;
        }
        let open_popup = !suggestions.is_empty();

        // Consumir teclas de sugerencia antes de `TextEdit` para que `Tab` no cambie el foco
        // ni `↑↓` muevan el cursor cuando el menu esta abierto.
        let mut accepted_tab = false;
        if input_active {
            if open_popup {
                let (key_up, key_down, key_tab, key_esc) = ui.input_mut(|i| {
                    (
                        i.consume_key(Modifiers::NONE, Key::ArrowUp),
                        i.consume_key(Modifiers::NONE, Key::ArrowDown),
                        i.consume_key(Modifiers::NONE, Key::Tab),
                        i.consume_key(Modifiers::NONE, Key::Escape),
                    )
                });
                if key_up {
                    if self.selected_suggestion == 0 {
                        self.selected_suggestion = suggestions.len() - 1;
                    } else {
                        self.selected_suggestion -= 1;
                    }
                }
                if key_down {
                    self.selected_suggestion = (self.selected_suggestion + 1) % suggestions.len();
                }
                if key_tab {
                    if let Some(sug) = suggestions.get(self.selected_suggestion) {
                        self.apply_suggestion(sug);
                        accepted_tab = true;
                    }
                }
                if key_esc {
                    self.suggest_dismissed = true;
                    self.force_suggest_empty = false;
                    self.focus_input_next_frame = true;
                }
            } else if was_focused {
                // Evitar que Tab salte el foco fuera de la barra de terminal.
                ui.input_mut(|i| {
                    let _ = i.consume_key(Modifiers::NONE, Key::Tab);
                });
            }
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("❯")
                    .font(FontId::new(theme::TERMINAL_FONT_SIZE, FontFamily::Monospace))
                    .strong()
                    .color(if pane.is_focused {
                        theme::ACCENT_BLUE
                    } else {
                        theme::TEXT_MUTED
                    }),
            );

            let prev_input = self.input.clone();
            let font_id = FontId::new(theme::TERMINAL_FONT_SIZE, FontFamily::Monospace);

            let text_edit = egui::TextEdit::singleline(&mut self.input)
                .id(input_id)
                .font(font_id.clone())
                .text_color(theme::TEXT_PRIMARY)
                .hint_text(
                    RichText::new("Escribe un comando y pulsa Enter...")
                        .color(theme::TEXT_MUTED),
                )
                .frame(false)
                .desired_width(f32::INFINITY)
                .lock_focus(true);

            let mut output = text_edit.show(ui);
            let response = output.response;

            if response.gained_focus() || response.clicked() {
                actions.focus_requested = true;
            }

            if pane.is_focused && self.focus_input_next_frame {
                response.request_focus();
                self.focus_input_next_frame = false;
            }

            if !accepted_tab && self.input != prev_input {
                self.suggest_dismissed = false;
                self.force_suggest_empty = false;
                self.selected_suggestion = 0;
                self.history_cursor = None;
            }

            if self.move_cursor_to_end_next_frame {
                let end_pos = egui::text::CCursor::new(self.input.chars().count());
                output
                    .state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end_pos)));
                output.state.store(ui.ctx(), input_id);
                self.move_cursor_to_end_next_frame = false;
            }

            // Vista previa inline (ghost text) si el cursor esta al final y el prefijo coincide.
            if open_popup && !self.suggest_dismissed && !self.input.is_empty() && response.has_focus()
            {
                if let Some(sug) = suggestions.get(self.selected_suggestion) {
                    if let Some(suffix) = ghost_suffix(&self.input, &sug.insert_text) {
                        let input_chars = self.input.chars().count();
                        let cursor_at_end = output
                            .cursor_range
                            .map(|r| r.primary.ccursor.index == input_chars)
                            .unwrap_or(false);
                        if cursor_at_end {
                            let text_end_x = output.galley_pos.x + output.galley.size().x;
                            let right_limit = response.rect.right() - 4.0;
                            if text_end_x + 12.0 < right_limit {
                                ui.painter_at(response.rect).text(
                                    egui::pos2(text_end_x, output.galley_pos.y),
                                    egui::Align2::LEFT_TOP,
                                    suffix,
                                    font_id,
                                    theme::TEXT_MUTED,
                                );
                            }
                        }
                    }
                }
            }

            let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
            if enter_pressed && (was_focused || response.has_focus() || response.lost_focus()) {
                submitted = true;
                actions.focus_requested = true;
            }

            if !open_popup && response.has_focus() {
                if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                    self.history_prev();
                    self.suggest_dismissed = true;
                    self.move_cursor_to_end_next_frame = true;
                } else if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                    self.history_next();
                    self.suggest_dismissed = true;
                    self.move_cursor_to_end_next_frame = true;
                }
            }

            // Atajos Ctrl+L y Ctrl+C solo si esta columna es la enfocada
            if pane.is_focused {
                let (ctrl_l, ctrl_c) = ui.input(|i| {
                    (
                        i.modifiers.ctrl && i.key_pressed(Key::L),
                        i.modifiers.ctrl && i.key_pressed(Key::C),
                    )
                });

                if ctrl_l {
                    session.clear_screen();
                    self.focus_input_next_frame = true;
                }

                if ctrl_c && (!response.has_focus() || self.input.is_empty()) {
                    session.send_ctrl_c();
                    self.focus_input_next_frame = true;
                }
            }

            if open_popup && !self.suggest_dismissed && !accepted_tab && !submitted {
                popup_result = Some(suggestions);
            }
        });

        if submitted {
            let cmd = std::mem::take(&mut self.input);
            self.push_history(&cmd);
            self.suggest_dismissed = false;
            self.force_suggest_empty = false;
            self.selected_suggestion = 0;
            let launches_tui = command_launches_interactive_cli(&cmd);
            session.send_command(&cmd);
            actions.command_submitted = true;
            if launches_tui {
                self.direct_mode = DirectModeState::Auto {
                    launched_at: Instant::now(),
                };
            } else {
                self.focus_input_next_frame = true;
            }
            return None;
        }

        popup_result
    }

    fn show_suggestions_popup(
        &mut self,
        ctx: &egui::Context,
        pane: &TerminalPaneContext<'_>,
        bar_rect: egui::Rect,
        suggestions: &[CommandSuggestion],
    ) {
        if suggestions.is_empty() {
            return;
        }

        let screen = ctx.screen_rect();
        let anchor_y = (bar_rect.top() - 6.0).max(screen.top() + 80.0);
        let max_list_h = (anchor_y - screen.top() - 56.0).clamp(90.0, 260.0);
        let popup_width = (bar_rect.width() - 24.0)
            .clamp(280.0, 620.0)
            .min((screen.width() - 16.0).max(200.0));
        let popup_x = (bar_rect.left() + 12.0)
            .max(screen.left() + 8.0)
            .min((screen.right() - popup_width - 8.0).max(screen.left() + 8.0));

        let mut clicked_suggestion: Option<CommandSuggestion> = None;

        egui::Area::new(egui::Id::new(("cmd_suggest_popup", pane.tab_id)))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(popup_x, anchor_y))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_ACTIVE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(popup_width);

                        egui::ScrollArea::vertical()
                            .id_salt(("cmd_suggest_scroll", pane.tab_id))
                            .max_height(max_list_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (idx, sug) in suggestions.iter().enumerate() {
                                    let selected = idx == self.selected_suggestion;
                                    let bg = if selected {
                                        theme::BG_CARD_ACTIVE
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let badge_color = suggestion_badge_color(sug.kind);

                                    let resp = egui::Frame::none()
                                        .fill(bg)
                                        .rounding(Rounding::same(5.0))
                                        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                                        .show(ui, |ui| {
                                            ui.set_min_width(popup_width - 16.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&sug.display_label)
                                                        .font(FontId::new(12.5, FontFamily::Monospace))
                                                        .strong()
                                                        .color(if selected {
                                                            theme::ACCENT_BLUE
                                                        } else {
                                                            theme::TEXT_PRIMARY
                                                        }),
                                                );
                                                ui.label(
                                                    RichText::new(format!("[{}]", sug.kind.badge()))
                                                        .size(10.5)
                                                        .color(badge_color),
                                                );
                                                if popup_width >= 340.0 {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&sug.description)
                                                                .size(11.0)
                                                                .color(theme::TEXT_SECONDARY),
                                                        )
                                                        .truncate(),
                                                    );
                                                }
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());

                                    if resp.hovered() {
                                        self.selected_suggestion = idx;
                                    }
                                    if resp.clicked() {
                                        clicked_suggestion = Some(sug.clone());
                                    }
                                }
                            });

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Tab completar · ↑↓ elegir · Esc cerrar · Enter ejecutar")
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
            });

        if let Some(sug) = clicked_suggestion {
            self.apply_suggestion(&sug);
        }
    }

    fn show_direct_tui_bar(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        session: &PtySession,
        modes: ScreenModes,
        is_focused: bool,
        compact_width: bool,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("DIRECTO")
                    .font(FontId::new(11.0, FontFamily::Monospace))
                    .strong()
                    .color(if is_focused {
                        theme::ACCENT_GREEN
                    } else {
                        theme::TEXT_MUTED
                    }),
            );
            let status_msg = if !is_focused {
                "Haz clic aqui para escribir en esta terminal"
            } else if compact_width {
                "Teclas activas (Ctrl+Shift+D barra)"
            } else {
                "Teclado directo al PTY (/, ↑↓, Tab, Esc, Enter). Ctrl+Shift+D para volver."
            };
            ui.add(
                egui::Label::new(
                    RichText::new(status_msg)
                        .size(11.5)
                        .color(theme::TEXT_SECONDARY),
                )
                .truncate(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ctrl_c_btn =
                    ui.small_button(RichText::new("Ctrl+C").color(theme::ACCENT_AMBER));
                if ctrl_c_btn.clicked() {
                    ctrl_c_btn.surrender_focus();
                    session.send_ctrl_c();
                }
                if !modes.alternate_screen && !compact_width {
                    let back_btn =
                        ui.small_button(RichText::new("Barra").color(theme::ACCENT_BLUE));
                    if back_btn.clicked() {
                        back_btn.surrender_focus();
                        self.direct_mode = DirectModeState::Off;
                        self.focus_input_next_frame = true;
                    }
                }
            });
        });

        // Solo la columna enfocada reenvia teclado directo al PTY.
        if is_focused && !ctx.wants_keyboard_input() {
            if let Some(focused_id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(focused_id));
            }

            let events = ctx.input(|i| i.events.clone());
            for ev in &events {
                match ev {
                    Event::Paste(text) => session.send_paste(text),
                    _ => {
                        if let Some(bytes) =
                            encode_egui_event_for_pty(ev, modes.application_cursor)
                        {
                            session.send_raw_bytes(bytes);
                        }
                    }
                }
            }

            ctx.input_mut(|i| {
                for key in [
                    Key::Tab,
                    Key::Enter,
                    Key::Space,
                    Key::Escape,
                    Key::Backspace,
                    Key::Delete,
                    Key::Home,
                    Key::End,
                    Key::ArrowUp,
                    Key::ArrowDown,
                    Key::ArrowLeft,
                    Key::ArrowRight,
                ] {
                    i.consume_key(Modifiers::NONE, key);
                    i.consume_key(Modifiers::SHIFT, key);
                }
            });
        }
    }

    fn show_output_area(
        &mut self,
        ui: &mut egui::Ui,
        session: &mut PtySession,
        pane: &TerminalPaneContext<'_>,
    ) {
        let panel_frame = egui::Frame::none()
            .fill(theme::BG_APP)
            .inner_margin(egui::Margin::symmetric(12.0, 10.0));

        egui::CentralPanel::default()
            .frame(panel_frame)
            .show_inside(ui, |ui| {
                let font_id = FontId::new(theme::TERMINAL_FONT_SIZE, FontFamily::Monospace);
                let (char_width, line_height) = ui.fonts(|f| {
                    let w = f.glyph_width(&font_id, 'M').max(6.0);
                    let h = f.row_height(&font_id).max(14.0);
                    (w, h)
                });

                // Calcular filas/columnas segun el ancho real de esta columna y redimensionar PTY
                let avail = ui.available_size();
                let cols = ((avail.x - 10.0) / char_width).floor().max(24.0) as u16;
                let rows = ((avail.y - 8.0) / line_height).floor().max(6.0) as u16;
                session.resize(rows, cols);

                let current_rev = session.revision();
                if self.cached_snapshot.revision != current_rev {
                    self.cached_snapshot = session.snapshot();
                }

                let total_rows = self.cached_snapshot.lines.len();
                let scroll = egui::ScrollArea::vertical()
                    .id_salt(("terminal_output_scroll", pane.tab_id))
                    .auto_shrink([false, false])
                    .stick_to_bottom(true);

                if total_rows == 0 {
                    scroll.show(ui, |ui| {
                        ui.label(
                            RichText::new("Iniciando cmd.exe...")
                                .font(font_id.clone())
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    return;
                }

                let modes = session.screen_modes();
                let show_cursor = session.is_alive()
                    && pane.is_focused
                    && (modes.alternate_screen
                        || modes.application_cursor
                        || modes.bracketed_paste
                        || !matches!(self.direct_mode, DirectModeState::Off));
                let cursor = if show_cursor {
                    self.cached_snapshot.cursor
                } else {
                    None
                };

                scroll.show_rows(ui, line_height, total_rows, |ui, row_range| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                    for idx in row_range {
                        if let Some(line) = self.cached_snapshot.lines.get(idx) {
                            let cursor_col =
                                cursor.and_then(|(row, col)| (row == idx).then_some(col));
                            let job = build_line_layout_job(line, &font_id, cursor_col);
                            ui.add(
                                egui::Label::new(job)
                                    .selectable(true)
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                    }
                });
            });
    }

    fn push_history(&mut self, cmd: &str) {
        let trimmed = cmd.trim();
        if !trimmed.is_empty() && self.history.last().map(String::as_str) != Some(trimmed) {
            self.history.push(trimmed.to_string());
        }
        self.history_cursor = None;
        self.draft_before_history.clear();
    }

    fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        match self.history_cursor {
            None => {
                self.draft_before_history = self.input.clone();
                let idx = self.history.len() - 1;
                self.history_cursor = Some(idx);
                self.input = self.history[idx].clone();
            }
            Some(idx) if idx > 0 => {
                let next = idx - 1;
                self.history_cursor = Some(next);
                self.input = self.history[next].clone();
            }
            Some(_) => {}
        }
    }

    fn history_next(&mut self) {
        let Some(idx) = self.history_cursor else {
            return;
        };
        if idx + 1 < self.history.len() {
            let next = idx + 1;
            self.history_cursor = Some(next);
            self.input = self.history[next].clone();
        } else {
            self.history_cursor = None;
            self.input = std::mem::take(&mut self.draft_before_history);
        }
    }
}

fn suggestion_badge_color(kind: SuggestionKind) -> Color32 {
    match kind {
        SuggestionKind::History => theme::ACCENT_GREEN,
        SuggestionKind::Builtin => theme::ACCENT_BLUE,
        SuggestionKind::CliTool => theme::ACCENT_AMBER,
        SuggestionKind::PathExec => theme::TEXT_SECONDARY,
        SuggestionKind::LocalDir => theme::ACCENT_BLUE,
        SuggestionKind::LocalFile => theme::TEXT_SECONDARY,
    }
}

fn ghost_suffix<'a>(input: &str, suggestion: &'a str) -> Option<&'a str> {
    if input.is_empty() || input.chars().any(char::is_control) {
        return None;
    }
    let mut in_chars = input.chars();
    let mut sug_indices = suggestion.char_indices();
    loop {
        match (in_chars.next(), sug_indices.next()) {
            (None, Some((byte_idx, _))) => return Some(&suggestion[byte_idx..]),
            (None, None) | (Some(_), None) => return None,
            (Some(a), Some((_, b))) => {
                if !a.to_lowercase().eq(b.to_lowercase()) {
                    return None;
                }
            }
        }
    }
}

/// Convierte una `TerminalLine` con spans ANSI en un `LayoutJob` de `egui`,
/// resaltando opcionalmente la celda del cursor en modo directo.
fn build_line_layout_job(
    line: &TerminalLine,
    font_id: &FontId,
    cursor_col: Option<usize>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let cursor_bg = theme::ACCENT_BLUE;
    let cursor_fg = theme::CURSOR_TEXT_DARK;

    let mut append_text = |text: &str, fg: Color32, bg: Color32, italic: bool, underline: Stroke| {
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: fg,
                background: bg,
                italics: italic,
                underline,
                ..Default::default()
            },
        );
    };

    let mut col = 0_usize;

    for span in &line.spans {
        let mut fg = theme::ansi_to_color32(span.style.fg, true);
        let mut bg = theme::ansi_to_color32(span.style.bg, false);

        if span.style.inverse {
            let resolved_bg = if bg == Color32::TRANSPARENT {
                theme::BG_APP
            } else {
                bg
            };
            std::mem::swap(&mut fg, &mut bg);
            if fg == Color32::TRANSPARENT {
                fg = resolved_bg;
            }
        }

        if span.style.bold && span.style.fg == vt100::Color::Default && !span.style.inverse {
            fg = theme::TEXT_BOLD_BRIGHT;
        }

        let underline = if span.style.underline {
            Stroke::new(1.0_f32, fg)
        } else {
            Stroke::NONE
        };

        let span_chars = span.text.chars().count();
        if let Some(target_col) = cursor_col {
            if target_col >= col && target_col < col + span_chars {
                let offset = target_col - col;
                let mut iter = span.text.char_indices();
                let split_start = iter.nth(offset).map(|(i, _)| i).unwrap_or(span.text.len());
                let split_end = iter
                    .next()
                    .map(|(i, _)| i)
                    .unwrap_or(span.text.len());

                let before = &span.text[..split_start];
                let on_cursor = &span.text[split_start..split_end];
                let after = &span.text[split_end..];

                if !before.is_empty() {
                    append_text(before, fg, bg, span.style.italic, underline);
                }
                append_text(on_cursor, cursor_fg, cursor_bg, span.style.italic, underline);
                if !after.is_empty() {
                    append_text(after, fg, bg, span.style.italic, underline);
                }
                col += span_chars;
                continue;
            }
        }

        append_text(&span.text, fg, bg, span.style.italic, underline);
        col += span_chars;
    }

    if let Some(target_col) = cursor_col {
        if target_col >= col {
            let pad = target_col - col;
            if pad > 0 {
                append_text(&" ".repeat(pad), theme::TEXT_PRIMARY, Color32::TRANSPARENT, false, Stroke::NONE);
            }
            append_text(" ", cursor_fg, cursor_bg, false, Stroke::NONE);
        }
    } else if line.spans.is_empty() {
        append_text(" ", theme::TEXT_PRIMARY, Color32::TRANSPARENT, false, Stroke::NONE);
    }

    job
}

/// Convierte eventos de teclado de `egui` en secuencias de bytes ANSI para programas TUI.
fn encode_egui_event_for_pty(event: &Event, application_cursor: bool) -> Option<Vec<u8>> {
    match event {
        Event::Text(text) if !text.is_empty() => Some(text.as_bytes().to_vec()),
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            if modifiers.ctrl && !modifiers.alt {
                return match key {
                    Key::C => Some(vec![0x03]),
                    Key::D => Some(vec![0x04]),
                    Key::L => Some(vec![0x0c]),
                    Key::Z => Some(vec![0x1a]),
                    _ => None,
                };
            }
            match key {
                Key::Enter => Some(b"\r".to_vec()),
                Key::Backspace => Some(vec![0x7f]),
                Key::Tab => Some(b"\t".to_vec()),
                Key::Escape => Some(vec![0x1b]),
                Key::ArrowUp => Some(if application_cursor { b"\x1bOA" } else { b"\x1b[A" }.to_vec()),
                Key::ArrowDown => Some(if application_cursor { b"\x1bOB" } else { b"\x1b[B" }.to_vec()),
                Key::ArrowRight => Some(if application_cursor { b"\x1bOC" } else { b"\x1b[C" }.to_vec()),
                Key::ArrowLeft => Some(if application_cursor { b"\x1bOD" } else { b"\x1b[D" }.to_vec()),
                Key::Home => Some(b"\x1b[H".to_vec()),
                Key::End => Some(b"\x1b[F".to_vec()),
                Key::Delete => Some(b"\x1b[3~".to_vec()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Detecta si el comando abre una CLI/TUI interactiva conocida (ej. `agy`, `claude`, `vim`).
fn command_launches_interactive_cli(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty()
        || trimmed.contains('|')
        || trimmed.contains('>')
        || trimmed.contains('&')
    {
        return false;
    }

    let mut parts = trimmed.split_whitespace();
    let Some(first) = parts.next() else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    if rest
        .iter()
        .any(|arg| matches!(*arg, "-h" | "--help" | "-v" | "--version" | "-V"))
    {
        return false;
    }

    let exe = first
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(first)
        .to_ascii_lowercase();
    let exe_stem = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".cmd"))
        .or_else(|| exe.strip_suffix(".bat"))
        .unwrap_or(&exe);

    match exe_stem {
        "agy" | "claude" | "codex" | "gemini" | "copilot" | "vim" | "nvim" | "nano" | "less" => {
            true
        }
        "python" | "python3" | "node" => rest.is_empty(),
        _ => false,
    }
}

/// Comprueba si la ultima linea no vacia del snapshot corresponde a un prompt clasico de `cmd.exe`.
fn snapshot_ends_with_cmd_prompt(snapshot: &ScreenSnapshot) -> bool {
    let last_non_empty = snapshot
        .lines
        .iter()
        .rev()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
        })
        .find(|text| !text.trim().is_empty());

    let Some(line) = last_non_empty else {
        return false;
    };
    let trimmed = line.trim_end();
    let bytes = trimmed.as_bytes();
    bytes.len() >= 4
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && trimmed.ends_with('>')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_tui_key_encoding_maps_arrows_and_ctrl_c() {
        let up = Event::Key {
            key: Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(
            encode_egui_event_for_pty(&up, false).as_deref(),
            Some(b"\x1b[A".as_slice())
        );
        assert_eq!(
            encode_egui_event_for_pty(&up, true).as_deref(),
            Some(b"\x1bOA".as_slice())
        );

        let ctrl_c = Event::Key {
            key: Key::C,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        };
        assert_eq!(
            encode_egui_event_for_pty(&ctrl_c, false).as_deref(),
            Some([0x03].as_slice())
        );
    }

    #[test]
    fn interactive_cli_detection_matches_agy_and_skips_help() {
        assert!(command_launches_interactive_cli("agy"));
        assert!(command_launches_interactive_cli("agy.cmd"));
        assert!(command_launches_interactive_cli("  claude "));
        assert!(command_launches_interactive_cli("python"));
        assert!(!command_launches_interactive_cli("agy --help"));
        assert!(!command_launches_interactive_cli("python script.py"));
        assert!(!command_launches_interactive_cli("dir | more"));
    }

    #[test]
    fn cmd_prompt_detection_recognizes_windows_drive_prompt() {
        let prompt_snap = ScreenSnapshot {
            revision: 1,
            cursor: None,
            lines: vec![TerminalLine {
                spans: vec![crate::terminal::pty_session::TerminalSpan {
                    text: r"D:\Rynaldo\Proyectos\Terminal>".to_string(),
                    style: Default::default(),
                }],
            }],
        };
        assert!(snapshot_ends_with_cmd_prompt(&prompt_snap));

        let agy_snap = ScreenSnapshot {
            revision: 2,
            cursor: None,
            lines: vec![TerminalLine {
                spans: vec![crate::terminal::pty_session::TerminalSpan {
                    text: "> ".to_string(),
                    style: Default::default(),
                }],
            }],
        };
        assert!(!snapshot_ends_with_cmd_prompt(&agy_snap));
    }

    #[test]
    fn command_history_navigation_preserves_draft() {
        let mut view = TerminalViewState::default();
        view.push_history("dir");
        view.push_history("echo hola");

        view.input = "borrador".to_string();
        view.history_prev();
        assert_eq!(view.input, "echo hola");
        view.history_prev();
        assert_eq!(view.input, "dir");
        view.history_prev();
        assert_eq!(view.input, "dir");

        view.history_next();
        assert_eq!(view.input, "echo hola");
        view.history_next();
        assert_eq!(view.input, "borrador");
    }

    #[test]
    fn ghost_suffix_handles_case_insensitive_and_utf8_prefixes() {
        assert_eq!(ghost_suffix("gi", "git status"), Some("t status"));
        assert_eq!(ghost_suffix("GI", "git status"), Some("t status"));
        assert_eq!(ghost_suffix("git status", "git status"), None);
        assert_eq!(ghost_suffix("cd mú", "cd Música\\"), Some("sica\\"));
        assert_eq!(ghost_suffix("xyz", "git status"), None);
    }
}
