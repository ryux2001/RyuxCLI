//! Consultas y persistencia de metricas locales:
//! - Sesiones de tiempo (`time_sessions`)
//! - Tarifas referenciales por 1M de tokens (`model_rates`)
//! - Consumo de tokens y modelos (`token_usage`)
//! - Configuracion global (`app_settings`)

use std::path::PathBuf;

use chrono::{Local, Utc};
use rusqlite::params;

use super::Database;

const SETTING_INACTIVITY_MINUTES: &str = "inactivity_minutes";
const SETTING_WATCH_PATHS: &str = "antigravity_watch_paths";
const SETTING_RATES_SEEDED: &str = "default_rates_catalog_v3";

/// Catalogo referencial por 1M de tokens (Input / Output en USD) para Gemini, Claude y GPT.
pub const DEFAULT_MODEL_RATES: &[(&str, f64, f64)] = &[
    // Google Gemini (lineas 4, 3 y 2.5)
    ("gemini-4-carbon", 4.00, 20.00),
    ("gemini-4-neon", 3.00, 15.00),
    ("gemini-4-hydrogen", 1.50, 7.50),
    ("gemini-3.8-flash", 0.75, 3.75),
    ("gemini-3.1-pro", 2.00, 12.00),
    ("gemini-2.5-pro", 1.25, 10.00),
    ("gemini-2.5-flash", 0.30, 2.50),
    // Anthropic Claude (lineas 5.5 y 4)
    ("claude-opus-5-5", 4.00, 20.00),
    ("claude-sonnet-5-5", 2.00, 10.00),
    ("claude-haiku-5-5", 0.10, 0.50),
    ("claude-sonnet-4", 3.00, 15.00),
    // OpenAI GPT (lineas 6 / 6.1 y 5.6: Astra, Sol, Terra, Luna)
    ("gpt-6-astra", 8.00, 40.00),
    ("gpt-6.1-sol", 2.00, 10.00),
    ("gpt-6-sol", 2.00, 10.00),
    ("gpt-6.1-terra", 1.00, 5.00),
    ("gpt-6-terra", 1.00, 5.00),
    ("gpt-6-luna", 0.10, 0.50),
    ("gpt-5.6-sol", 4.00, 20.00),
    ("gpt-5.6-terra", 2.00, 12.00),
    ("gpt-5.6-luna", 0.20, 1.20),
];

/// Configuracion global persistida para telemetria y cronometro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalSettings {
    pub inactivity_minutes: u32,
    pub watch_paths: Vec<PathBuf>,
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self {
            inactivity_minutes: 3,
            watch_paths: default_antigravity_watch_paths(),
        }
    }
}

/// Resumen de tiempo invertido en un proyecto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectTimeSummary {
    pub total_seconds: i64,
    pub today_seconds: i64,
    pub session_count: i64,
}

/// Tarifa referencial configurada para un modelo (USD por cada 1,000,000 tokens).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRateRecord {
    pub model_name: String,
    pub input_cost_per_million: f64,
    pub output_cost_per_million: f64,
    pub updated_at: String,
}

/// Evento de consumo de tokens capturado para persistencia deduplicada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTokenUsage {
    pub project_id: i64,
    pub model_name: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub recorded_at: String,
    pub source_hash: String,
}

/// Desglose agregado por modelo dentro de un proyecto.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelUsageSummary {
    pub model_name: String,
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub total_tokens: i64,
    pub percent_of_total: f64,
    pub estimated_cost_usd: f64,
    pub has_rate: bool,
}

/// Resumen global de tokens, coste referencial y tiempo para un proyecto.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectTokenSummary {
    pub total_calls: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_tokens: i64,
    pub estimated_cost_usd: f64,
    pub unrated_models_count: usize,
    pub total_time_seconds: i64,
    pub today_time_seconds: i64,
    pub by_model: Vec<ModelUsageSummary>,
}

/// Rutas por defecto en Windows donde Antigravity almacena sesiones o logs locales.
pub fn default_antigravity_watch_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        paths.push(profile.join(".antigravity"));
        paths.push(profile.join(".gemini").join("antigravity"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        paths.push(appdata.join("Antigravity").join("logs"));
    }
    paths
}

impl Database {
    /// Siembra el catalogo referencial una sola vez sin sobrescribir tarifas ya editadas.
    pub(crate) fn seed_default_model_rates_once(&self) -> Result<(), String> {
        let already_seeded: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![SETTING_RATES_SEEDED],
                |row| row.get(0),
            )
            .ok();

        if already_seeded.is_some() {
            return Ok(());
        }

        let _ = self.seed_missing_default_rates()?;

        self.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings (key, value) VALUES (?1, '1')",
                params![SETTING_RATES_SEEDED],
            )
            .map_err(|e| format!("Error registrando seed de tarifas: {e}"))?;

        Ok(())
    }

    /// Inserta las tarifas del catalogo por defecto que falten sin sobrescribir las existentes.
    pub fn seed_missing_default_rates(&self) -> Result<usize, String> {
        let now = Utc::now().to_rfc3339();
        let mut inserted = 0_usize;
        for &(name, input_c, output_c) in DEFAULT_MODEL_RATES {
            let affected = self
                .conn()
                .execute(
                    "INSERT OR IGNORE INTO model_rates (model_name, input_cost_per_million, output_cost_per_million, updated_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![name, input_c, output_c, now],
                )
                .map_err(|e| format!("Error sembrando tarifa inicial {name}: {e}"))?;
            inserted += affected;
        }
        Ok(inserted)
    }

    /// Inserta un bloque de tiempo registrado para un proyecto.
    pub fn record_time_session(
        &self,
        project_id: i64,
        started_at: &str,
        ended_at: &str,
        duration_seconds: i64,
    ) -> Result<(), String> {
        if duration_seconds <= 0 {
            return Ok(());
        }
        self.conn()
            .execute(
                "INSERT INTO time_sessions (project_id, started_at, ended_at, duration_seconds)
                 VALUES (?1, ?2, ?3, ?4)",
                params![project_id, started_at, ended_at, duration_seconds],
            )
            .map_err(|e| format!("Error guardando sesion de tiempo: {e}"))?;
        Ok(())
    }

    /// Devuelve tiempo acumulado historico y del dia local actual para un proyecto.
    pub fn project_time_summary(&self, project_id: i64) -> Result<ProjectTimeSummary, String> {
        let (total_seconds, session_count): (i64, i64) = self
            .conn()
            .query_row(
                "SELECT COALESCE(SUM(duration_seconds), 0), COUNT(*)
                 FROM time_sessions
                 WHERE project_id = ?1",
                params![project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| format!("Error consultando tiempo total: {e}"))?;

        let today_prefix = Local::now().format("%Y-%m-%d").to_string();
        let today_seconds: i64 = self
            .conn()
            .query_row(
                "SELECT COALESCE(SUM(duration_seconds), 0)
                 FROM time_sessions
                 WHERE project_id = ?1 AND substr(started_at, 1, 10) = ?2",
                params![project_id, today_prefix],
                |row| row.get(0),
            )
            .map_err(|e| format!("Error consultando tiempo de hoy: {e}"))?;

        Ok(ProjectTimeSummary {
            total_seconds,
            today_seconds,
            session_count,
        })
    }

    /// Lista todas las tarifas configuradas ordenadas alfabeticamente.
    pub fn list_model_rates(&self) -> Result<Vec<ModelRateRecord>, String> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT model_name, input_cost_per_million, output_cost_per_million, updated_at
                 FROM model_rates
                 ORDER BY LOWER(model_name) ASC",
            )
            .map_err(|e| format!("Error preparando consulta de model_rates: {e}"))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(ModelRateRecord {
                    model_name: row.get(0)?,
                    input_cost_per_million: row.get(1)?,
                    output_cost_per_million: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })
            .map_err(|e| format!("Error listando tarifas de modelos: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Error leyendo filas de model_rates: {e}"))
    }

    /// Crea o actualiza la tarifa referencial por 1M de tokens de un modelo.
    pub fn upsert_model_rate(
        &self,
        model_name: &str,
        input_cost_per_million: f64,
        output_cost_per_million: f64,
    ) -> Result<ModelRateRecord, String> {
        let clean_name = model_name.trim();
        if clean_name.is_empty() {
            return Err("El nombre del modelo no puede estar vacio.".to_string());
        }
        if !input_cost_per_million.is_finite()
            || !output_cost_per_million.is_finite()
            || input_cost_per_million < 0.0
            || output_cost_per_million < 0.0
        {
            return Err("Las tarifas por millon deben ser numeros mayores o iguales a 0.".to_string());
        }

        let updated_at = Utc::now().to_rfc3339();
        self.conn()
            .execute(
                "INSERT INTO model_rates (model_name, input_cost_per_million, output_cost_per_million, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(model_name) DO UPDATE SET
                    input_cost_per_million = excluded.input_cost_per_million,
                    output_cost_per_million = excluded.output_cost_per_million,
                    updated_at = excluded.updated_at",
                params![
                    clean_name,
                    input_cost_per_million,
                    output_cost_per_million,
                    updated_at,
                ],
            )
            .map_err(|e| format!("Error guardando tarifa de {clean_name}: {e}"))?;

        Ok(ModelRateRecord {
            model_name: clean_name.to_string(),
            input_cost_per_million,
            output_cost_per_million,
            updated_at,
        })
    }

    /// Elimina una tarifa de modelo por nombre exacto.
    pub fn delete_model_rate(&self, model_name: &str) -> Result<bool, String> {
        let affected = self
            .conn()
            .execute(
                "DELETE FROM model_rates WHERE model_name = ?1",
                params![model_name.trim()],
            )
            .map_err(|e| format!("Error eliminando tarifa de {model_name}: {e}"))?;
        Ok(affected > 0)
    }

    /// Inserta un evento de tokens ignorando duplicados con el mismo `source_hash`.
    /// Devuelve `true` si se inserto un nuevo registro.
    pub fn insert_token_usage_dedup(&self, entry: &NewTokenUsage) -> Result<bool, String> {
        let model = entry.model_name.trim();
        if model.is_empty() {
            return Err("El modelo en token_usage no puede estar vacio.".to_string());
        }
        let input_tokens = entry.input_tokens.max(0);
        let output_tokens = entry.output_tokens.max(0);
        if input_tokens == 0 && output_tokens == 0 {
            return Ok(false);
        }

        let affected = self
            .conn()
            .execute(
                "INSERT OR IGNORE INTO token_usage
                    (project_id, model_name, input_tokens, output_tokens, recorded_at, source_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    entry.project_id,
                    model,
                    input_tokens,
                    output_tokens,
                    entry.recorded_at,
                    entry.source_hash,
                ],
            )
            .map_err(|e| format!("Error insertando token_usage: {e}"))?;

        Ok(affected > 0)
    }

    /// Agrega uso de tokens por modelo, costes referenciales y tiempo total para un proyecto.
    pub fn project_token_summary(&self, project_id: i64) -> Result<ProjectTokenSummary, String> {
        let rates = self.list_model_rates()?;
        let time = self.project_time_summary(project_id)?;

        let mut stmt = self
            .conn()
            .prepare(
                "SELECT model_name,
                        COUNT(*) as calls,
                        COALESCE(SUM(input_tokens), 0) as total_in,
                        COALESCE(SUM(output_tokens), 0) as total_out
                 FROM token_usage
                 WHERE project_id = ?1
                 GROUP BY model_name
                 ORDER BY (total_in + total_out) DESC, model_name ASC",
            )
            .map_err(|e| format!("Error preparando consulta de token_usage: {e}"))?;

        let raw_rows = stmt
            .query_map(params![project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| format!("Error agregando token_usage: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Error leyendo token_usage: {e}"))?;

        let total_calls: i64 = raw_rows.iter().map(|r| r.1).sum();
        let total_input: i64 = raw_rows.iter().map(|r| r.2).sum();
        let total_output: i64 = raw_rows.iter().map(|r| r.3).sum();
        let grand_total = total_input + total_output;

        let mut total_cost = 0.0_f64;
        let mut unrated_models_count = 0_usize;
        let mut by_model = Vec::with_capacity(raw_rows.len());

        for (model_name, calls, input_tokens, output_tokens) in raw_rows {
            let total_tokens = input_tokens + output_tokens;
            let percent_of_total = if grand_total > 0 {
                (total_tokens as f64 / grand_total as f64) * 100.0
            } else {
                0.0
            };

            let (has_rate, estimated_cost_usd) = match find_rate_for_model(&rates, &model_name) {
                Some(rate) => (
                    true,
                    compute_referential_cost_usd(
                        input_tokens,
                        output_tokens,
                        rate.input_cost_per_million,
                        rate.output_cost_per_million,
                    ),
                ),
                None => {
                    unrated_models_count += 1;
                    (false, 0.0)
                }
            };

            total_cost += estimated_cost_usd;
            by_model.push(ModelUsageSummary {
                model_name,
                calls,
                input_tokens,
                output_tokens,
                total_tokens,
                percent_of_total,
                estimated_cost_usd,
                has_rate,
            });
        }

        Ok(ProjectTokenSummary {
            total_calls,
            total_input_tokens: total_input,
            total_output_tokens: total_output,
            total_tokens: grand_total,
            estimated_cost_usd: total_cost,
            unrated_models_count,
            total_time_seconds: time.total_seconds,
            today_time_seconds: time.today_seconds,
            by_model,
        })
    }

    /// Carga configuracion global de cronometro y rutas de Antigravity.
    pub fn load_global_settings(&self) -> GlobalSettings {
        let mut settings = GlobalSettings::default();

        if let Ok(raw_mins) = self.conn().query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![SETTING_INACTIVITY_MINUTES],
            |row| row.get::<_, String>(0),
        ) {
            if let Ok(parsed) = raw_mins.trim().parse::<u32>() {
                settings.inactivity_minutes = parsed.clamp(1, 120);
            }
        }

        if let Ok(raw_paths) = self.conn().query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![SETTING_WATCH_PATHS],
            |row| row.get::<_, String>(0),
        ) {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw_paths) {
                let parsed: Vec<PathBuf> = list
                    .into_iter()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .collect();
                settings.watch_paths = parsed;
            }
        }

        settings
    }

    /// Guarda configuracion global de cronometro y rutas de Antigravity.
    pub fn save_global_settings(&self, settings: &GlobalSettings) -> Result<(), String> {
        let mins = settings.inactivity_minutes.clamp(1, 120);
        let serialized_paths = serde_json::to_string(
            &settings
                .watch_paths
                .iter()
                .filter_map(|p| p.to_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>(),
        )
        .map_err(|e| format!("Error serializando rutas de Antigravity: {e}"))?;

        self.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings (key, value) VALUES (?1, ?2)",
                params![SETTING_INACTIVITY_MINUTES, mins.to_string()],
            )
            .map_err(|e| format!("Error guardando tiempo de inactividad: {e}"))?;

        self.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings (key, value) VALUES (?1, ?2)",
                params![SETTING_WATCH_PATHS, serialized_paths],
            )
            .map_err(|e| format!("Error guardando rutas de Antigravity: {e}"))?;

        Ok(())
    }
}

/// Calcula el coste referencial estimado en USD segun precios por 1M de tokens.
pub fn compute_referential_cost_usd(
    input_tokens: i64,
    output_tokens: i64,
    input_cost_per_million: f64,
    output_cost_per_million: f64,
) -> f64 {
    let in_cost = (input_tokens.max(0) as f64 / 1_000_000.0) * input_cost_per_million;
    let out_cost = (output_tokens.max(0) as f64 / 1_000_000.0) * output_cost_per_million;
    in_cost + out_cost
}

/// Busca tarifa por nombre exacto (case-insensitive) o por prefijo mas largo compatible.
fn find_rate_for_model<'a>(
    rates: &'a [ModelRateRecord],
    model_name: &str,
) -> Option<&'a ModelRateRecord> {
    let needle = model_name.trim().to_ascii_lowercase();
    if let Some(exact) = rates
        .iter()
        .find(|r| r.model_name.to_ascii_lowercase() == needle)
    {
        return Some(exact);
    }

    rates
        .iter()
        .filter(|r| {
            let candidate = r.model_name.to_ascii_lowercase();
            !candidate.is_empty() && (needle.starts_with(&candidate) || candidate.starts_with(&needle))
        })
        .max_by_key(|r| r.model_name.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_sessions_and_dedup_token_usage_compute_referential_costs() {
        let db = Database::open_in_memory().expect("db in memory");
        let proj = db
            .create_project("Proyecto Metricas", &std::env::temp_dir())
            .expect("create project");

        // Sesion de tiempo
        let now_str = Local::now().to_rfc3339();
        db.record_time_session(proj.id, &now_str, &now_str, 185)
            .expect("record time");
        let t_sum = db.project_time_summary(proj.id).expect("time summary");
        assert_eq!(t_sum.total_seconds, 185);
        assert_eq!(t_sum.today_seconds, 185);
        assert_eq!(t_sum.session_count, 1);

        // Tarifa personalizada
        db.upsert_model_rate("gemini-4-neon", 2.0, 8.0)
            .expect("upsert rate");

        let entry = NewTokenUsage {
            project_id: proj.id,
            model_name: "gemini-4-neon".to_string(),
            input_tokens: 500_000,  // $1.00
            output_tokens: 250_000, // $2.00
            recorded_at: Utc::now().to_rfc3339(),
            source_hash: "evt-hash-1".to_string(),
        };
        assert!(db.insert_token_usage_dedup(&entry).expect("insert 1"));
        // Mismo source_hash debe ignorarse
        assert!(!db.insert_token_usage_dedup(&entry).expect("dedup 2"));

        let summary = db.project_token_summary(proj.id).expect("token summary");
        assert_eq!(summary.total_calls, 1);
        assert_eq!(summary.total_input_tokens, 500_000);
        assert_eq!(summary.total_output_tokens, 250_000);
        assert_eq!(summary.total_tokens, 750_000);
        assert!((summary.estimated_cost_usd - 3.0).abs() < 1e-6);
        assert_eq!(summary.by_model.len(), 1);
        assert!((summary.by_model[0].percent_of_total - 100.0).abs() < 1e-6);
        assert_eq!(summary.total_time_seconds, 185);
    }

    #[test]
    fn global_settings_roundtrip_works() {
        let db = Database::open_in_memory().expect("db in memory");
        let custom = GlobalSettings {
            inactivity_minutes: 7,
            watch_paths: vec![PathBuf::from(r"D:\Logs\Antigravity")],
        };
        db.save_global_settings(&custom).expect("save settings");
        let loaded = db.load_global_settings();
        assert_eq!(loaded, custom);
    }
}
