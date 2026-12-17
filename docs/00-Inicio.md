---
title: Inicio — Documentación cli-rust
date: 2026-12-15
tags: [cli-rust, moc, inicio]
status: en-progreso
---

# `cli-rust` — Bóveda de Documentación

> [!info] Cómo usar esta carpeta en Obsidian
> Abre la carpeta `docs/` directamente como un **Vault** en Obsidian (`Open folder as vault`). Todas las notas usan *frontmatter*, *wikilinks* y diagramas Mermaid para aprovechar la vista de grafo y búsqueda por etiquetas.

## Visión Rápida
Terminal nativa en **Rust** para **Windows**, inspirada en el diseño limpio de **Warp** (sin IA integrada), orientada a proyectos locales, múltiples terminales `cmd.exe` independientes y una vista **`Datos`** con *slash commands* para métricas de tiempo, tokens referenciales de **Antigravity** y gestión de tareas.

---

## Mapa de Contenidos (MOC)

### Documentación Principal
- [[01-Arquitectura|Arquitectura Técnica, Concurrencia y SQLite]]
- [[02-Roadmap|Roadmap y Progreso por Fases]]

### Módulos del Proyecto (`src/`)
- [[04-Modulos/ui|Módulo UI (`src/ui`)]] — Sidebar, Vista Terminal, Vista Datos, Formularios y Ajustes
- [[04-Modulos/terminal|Módulo Terminal (`src/terminal`)]] — ConPTY (`cmd.exe`), `vt100` y rama Git
- [[04-Modulos/db|Módulo Base de Datos (`src/db`)]] — SQLite local (`projects`, `tasks`, métricas)
- [[04-Modulos/telemetry|Módulo Telemetría (`src/telemetry`)]] — Cronómetro automático y watcher de Antigravity

### Decisiones de Arquitectura (ADR)
- [[03-Decisiones/ADR-0001-estructura-inicial|ADR-0001: Estructura inicial del proyecto y bóveda de documentación]]
- [[03-Decisiones/ADR-0002-prioridad-tareas-datos|ADR-0002: Columna priority en tabla tasks e historial en memoria por proyecto]]

### Bitácora de Desarrollo
- [[05-Bitacora/2026-12-17-sugerencias-comandos-cmd|2026-12-17 — Sugerencias y autocompletado en terminal cmd.exe]]
- [[05-Bitacora/2026-12-15-fase-4-telemetria-tarifas-cronometro|2026-12-15 — Fase 4: Cronómetro, Tarifas y Telemetría de Antigravity]]
- [[05-Bitacora/2026-12-15-fase-3-vista-datos-tareas|2026-12-15 — Fase 3: Vista Datos, Slash Commands y Tareas]]
- [[05-Bitacora/2026-12-15-fase-2-proyectos-multiterminal-git|2026-12-15 — Fase 2: Proyectos SQLite, Multiterminal y Git]]
- [[05-Bitacora/2026-12-15-fase-1-ui-pty|2026-12-15 — Fase 1: UI oscura estilo Warp y motor ConPTY (`cmd.exe`)]]
- [[05-Bitacora/2026-12-15-inicio-proyecto|2026-12-15 — Inicialización de estructura, AGENTS.md y docs]]

---

## Estado Actual del Proyecto
- **Fase actual:** **Fases 0–4 completadas + mejoras post-fase** (`cargo check` 0 advertencias, `cargo test` **26/26** pasando).
- **Entorno verificado:** Rust `1.100.1` (`stable-x86_64-pc-windows-msvc`), SQLite embebido (`rusqlite`), multiterminal ConPTY (hasta 3 columnas en pantalla + sidebar colapsable), detección Git asíncrona, vista `Datos` y telemetría local de Antigravity + cronómetro automático.
