# AGENTS.md — Guía Maestra, Especificación Técnica y Reglas del Proyecto `cli-rust`

> Este archivo es la fuente de verdad operativa para cualquier agente de IA o desarrollador que trabaje en este repositorio. Combina la especificación técnica completa del proyecto (origen: `especificaci_n_t_cnica_terminal_rust.md`), las restricciones de arquitectura en Rust/Windows y el protocolo obligatorio de documentación continua en formato Markdown compatible con **Obsidian** dentro de `docs/`.

---

## 1. Visión General del Proyecto

Aplicación de escritorio nativa para **Windows** escrita en **Rust**, inspirada en el diseño limpio y la ergonomía de **Warp**, pero **sin IA integrada**. Su objetivo es organizar el flujo de trabajo por **proyectos (carpetas)**, permitir abrir múltiples terminales `cmd.exe` independientes dentro de cada proyecto y ofrecer un panel integrado de **`Datos`** (operado mediante *slash commands*) para monitorizar tiempo invertido, consumo referencial de tokens/modelos del agente externo **Antigravity** y gestión de tareas.

### Principios de Diseño
- **Minimalismo y teclado primero:** Interfaz oscura, limpia, bordes finos y navegación rápida por teclado.
- **Separación por proyectos:** Cada proyecto corresponde a una carpeta local y aísla sus terminales, su tiempo de uso, sus métricas de tokens y sus tareas.
- **Flexibilidad total en terminales:** El usuario crea proyectos y abre dentro las terminales que necesite, pudiendo renombrar libremente sus títulos (ej. `Antigravity`, `Backend`, `Frontend`) y ejecutar en ellas lo que decida.
- **Sin IA nativa:** La terminal no llama a APIs de IA; únicamente aloja al agente externo (Antigravity) y recolecta métricas de uso de forma pasiva y referencial.

---

## 2. Stack Tecnológico (Rust + Windows)

| Capa | Crate / Tecnología | Responsabilidad |
| :--- | :--- | :--- |
| **GUI / Renderizado** | `eframe` + `egui` | Interfaz acelerada por GPU, paneles laterales colapsables, bloques de terminal, menú de slash commands y mini-formularios. |
| **Backend PTY (Windows)** | `portable-pty` | Creación y gestión de sesiones nativas de `cmd.exe` usando **Windows ConPTY** en hilos independientes. |
| **Parser Terminal ANSI** | `vt100` | Procesamiento del stream de bytes de salida (colores ANSI, cursor, limpieza de pantalla, dimensiones de cuadrícula). |
| **Persistencia Local** | `rusqlite` (`bundled`) | Base de datos SQLite embebida para proyectos, sesiones de tiempo, uso de tokens, tarifas por modelo y tareas. |
| **Detección de Git** | `git2` (o comando asíncrono ligero) | Lectura de la rama activa (`branch: main`) del directorio de trabajo actual sin bloquear la UI. |
| **Monitor de Archivos** | `notify` | Observación en tiempo real de carpetas locales de logs/sesiones de **Antigravity** para extraer consumo de tokens y modelos. |
| **Serialización / Regex** | `serde`, `serde_json`, `regex` | Parseo de archivos de sesión de Antigravity, configuración local y captura opcional desde el stream del PTY. |
| **Fechas y Tiempos** | `chrono` | Registro de timestamps en UTC, duración de sesiones y agrupaciones por día/proyecto. |

---

## 3. Arquitectura Visual y Pantallas

La ventana se divide en un **Sidebar Izquierdo fijo** y un **Área Principal** que alterna entre la **Vista de Terminal** y la **Vista de Datos**.

### 3.1. Sidebar Izquierdo
1. **Lista de Proyectos (Tarjetas colapsables / Acordeón):**
   - Cada proyecto se muestra en una tarjeta con borde redondeado, su nombre (ej. `Proyecto 1`) y un **indicador circular a la derecha** (muestra estado activo/procesos corriendo).
   - Al expandir un proyecto, se muestra una línea vertical guía a la izquierda seguida de la lista de sus terminales abiertas (ej. `Antigravity`, `Backend`, `Frontend`).
   - Acciones en cada proyecto: botón `+` (o menú contextual) para abrir una nueva terminal `cmd.exe` en la carpeta raíz del proyecto; doble clic o menú contextual en el nombre de una terminal para **renombrarla** o cerrarla.
2. **Pie del Sidebar:**
   - Acceso directo **`Datos`**: cambia el Área Principal a la vista de métricas y tareas del proyecto actualmente seleccionado.
   - **Botón circular (esquina inferior izquierda)**: abre el modal/panel de **Ajustes Globales** (crear/editar proyectos, configurar tarifas referenciales por millón de tokens, rutas de logs de Antigravity y tiempo de inactividad del cronómetro).

### 3.2. Pantalla 1: Vista de Terminal (Estilo Warp)
- **Área de Salida (Superior):**
  - Renderiza el contenido de la terminal `cmd.exe` seleccionada con fuente monoespaciada y soporte de colores ANSI.
  - Mantiene vivos los procesos de las demás terminales en segundo plano al cambiar de pestaña o proyecto.
- **Barra de Entrada Fija (Inferior):**
  - Encima del input: ruta del directorio actual (ej. `D:\Descargas`) + badge/pill con la rama Git actual (ej. `branch: main`).
  - Línea de entrada fija con separador inferior horizontal limpio.
  - Al pulsar `Enter`, envía el comando + `\r\n` al `Writer` del PTY activo.
  - Soporte para historial de comandos (flechas `↑`/`↓`), `Ctrl+C` (enviar señal de interrupción al PTY) y `Ctrl+L` (limpiar vista).

### 3.3. Pantalla 2: Vista `Datos` (Slash Commands + Mini-Formularios)
- **Encabezado:** Nombre del proyecto activo (ej. `Proyecto 1`).
- **Área de Resultados:**
  - Muestra la salida de los comandos ejecutados como **bloques de texto con estilo de terminal** (tablas ASCII/Unicode alineadas, fuente monoespaciada, etiquetas de color sutiles y separadores limpios).
- **Barra de Comandos `/` (Inferior o integrada):**
  - Al escribir `/`, se despliega automáticamente un **menú flotante de autocompletado** navegable con flechas y `Enter`/`Tab`.
  - **Comandos de Consulta (renderizan bloques estilo terminal):**
    - `/help` — Lista todos los comandos disponibles y su descripción.
    - `/Uso de modelos` — Tabla con los modelos utilizados en el proyecto, número de llamadas, tokens totales y porcentaje de uso.
    - `/Uso de tokens` — Desglose de tokens (Input, Output, Total), coste referencial estimado en USD (calculado por cada 1M de tokens) y tiempo total registrado en el proyecto.
    - `/Tareas` — Listado de tareas del proyecto (ID, estado `[ ]` / `[x]`, título, prioridad/fecha).
  - **Comandos de Acción (despliegan un Mini-Formulario interactivo):**
    - `/Crear tareas` — Abre un mini-formulario compacto (Título, Descripción opcional, Prioridad) con botones `Guardar` (`Enter`) / `Cancelar` (`Esc`).
    - `/Editar tareas` — Abre un selector rápido de tareas existentes + mini-formulario para modificar título, descripción o estado.
    - `/Completar tareas` — Abre un selector rápido (checkboxes/lista filtrable) para marcar una o varias tareas como completadas.
    - `/Eliminar tareas` — Abre un selector rápido con confirmación para eliminar una tarea.

---

## 4. Tracking de Tiempo y Recolección de Datos de Antigravity

### 4.1. Cronómetro Automático por Proyecto
- Un hilo ligero en segundo plano evalúa cada segundo el estado de la aplicación:
  - **Suma tiempo** al `project_id` activo si la ventana tiene foco y hubo interacción reciente (teclado/ratón) **O** si alguna terminal del proyecto activo está generando output activamente.
  - **Pausa automática** tras `N` minutos de inactividad sin foco ni output (por defecto: `3` minutos, configurable).
- Persiste los bloques de tiempo en SQLite (`time_sessions`) de forma periódica (ej. cada 30 segundos y al cerrar la app) para evitar pérdida de datos.

### 4.2. Recolección de Tokens y Modelos (Antigravity)
Dado que el usuario puede operar con suscripción o API Key, el coste es **estrictamente referencial** por millón de tokens:

$$\text{Coste Ref. (USD)} = \left(\frac{\text{Input Tokens}}{1,000,000} \times \text{Precio Input}\right) + \left(\frac{\text{Output Tokens}}{1,000,000} \times \text{Precio Output}\right)$$

Estrategia de captura en dos capas (`src/telemetry/antigravity.rs`):
1. **Capa 1 — File Watcher local (Principal):**
   - Monitoriza con `notify` las rutas locales donde Antigravity guarda sus sesiones/logs/trazas (ruta configurable en Ajustes Globales, con autodetección en `%USERPROFILE%\.antigravity` y `%APPDATA%`).
   - Al detectar cambios o nuevos registros JSON/log, extrae `model_name`, `input_tokens`, `output_tokens` y `timestamp`, asociándolos al proyecto cuyo directorio coincida con el workspace de la sesión (o al proyecto activo).
   - Evita duplicados guardando un `source_hash` único por evento en SQLite.
2. **Capa 2 — Parser de Output PTY (Respaldo):**
   - Inspecciona de forma no intrusiva el stream de salida de las terminales del proyecto buscando patrones configurables de resumen de tokens/modelos si Antigravity los imprime en consola.

---

## 5. Esquema de Base de Datos (SQLite)

Archivo local almacenado en `%APPDATA%\cli-rust\data.db`.

```sql
CREATE TABLE IF NOT EXISTS projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS terminal_tabs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    shell TEXT NOT NULL DEFAULT 'cmd.exe',
    sort_order INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS time_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT NOT NULL,
    duration_seconds INTEGER NOT NULL,
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS model_rates (
    model_name TEXT PRIMARY KEY,
    input_cost_per_million REAL NOT NULL DEFAULT 0.0,
    output_cost_per_million REAL NOT NULL DEFAULT 0.0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS token_usage (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    model_name TEXT NOT NULL,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    recorded_at TEXT NOT NULL,
    source_hash TEXT UNIQUE,
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    description TEXT,
    priority TEXT NOT NULL DEFAULT 'media', -- 'alta' | 'media' | 'baja'
    status TEXT NOT NULL DEFAULT 'pending', -- 'pending' | 'completed'
    created_at TEXT NOT NULL,
    completed_at TEXT,
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);
```

---

## 6. Estructura del Repositorio

```text
Terminal/
├── AGENTS.md                                # Guía maestra, especificaciones y reglas (este archivo)
├── Cargo.toml                               # Manifiesto del crate `cli-rust`
├── .gitignore                               # Exclusiones de Git (Rust, OS, estado de Obsidian)
├── especificaci_n_t_cnica_terminal_rust.md  # Especificación original de referencia
├── docs/                                    # Bóveda de documentación en Markdown para Obsidian
│   ├── 00-Inicio.md                         # Índice principal (MOC) para navegar en Obsidian
│   ├── 01-Arquitectura.md                   # Arquitectura técnica, concurrencia y esquema SQLite
│   ├── 02-Roadmap.md                        # Estado y checklist de las 4 fases
│   ├── 03-Decisiones/                       # Registros de decisiones técnicas (ADR-XXXX-*.md)
│   ├── 04-Modulos/                          # Documentación viva por módulo (`db`, `terminal`, `telemetry`, `ui`)
│   └── 05-Bitacora/                         # Registro cronológico de cada avance (`YYYY-MM-DD-tema.md`)
└── src/
    ├── main.rs                              # Punto de entrada, configuración de eframe y ventana
    ├── app.rs                               # Estado global (AppState) y bucle principal de UI
    ├── db/
    │   ├── mod.rs                           # Conexión SQLite y migraciones iniciales
    │   ├── projects.rs                      # CRUD de proyectos y pestañas guardadas
    │   ├── metrics.rs                       # Consultas de tiempo, tokens y tarifas por modelo
    │   └── tasks.rs                         # CRUD de tareas por proyecto
    ├── terminal/
    │   ├── mod.rs
    │   ├── pty_session.rs                   # Wrapper de portable-pty (cmd.exe) + hilo lector + vt100
    │   └── git_info.rs                      # Obtención asíncrona de ruta actual y rama Git
    ├── telemetry/
    │   ├── mod.rs
    │   ├── time_tracker.rs                  # Cronómetro automático con detección de inactividad
    │   └── antigravity.rs                   # Watcher de logs de Antigravity + parser de tokens
    └── ui/
        ├── mod.rs
        ├── theme.rs                         # Paleta oscura minimalista, fuentes y estilos
        ├── sidebar.rs                       # Acordeón de proyectos, terminales, botón Datos y Ajustes
        ├── terminal_view.rs                 # Renderizado de salida ANSI + input fijo estilo Warp
        ├── data_view.rs                     # Vista Datos, menú /slash y bloques de texto estilo terminal
        ├── task_forms.rs                    # Mini-formularios para Crear/Editar/Completar/Eliminar tareas
        └── settings_modal.rs                # Modal de Ajustes Globales (tarifas por 1M, proyectos, rutas)
```

---

## 7. Plan de Implementación por Fases

### Fase 1: Esqueleto UI + Motor PTY (`cmd.exe`)
- [x] Inicializar compilación con `eframe`, `egui`, `portable-pty` y `vt100`.
- [x] Aplicar el tema oscuro minimalista y replicar el layout: Sidebar izquierdo + Área principal + Barra inferior fija.
- [x] Levantar una sesión funcional de `cmd.exe` en Windows mediante `portable-pty`, enviando comandos desde el input inferior y renderizando la salida ANSI con `vt100`.

### Fase 2: Gestión de Proyectos y Multiterminal Flexible
- [x] Integrar `rusqlite` con las tablas `projects` y `terminal_tabs`.
- [x] Implementar la creación de proyectos (nombre + carpeta raíz) y el acordeón desplegable en el sidebar.
- [x] Permitir abrir múltiples terminales `cmd.exe` por proyecto, cambiar entre ellas manteniendo los procesos vivos en segundo plano y renombrar sus títulos.
- [x] Añadir la detección de directorio actual y rama Git (`branch: ...`) en la barra inferior.

### Fase 3: Vista `Datos`, Slash Commands y Mini-Formularios de Tareas
- [x] Implementar el botón `Datos` y el cambio de vista en el área principal para el proyecto activo.
- [x] Crear el input con menú desplegable de autocompletado al escribir `/`.
- [x] Implementar `/help` y el renderizador de bloques de texto con estilo de terminal (tablas monoespaciadas).
- [x] Implementar las tablas y operaciones CRUD de `tasks` junto con los mini-formularios para `/Crear tareas`, `/Editar tareas`, `/Completar tareas` y `/Eliminar tareas`, además de la consulta `/Tareas`.

### Fase 4: Cronómetro Automático, Tarifas y Telemetría de Antigravity
- [x] Implementar `time_tracker.rs` con suma automática por proyecto activo y pausa por inactividad.
- [x] Implementar el modal de Ajustes Globales (botón circular inferior izquierdo) con la tabla editable de `model_rates` (precio por 1M de tokens Input/Output).
- [x] Implementar `antigravity.rs` (file watcher + parser) para poblar `token_usage` sin duplicados.
- [x] Conectar los comandos `/Uso de modelos` y `/Uso de tokens` a los datos reales de SQLite y mostrar los costes referenciales.

---

## 8. Reglas Técnicas Obligatorias (Rust + Windows)

1. **Nunca bloquear el hilo de UI (`egui`):**
   - Toda lectura de PTY, consulta de Git, escritura/lectura pesada en SQLite y vigilancia de archivos (`notify`) debe ejecutarse en hilos dedicados.
   - Comunicar resultados a la UI mediante canales (`std::sync::mpsc` o `crossbeam-channel`) y despertar la interfaz llamando a `ctx.request_repaint()` cuando lleguen nuevos datos.
2. **Compatibilidad Windows:**
   - Usar `std::path::PathBuf` / `Path` para rutas Windows (`\`); nunca concatenar rutas con `/` a mano.
   - Soportar UTF-8 en `cmd.exe` (`chcp 65001` opcional al iniciar la sesión) y evitar artefactos de codificación.
   - Garantizar el cierre limpio de procesos hijos (`cmd.exe` y subprocesos) al cerrar una pestaña o salir de la aplicación.
3. **Calidad y verificación:**
   - Antes de dar por completada una funcionalidad, ejecutar `cargo check` / `cargo test` (cuando el toolchain Rust esté disponible en el entorno) y verificar que no haya advertencias críticas ni bloqueos de UI.

---

## 9. Protocolo Obligatorio de Documentación para Obsidian (`docs/`)

La carpeta `docs/` está diseñada para abrirse directamente como un **Vault de Obsidian**. **Todo cambio significativo en el proyecto debe quedar documentado en `docs/` antes de dar una tarea por finalizada.**

### 9.1. Qué actualizar según el tipo de trabajo

| Tipo de cambio | Acción obligatoria en `docs/` |
| :--- | :--- |
| **Cualquier sesión de desarrollo / feature / bugfix** | Crear o actualizar la nota del día en `docs/05-Bitacora/YYYY-MM-DD-<tema>.md` y añadir el enlace en `docs/00-Inicio.md`. |
| **Cambios en módulos (`db`, `terminal`, `telemetry`, `ui`)** | Actualizar la nota correspondiente en `docs/04-Modulos/<modulo>.md` (responsabilidades, structs clave, flujos y notas de uso). |
| **Avance o cierre de hitos** | Marcar las casillas completadas en `docs/02-Roadmap.md` (y mantener sincronizada la sección 7 de este `AGENTS.md`). |
| **Cambio de arquitectura, esquema SQL o crates** | Actualizar `docs/01-Arquitectura.md` y crear un ADR en `docs/03-Decisiones/ADR-XXXX-titulo.md`. |

### 9.2. Convenciones de formato Obsidian
- **Frontmatter YAML obligatorio** al inicio de cada archivo `.md` en `docs/`:
  ```yaml
  ---
  title: Título legible de la nota
  date: YYYY-MM-DD
  tags: [cli-rust, fase-1, modulo-ui]
  status: borrador | en-progreso | completado
  ---
  ```
- **Wikilinks internos:** Usar enlaces tipo Obsidian (`[[00-Inicio]]`, `[[01-Arquitectura]]`, `[[terminal|Módulo Terminal]]`) para conectar notas y enriquecer la vista de grafo (*Graph View*).
- **Callouts de Obsidian:** Usar `> [!note]`, `> [!tip]`, `> [!warning]`, `> [!important]` para resaltar detalles técnicos.
- **Diagramas Mermaid:** Preferir bloques ```` ```mermaid ```` (`flowchart`, `sequenceDiagram`, `erDiagram`) para ilustrar flujos de hilos, canales y tablas.
- **Nombres de archivo:** Sin espacios problemáticos ni tildes (usar `kebab-case`, ej. `2026-12-15-inicio-proyecto.md` o `ADR-0001-estructura-inicial.md`).

### 9.3. Definition of Done (DoD)
Ninguna tarea o fase se considera terminada hasta cumplir los 3 puntos:
1. Código implementado respetando las reglas de concurrencia y compatibilidad Windows.
2. Verificación técnica realizada (`cargo check` / pruebas manuales o unitarias).
3. Documentación en `docs/` actualizada (Bitácora + Módulo/Roadmap/ADR según corresponda) para que el historial completo pueda consultarse en Obsidian.
