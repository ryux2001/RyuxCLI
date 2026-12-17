//! Capa de persistencia local SQLite (`%APPDATA%\cli-rust\data.db`).
//!
//! Gestiona conexion, migraciones iniciales y operaciones por dominio.

pub mod metrics;
pub mod projects;
pub mod tasks;

use std::path::{Path, PathBuf};

use rusqlite::Connection;

/// Contenedor de conexion SQLite para operaciones locales de `cli-rust`.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Devuelve la ruta estandar en Windows: `%APPDATA%\cli-rust\data.db`.
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("cli-rust").join("data.db")
    }

    /// Abre o crea la base de datos SQLite en `path` y ejecuta las migraciones iniciales.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("No se pudo crear carpeta de base de datos: {e}"))?;
            }
        }

        let conn = Connection::open(path)
            .map_err(|e| format!("No se pudo abrir SQLite ({}): {e}", path.display()))?;

        let db = Self { conn };
        db.configure_pragmas()?;
        db.migrate()?;
        Ok(db)
    }

    /// Base de datos en memoria (usada en pruebas o como respaldo si falla la apertura en disco).
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("No se pudo abrir SQLite en memoria: {e}"))?;
        let db = Self { conn };
        db.configure_pragmas()?;
        db.migrate()?;
        Ok(db)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    fn configure_pragmas(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 PRAGMA journal_mode = WAL;
                 PRAGMA busy_timeout = 3000;",
            )
            .map_err(|e| format!("Error configurando PRAGMA SQLite: {e}"))
    }

    fn migrate(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS projects (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL,
                    root_path TEXT NOT NULL UNIQUE,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS terminal_tabs (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    shell TEXT NOT NULL DEFAULT 'cmd.exe',
                    sort_order INTEGER NOT NULL DEFAULT 0,
                    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS time_sessions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id INTEGER NOT NULL,
                    started_at TEXT NOT NULL,
                    ended_at TEXT NOT NULL,
                    duration_seconds INTEGER NOT NULL,
                    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS model_rates (
                    model_name TEXT PRIMARY KEY,
                    input_cost_per_million REAL NOT NULL DEFAULT 0.0,
                    output_cost_per_million REAL NOT NULL DEFAULT 0.0,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS token_usage (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id INTEGER NOT NULL,
                    model_name TEXT NOT NULL,
                    input_tokens INTEGER NOT NULL DEFAULT 0,
                    output_tokens INTEGER NOT NULL DEFAULT 0,
                    recorded_at TEXT NOT NULL,
                    source_hash TEXT UNIQUE,
                    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS tasks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    description TEXT,
                    priority TEXT NOT NULL DEFAULT 'media',
                    status TEXT NOT NULL DEFAULT 'pending',
                    created_at TEXT NOT NULL,
                    completed_at TEXT,
                    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS app_settings (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );",
            )
            .map_err(|e| format!("Error ejecutando migraciones SQLite: {e}"))?;

        self.ensure_tasks_priority_column()?;
        self.seed_default_model_rates_once()
    }

    /// Garantiza compatibilidad hacia atras si la tabla `tasks` se creo sin `priority`.
    fn ensure_tasks_priority_column(&self) -> Result<(), String> {
        let mut stmt = self
            .conn
            .prepare("PRAGMA table_info(tasks)")
            .map_err(|e| format!("Error inspeccionando columnas de tasks: {e}"))?;
        let columns = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("Error leyendo columnas de tasks: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Error recopilando columnas de tasks: {e}"))?;

        if !columns.iter().any(|name| name == "priority") {
            self.conn
                .execute(
                    "ALTER TABLE tasks ADD COLUMN priority TEXT NOT NULL DEFAULT 'media'",
                    [],
                )
                .map_err(|e| format!("Error migrando columna priority en tasks: {e}"))?;
        }
        Ok(())
    }
}
