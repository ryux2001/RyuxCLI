---
title: Roadmap por Fases
date: 2026-12-15
tags: [cli-rust, roadmap, planificacion]
status: en-progreso
---

# Roadmap de Implementación

Volver a [[00-Inicio]].

## Fase 0: Preparación del Proyecto
- [x] Definir estructura de carpetas Rust (`Cargo.toml`, `src/`).
- [x] Crear `AGENTS.md` con especificaciones completas y protocolo de documentación.
- [x] Crear bóveda de documentación en `docs/` compatible con Obsidian.
- [x] Verificar/instalar toolchain de Rust (`rustc` y `cargo`) y ejecutar primer `cargo check`.

---

## Fase 1: Esqueleto UI + Motor PTY (`cmd.exe`)
- [x] Inicializar aplicación con `eframe`, `egui`, `portable-pty` y `vt100`.
- [x] Aplicar tema oscuro minimalista (`src/ui/theme.rs`) y layout base (Sidebar izquierdo + Área principal + Barra inferior fija).
- [x] Levantar sesión funcional de `cmd.exe` en Windows con `portable-pty`, enviando comandos desde el input inferior y renderizando salida ANSI con `vt100`.
- [x] Soportar historial (`↑`/`↓`), `Ctrl+C` y `Ctrl+L`.

---

## Fase 2: Gestión de Proyectos y Multiterminal Flexible
- [x] Integrar `rusqlite` (`bundled`) con migraciones para `projects` y `terminal_tabs`.
- [x] Implementar creación de proyectos (nombre + carpeta raíz) y acordeón desplegable en el sidebar con indicador circular de actividad.
- [x] Permitir abrir múltiples terminales `cmd.exe` por proyecto, alternar entre ellas manteniendo procesos vivos en segundo plano, renombrar y cerrar pestañas.
- [x] Añadir detección asíncrona del directorio actual y rama Git (`branch: ...`) en la barra inferior.

---

## Fase 3: Vista `Datos`, Slash Commands y Mini-Formularios de Tareas
- [x] Implementar el botón `Datos` y el cambio de vista en el área principal para el proyecto activo.
- [x] Crear input con menú flotante de autocompletado al escribir `/` (navegable con flechas y `Enter`/`Tab`).
- [x] Implementar `/help` y el renderizador de bloques de texto estilo terminal (tablas monoespaciadas alineadas).
- [x] Implementar tabla `tasks`, consulta `/Tareas` y mini-formularios para `/Crear tareas`, `/Editar tareas`, `/Completar tareas` y `/Eliminar tareas`.

---

## Fase 4: Cronómetro Automático, Tarifas y Telemetría de Antigravity
- [x] Implementar `time_tracker.rs` con suma automática por proyecto activo, pausa tras inactividad (3 min por defecto) y persistencia periódica cada 30s.
- [x] Implementar modal de Ajustes Globales (botón circular inferior izquierdo) con edición de proyectos, rutas de logs, umbral de inactividad y tabla editable `model_rates`.
- [x] Implementar `antigravity.rs` (Capa 1: `notify` file watcher + `source_hash`; Capa 2: parser de respaldo en output PTY).
- [x] Conectar `/Uso de modelos` y `/Uso de tokens` a datos reales de SQLite mostrando costes referenciales en USD.
