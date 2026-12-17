---
title: Módulo UI (eframe / egui)
date: 2026-12-15
tags: [cli-rust, modulo-ui, egui, warp-style, fase-1, fase-2, fase-3]
status: en-progreso
---

# Módulo `src/ui/` — Interfaz de Usuario (`egui`)

Volver a [[00-Inicio]] | Ver [[01-Arquitectura]] | Bitácora: [[05-Bitacora/2026-12-15-fase-3-vista-datos-tareas]].

## Responsabilidad
Implementa la interfaz oscura minimalista inspirada en **Warp**, priorizando navegación rápida por teclado, separación visual por proyectos y bloques de texto tipo terminal para la vista `Datos`.

## Archivos del módulo
| Archivo | Responsabilidad | Estado |
| :--- | :--- | :--- |
| `src/ui/mod.rs` | Registro y orquestación de componentes visuales | Activo |
| `src/ui/theme.rs` | Paleta AMOLED negro puro (`#000000`), tipografía monoespaciada (`13.5pt`), fuentes de respaldo Windows (`seguisym`/`consola`) y conversor `ansi_to_color32` | Implementado (Fase 1–4) |
| `src/ui/sidebar.rs` | Acordeón de proyectos, colapso lateral (`«`/`»` y `Ctrl+B`), apertura en columnas divididas (`||` / `Ctrl+Clic`), botón `+`, renombrado inline, cierre `×` e indicador de actividad | Implementado (Fase 2–4) |
| `src/ui/terminal_view.rs` | Renderizado en hasta 3 columnas simultáneas (`Proyecto \| Terminal`), virtualizado con `show_rows`, cursor PTY, modo directo (`Directo: AUTO` / `Ctrl+Shift+D`), barra adaptativa, popup de sugerencias y *ghost text* inline | Implementado (Fase 1–4+) |
| `src/ui/data_view.rs` | Vista `Datos` responsive (`horizontal_wrapped`), historial por proyecto, tablas Unicode monoespaciadas, barra `/` con autocompletado y métricas reales | Implementado (Fase 3–4) |
| `src/ui/task_forms.rs` | Mini-formularios interactivos para `/Crear`, `/Editar`, `/Completar` y `/Eliminar tareas`, con selección por flechas `↑`/`↓` en selectores | Implementado (Fase 3–4) |
| `src/ui/settings_modal.rs` | Modal AMOLED (`Esc` para cerrar) con 3 pestañas: `Proyectos`, `Tarifas (USD/1M)` (`model_rates`) y `Antigravity y Tiempo` | Implementado (Fase 2–4) |

## Comandos `/` en `data_view.rs`
- **Consulta:** `/help`, `/Tareas`, `/Uso de modelos` y `/Uso de tokens` (todos activos con datos reales de SQLite y cronómetro).
- **Acción (mini-formularios):** `/Crear tareas`, `/Editar tareas`, `/Completar tareas`, `/Eliminar tareas`.
