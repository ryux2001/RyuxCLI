---
title: Bitácora 2026-12-17 — Sugerencias de Comandos en Terminal cmd.exe
date: 2026-12-17
tags: [cli-rust, bitacora, modulo-terminal, modulo-ui, autocompletado]
status: completado
---

# 2026-12-17 — Sugerencias y Autocompletado en Terminal `cmd.exe`

Volver a [[00-Inicio]] | Módulos: [[04-Modulos/terminal]], [[04-Modulos/ui]].

## Resumen del trabajo
Se añadió un sistema de sugerencias en tiempo real para la barra de entrada de `cmd.exe` que combina historial reciente, catálogo de comandos de Windows/CLIs, ejecutables descubiertos en `PATH` y autocompletado de carpetas/archivos locales sin bloquear el hilo de UI.

## Cambios realizados

### 1. Motor de sugerencias asíncrono (`src/terminal/suggestions.rs`, `src/terminal/mod.rs`)
- Implementado `CommandSuggester` con hilo secundario `cmd-suggester`:
  - Indexa una vez los ejecutables de `PATH` (`.exe`, `.cmd`, `.bat`).
  - Lista de forma asíncrona archivos y carpetas de `cwd` (o subrutas escritas) con caché TTL de 2 segundos.
- Implementado `rank_suggestions` combinando:
  1. Historial reciente de la terminal (`SuggestionKind::History`).
  2. Catálogo curado de comandos internos de `cmd.exe` y CLIs habituales como `git`, `cargo`, `npm`, `python`, `docker`, `agy` (`Builtin` / `CliTool`).
  3. Ejecutables en `PATH` (`PathExec`).
  4. Carpetas y archivos locales (`LocalDir` / `LocalFile`), priorizando carpetas para comandos como `cd`, `rmdir`, `tree` y añadiendo `\` al completar directorios.

### 2. Popup flotante y vista previa inline (`src/ui/terminal_view.rs`, `src/app.rs`)
- Añadido popup flotante sobre la barra inferior (`pivot(Align2::LEFT_BOTTOM)` anclado a `bar_rect.top() - 6.0` con `ScrollArea`) para no tapar nunca el campo de entrada ni la fila de ruta/Git, mostrando insignia de origen (`[reciente]`, `[cmd]`, `[cli]`, `[path]`, `[carpeta]`, `[archivo]`) y descripción breve.
- Corregida la detección de comandos exactos (como `cls`, `dir`, `cd`) y eliminada la búsqueda por subcadena en ejecutables de `PATH` para evitar ruido como `verclsid` / `cacls` al escribir `cls`.
- Añadido *ghost text* inline cuando el cursor está al final del texto y coincide con el prefijo de la sugerencia seleccionada.
- Controles de teclado integrados:
  - `Tab` o clic: completa la sugerencia en la barra (y si es carpeta terminada en `\`, mantiene el menú abierto para seguir navegando).
  - `↑` / `↓`: navega las sugerencias cuando el popup está abierto, o el historial cuando está cerrado.
  - `Esc`: oculta el popup manteniendo el foco.
  - `Ctrl+Espacio`: abre/cierra manualmente las sugerencias (útil con el input vacío para ver recientes/frecuentes).
  - `Enter`: ejecuta exactamente el comando escrito en la barra.
- Conectado `CommandSuggester` en `AppState` (`poll_results()` e invalidación de carpeta tras ejecutar un comando).

## Verificación
- `cargo check --all-targets`: `exit 0`, **0 advertencias**.
- `cargo test`: **26/26** pruebas pasando (incluyendo 4 pruebas nuevas de `suggestions` y `ghost_suffix`).
- Nota: `cargo build` sobre `target\debug\cli-rust.exe` quedó pendiente de cerrar la instancia en ejecución (`os error 5`).
