---
title: Módulo Terminal (ConPTY + vt100 + Git)
date: 2026-12-15
tags: [cli-rust, modulo-terminal, conpty, vt100, git, fase-2]
status: completado
---

# Módulo `src/terminal/` — Motor PTY y Contexto Git

Volver a [[00-Inicio]] | Ver [[01-Arquitectura]] | Bitácora: [[05-Bitacora/2026-12-15-fase-2-proyectos-multiterminal-git]].

## Responsabilidad
Administra sesiones nativas de `cmd.exe` en Windows mediante **Windows ConPTY** (`portable-pty`), interpreta el flujo de salida ANSI con `vt100` y obtiene el directorio de trabajo actual junto con la rama Git activa sin bloquear la UI.

## Archivos del módulo
| Archivo | Responsabilidad | Estado |
| :--- | :--- | :--- |
| `src/terminal/mod.rs` | Exportación y tipos compartidos del subsistema de terminal | Completado |
| `src/terminal/pty_session.rs` | Spawn de `cmd.exe /K "chcp 65001 >nul"`, hilos `pty-reader`/`pty-writer`, parser `vt100` (`ScreenModes`, cursor visible, `send_raw_bytes`, `send_paste`), `set_title` y snapshots ANSI | Completado (Fase 1–3) |
| `src/terminal/git_info.rs` | `GitInfoWorker` asíncrono con caché TTL (3s), `CREATE_NO_WINDOW` y soporte para ramas activas, detached HEAD y repos sin commits | Completado (Fase 2) |
| `src/terminal/suggestions.rs` | `CommandSuggester` asíncrono (índice `PATH` + caché TTL 2s de `cwd`) y `rank_suggestions` para historial, `cmd.exe`, CLIs y rutas locales | Completado |

## Flujo de `GitInfoWorker`
1. `AppState::update()` llama a `git_worker.poll_results()` para recoger resultados listos del canal `mpsc`.
2. Si el directorio activo no está en caché o caducó su TTL (`3s`), solicita la consulta al hilo `git-info-worker`.
3. Al enviar un comando en `terminal_view.rs`, `AppState` invalida la caché del directorio actual para reflejar cambios de rama (`git checkout`) o `cd` de forma inmediata.
