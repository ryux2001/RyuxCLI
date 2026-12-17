//! Mini-formularios interactivos para comandos de accion sobre tareas en `Datos`.

use std::collections::BTreeMap;

use eframe::egui::{self, Color32, FontId, Key, RichText, Rounding, Stroke};

use crate::db::tasks::{NewTask, TaskPriority, TaskRecord, TaskStatus, UpdateTask};

use super::theme;

/// Resultado devuelto al ciclo de `Datos` / `AppState` por los mini-formularios.
#[derive(Debug, Default)]
pub struct TaskFormActions {
    pub create_task: Option<NewTask>,
    pub update_task: Option<UpdateTask>,
    pub batch_complete: Option<Vec<(i64, bool)>>,
    pub delete_task_id: Option<i64>,
    /// Se activa al cerrar (guardar o cancelar) para devolver foco al input `/`.
    pub closed: bool,
}

#[derive(Debug, Clone)]
pub struct CreateTaskForm {
    pub title: String,
    pub description: String,
    pub priority: TaskPriority,
    pub focus_title: bool,
    pub error: Option<String>,
}

impl Default for CreateTaskForm {
    fn default() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            priority: TaskPriority::Media,
            focus_title: true,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditTaskForm {
    pub filter: String,
    pub selected_id: Option<i64>,
    pub title: String,
    pub description: String,
    pub priority: TaskPriority,
    pub status: TaskStatus,
    pub focus_title: bool,
    pub error: Option<String>,
}

impl EditTaskForm {
    fn from_tasks(tasks: &[TaskRecord]) -> Self {
        let mut form = Self {
            filter: String::new(),
            selected_id: None,
            title: String::new(),
            description: String::new(),
            priority: TaskPriority::Media,
            status: TaskStatus::Pending,
            focus_title: true,
            error: None,
        };
        if let Some(first) = tasks.first() {
            form.load_task(first);
        }
        form
    }

    fn load_task(&mut self, task: &TaskRecord) {
        self.selected_id = Some(task.id);
        self.title = task.title.clone();
        self.description = task.description.clone().unwrap_or_default();
        self.priority = task.priority;
        self.status = task.status;
        self.error = None;
    }
}

#[derive(Debug, Clone)]
pub struct CompleteTasksForm {
    pub filter: String,
    pub only_pending: bool,
    pub checked_map: BTreeMap<i64, bool>,
    pub focus_filter: bool,
    pub error: Option<String>,
}

impl CompleteTasksForm {
    fn from_tasks(tasks: &[TaskRecord]) -> Self {
        let mut checked_map = BTreeMap::new();
        for task in tasks {
            checked_map.insert(task.id, task.status.is_completed());
        }
        Self {
            filter: String::new(),
            only_pending: false,
            checked_map,
            focus_filter: true,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeleteTaskForm {
    pub filter: String,
    pub selected_id: Option<i64>,
    pub confirm_armed: bool,
    pub focus_filter: bool,
    pub error: Option<String>,
}

impl DeleteTaskForm {
    fn from_tasks(tasks: &[TaskRecord]) -> Self {
        Self {
            filter: String::new(),
            selected_id: tasks.first().map(|t| t.id),
            confirm_armed: false,
            focus_filter: true,
            error: None,
        }
    }
}

/// Estado del mini-formulario actualmente desplegado en `Datos`.
#[derive(Debug, Clone, Default)]
pub enum ActiveTaskForm {
    #[default]
    None,
    Create(CreateTaskForm),
    Edit(EditTaskForm),
    Complete(CompleteTasksForm),
    Delete(DeleteTaskForm),
}

impl ActiveTaskForm {
    pub fn is_open(&self) -> bool {
        !matches!(self, ActiveTaskForm::None)
    }

    pub fn open_create(&mut self) {
        *self = ActiveTaskForm::Create(CreateTaskForm::default());
    }

    pub fn open_edit(&mut self, tasks: &[TaskRecord]) {
        *self = ActiveTaskForm::Edit(EditTaskForm::from_tasks(tasks));
    }

    pub fn open_complete(&mut self, tasks: &[TaskRecord]) {
        *self = ActiveTaskForm::Complete(CompleteTasksForm::from_tasks(tasks));
    }

    pub fn open_delete(&mut self, tasks: &[TaskRecord]) {
        *self = ActiveTaskForm::Delete(DeleteTaskForm::from_tasks(tasks));
    }

    pub fn close(&mut self) {
        *self = ActiveTaskForm::None;
    }

    /// Renderiza el mini-formulario activo (si existe) encima de la barra `/`.
    pub fn show(&mut self, ui: &mut egui::Ui, project_id: i64, tasks: &[TaskRecord]) -> TaskFormActions {
        if !self.is_open() {
            return TaskFormActions::default();
        }

        let mut actions = TaskFormActions::default();
        let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));

        egui::Frame::none()
            .fill(theme::BG_CARD)
            .stroke(Stroke::new(1.0_f32, theme::BORDER_ACTIVE))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match self {
                    ActiveTaskForm::None => {}
                    ActiveTaskForm::Create(form) => {
                        render_create_form(ui, form, project_id, &mut actions);
                    }
                    ActiveTaskForm::Edit(form) => {
                        render_edit_form(ui, form, tasks, &mut actions);
                    }
                    ActiveTaskForm::Complete(form) => {
                        render_complete_form(ui, form, tasks, &mut actions);
                    }
                    ActiveTaskForm::Delete(form) => {
                        render_delete_form(ui, form, tasks, &mut actions);
                    }
                }
            });

        if esc_pressed || actions.closed {
            self.close();
            actions.closed = true;
        }

        actions
    }
}

fn render_form_header(ui: &mut egui::Ui, title: &str, hint: &str, actions: &mut TaskFormActions) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(13.0)
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.label(RichText::new(hint).size(11.5).color(theme::TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button(RichText::new("Cerrar (Esc)").color(theme::TEXT_SECONDARY))
                .clicked()
            {
                actions.closed = true;
            }
        });
    });
    ui.add_space(6.0);
}

fn render_priority_selector(ui: &mut egui::Ui, priority: &mut TaskPriority) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Prioridad:")
                .size(12.0)
                .color(theme::TEXT_SECONDARY),
        );
        for candidate in TaskPriority::ALL {
            let selected = *priority == candidate;
            let color = priority_color(candidate);
            let label = RichText::new(candidate.label()).size(12.0).color(if selected {
                theme::TEXT_PRIMARY
            } else {
                color
            });
            if ui.selectable_label(selected, label).clicked() {
                *priority = candidate;
            }
        }
    });
}

fn render_title_description_fields(
    ui: &mut egui::Ui,
    id_prefix: &str,
    title: &mut String,
    description: &mut String,
    focus_title: &mut bool,
) -> (bool, bool) {
    let mut enter_in_title = false;
    let mut ctrl_enter_in_desc = false;

    ui.label(
        RichText::new("Titulo")
            .size(12.0)
            .color(theme::TEXT_SECONDARY),
    );
    let title_resp = ui.add(
        egui::TextEdit::singleline(title)
            .id(egui::Id::new(format!("{id_prefix}_title")))
            .desired_width(f32::INFINITY)
            .hint_text("Ej. Implementar barra de comandos /"),
    );
    if *focus_title {
        title_resp.request_focus();
        *focus_title = false;
    }
    if title_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        enter_in_title = true;
    }

    ui.add_space(4.0);
    ui.label(
        RichText::new("Descripcion (opcional)")
            .size(12.0)
            .color(theme::TEXT_SECONDARY),
    );
    let desc_resp = ui.add(
        egui::TextEdit::multiline(description)
            .id(egui::Id::new(format!("{id_prefix}_desc")))
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text("Notas o criterios de aceptacion (Ctrl+Enter para guardar)"),
    );
    if desc_resp.has_focus() && ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Enter)) {
        ctrl_enter_in_desc = true;
    }

    (enter_in_title, ctrl_enter_in_desc)
}

fn render_error(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(msg) = error {
        ui.add_space(4.0);
        ui.label(RichText::new(msg).size(12.0).color(theme::ACCENT_RED));
    }
}

fn render_create_form(
    ui: &mut egui::Ui,
    form: &mut CreateTaskForm,
    project_id: i64,
    actions: &mut TaskFormActions,
) {
    render_form_header(
        ui,
        "Nueva tarea",
        "Enter para guardar · Esc para cancelar",
        actions,
    );

    let (enter_title, ctrl_enter_desc) = render_title_description_fields(
        ui,
        "create_task",
        &mut form.title,
        &mut form.description,
        &mut form.focus_title,
    );
    ui.add_space(6.0);
    render_priority_selector(ui, &mut form.priority);
    render_error(ui, &form.error);

    ui.add_space(8.0);
    let mut submit = enter_title || ctrl_enter_desc;
    ui.horizontal(|ui| {
        if ui
            .button(RichText::new("Guardar (Enter)").color(theme::ACCENT_GREEN))
            .clicked()
        {
            submit = true;
        }
        if ui.button("Cancelar (Esc)").clicked() {
            actions.closed = true;
        }
    });

    if submit && !actions.closed {
        let trimmed = form.title.trim();
        if trimmed.is_empty() {
            form.error = Some("Escribe un titulo para crear la tarea.".to_string());
        } else {
            let desc = form.description.trim();
            actions.create_task = Some(NewTask {
                project_id,
                title: trimmed.to_string(),
                description: if desc.is_empty() {
                    None
                } else {
                    Some(desc.to_string())
                },
                priority: form.priority,
            });
            actions.closed = true;
        }
    }
}

fn render_edit_form(
    ui: &mut egui::Ui,
    form: &mut EditTaskForm,
    tasks: &[TaskRecord],
    actions: &mut TaskFormActions,
) {
    render_form_header(
        ui,
        "Editar tarea",
        "Selecciona una tarea y modifica sus campos",
        actions,
    );

    if tasks.is_empty() {
        ui.label(
            RichText::new("No hay tareas en este proyecto para editar. Usa /Crear tareas.")
                .size(12.5)
                .color(theme::TEXT_SECONDARY),
        );
        return;
    }

    render_filter_box(ui, "edit_filter", &mut form.filter, &mut false);
    ui.add_space(4.0);

    let filtered = filter_tasks(tasks, &form.filter);
    if !ui.memory(|m| m.has_focus(egui::Id::new("edit_task_desc"))) {
        if let Some(next_task) = step_selection_by_arrows(ui, &filtered, form.selected_id) {
            form.load_task(next_task);
        }
    }
    egui::ScrollArea::vertical()
        .id_salt("edit_task_selector")
        .max_height(96.0)
        .show(ui, |ui| {
            if filtered.is_empty() {
                ui.label(
                    RichText::new("Sin coincidencias para el filtro.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                return;
            }
            for task in filtered {
                let selected = form.selected_id == Some(task.id);
                let mark = if task.status.is_completed() { "x" } else { " " };
                let line = format!("#{} [{}] {} ({})", task.id, mark, task.title, task.priority.label());
                if ui
                    .selectable_label(selected, RichText::new(line).font(FontId::monospace(12.0)))
                    .clicked()
                {
                    form.load_task(task);
                }
            }
        });

    ui.add_space(6.0);
    if let Some(selected_id) = form.selected_id {
        let (enter_title, ctrl_enter_desc) = render_title_description_fields(
            ui,
            "edit_task",
            &mut form.title,
            &mut form.description,
            &mut form.focus_title,
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            render_priority_selector(ui, &mut form.priority);
            ui.add_space(12.0);
            ui.label(
                RichText::new("Estado:")
                    .size(12.0)
                    .color(theme::TEXT_SECONDARY),
            );
            for candidate in [TaskStatus::Pending, TaskStatus::Completed] {
                if ui
                    .selectable_label(form.status == candidate, candidate.label())
                    .clicked()
                {
                    form.status = candidate;
                }
            }
        });
        render_error(ui, &form.error);

        ui.add_space(8.0);
        let mut submit = enter_title || ctrl_enter_desc;
        ui.horizontal(|ui| {
            if ui
                .button(RichText::new("Guardar cambios (Enter)").color(theme::ACCENT_BLUE))
                .clicked()
            {
                submit = true;
            }
            if ui.button("Cancelar (Esc)").clicked() {
                actions.closed = true;
            }
        });

        if submit && !actions.closed {
            let trimmed = form.title.trim();
            if trimmed.is_empty() {
                form.error = Some("El titulo no puede quedar vacio.".to_string());
            } else {
                let desc = form.description.trim();
                actions.update_task = Some(UpdateTask {
                    id: selected_id,
                    title: trimmed.to_string(),
                    description: if desc.is_empty() {
                        None
                    } else {
                        Some(desc.to_string())
                    },
                    priority: form.priority,
                    status: form.status,
                });
                actions.closed = true;
            }
        }
    }
}

fn render_complete_form(
    ui: &mut egui::Ui,
    form: &mut CompleteTasksForm,
    tasks: &[TaskRecord],
    actions: &mut TaskFormActions,
) {
    render_form_header(
        ui,
        "Completar tareas",
        "Marca o desmarca tareas y aplica cambios",
        actions,
    );

    if tasks.is_empty() {
        ui.label(
            RichText::new("No hay tareas registradas en este proyecto.")
                .size(12.5)
                .color(theme::TEXT_SECONDARY),
        );
        return;
    }

    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        let filter_resp = ui.add(
            egui::TextEdit::singleline(&mut form.filter)
                .id(egui::Id::new("complete_filter"))
                .desired_width(240.0)
                .hint_text("Filtrar por titulo o #id..."),
        );
        if form.focus_filter {
            filter_resp.request_focus();
            form.focus_filter = false;
        }
        ui.checkbox(&mut form.only_pending, "Solo pendientes");
    });

    ui.add_space(6.0);
    let filtered = filter_tasks(tasks, &form.filter);
    egui::ScrollArea::vertical()
        .id_salt("complete_tasks_list")
        .max_height(150.0)
        .show(ui, |ui| {
            let mut shown = 0_usize;
            for task in filtered {
                if form.only_pending && task.status.is_completed() {
                    continue;
                }
                shown += 1;
                let checked = form
                    .checked_map
                    .entry(task.id)
                    .or_insert_with(|| task.status.is_completed());
                let text = format!("#{} {} [{}]", task.id, task.title, task.priority.label());
                let color = if *checked {
                    theme::TEXT_MUTED
                } else {
                    theme::TEXT_PRIMARY
                };
                ui.checkbox(
                    checked,
                    RichText::new(text)
                        .font(FontId::monospace(12.5))
                        .color(color),
                );
            }
            if shown == 0 {
                ui.label(
                    RichText::new("No hay tareas que coincidan con el filtro.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            }
        });

    render_error(ui, &form.error);
    ui.add_space(8.0);
    let enter_apply = ui.input(|i| i.key_pressed(Key::Enter));
    let mut apply = enter_apply;

    ui.horizontal(|ui| {
        if ui
            .button(RichText::new("Aplicar cambios (Enter)").color(theme::ACCENT_GREEN))
            .clicked()
        {
            apply = true;
        }
        if ui.button("Marcar todas visibles").clicked() {
            for task in filter_tasks(tasks, &form.filter) {
                if !form.only_pending || !task.status.is_completed() {
                    form.checked_map.insert(task.id, true);
                }
            }
        }
        if ui.button("Cancelar (Esc)").clicked() {
            actions.closed = true;
        }
    });

    if apply && !actions.closed {
        let updates: Vec<(i64, bool)> = tasks
            .iter()
            .filter_map(|t| {
                let desired = *form.checked_map.get(&t.id)?;
                if desired != t.status.is_completed() {
                    Some((t.id, desired))
                } else {
                    None
                }
            })
            .collect();

        actions.batch_complete = Some(updates);
        actions.closed = true;
    }
}

fn render_delete_form(
    ui: &mut egui::Ui,
    form: &mut DeleteTaskForm,
    tasks: &[TaskRecord],
    actions: &mut TaskFormActions,
) {
    render_form_header(
        ui,
        "Eliminar tareas",
        "Selecciona una tarea y confirma su eliminacion",
        actions,
    );

    if tasks.is_empty() {
        ui.label(
            RichText::new("No hay tareas en este proyecto para eliminar.")
                .size(12.5)
                .color(theme::TEXT_SECONDARY),
        );
        return;
    }

    render_filter_box(ui, "delete_filter", &mut form.filter, &mut form.focus_filter);
    ui.add_space(4.0);

    let filtered = filter_tasks(tasks, &form.filter);
    if let Some(next_task) = step_selection_by_arrows(ui, &filtered, form.selected_id) {
        form.selected_id = Some(next_task.id);
        form.confirm_armed = false;
    }
    egui::ScrollArea::vertical()
        .id_salt("delete_task_selector")
        .max_height(130.0)
        .show(ui, |ui| {
            if filtered.is_empty() {
                ui.label(
                    RichText::new("Sin coincidencias para el filtro.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                return;
            }
            for task in filtered {
                let selected = form.selected_id == Some(task.id);
                let mark = if task.status.is_completed() { "x" } else { " " };
                let label = format!("#{} [{}] {}", task.id, mark, task.title);
                if ui
                    .selectable_label(selected, RichText::new(label).font(FontId::monospace(12.5)))
                    .clicked()
                {
                    form.selected_id = Some(task.id);
                    form.confirm_armed = false;
                }
            }
        });

    render_error(ui, &form.error);
    ui.add_space(8.0);

    if let Some(selected_id) = form.selected_id {
        let selected_title = tasks
            .iter()
            .find(|t| t.id == selected_id)
            .map(|t| t.title.as_str())
            .unwrap_or("");

        ui.horizontal(|ui| {
            if !form.confirm_armed {
                if ui
                    .button(RichText::new("Eliminar tarea seleccionada").color(theme::ACCENT_RED))
                    .clicked()
                {
                    form.confirm_armed = true;
                }
            } else {
                ui.label(
                    RichText::new(format!("Confirmar borrado de #{selected_id} \"{selected_title}\"?"))
                        .size(12.0)
                        .color(theme::ACCENT_AMBER),
                );
                if ui
                    .button(RichText::new("Si, eliminar").color(theme::ACCENT_RED))
                    .clicked()
                {
                    actions.delete_task_id = Some(selected_id);
                    actions.closed = true;
                }
                if ui.button("No").clicked() {
                    form.confirm_armed = false;
                }
            }

            if ui.button("Cancelar (Esc)").clicked() {
                actions.closed = true;
            }
        });
    }
}

fn render_filter_box(
    ui: &mut egui::Ui,
    id: &str,
    filter: &mut String,
    focus_filter: &mut bool,
) {
    let resp = ui.add(
        egui::TextEdit::singleline(filter)
            .id(egui::Id::new(id))
            .desired_width(f32::INFINITY)
            .hint_text("Filtrar por titulo o #id..."),
    );
    if *focus_filter {
        resp.request_focus();
        *focus_filter = false;
    }
}

fn step_selection_by_arrows<'a>(
    ui: &mut egui::Ui,
    filtered: &[&'a TaskRecord],
    current_id: Option<i64>,
) -> Option<&'a TaskRecord> {
    if filtered.is_empty() {
        return None;
    }
    let delta = if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
        1_isize
    } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
        -1_isize
    } else {
        return None;
    };

    let cur_idx = current_id
        .and_then(|id| filtered.iter().position(|t| t.id == id))
        .unwrap_or(0) as isize;
    let next_idx = (cur_idx + delta).rem_euclid(filtered.len() as isize) as usize;
    Some(filtered[next_idx])
}

fn filter_tasks<'a>(tasks: &'a [TaskRecord], query: &str) -> Vec<&'a TaskRecord> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return tasks.iter().collect();
    }
    tasks
        .iter()
        .filter(|t| {
            let id_str = format!("#{}", t.id);
            id_str.contains(&q)
                || t.title.to_ascii_lowercase().contains(&q)
                || t.description
                    .as_deref()
                    .map(|d| d.to_ascii_lowercase().contains(&q))
                    .unwrap_or(false)
        })
        .collect()
}

fn priority_color(priority: TaskPriority) -> Color32 {
    match priority {
        TaskPriority::Alta => theme::ACCENT_RED,
        TaskPriority::Media => theme::ACCENT_AMBER,
        TaskPriority::Baja => theme::ACCENT_BLUE,
    }
}
