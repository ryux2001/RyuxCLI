---
title: ADR-0001 Estructura inicial del proyecto y bóveda Obsidian
date: 2026-12-15
tags: [cli-rust, adr, arquitectura, documentacion]
status: completado
---

# ADR-0001: Estructura inicial del proyecto y bóveda de documentación en Obsidian

Volver a [[00-Inicio]] | Ver [[01-Arquitectura]].

## Contexto
Antes de iniciar la implementación de la Fase 1 de `cli-rust`, se requiere una base ordenada que refleje la arquitectura modular definida en la especificación técnica, centralice las reglas de desarrollo en `AGENTS.md` y permita llevar trazabilidad completa en formato Markdown compatible con Obsidian.

## Decisión
1. **Raíz del repositorio como crate principal:** Se crea `Cargo.toml` y `src/` directamente en la raíz del proyecto (`Terminal/`) para evitar anidamientos innecesarios.
2. **Activación gradual de dependencias en `Cargo.toml`:** Se dejan activas inicialmente las dependencias de Fase 1 (`eframe`, `egui`, `portable-pty`, `vt100`) y preparadas/comentadas por fase las dependencias de Fases 2–4 (`rusqlite`, `git2`, `chrono`, `serde`, `serde_json`, `notify`, `regex`) para acelerar las primeras compilaciones.
3. **Bóveda Obsidian en `docs/`:** Se organiza en cinco bloques claros (`00-Inicio`, `01-Arquitectura`, `02-Roadmap`, `03-Decisiones`, `04-Modulos`, `05-Bitacora`) con *frontmatter* YAML y *wikilinks*.
4. **`AGENTS.md` como contrato operativo:** Concentra toda la especificación funcional/técnica y establece como *Definition of Done* la actualización obligatoria de `docs/` en cada cambio.

## Consecuencias
- **Positivas:** Cualquier agente o desarrollador puede retomar el proyecto con contexto inmediato; el avance queda navegable en Obsidian (incluyendo Graph View).
- **A vigilar:** Mantener sincronizados `AGENTS.md` y `docs/02-Roadmap.md` al completar cada hito.
