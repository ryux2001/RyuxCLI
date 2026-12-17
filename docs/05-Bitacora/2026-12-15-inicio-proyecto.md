---
title: Bitácora 2026-12-15 — Inicio y estructura del proyecto
date: 2026-12-15
tags: [cli-rust, bitacora, fase-0]
status: completado
---

# 2026-12-15 — Inicio y Estructura del Proyecto

Volver a [[00-Inicio]] | Ver [[02-Roadmap]].

## Resumen de lo realizado
Se preparó la estructura base del proyecto `cli-rust`, la guía maestra `AGENTS.md` y la bóveda de documentación `docs/` lista para abrir en Obsidian.

### Archivos creados
- `Cargo.toml` y `.gitignore` para el proyecto Rust `cli-rust`.
- Esqueleto completo de módulos en `src/`:
  - `src/main.rs` y `src/app.rs`
  - `src/db/` (`mod.rs`, `projects.rs`, `metrics.rs`, `tasks.rs`) — ver [[04-Modulos/db|Módulo DB]]
  - `src/terminal/` (`mod.rs`, `pty_session.rs`, `git_info.rs`) — ver [[04-Modulos/terminal|Módulo Terminal]]
  - `src/telemetry/` (`mod.rs`, `time_tracker.rs`, `antigravity.rs`) — ver [[04-Modulos/telemetry|Módulo Telemetría]]
  - `src/ui/` (`mod.rs`, `theme.rs`, `sidebar.rs`, `terminal_view.rs`, `data_view.rs`, `task_forms.rs`, `settings_modal.rs`) — ver [[04-Modulos/ui|Módulo UI]]
- `AGENTS.md` con todas las especificaciones técnicas, esquema SQLite, plan por fases y reglas de documentación en Obsidian.
- Bóveda `docs/` con [[00-Inicio]], [[01-Arquitectura]], [[02-Roadmap]], [[03-Decisiones/ADR-0001-estructura-inicial|ADR-0001]] y notas iniciales de cada módulo.

## Entorno y verificación
> [!tip] Toolchain de Rust instalado y verificado
> Se detectó Visual Studio C++ Build Tools ya presente en Windows y se instaló el toolchain oficial **Rust `1.100.1` (`stable-x86_64-pc-windows-msvc`)** mediante `rustup-init.exe`.
> - `rustc 1.100.1` y `cargo 1.100.1` operativos.
> - `cargo check` completado con éxito (código 0) resolviendo las dependencias de Fase 1 (`eframe`, `egui`, `portable-pty`, `vt100`).

## Próximos pasos
1. Comenzar la **Fase 1**: ventana `eframe`/`egui` con tema oscuro minimalista, layout (Sidebar + Área principal + Barra inferior fija) y primera sesión interactiva de `cmd.exe` con `portable-pty` y `vt100`.
