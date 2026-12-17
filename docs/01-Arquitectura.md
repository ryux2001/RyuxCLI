---
title: Arquitectura Técnica
date: 2026-12-15
tags: [cli-rust, arquitectura, rust, sqlite, windows]
status: en-progreso
---

# Arquitectura Técnica de `cli-rust`

Volver a [[00-Inicio]].

## 1. Modelo de Concurrencia (UI No Bloqueante)

> [!important] Regla de oro
> El hilo principal de `egui` (`eframe`) **nunca** debe bloquearse leyendo del PTY, consultando Git, vigilando archivos o haciendo escrituras pesadas en SQLite.

```mermaid
flowchart LR
    UI["Hilo Principal UI (eframe / egui)"]
    PTY["Hilos PTY (portable-pty + vt100)"]
    GIT["Worker Git (rama y cwd)"]
    TIME["Hilo Cronometro (1s tick)"]
    AGY["Watcher Antigravity (notify)"]
    DB["SQLite Local (%APPDATA%\\cli-rust\\data.db)"]

    UI -->|"comandos + \\r\\n / Ctrl+C"| PTY
    PTY -->|"eventos output + request_repaint()"| UI
    GIT -->|"cwd + branch"| UI
    TIME -->|"sesiones cada 30s"| DB
    AGY -->|"token_usage deduplicado"| DB
    UI <-->|"consultas / CRUD"| DB
```

---

## 2. Capas y Módulos

- **[[04-Modulos/ui|UI (`src/ui`)]]:** Renderizado oscuro minimalista, sidebar en acordeón, vista de terminal y vista `Datos` con autocompletado de *slash commands*.
- **[[04-Modulos/terminal|Terminal (`src/terminal`)]]:** Sesiones concurrentes de `cmd.exe` vía **Windows ConPTY** (`portable-pty`) y parseo ANSI (`vt100`), más detección asíncrona de ruta/rama Git.
- **[[04-Modulos/db|Persistencia (`src/db`)]]:** SQLite embebido con `rusqlite` (`bundled`).
- **[[04-Modulos/telemetry|Telemetría (`src/telemetry`)]]:** Cronómetro automático por proyecto + captura de uso de modelos/tokens de Antigravity en dos capas (File Watcher + respaldo por output PTY).

---

## 3. Esquema de Base de Datos (SQLite)

Ubicación objetivo: `%APPDATA%\cli-rust\data.db`.

```mermaid
erDiagram
    projects ||--o{ terminal_tabs : "contiene"
    projects ||--o{ time_sessions : "registra"
    projects ||--o{ token_usage : "acumula"
    projects ||--o{ tasks : "gestiona"
    model_rates ||--o{ token_usage : "tarifa referencial"

    projects {
        int id PK
        text name
        text root_path UK
        text created_at
    }
    terminal_tabs {
        int id PK
        int project_id FK
        text title
        text shell
        int sort_order
    }
    time_sessions {
        int id PK
        int project_id FK
        text started_at
        text ended_at
        int duration_seconds
    }
    model_rates {
        text model_name PK
        real input_cost_per_million
        real output_cost_per_million
        text updated_at
    }
    token_usage {
        int id PK
        int project_id FK
        text model_name
        int input_tokens
        int output_tokens
        text recorded_at
        text source_hash UK
    }
    tasks {
        int id PK
        int project_id FK
        text title
        text description
        text priority
        text status
        text created_at
        text completed_at
    }
    app_settings {
        text key PK
        text value
    }
```

---

## 4. Consideraciones Específicas de Windows
- Manejo de rutas con `std::path::PathBuf` para evitar errores con `\`.
- Soporte UTF-8 en `cmd.exe` (`chcp 65001` opcional al iniciar cada sesión PTY).
- Terminación limpia de procesos hijos al cerrar pestañas o al cerrar la ventana principal.
