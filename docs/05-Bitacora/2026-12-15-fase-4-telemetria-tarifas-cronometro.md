---
title: Bitácora 2026-12-15 — Fase 4 Cronómetro, Tarifas y Telemetría de Antigravity
date: 2026-12-15
tags: [cli-rust, bitacora, fase-4, modulo-telemetry, modulo-db, modulo-ui]
status: completado
---

# 2026-12-15 — Fase 4: Cronómetro Automático, Tarifas y Telemetría de Antigravity

Volver a [[00-Inicio]] | Ver [[02-Roadmap]] | Módulos: [[04-Modulos/telemetry]], [[04-Modulos/db]], [[04-Modulos/ui]].

## Resumen del trabajo
Se completó la **Fase 4** (y con ella las 4 fases del plan maestro), incorporando el cronómetro automático por proyecto con pausa por inactividad, la persistencia de métricas y tarifas referenciales en SQLite, el monitor en dos capas para logs/stream de **Antigravity**, la ampliación del modal de **Ajustes Globales** y la conexión real de `/Uso de modelos` y `/Uso de tokens` en la vista **`Datos`**.

## Cambios realizados

### 1. Crates y capa de métricas SQLite (`Cargo.toml`, `src/db/mod.rs`, `src/db/metrics.rs`)
- Activados `serde`, `serde_json`, `notify` y `regex` en `Cargo.toml`.
- Añadida tabla `app_settings` para `inactivity_minutes`, rutas vigiladas de Antigravity y control de semilla única de tarifas iniciales (`seed_default_model_rates_once`).
- Implementados `record_time_session`, `project_time_summary`, `list_model_rates`, `upsert_model_rate`, `delete_model_rate`, `insert_token_usage_dedup` (deduplicación por `source_hash UNIQUE`), `project_token_summary` y `load_global_settings` / `save_global_settings`.

### 2. Cronómetro automático (`src/telemetry/time_tracker.rs`)
- Hilo dedicado `time-tracker` (`1s` por tick): suma tiempo al `project_id` activo cuando la ventana tiene foco con interacción reciente **o** alguna terminal del proyecto produce salida activa.
- Pausa automática tras `N` minutos de inactividad (`3` por defecto, configurable) y persistencia en `time_sessions` cada `30s`, al cambiar de proyecto, al pausar y en `on_exit`.

### 3. Telemetría pasiva de Antigravity (`src/telemetry/antigravity.rs`, `src/terminal/pty_session.rs`)
- **Capa 1 (`notify`):** vigilancia recursiva con debounce (`350ms`) sobre rutas locales (`%USERPROFILE%\.antigravity`, `%USERPROFILE%\.gemini\antigravity`, `%APPDATA%\Antigravity\logs` y rutas personalizadas) parseando JSON, JSONL/NDJSON y `.log`, con emparejamiento por `workspace` hacia cada proyecto y hash determinista FNV-1a 128-bit.
- **Capa 2 (PTY stream):** tap no bloqueante `PtySession::set_telemetry_tap` que limpia ANSI y extrae resúmenes de tokens/modelo en consola sin duplicar redraws.

### 4. Ajustes Globales y Vista `Datos` (`src/ui/settings_modal.rs`, `src/ui/data_view.rs`, `src/app.rs`)
- Modal de **Ajustes Globales** reorganizado en 3 pestañas: **`Proyectos`**, **`Tarifas (USD/1M)`** (CRUD completo de `model_rates`) y **`Antigravity y Tiempo`** (umbral de inactividad + lista editable de carpetas vigiladas con autodetección).
- Conectados **`/Uso de modelos`** y **`/Uso de tokens`** a SQLite y al estado en vivo del cronómetro, mostrando llamadas, Input/Output/Total, porcentaje de uso, coste referencial USD y tiempo de hoy / acumulado.

### 5. Paleta AMOLED negra pura y fuentes de respaldo (`src/ui/theme.rs`, `src/ui/sidebar.rs`, `src/ui/terminal_view.rs`, `src/ui/data_view.rs`)
- Ajustados `BG_APP`, `BG_SIDEBAR` y `BG_INPUT` a negro puro AMOLED (`#000000`), tarjetas a `#09090B` y bordes neutros oscuros (`#1E1E24`) eliminando tintes azulados en cabeceras y popups.
- Añadido `install_windows_font_fallbacks` (`segoeui.ttf`, `seguisym.ttf`, `consola.ttf`) y reemplazo de `∥` por `||` para evitar glifos `□` en flechas y botones.

### 6. Correcciones de auditoría UI (estilo `Impeccable /audit`)
- **Rendimiento:** virtualizado el scrollback de `terminal_view.rs` con `ScrollArea::show_rows`; eliminados el clonado de `tasks` en `Datos` y el `sync_telemetry_projects()` por frame en `AppState::update`.
- **Contraste y Tokens AMOLED:** elevado `TEXT_MUTED` a `#7E838E` (>5:1 sobre `#000000`) y centralizados `ACCENT_GREEN_DIM`, `TEXT_BOLD_BRIGHT` y `CURSOR_TEXT_DARK` en `theme.rs`.
- **Responsive y Teclado:** aplicado `horizontal_wrapped` al encabezado de `Datos`, ocultación inteligente de `cwd` en columnas `<260px` (con tooltip en badge), cierre con `Esc` y limpieza de edición en `settings_modal.rs`, y navegación `↑`/`↓` en selectores de `task_forms.rs`.

### 7. Corrección visual y de alineación en el sidebar (`src/ui/sidebar.rs`)
- Eliminado el `stroke` exterior del `SidePanel` (reemplazado por `show_separator_line(true)`) y fijado el ancho máximo interno en `ScrollArea` y `card_frame` para evitar que la tarjeta del proyecto y el botón `×` se recorten por la derecha.
- Reorganizadas las filas de terminales con `right_to_left` primero para `×` y `||` (quedando alineados en columna fija) y filas izquierdas estilo árbol alineadas a la izquierda con punto de estado.
- Unificados el estilo del botón `Datos` (centrado y coherente con tarjetas) y la fila inferior con el botón circular + `"Ajustes"`.

### 8. Selector nativo de carpetas Windows (`rfd`) en Ajustes Globales (`Cargo.toml`, `src/ui/settings_modal.rs`)
- Añadido `rfd = "0.15"` ejecutado en un hilo de fondo (`folder-picker`) + canal `mpsc` + `ctx.request_repaint()` para no bloquear el hilo de UI de `egui`.
- Añadido el botón **`Examinar...`** en *Nuevo Proyecto* (auto-rellenando el nombre si está vacío), *Editar Proyecto* y *Antigravity y Tiempo*.

### 9. Catálogo actualizado de tarifas (Gemini, Claude y GPT) y etiqueta `sin tarifa` (`src/db/metrics.rs`, `src/ui/data_view.rs`, `src/ui/settings_modal.rs`)
- Añadidos `has_rate` en `ModelUsageSummary` y `unrated_models_count` en `ProjectTokenSummary` para mostrar **`sin tarifa`** en `/Uso de modelos` y `/Uso de tokens` cuando un modelo no tiene tarifa configurada.
- Sembrado catálogo referencial `default_rates_catalog_v3` (con `INSERT OR IGNORE` para no sobrescribir personalizaciones) incluyendo Gemini (`gemini-4-carbon`, `gemini-4-neon`, `gemini-4-hydrogen`, `gemini-3.8-flash`, `gemini-3.1-pro`, `gemini-2.5-pro`, `gemini-2.5-flash`), Claude (`claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`, `claude-sonnet-4`) y OpenAI GPT-5.6 / GPT-6 (`gpt-6-astra`, `gpt-6.1-sol`, `gpt-6-sol`, `gpt-6.1-terra`, `gpt-6-terra`, `gpt-6-luna`, `gpt-5.6-sol`, `gpt-5.6-terra`, `gpt-5.6-luna`).
- Añadido botón `Cargar tarifas por defecto (Gemini / Claude / GPT)` en Ajustes Globales.

## Verificación
- `cargo check`: `exit 0`, **0 advertencias**.
- `cargo test`: **22/22** pruebas unitarias pasando (incluyendo las 8 pruebas nuevas de `metrics`, `time_tracker`, `antigravity` y `data_view`).
