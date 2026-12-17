---
title: Módulo Telemetría (Cronómetro y Antigravity)
date: 2026-12-15
tags: [cli-rust, modulo-telemetry, antigravity, cronometro, fase-4]
status: completado
---

# Módulo `src/telemetry/` — Tiempo y Tokens Referenciales

Volver a [[00-Inicio]] | Ver [[01-Arquitectura]] | Bitácora: [[05-Bitacora/2026-12-15-fase-4-telemetria-tarifas-cronometro]].

## Responsabilidad
Recolecta de forma pasiva y local sin bloquear el hilo de UI:
1. Tiempo invertido por proyecto mediante un cronómetro automático con pausa por inactividad.
2. Uso de modelos y tokens del agente externo **Antigravity** para calcular costes estrictamente referenciales por millón de tokens.

## Archivos del módulo
| Archivo | Responsabilidad | Estado |
| :--- | :--- | :--- |
| `src/telemetry/mod.rs` | Coordinación de servicios de telemetría en segundo plano | Completado |
| `src/telemetry/time_tracker.rs` | `TimeTracker` (`1s` tick), `TimeAccumulator`, pausa tras inactividad (`3 min` default) y volcado cada `30s` + al salir | Completado (Fase 4) |
| `src/telemetry/antigravity.rs` | `AntigravityMonitor`: Capa 1 `notify` + parser JSON/JSONL/log (`fnv1a_128_hex`) y Capa 2 `PtyStreamTokenParser` | Completado (Fase 4) |

## Fórmula de Coste Referencial
$$\text{Coste Ref. (USD)} = \left(\frac{\text{Input Tokens}}{1,000,000} \times \text{Precio Input}\right) + \left(\frac{\text{Output Tokens}}{1,000,000} \times \text{Precio Output}\right)$$

## Estrategia de Captura de Antigravity
1. **Capa 1 (Principal):** Observa rutas locales configurables (autodetección en `%USERPROFILE%\.antigravity` y `%APPDATA%`) con `notify`, extrayendo `model_name`, `input_tokens`, `output_tokens` y `timestamp`, deduplicados con `source_hash`.
2. **Capa 2 (Respaldo):** Inspecciona de forma no intrusiva la salida del PTY buscando patrones configurables de consumo de tokens/modelos.
