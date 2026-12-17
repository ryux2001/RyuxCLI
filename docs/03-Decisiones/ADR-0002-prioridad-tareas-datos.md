---
title: ADR-0002 — Columna priority en tabla tasks e historial en memoria por proyecto
date: 2026-12-15
tags: [cli-rust, adr, sqlite, tareas, fase-3]
status: completado
---

# ADR-0002: Columna `priority` en `tasks` e historial por proyecto en `Datos`

Volver a [[00-Inicio]] | Ver [[01-Arquitectura]] | Bitácora: [[05-Bitacora/2026-12-15-fase-3-vista-datos-tareas]].

## Contexto
La sección de interfaz de la vista `Datos` (`AGENTS.md` §3.3) requiere que `/Crear tareas` permita elegir una prioridad, `/Editar tareas` permita modificarla y `/Tareas` muestre la columna de prioridad en la tabla. Sin embargo, el DDL inicial en §5 omitía una columna `priority` en `tasks`.

Además, bases de datos creadas durante la [[05-Bitacora/2026-12-15-fase-2-proyectos-multiterminal-git|Fase 2]] ya tienen la tabla `tasks` creada sin esa columna.

## Decisión
1. Añadir la columna `priority TEXT NOT NULL DEFAULT 'media'` (`alta` | `media` | `baja`) en la tabla `tasks`.
2. Incluir `ensure_tasks_priority_column()` en `Database::migrate()` usando `PRAGMA table_info(tasks)` para ejecutar `ALTER TABLE tasks ADD COLUMN priority TEXT NOT NULL DEFAULT 'media'` solo si la columna no existe.
3. Cachear `tasks: Vec<TaskRecord>` dentro de cada `ProjectEntry` en `AppState`, recargando desde SQLite únicamente tras mutaciones CRUD (evitando consultas en cada frame de `egui`).
4. Mantener un `BTreeMap<i64, ProjectDataBuffer>` en `DataViewState` para conservar por separado los bloques de resultados y formularios activos al cambiar de proyecto.

## Consecuencias
- **Positivas:** Migración 100% retrocompatible con bases de datos existentes de Fase 2, ordenación natural en `/Tareas` (`pending` primero, luego `alta > media > baja`) y cero lecturas SQLite por frame.
- **Negativas:** Si un proceso externo modificara `tasks` directamente en SQLite sin pasar por la app, la lista en memoria requeriría reiniciar o mutar una tarea para refrescarse (no aplica al uso local monousuario previsto).
