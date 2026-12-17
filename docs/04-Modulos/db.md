---
title: Módulo DB (Persistencia SQLite)
date: 2026-12-15
tags: [cli-rust, modulo-db, sqlite, fase-2, fase-3]
status: en-progreso
---

# Módulo `src/db/` — Persistencia Local (SQLite)

Volver a [[00-Inicio]] | Ver [[01-Arquitectura]] | Bitácora: [[05-Bitacora/2026-12-15-fase-3-vista-datos-tareas]].

## Responsabilidad
Gestiona la base de datos embebida SQLite (`rusqlite` con feature `bundled`) ubicada en `%APPDATA%\cli-rust\data.db`, incluyendo migraciones iniciales y operaciones CRUD separadas por dominio.

## Archivos del módulo
| Archivo | Responsabilidad | Estado |
| :--- | :--- | :--- |
| `src/db/mod.rs` | `Database::open`, `default_path`, `PRAGMA foreign_keys = ON` + `WAL`, migración de las 7 tablas (incluyendo `app_settings`) y columna `priority` en `tasks` | Implementado (Fase 2–4) |
| `src/db/projects.rs` | CRUD de `projects` y `terminal_tabs` (`ProjectRecord`, `TerminalTabRecord`) | Implementado (Fase 2) |
| `src/db/tasks.rs` | CRUD completo de `tasks` (`TaskPriority`, `TaskStatus`, `list_tasks`, `create_task`, `update_task`, `set_tasks_completed_batch`, `delete_task`) | Implementado (Fase 3) |
| `src/db/metrics.rs` | Registro y consulta de `time_sessions`, `token_usage` (deduplicado), `model_rates`, `app_settings` y cálculo referencial USD | Implementado (Fase 4) |

## Detalles de implementación (Fases 2, 3 y 4)
- `create_project` y `update_project` validan nombre no vacío y normalizan rutas existentes con `std::fs::canonicalize` eliminando el prefijo `\\?\` en Windows.
- Las pestañas `terminal_tabs` mantienen un `sort_order` incremental y se eliminan en cascada al borrar su proyecto.
- `tasks` soporta prioridad (`alta`, `media`, `baja`) con ordenación automática (pendientes primero, luego prioridad e ID) y actualización automática de `completed_at` (ver [[03-Decisiones/ADR-0002-prioridad-tareas-datos]]).
- `metrics.rs` calcula el coste referencial por 1M de tokens cruzando `token_usage` con `model_rates` (coincidencia exacta o por prefijo más largo) y gestiona `GlobalSettings`.
- `Database::open_in_memory()` habilita pruebas unitarias aisladas (`crud_projects_and_terminal_tabs_with_cascade_delete`, `crud_tasks_and_priority_ordering_work`, `empty_task_title_is_rejected`, `time_sessions_and_dedup_token_usage_compute_referential_costs`, `global_settings_roundtrip_works`).
