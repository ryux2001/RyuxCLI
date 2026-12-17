//! Sidebar izquierdo: acordeon de proyectos con indicador circular de actividad,
//! creacion/renombrado/cierre de multiples terminales por proyecto, acceso `Datos`
//! y boton circular de Ajustes Globales.

use eframe::egui::{self, Align, Color32, Key, Layout, Modifiers, RichText, Rounding, Sense, Stroke, Vec2};

use crate::app::MainView;
use crate::ui::theme;

/// Resumen liviano de un proyecto para renderizar en el sidebar.
pub struct SidebarProjectItem<'a> {
    pub id: i64,
    pub name: &'a str,
    pub expanded: bool,
    pub is_active_project: bool,
    pub is_running: bool,
    pub has_recent_activity: bool,
    pub terminals: Vec<SidebarTerminalItem<'a>>,
}

/// Resumen liviano de una terminal dentro de un proyecto.
pub struct SidebarTerminalItem<'a> {
    pub id: i64,
    pub title: &'a str,
    pub is_selected: bool,
    pub is_visible_in_split: bool,
    pub is_alive: bool,
}

/// Estado local de UI del sidebar (colapso lateral y edicion inline de nombres de terminal).
#[derive(Default)]
pub struct SidebarState {
    pub collapsed: bool,
    renaming_tab_id: Option<i64>,
    rename_buffer: String,
    focus_rename_next_frame: bool,
}

impl SidebarState {
    fn start_rename(&mut self, tab_id: i64, current_title: &str) {
        self.renaming_tab_id = Some(tab_id);
        self.rename_buffer = current_title.to_string();
        self.focus_rename_next_frame = true;
    }

    fn cancel_rename(&mut self) {
        self.renaming_tab_id = None;
        self.rename_buffer.clear();
        self.focus_rename_next_frame = false;
    }
}

/// Acciones emitidas por la interaccion del usuario en el sidebar.
#[derive(Debug, Default)]
pub struct SidebarActions {
    pub toggle_project_expand: Option<usize>,
    pub select_project: Option<usize>,
    pub new_terminal_in_project: Option<usize>,
    pub select_terminal: Option<(usize, usize)>,
    pub open_terminal_split: Option<(usize, usize)>,
    pub rename_terminal: Option<(usize, usize, String)>,
    pub close_terminal: Option<(usize, usize)>,
    pub open_new_project_modal: bool,
    pub select_data_view: bool,
    pub open_settings: bool,
}

/// Renderiza el panel lateral izquierdo fijo.
pub fn show(
    ctx: &egui::Context,
    state: &mut SidebarState,
    projects: &[SidebarProjectItem<'_>],
    current_view: MainView,
) -> SidebarActions {
    let mut actions = SidebarActions::default();

    // Atajo global Ctrl+B para colapsar o expandir la barra lateral.
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::B)) {
        state.collapsed = !state.collapsed;
    }

    if state.collapsed {
        show_collapsed_sidebar(ctx, state, projects, current_view, &mut actions);
    } else {
        show_expanded_sidebar(ctx, state, projects, current_view, &mut actions);
    }

    actions
}

fn show_expanded_sidebar(
    ctx: &egui::Context,
    state: &mut SidebarState,
    projects: &[SidebarProjectItem<'_>],
    current_view: MainView,
    actions: &mut SidebarActions,
) {
    let panel_frame = egui::Frame::none()
        .fill(theme::BG_SIDEBAR)
        .inner_margin(egui::Margin::symmetric(12.0, 12.0));

    egui::SidePanel::left("left_sidebar")
        .resizable(false)
        .exact_width(248.0)
        .show_separator_line(true)
        .frame(panel_frame)
        .show(ctx, |ui| {
            // Encabezado superior con botones uniformes `+` y `«`
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("PROYECTOS")
                        .size(11.0)
                        .strong()
                        .color(theme::TEXT_MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().button_padding = Vec2::new(6.0, 3.0);

                    let collapse_btn = egui::Button::new(
                        RichText::new("«")
                            .size(12.5)
                            .strong()
                            .color(theme::TEXT_SECONDARY),
                    )
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .rounding(Rounding::same(5.0))
                    .min_size(Vec2::new(24.0, 22.0));

                    let collapse_resp = ui
                        .add(collapse_btn)
                        .on_hover_text("Colapsar barra lateral (Ctrl+B)");
                    if collapse_resp.clicked() {
                        collapse_resp.surrender_focus();
                        state.collapsed = true;
                    }

                    let add_proj_btn = egui::Button::new(
                        RichText::new("+")
                            .size(13.0)
                            .strong()
                            .color(theme::TEXT_SECONDARY),
                    )
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .rounding(Rounding::same(5.0))
                    .min_size(Vec2::new(24.0, 22.0));

                    let add_resp = ui
                        .add(add_proj_btn)
                        .on_hover_text("Nuevo proyecto (Ajustes)");
                    if add_resp.clicked() {
                        add_resp.surrender_focus();
                        actions.open_new_project_modal = true;
                    }
                });
            });
            ui.add_space(10.0);

            // Pie fijo del sidebar (Datos + boton circular de Ajustes)
            egui::TopBottomPanel::bottom("sidebar_footer_expanded")
                .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
                .show_separator_line(false)
                .show_inside(ui, |ui| {
                    ui.add_space(6.0);
                    draw_horizontal_separator(ui);
                    ui.add_space(10.0);

                    // Boton directo a Vista Datos (centrado y coherente con el ancho exacto)
                    let is_data = current_view == MainView::Data;
                    let data_resp = egui::Frame::none()
                        .fill(if is_data {
                            theme::BG_CARD_ACTIVE
                        } else {
                            theme::BG_CARD
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_data {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Datos")
                                        .size(13.0)
                                        .strong()
                                        .color(if is_data {
                                            theme::TEXT_PRIMARY
                                        } else {
                                            theme::TEXT_SECONDARY
                                        }),
                                );
                            });
                        })
                        .response
                        .interact(Sense::click());

                    if data_resp.clicked() {
                        data_resp.surrender_focus();
                        actions.select_data_view = true;
                    }

                    ui.add_space(10.0);

                    // Boton circular en esquina inferior izquierda + etiqueta "Ajustes"
                    ui.horizontal(|ui| {
                        draw_settings_circle_button(ui, actions);
                        let label_resp = ui.add(
                            egui::Label::new(
                                RichText::new("Ajustes")
                                    .size(12.0)
                                    .color(theme::TEXT_MUTED),
                            )
                            .sense(Sense::click()),
                        );
                        if label_resp.clicked() {
                            actions.open_settings = true;
                        }
                    });
                });

            // Lista scrollable de tarjetas de proyectos (acordeon contenido al ancho exacto)
            egui::ScrollArea::vertical()
                .id_salt("sidebar_projects_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let list_width = ui.available_width();
                    ui.set_max_width(list_width);
                    if projects.is_empty() {
                        ui.label(
                            RichText::new("Sin proyectos. Pulsa + para crear uno.")
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                        return;
                    }

                    for (proj_idx, project) in projects.iter().enumerate() {
                        draw_project_card(
                            ui,
                            state,
                            proj_idx,
                            project,
                            current_view,
                            actions,
                        );
                        ui.add_space(8.0);
                    }
                });
        });
}

fn show_collapsed_sidebar(
    ctx: &egui::Context,
    state: &mut SidebarState,
    projects: &[SidebarProjectItem<'_>],
    current_view: MainView,
    actions: &mut SidebarActions,
) {
    let panel_frame = egui::Frame::none()
        .fill(theme::BG_SIDEBAR)
        .inner_margin(egui::Margin::symmetric(8.0, 12.0));

    egui::SidePanel::left("left_sidebar")
        .resizable(false)
        .exact_width(48.0)
        .show_separator_line(true)
        .frame(panel_frame)
        .show(ctx, |ui| {
            // Pie compacto con boton Datos y Ajustes
            egui::TopBottomPanel::bottom("sidebar_footer_collapsed")
                .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
                .show_separator_line(false)
                .show_inside(ui, |ui| {
                    ui.add_space(6.0);
                    draw_horizontal_separator(ui);
                    ui.add_space(8.0);

                    let is_data = current_view == MainView::Data;
                    let data_btn = egui::Button::new(
                        RichText::new("D")
                            .size(13.0)
                            .strong()
                            .color(if is_data {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_SECONDARY
                            }),
                    )
                    .fill(if is_data {
                        theme::BG_CARD_ACTIVE
                    } else {
                        theme::BG_CARD
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if is_data {
                            theme::BORDER_ACTIVE
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ))
                    .rounding(Rounding::same(7.0))
                    .min_size(Vec2::new(30.0, 28.0));

                    ui.vertical_centered(|ui| {
                        let resp = ui.add(data_btn).on_hover_text("Vista Datos");
                        if resp.clicked() {
                            resp.surrender_focus();
                            actions.select_data_view = true;
                        }
                        ui.add_space(8.0);
                        draw_settings_circle_button(ui, actions);
                    });
                });

            ui.vertical_centered(|ui| {
                let expand_btn = egui::Button::new(
                    RichText::new("»")
                        .size(13.0)
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                )
                .fill(theme::BG_CARD)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(30.0, 24.0));

                let expand_resp = ui
                    .add(expand_btn)
                    .on_hover_text("Expandir barra lateral (Ctrl+B)");
                if expand_resp.clicked() {
                    expand_resp.surrender_focus();
                    state.collapsed = false;
                }

                ui.add_space(10.0);

                // Selector rapido numerado de las terminales del proyecto activo
                egui::ScrollArea::vertical()
                    .id_salt("collapsed_sidebar_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            if let Some((active_idx, project)) =
                                projects.iter().enumerate().find(|(_, p)| p.is_active_project)
                            {
                                let dot_color = if project.has_recent_activity {
                                    theme::ACCENT_GREEN
                                } else if project.is_running {
                                    theme::ACCENT_BLUE
                                } else {
                                    theme::TEXT_MUTED
                                };
                                let (dot_rect, dot_resp) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                ui.painter().circle_filled(dot_rect.center(), 4.5, dot_color);
                                dot_resp.on_hover_text(format!("Proyecto activo: {}", project.name));

                                ui.add_space(6.0);

                                for (term_idx, term) in project.terminals.iter().enumerate() {
                                    let selected =
                                        current_view == MainView::Terminal && term.is_selected;
                                    let text_color = if selected {
                                        theme::TEXT_PRIMARY
                                    } else if term.is_alive {
                                        theme::TEXT_SECONDARY
                                    } else {
                                        theme::TEXT_MUTED
                                    };
                                    let btn = egui::Button::new(
                                        RichText::new(format!("{}", term_idx + 1))
                                            .size(12.0)
                                            .strong()
                                            .color(text_color),
                                    )
                                    .fill(if selected {
                                        theme::BG_CARD_ACTIVE
                                    } else {
                                        theme::BG_CARD
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if selected {
                                            theme::BORDER_ACTIVE
                                        } else {
                                            theme::BORDER_SUBTLE
                                        },
                                    ))
                                    .rounding(Rounding::same(6.0))
                                    .min_size(Vec2::new(30.0, 26.0));

                                    let tip = if term.is_alive {
                                        term.title.to_string()
                                    } else {
                                        format!("{} (cerrada)", term.title)
                                    };
                                    let resp = ui.add(btn).on_hover_text(tip);
                                    if resp.clicked() {
                                        resp.surrender_focus();
                                        if ui.input(|i| i.modifiers.ctrl) {
                                            actions.open_terminal_split = Some((active_idx, term_idx));
                                        } else {
                                            actions.select_terminal = Some((active_idx, term_idx));
                                        }
                                    }
                                    ui.add_space(4.0);
                                }

                                let add_term_btn = egui::Button::new(
                                    RichText::new("+")
                                        .size(13.0)
                                        .strong()
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .rounding(Rounding::same(6.0))
                                .min_size(Vec2::new(30.0, 24.0));

                                let add_resp = ui
                                    .add(add_term_btn)
                                    .on_hover_text("Nueva terminal en el proyecto activo");
                                if add_resp.clicked() {
                                    add_resp.surrender_focus();
                                    actions.new_terminal_in_project = Some(active_idx);
                                }
                            }
                        });
                    });
            });
        });
}

fn draw_horizontal_separator(ui: &mut egui::Ui) {
    let sep_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            egui::pos2(sep_rect.left(), sep_rect.top()),
            egui::pos2(sep_rect.right(), sep_rect.top()),
        ],
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
    );
}

fn draw_settings_circle_button(ui: &mut egui::Ui, actions: &mut SidebarActions) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let center = rect.center();
    let bg = if response.hovered() {
        theme::BG_CARD_HOVER
    } else {
        theme::BG_CARD
    };
    let border = if response.hovered() {
        theme::BORDER_ACTIVE
    } else {
        theme::BORDER_SUBTLE
    };

    ui.painter()
        .circle(center, 14.0, bg, Stroke::new(1.0_f32, border));
    ui.painter()
        .circle_stroke(center, 4.5, Stroke::new(1.3_f32, theme::TEXT_SECONDARY));

    if response.on_hover_text("Ajustes Globales").clicked() {
        actions.open_settings = true;
    }
}

fn draw_project_card(
    ui: &mut egui::Ui,
    state: &mut SidebarState,
    proj_idx: usize,
    project: &SidebarProjectItem<'_>,
    current_view: MainView,
    actions: &mut SidebarActions,
) {
    let card_border = if project.is_active_project {
        theme::BORDER_ACTIVE
    } else {
        theme::BORDER_SUBTLE
    };

    let card_frame = egui::Frame::none()
        .fill(theme::BG_CARD)
        .stroke(Stroke::new(1.0_f32, card_border))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(10.0, 8.0));

    card_frame.show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Cabecera de la tarjeta: acordeon (izquierda) + boton `+` e indicador circular (derecha)
        let header_resp = ui
            .horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    // Indicador circular de estado a la derecha
                    let (dot_rect, dot_resp) =
                        ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    let dot_color = if !project.is_running {
                        theme::TEXT_MUTED
                    } else if project.has_recent_activity {
                        theme::ACCENT_GREEN
                    } else {
                        theme::ACCENT_GREEN_DIM
                    };
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.2, dot_color);
                    let status_tip = if project.has_recent_activity {
                        "Actividad reciente"
                    } else if project.is_running {
                        "Terminales activas"
                    } else {
                        "Sin terminales activas"
                    };
                    dot_resp.on_hover_text(status_tip);

                    // Boton `+` para abrir nueva terminal cmd.exe en la carpeta raiz del proyecto
                    let add_term_btn = egui::Button::new(
                        RichText::new("+")
                            .size(13.0)
                            .color(theme::TEXT_SECONDARY),
                    )
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0))
                    .min_size(Vec2::new(20.0, 20.0));

                    let add_resp = ui
                        .add(add_term_btn)
                        .on_hover_text("Nueva terminal cmd.exe");
                    if add_resp.clicked() {
                        add_resp.surrender_focus();
                        actions.new_terminal_in_project = Some(proj_idx);
                    }

                    // Nombre del proyecto alineado a la izquierda en el espacio restante
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let chevron = if project.expanded { "▾" } else { "▸" };
                        let toggle_resp = ui.add(
                            egui::Label::new(
                                RichText::new(format!("{chevron} {}", project.name))
                                    .size(13.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .truncate()
                            .sense(Sense::click()),
                        );

                        if toggle_resp.clicked() {
                            actions.toggle_project_expand = Some(proj_idx);
                            actions.select_project = Some(proj_idx);
                        }
                    });
                });
            })
            .response;

        header_resp.context_menu(|ui| {
            if ui.button("Nueva terminal").clicked() {
                actions.new_terminal_in_project = Some(proj_idx);
                ui.close_menu();
            }
            if ui.button("Ver Datos del proyecto").clicked() {
                actions.select_project = Some(proj_idx);
                actions.select_data_view = true;
                ui.close_menu();
            }
            if ui.button("Gestionar proyectos").clicked() {
                actions.open_settings = true;
                ui.close_menu();
            }
        });

        // Lista desplegable de terminales con linea vertical guia a la izquierda
        if project.expanded {
            if project.terminals.is_empty() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("+ Abrir terminal")
                                    .size(12.0)
                                    .color(theme::TEXT_MUTED),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        actions.new_terminal_in_project = Some(proj_idx);
                    }
                });
                return;
            }

            ui.add_space(6.0);
            let start_y = ui.cursor().top();
            let guide_x = ui.cursor().left() + 5.0;
            let mut end_y = start_y;

            for (term_idx, term) in project.terminals.iter().enumerate() {
                let is_highlighted = term.is_selected && current_view == MainView::Terminal;
                let is_renaming = state.renaming_tab_id == Some(term.id);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(12.0);

                    if is_renaming {
                        let edit_id = egui::Id::new(("rename_tab", project.id, term.id));
                        let edit = egui::TextEdit::singleline(&mut state.rename_buffer)
                            .id(edit_id)
                            .font(egui::FontId::proportional(13.0))
                            .desired_width(ui.available_width());
                        let resp = ui.add(edit);

                        if state.focus_rename_next_frame {
                            resp.request_focus();
                            state.focus_rename_next_frame = false;
                        }

                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            state.cancel_rename();
                        } else if (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                            || resp.lost_focus()
                        {
                            let new_title = state.rename_buffer.trim().to_string();
                            state.cancel_rename();
                            if !new_title.is_empty() && new_title != term.title {
                                actions.rename_terminal = Some((proj_idx, term_idx, new_title));
                            }
                        }
                    } else {
                        let is_split_visible =
                            term.is_visible_in_split && current_view == MainView::Terminal;

                        // Primero reservamos `×` y `||` a la derecha para alinear todas las filas
                        // en columna fija sin desbordar jamas el borde de la tarjeta.
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.spacing_mut().button_padding = Vec2::new(4.0, 2.0);

                            let close_btn = egui::Button::new(
                                RichText::new("×").size(12.5).color(theme::TEXT_MUTED),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(18.0, 22.0));

                            let close_resp = ui.add(close_btn).on_hover_text("Cerrar terminal");
                            if close_resp.clicked() {
                                close_resp.surrender_focus();
                                actions.close_terminal = Some((proj_idx, term_idx));
                            }

                            let split_btn = egui::Button::new(
                                RichText::new("||")
                                    .size(11.0)
                                    .color(if is_split_visible {
                                        theme::ACCENT_BLUE
                                    } else {
                                        theme::TEXT_MUTED
                                    }),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(18.0, 22.0));

                            let split_resp = ui.add(split_btn).on_hover_text(
                                "Abrir en columna dividida (hasta 3 a la vez · Ctrl+Clic)",
                            );
                            if split_resp.clicked() {
                                split_resp.surrender_focus();
                                actions.open_terminal_split = Some((proj_idx, term_idx));
                            }

                            // Fila de terminal alineada a la izquierda en el espacio restante
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                let row_bg = if is_highlighted {
                                    theme::BG_CARD_ACTIVE
                                } else if is_split_visible {
                                    theme::BG_CARD_HOVER
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let row_border = if is_highlighted {
                                    Stroke::new(1.0_f32, theme::BORDER_ACTIVE)
                                } else if is_split_visible {
                                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                                } else {
                                    Stroke::NONE
                                };

                                let term_resp = egui::Frame::none()
                                    .fill(row_bg)
                                    .stroke(row_border)
                                    .rounding(Rounding::same(6.0))
                                    .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let dot_color = if !term.is_alive {
                                                theme::TEXT_MUTED
                                            } else if is_highlighted {
                                                theme::ACCENT_BLUE
                                            } else {
                                                theme::ACCENT_GREEN_DIM
                                            };
                                            let (dr, _) = ui.allocate_exact_size(
                                                Vec2::splat(6.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dr.center(), 2.5, dot_color);

                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(term.title).size(12.5).color(
                                                        if is_highlighted {
                                                            theme::TEXT_PRIMARY
                                                        } else if is_split_visible {
                                                            theme::ACCENT_BLUE
                                                        } else if term.is_alive {
                                                            theme::TEXT_SECONDARY
                                                        } else {
                                                            theme::TEXT_MUTED
                                                        },
                                                    ),
                                                )
                                                .truncate(),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(Sense::click());

                                if term_resp.double_clicked() {
                                    state.start_rename(term.id, term.title);
                                } else if term_resp.clicked() {
                                    term_resp.surrender_focus();
                                    if ui.input(|i| i.modifiers.ctrl) {
                                        actions.open_terminal_split = Some((proj_idx, term_idx));
                                    } else {
                                        actions.select_terminal = Some((proj_idx, term_idx));
                                    }
                                }

                                term_resp.context_menu(|ui| {
                                    if ui.button("Abrir en columna dividida (max 3)").clicked() {
                                        actions.open_terminal_split = Some((proj_idx, term_idx));
                                        ui.close_menu();
                                    }
                                    if ui.button("Renombrar").clicked() {
                                        state.start_rename(term.id, term.title);
                                        ui.close_menu();
                                    }
                                    if ui.button("Cerrar terminal").clicked() {
                                        actions.close_terminal = Some((proj_idx, term_idx));
                                        ui.close_menu();
                                    }
                                });
                            });
                        });
                    }
                });
                end_y = ui.min_rect().bottom() - 3.0;
            }

            // Linea vertical guia izquierda
            if end_y > start_y {
                ui.painter().line_segment(
                    [egui::pos2(guide_x, start_y), egui::pos2(guide_x, end_y)],
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                );
            }
        }
    });
}
