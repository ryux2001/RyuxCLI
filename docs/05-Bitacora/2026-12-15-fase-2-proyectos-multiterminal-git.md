---
title: Bitácora 2026-12-15 — Fase 2 Proyectos SQLite, Multiterminal y Git
date: 2026-12-15
tags: [cli-rust, bitacora, fase-2, sqlite, multiterminal, git]
status: completado
---

# 2026-12-15 — Fase 2: Proyectos SQLite, Multiterminal Flexible y Git

Volver a [[00-Inicio]] | Ver [[02-Roadmap]] | Ver [[04-Modulos/db|Módulo DB]] y [[04-Modulos/terminal|Módulo Terminal]].

## Resumen de lo implementado
Se completó la **Fase 2**, añadiendo persistencia local en SQLite, gestión de múltiples proyectos, múltiples terminales `cmd.exe` concurrentes por proyecto con renombrado/cierre y detección asíncrona de la rama Git.

### Cambios principales
- **Persistencia SQLite (`src/db/mod.rs`, `src/db/projects.rs`):**
  - Integrado `rusqlite` (`bundled`) y `chrono` en `Cargo.toml`.
  - Base de datos ubicada en `%APPDATA%\cli-rust\data.db` con `PRAGMA foreign_keys = ON`, `journal_mode = WAL` y migración inicial de las 6 tablas del esquema (`projects`, `terminal_tabs`, `time_sessions`, `model_rates`, `token_usage`, `tasks`).
  - CRUD completo de proyectos (validación de carpeta existente, prevención de duplicados por `root_path` y borrado en cascada) y de pestañas de terminal (`create_terminal_tab`, `rename_terminal_tab`, `delete_terminal_tab`).
- **Detección asíncrona de Git (`src/terminal/git_info.rs`):**
  - `GitInfoWorker` con hilo dedicado (`git-info-worker`), caché con TTL de 3s e invalidación inmediata al ejecutar comandos.
  - Ejecuta `git -C <dir> rev-parse --abbrev-ref HEAD` (más soporte para *detached HEAD* y repositorios sin commits iniciales) usando `CREATE_NO_WINDOW` en Windows para evitar destellos de consola.
- **Multiterminal y gestión de proyectos en UI (`src/ui/sidebar.rs`, `src/ui/settings_modal.rs`, `src/ui/terminal_view.rs`, `src/app.rs`):**
  - Botón `+` en la cabecera `PROYECTOS` y formulario completo de crear/editar/eliminar proyectos en Ajustes Globales.
  - Botón `+` por tarjeta de proyecto (y menú contextual) para abrir nuevas terminales `cmd.exe` independientes que permanecen vivas en segundo plano al cambiar entre pestañas o proyectos.
  - Renombrado *inline* de terminales mediante doble clic o menú contextual (`Enter`/foco para guardar, `Esc` para cancelar) y cierre limpio mediante botón `×` o menú contextual.
  - Pill de rama Git conectada en la barra inferior de `terminal_view.rs`.

## Verificación
- `cargo check`: **0 errores, 0 advertencias**.
- `cargo test`: **7/7 pruebas superadas** (incluyendo `crud_projects_and_terminal_tabs_with_cascade_delete` y `non_git_temp_dir_returns_none`).
- `cargo build`: binario compilado en `target\debug\cli-rust.exe`.

## Próximos pasos
Iniciar **Fase 3**: Vista `Datos` interactiva con menú flotante de autocompletado `/`, renderizado estilo terminal (`/help`, `/Tareas`) y mini-formularios CRUD (`/Crear tareas`, `/Editar tareas`, `/Completar tareas`, `/Eliminar tareas`).
