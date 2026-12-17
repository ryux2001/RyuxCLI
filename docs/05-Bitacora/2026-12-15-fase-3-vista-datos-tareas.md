---
title: Bitácora 2026-12-15 — Fase 3 Vista Datos, Slash Commands y Tareas
date: 2026-12-15
tags: [cli-rust, bitacora, fase-3, modulo-ui, modulo-db]
status: completado
---

# 2026-12-15 — Fase 3: Vista `Datos`, Slash Commands y Tareas

Volver a [[00-Inicio]] | Ver [[02-Roadmap]] | ADR: [[03-Decisiones/ADR-0002-prioridad-tareas-datos]].

## Resumen del trabajo
Se completó la implementación de la vista **`Datos`** por proyecto, el sistema de *slash commands* con menú flotante de autocompletado navegable por teclado, el renderizado de tablas monoespaciadas estilo terminal y la gestión completa de tareas (`tasks`) en SQLite mediante mini-formularios interactivos.

## Cambios realizados

### 1. Persistencia de tareas (`src/db/mod.rs`, `src/db/tasks.rs`)
- Añadida migración idempotente `ensure_tasks_priority_column()` (`PRAGMA table_info(tasks)`) para agregar `priority TEXT NOT NULL DEFAULT 'media'` sin romper bases de datos previas de Fase 2.
- Implementados tipos `TaskPriority` (`Alta`, `Media`, `Baja`), `TaskStatus` (`Pending`, `Completed`), `TaskRecord`, `NewTask` y `UpdateTask`.
- Implementado CRUD en `Database`: `list_tasks` (ordenadas por pendientes primero y prioridad), `get_task`, `create_task`, `update_task`, `set_tasks_completed_batch` (transaccional) y `delete_task`.

### 2. Mini-formularios de acción (`src/ui/task_forms.rs`)
- `ActiveTaskForm` soporta cuatro formularios compactos encima de la barra `/`:
  - **`/Crear tareas`**: Título, Descripción opcional y Prioridad (`Guardar` con `Enter` / `Ctrl+Enter` en descripción, `Esc` para cancelar).
  - **`/Editar tareas`**: Buscador rápido de tareas + edición de Título, Descripción, Prioridad y Estado.
  - **`/Completar tareas`**: Lista filtrable con filtro `"Solo pendientes"`, checkboxes por tarea y aplicación en lote.
  - **`/Eliminar tareas`**: Selector filtrable con confirmación en dos pasos antes de borrar.

### 3. Vista `Datos` y Slash Commands (`src/ui/data_view.rs`)
- Encabezado con el proyecto activo, contador de tareas pendientes/completadas y botones rápidos (`/help`, `/Tareas`, `Limpiar`).
- Barra inferior fija con prefijo `>` y autocompletado flotante (`egui::Area`) al escribir `/`:
  - Navegación por teclado (`↑`/`↓`), `Tab` para completar, `Enter` para ejecutar, `Esc` para ocultar y clic con ratón.
- Comandos implementados:
  - `/help`: tabla alineada con todos los comandos y atajos.
  - `/Tareas`: tabla Unicode alineada (`ID | Est | Prioridad | Titulo | Fecha`), notas opcionales y resumen de totales.
  - `/Uso de modelos` y `/Uso de tokens`: bloques informativos claros preparando su conexión a métricas reales en la **Fase 4**.
  - `/Crear tareas`, `/Editar tareas`, `/Completar tareas`, `/Eliminar tareas`: despliegan su mini-formulario y generan un bloque de confirmación tras guardar en SQLite.

### 4. Integración en `AppState` (`src/app.rs`)
- Cacheada la lista `tasks` en cada `ProjectEntry` (refresco bajo demanda al mutar tareas).
- Conectado `DataViewState` y `handle_data_actions` dentro de `MainView::Data`.

### 5. Corrección en vista de terminal (`Enter` + Integración automática TUI para `agy`)
- Corregido el envío de comandos en `src/ui/terminal_view.rs`: `egui::TextEdit::singleline` suelta el foco al pulsar `Enter` (`lost_focus()`), por lo que comprobar solo `has_focus()` impedía enviar el comando al PTY. Ahora se verifica `was_focused || response.has_focus() || response.lost_focus()`.
- Añadidos `PtySession::send_raw_bytes`, `send_paste`, `screen_modes()` (`alternate_screen`, `application_cursor`, `bracketed_paste`) y posición de cursor en `ScreenSnapshot` (`src/terminal/pty_session.rs`).
- En `src/ui/terminal_view.rs`, al lanzar `agy` (u otra CLI/TUI interactiva como `claude`, `codex`, `gemini`, `vim`) o activarse modos TUI en `vt100`, se activa automáticamente `Directo: AUTO` para enviar teclas en tiempo real (`/`, `↑`/`↓`, `Tab`, `Esc`, `Ctrl+V` bracketed paste, `Ctrl+C`), renderizar el cursor del PTY en pantalla y volver automáticamente a la barra Warp cuando reaparece el prompt de `cmd.exe` (o manualmente con `Ctrl+Shift+D`).

### 6. Sidebar izquierdo colapsable (`src/ui/sidebar.rs`)
- Añadido `SidebarState::collapsed` con botones `«` / `»` y atajo global **`Ctrl+B`** para colapsar el panel izquierdo (`248px` → `48px`).
- En modo colapsado se mantiene una tira compacta con el indicador de actividad del proyecto activo, selector rápido numerado de terminales (`1`, `2`, `3`...), botón `+` para nueva terminal, acceso `D` (`Datos`) y el botón circular de Ajustes.

### 7. Vista dividida hasta 3 terminales simultáneas en pantalla (`src/app.rs`, `src/ui/terminal_view.rs`, `src/ui/sidebar.rs`)
- Añadido soporte en `AppState` (`visible_panes` hasta 3 columnas + `focused_pane`) para mostrar hasta **3 terminales a la vez en columnas lado a lado**, incluso combinando proyectos distintos (ej. `Proyecto 1 | agy`, `Proyecto 2 | agy`, `Proyecto 3 | agy`).
- Refactorizado `TerminalViewState::show_in_ui` con cabecera `Proyecto | Terminal`, barra inferior y `CentralPanel` internos por columna (`Id` único por `tab_id`), redimensionado automático `PTY` según el ancho de cada columna y botón `×` para quitar columnas de la vista dividida sin cerrar el proceso.
- Añadido en `sidebar.rs` el botón **`∥`**, **`Ctrl+Clic`** y opción de menú contextual `"Abrir en columna dividida (max 3)"`, marcando en el sidebar las terminales visibles en columnas.

## Verificación
- `cargo check`: exit `0`, `0` advertencias.
- `cargo test`: **14/14** pruebas unitarias pasando (`direct_tui_key_encoding_maps_arrows_and_ctrl_c`, `interactive_cli_detection_matches_agy_and_skips_help`, `cmd_prompt_detection_recognizes_windows_drive_prompt`, además de las 11 previas).

## Próximos pasos
- **Fase 4:** Cronómetro automático (`time_tracker.rs`), configuración de `model_rates` y rutas en `settings_modal.rs`, watcher `antigravity.rs` y conexión real de `/Uso de modelos` y `/Uso de tokens`.
