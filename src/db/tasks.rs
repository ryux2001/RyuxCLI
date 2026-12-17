//! Operaciones CRUD de tareas por proyecto en SQLite (`tasks`).

use chrono::Utc;
use rusqlite::{params, Row};

use super::Database;

/// Nivel de prioridad asignado a una tarea del proyecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskPriority {
    Alta,
    #[default]
    Media,
    Baja,
}

impl TaskPriority {
    /// Lista ordenada de prioridades disponibles para formularios.
    pub const ALL: [TaskPriority; 3] = [TaskPriority::Alta, TaskPriority::Media, TaskPriority::Baja];

    /// Representacion canonica persistida en SQLite.
    pub fn as_str(self) -> &'static str {
        match self {
            TaskPriority::Alta => "alta",
            TaskPriority::Media => "media",
            TaskPriority::Baja => "baja",
        }
    }

    /// Etiqueta legible para tablas y selectores.
    pub fn label(self) -> &'static str {
        match self {
            TaskPriority::Alta => "Alta",
            TaskPriority::Media => "Media",
            TaskPriority::Baja => "Baja",
        }
    }

    /// Parsea un texto desde SQLite con respaldo seguro a `Media`.
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "alta" | "high" => TaskPriority::Alta,
            "baja" | "low" => TaskPriority::Baja,
            _ => TaskPriority::Media,
        }
    }
}

/// Estado de ejecucion de una tarea (`pending` | `completed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskStatus {
    #[default]
    Pending,
    Completed,
}

impl TaskStatus {
    /// Representacion canonica persistida en SQLite.
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Pending => "pending",
            TaskStatus::Completed => "completed",
        }
    }

    /// Etiqueta legible para UI.
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Pending => "Pendiente",
            TaskStatus::Completed => "Completada",
        }
    }

    /// Indica si la tarea esta completada.
    pub fn is_completed(self) -> bool {
        matches!(self, TaskStatus::Completed)
    }

    /// Parsea un texto desde SQLite con respaldo seguro a `Pending`.
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "completed" | "done" => TaskStatus::Completed,
            _ => TaskStatus::Pending,
        }
    }
}

/// Registro completo de una tarea almacenada en la tabla `tasks`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRecord {
    pub id: i64,
    pub project_id: i64,
    pub title: String,
    pub description: Option<String>,
    pub priority: TaskPriority,
    pub status: TaskStatus,
    pub created_at: String,
    pub completed_at: Option<String>,
}

/// Datos de entrada para crear una tarea nueva.
#[derive(Debug, Clone)]
pub struct NewTask {
    pub project_id: i64,
    pub title: String,
    pub description: Option<String>,
    pub priority: TaskPriority,
}

/// Datos de entrada para actualizar una tarea existente.
#[derive(Debug, Clone)]
pub struct UpdateTask {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub priority: TaskPriority,
    pub status: TaskStatus,
}

fn normalize_optional_text(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn map_task_row(row: &Row<'_>) -> rusqlite::Result<TaskRecord> {
    let priority_raw: String = row.get(4)?;
    let status_raw: String = row.get(5)?;
    Ok(TaskRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        priority: TaskPriority::from_str_lossy(&priority_raw),
        status: TaskStatus::from_str_lossy(&status_raw),
        created_at: row.get(6)?,
        completed_at: row.get(7)?,
    })
}

impl Database {
    /// Lista todas las tareas de un proyecto (pendientes primero, luego por prioridad e ID).
    pub fn list_tasks(&self, project_id: i64) -> Result<Vec<TaskRecord>, String> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT id, project_id, title, description, priority, status, created_at, completed_at
                 FROM tasks
                 WHERE project_id = ?1
                 ORDER BY
                    CASE status WHEN 'pending' THEN 0 ELSE 1 END ASC,
                    CASE priority WHEN 'alta' THEN 0 WHEN 'media' THEN 1 ELSE 2 END ASC,
                    id ASC",
            )
            .map_err(|e| format!("Error preparando consulta de tareas: {e}"))?;

        let rows = stmt
            .query_map(params![project_id], map_task_row)
            .map_err(|e| format!("Error listando tareas: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Error leyendo filas de tareas: {e}"))
    }

    /// Obtiene una tarea puntual por su ID.
    pub fn get_task(&self, task_id: i64) -> Result<Option<TaskRecord>, String> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT id, project_id, title, description, priority, status, created_at, completed_at
                 FROM tasks
                 WHERE id = ?1",
            )
            .map_err(|e| format!("Error preparando consulta de tarea: {e}"))?;

        let mut rows = stmt
            .query_map(params![task_id], map_task_row)
            .map_err(|e| format!("Error consultando tarea: {e}"))?;

        match rows.next() {
            Some(row) => row
                .map(Some)
                .map_err(|e| format!("Error leyendo tarea: {e}")),
            None => Ok(None),
        }
    }

    /// Crea una nueva tarea en estado `pending` para el proyecto indicado.
    pub fn create_task(&self, input: &NewTask) -> Result<TaskRecord, String> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err("El titulo de la tarea no puede estar vacio.".to_string());
        }

        let description = normalize_optional_text(input.description.as_deref());
        let created_at = Utc::now().to_rfc3339();

        self.conn()
            .execute(
                "INSERT INTO tasks (project_id, title, description, priority, status, created_at, completed_at)
                 VALUES (?1, ?2, ?3, ?4, 'pending', ?5, NULL)",
                params![
                    input.project_id,
                    title,
                    description,
                    input.priority.as_str(),
                    created_at,
                ],
            )
            .map_err(|e| format!("Error creando tarea: {e}"))?;

        let id = self.conn().last_insert_rowid();
        self.get_task(id)?
            .ok_or_else(|| "La tarea se inserto pero no pudo leerse".to_string())
    }

    /// Edita titulo, descripcion, prioridad y estado de una tarea existente.
    pub fn update_task(&self, input: &UpdateTask) -> Result<TaskRecord, String> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err("El titulo de la tarea no puede estar vacio.".to_string());
        }

        let existing = self
            .get_task(input.id)?
            .ok_or_else(|| format!("No existe la tarea con ID #{}.", input.id))?;

        let description = normalize_optional_text(input.description.as_deref());
        let completed_at = match input.status {
            TaskStatus::Pending => None,
            TaskStatus::Completed => existing
                .completed_at
                .or_else(|| Some(Utc::now().to_rfc3339())),
        };

        self.conn()
            .execute(
                "UPDATE tasks
                 SET title = ?1, description = ?2, priority = ?3, status = ?4, completed_at = ?5
                 WHERE id = ?6",
                params![
                    title,
                    description,
                    input.priority.as_str(),
                    input.status.as_str(),
                    completed_at,
                    input.id,
                ],
            )
            .map_err(|e| format!("Error actualizando tarea #{}: {e}", input.id))?;

        self.get_task(input.id)?
            .ok_or_else(|| format!("La tarea #{} desaparecio tras actualizar", input.id))
    }

    /// Marca una lista de pares `(task_id, completed)` de forma atomica.
    pub fn set_tasks_completed_batch(&self, updates: &[(i64, bool)]) -> Result<usize, String> {
        if updates.is_empty() {
            return Ok(0);
        }

        let tx = self
            .conn()
            .unchecked_transaction()
            .map_err(|e| format!("Error iniciando transaccion de tareas: {e}"))?;

        let now = Utc::now().to_rfc3339();
        let mut changed = 0_usize;

        for &(task_id, completed) in updates {
            let affected = if completed {
                tx.execute(
                    "UPDATE tasks
                     SET status = 'completed',
                         completed_at = COALESCE(completed_at, ?1)
                     WHERE id = ?2 AND status != 'completed'",
                    params![now, task_id],
                )
            } else {
                tx.execute(
                    "UPDATE tasks
                     SET status = 'pending',
                         completed_at = NULL
                     WHERE id = ?1 AND status != 'pending'",
                    params![task_id],
                )
            }
            .map_err(|e| format!("Error cambiando estado de tarea #{task_id}: {e}"))?;

            changed += affected;
        }

        tx.commit()
            .map_err(|e| format!("Error confirmando actualizacion de tareas: {e}"))?;

        Ok(changed)
    }

    /// Elimina una tarea por ID. Devuelve `true` si existia y fue eliminada.
    pub fn delete_task(&self, task_id: i64) -> Result<bool, String> {
        let affected = self
            .conn()
            .execute("DELETE FROM tasks WHERE id = ?1", params![task_id])
            .map_err(|e| format!("Error eliminando tarea #{task_id}: {e}"))?;
        Ok(affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crud_tasks_and_priority_ordering_work() {
        let db = Database::open_in_memory().expect("db in memory");
        let temp_dir = std::env::temp_dir();
        let proj = db
            .create_project("Proyecto Tareas", &temp_dir)
            .expect("create project");

        let t_low = db
            .create_task(&NewTask {
                project_id: proj.id,
                title: "Documentar notas".to_string(),
                description: Some("  Detalle opcional  ".to_string()),
                priority: TaskPriority::Baja,
            })
            .expect("create low task");
        assert_eq!(t_low.description.as_deref(), Some("Detalle opcional"));
        assert_eq!(t_low.status, TaskStatus::Pending);

        let t_high = db
            .create_task(&NewTask {
                project_id: proj.id,
                title: "Corregir PTY".to_string(),
                description: None,
                priority: TaskPriority::Alta,
            })
            .expect("create high task");

        // Debe ordenarse primero la prioridad alta aunque se creara despues.
        let ordered = db.list_tasks(proj.id).expect("list tasks");
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].id, t_high.id);
        assert_eq!(ordered[1].id, t_low.id);

        // Editar tarea y marcar completada
        let updated = db
            .update_task(&UpdateTask {
                id: t_high.id,
                title: "Corregir ConPTY".to_string(),
                description: Some("Revisar resize".to_string()),
                priority: TaskPriority::Media,
                status: TaskStatus::Completed,
            })
            .expect("update task");
        assert_eq!(updated.title, "Corregir ConPTY");
        assert_eq!(updated.priority, TaskPriority::Media);
        assert!(updated.status.is_completed());
        assert!(updated.completed_at.is_some());

        // Completar en lote y luego revertir una
        let changed = db
            .set_tasks_completed_batch(&[(t_low.id, true), (t_high.id, false)])
            .expect("batch update");
        assert_eq!(changed, 2);

        let after_batch = db.list_tasks(proj.id).expect("list after batch");
        assert_eq!(after_batch[0].id, t_high.id);
        assert_eq!(after_batch[0].status, TaskStatus::Pending);
        assert!(after_batch[0].completed_at.is_none());
        assert_eq!(after_batch[1].id, t_low.id);
        assert_eq!(after_batch[1].status, TaskStatus::Completed);

        // Eliminar tarea
        assert!(db.delete_task(t_low.id).expect("delete low"));
        assert!(!db.delete_task(t_low.id).expect("delete missing"));
        assert_eq!(db.list_tasks(proj.id).expect("remaining").len(), 1);

        // Cascada al borrar proyecto
        db.delete_project(proj.id).expect("delete project");
        assert!(db.list_tasks(proj.id).expect("cascade empty").is_empty());
    }

    #[test]
    fn empty_task_title_is_rejected() {
        let db = Database::open_in_memory().expect("db in memory");
        let temp_dir = std::env::temp_dir();
        let proj = db
            .create_project("Proyecto", &temp_dir)
            .expect("create project");
        let err = db
            .create_task(&NewTask {
                project_id: proj.id,
                title: "   ".to_string(),
                description: None,
                priority: TaskPriority::Media,
            })
            .unwrap_err();
        assert!(err.contains("vacio"));
    }
}
