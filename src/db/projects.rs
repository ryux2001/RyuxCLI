//! CRUD de proyectos (`projects`) y pestanas guardadas (`terminal_tabs`).

use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::params;

use crate::db::Database;

/// Registro persistido de un proyecto local.
#[derive(Debug, Clone)]
pub struct ProjectRecord {
    pub id: i64,
    pub name: String,
    pub root_path: PathBuf,
    #[allow(dead_code)]
    pub created_at: String,
}

/// Registro persistido de una pestana de terminal dentro de un proyecto.
#[derive(Debug, Clone)]
pub struct TerminalTabRecord {
    pub id: i64,
    #[allow(dead_code)]
    pub project_id: i64,
    pub title: String,
    #[allow(dead_code)]
    pub shell: String,
    #[allow(dead_code)]
    pub sort_order: i32,
}

impl Database {
    /// Lista todos los proyectos ordenados por fecha de creacion (ID ascendente).
    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>, String> {
        let mut stmt = self
            .conn()
            .prepare("SELECT id, name, root_path, created_at FROM projects ORDER BY id ASC")
            .map_err(|e| format!("Error preparando consulta de proyectos: {e}"))?;

        let rows = stmt
            .query_map([], |row| {
                let root_raw: String = row.get(2)?;
                Ok(ProjectRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    root_path: PathBuf::from(root_raw),
                    created_at: row.get(3)?,
                })
            })
            .map_err(|e| format!("Error leyendo proyectos: {e}"))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| format!("Error deserializando proyecto: {e}"))?);
        }
        Ok(items)
    }

    /// Crea un nuevo proyecto validando nombre y carpeta existente en disco.
    pub fn create_project(&self, name: &str, root_path: &Path) -> Result<ProjectRecord, String> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err("El nombre del proyecto no puede estar vacío.".to_string());
        }

        let normalized_path = normalize_existing_dir(root_path)?;
        let path_str = normalized_path.to_string_lossy().to_string();
        let created_at = Utc::now().to_rfc3339();

        self.conn()
            .execute(
                "INSERT INTO projects (name, root_path, created_at) VALUES (?1, ?2, ?3)",
                params![clean_name, path_str, created_at],
            )
            .map_err(|e| map_project_write_error(e, &normalized_path))?;

        let id = self.conn().last_insert_rowid();
        Ok(ProjectRecord {
            id,
            name: clean_name.to_string(),
            root_path: normalized_path,
            created_at,
        })
    }

    /// Actualiza nombre y carpeta raiz de un proyecto existente.
    pub fn update_project(&self, id: i64, name: &str, root_path: &Path) -> Result<PathBuf, String> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err("El nombre del proyecto no puede estar vacío.".to_string());
        }

        let normalized_path = normalize_existing_dir(root_path)?;
        let path_str = normalized_path.to_string_lossy().to_string();

        self.conn()
            .execute(
                "UPDATE projects SET name = ?1, root_path = ?2 WHERE id = ?3",
                params![clean_name, path_str, id],
            )
            .map_err(|e| map_project_write_error(e, &normalized_path))?;

        Ok(normalized_path)
    }

    /// Elimina un proyecto (y en cascada sus `terminal_tabs`, `tasks`, etc.).
    pub fn delete_project(&self, id: i64) -> Result<(), String> {
        self.conn()
            .execute("DELETE FROM projects WHERE id = ?1", params![id])
            .map_err(|e| format!("Error eliminando proyecto: {e}"))?;
        Ok(())
    }

    /// Lista las pestanas de terminal guardadas de un proyecto en su orden visual.
    pub fn list_terminal_tabs(&self, project_id: i64) -> Result<Vec<TerminalTabRecord>, String> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT id, project_id, title, shell, sort_order
                 FROM terminal_tabs
                 WHERE project_id = ?1
                 ORDER BY sort_order ASC, id ASC",
            )
            .map_err(|e| format!("Error preparando consulta de terminales: {e}"))?;

        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok(TerminalTabRecord {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    title: row.get(2)?,
                    shell: row.get(3)?,
                    sort_order: row.get(4)?,
                })
            })
            .map_err(|e| format!("Error leyendo terminales: {e}"))?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| format!("Error deserializando terminal: {e}"))?);
        }
        Ok(items)
    }

    /// Crea y persiste una nueva pestana de terminal (`cmd.exe`) para `project_id`.
    pub fn create_terminal_tab(
        &self,
        project_id: i64,
        title: &str,
    ) -> Result<TerminalTabRecord, String> {
        let clean_title = title.trim();
        let effective_title = if clean_title.is_empty() {
            "cmd.exe"
        } else {
            clean_title
        };

        let next_order: i32 = self
            .conn()
            .query_row(
                "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM terminal_tabs WHERE project_id = ?1",
                params![project_id],
                |row| row.get(0),
            )
            .map_err(|e| format!("Error calculando orden de terminal: {e}"))?;

        self.conn()
            .execute(
                "INSERT INTO terminal_tabs (project_id, title, shell, sort_order)
                 VALUES (?1, ?2, 'cmd.exe', ?3)",
                params![project_id, effective_title, next_order],
            )
            .map_err(|e| format!("Error creando terminal en SQLite: {e}"))?;

        let id = self.conn().last_insert_rowid();
        Ok(TerminalTabRecord {
            id,
            project_id,
            title: effective_title.to_string(),
            shell: "cmd.exe".to_string(),
            sort_order: next_order,
        })
    }

    /// Renombra el titulo de una pestana de terminal en SQLite.
    pub fn rename_terminal_tab(&self, tab_id: i64, new_title: &str) -> Result<(), String> {
        let clean = new_title.trim();
        if clean.is_empty() {
            return Err("El título de la terminal no puede estar vacío.".to_string());
        }

        self.conn()
            .execute(
                "UPDATE terminal_tabs SET title = ?1 WHERE id = ?2",
                params![clean, tab_id],
            )
            .map_err(|e| format!("Error renombrando terminal: {e}"))?;
        Ok(())
    }

    /// Elimina una pestana de terminal de SQLite.
    pub fn delete_terminal_tab(&self, tab_id: i64) -> Result<(), String> {
        self.conn()
            .execute("DELETE FROM terminal_tabs WHERE id = ?1", params![tab_id])
            .map_err(|e| format!("Error eliminando terminal: {e}"))?;
        Ok(())
    }
}

fn normalize_existing_dir(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err("La ruta del proyecto no puede estar vacía.".to_string());
    }
    if !path.is_dir() {
        return Err(format!(
            "La carpeta no existe o no es un directorio válido: {}",
            path.display()
        ));
    }

    let canonical = std::fs::canonicalize(path)
        .map_err(|e| format!("No se pudo resolver la ruta {}: {e}", path.display()))?;
    let raw = canonical.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        Ok(PathBuf::from(stripped))
    } else {
        Ok(canonical)
    }
}

fn map_project_write_error(err: rusqlite::Error, path: &Path) -> String {
    if let rusqlite::Error::SqliteFailure(sqlite_err, _) = &err {
        if sqlite_err.code == rusqlite::ErrorCode::ConstraintViolation {
            return format!(
                "Ya existe un proyecto registrado para la carpeta: {}",
                path.display()
            );
        }
    }
    format!("Error guardando proyecto en SQLite: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crud_projects_and_terminal_tabs_with_cascade_delete() {
        let db = Database::open_in_memory().expect("debe abrir DB en memoria");
        let dir = std::env::temp_dir();

        let proj = db
            .create_project("Mi Proyecto", &dir)
            .expect("debe crear proyecto");
        assert_eq!(proj.name, "Mi Proyecto");

        // No debe permitir duplicar la misma carpeta raiz
        let dup = db.create_project("Duplicado", &dir);
        assert!(dup.is_err());

        let tab1 = db
            .create_terminal_tab(proj.id, "Antigravity")
            .expect("debe crear tab 1");
        let tab2 = db
            .create_terminal_tab(proj.id, "Backend")
            .expect("debe crear tab 2");
        assert_eq!(tab1.sort_order, 0);
        assert_eq!(tab2.sort_order, 1);

        db.rename_terminal_tab(tab2.id, "API Server")
            .expect("debe renombrar");
        let tabs = db
            .list_terminal_tabs(proj.id)
            .expect("debe listar pestanas");
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[1].title, "API Server");

        db.delete_terminal_tab(tab1.id).expect("debe eliminar tab1");
        assert_eq!(db.list_terminal_tabs(proj.id).unwrap().len(), 1);

        // Borrar el proyecto debe borrar sus tabs en cascada
        db.delete_project(proj.id)
            .expect("debe eliminar proyecto");
        assert!(db.list_projects().unwrap().is_empty());
        assert!(db.list_terminal_tabs(proj.id).unwrap().is_empty());
    }
}
