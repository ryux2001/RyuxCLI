//! Obtencion asincrona del directorio de trabajo actual y de la rama Git activa
//! (`branch: ...`) sin bloquear el hilo de UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const REFRESH_TTL: Duration = Duration::from_secs(3);

struct CacheEntry {
    branch: Option<String>,
    updated_at: Instant,
    in_flight: bool,
}

/// Worker en segundo plano que resuelve ramas Git sin bloquear la UI.
pub struct GitInfoWorker {
    query_tx: Option<mpsc::Sender<PathBuf>>,
    result_rx: mpsc::Receiver<(PathBuf, Option<String>)>,
    cache: HashMap<PathBuf, CacheEntry>,
    _worker: Option<JoinHandle<()>>,
}

impl GitInfoWorker {
    /// Crea el hilo dedicado de consultas Git conectado a `ctx` para despertar la UI.
    pub fn new(repaint_ctx: Option<egui::Context>) -> Self {
        let (query_tx, query_rx) = mpsc::channel::<PathBuf>();
        let (result_tx, result_rx) = mpsc::channel::<(PathBuf, Option<String>)>();

        let worker = thread::Builder::new()
            .name("git-info-worker".to_string())
            .spawn(move || {
                while let Ok(mut target) = query_rx.recv() {
                    // Drenar cola para quedarse con la consulta mas reciente si hubo rafaga.
                    while let Ok(newer) = query_rx.try_recv() {
                        target = newer;
                    }

                    let branch = detect_git_branch(&target);
                    if result_tx.send((target, branch)).is_err() {
                        break;
                    }
                    if let Some(ctx) = &repaint_ctx {
                        ctx.request_repaint();
                    }
                }
            })
            .ok();

        Self {
            query_tx: Some(query_tx),
            result_rx,
            cache: HashMap::new(),
            _worker: worker,
        }
    }

    /// Recoge resultados listos desde el hilo worker. Debe llamarse al inicio de `update()`.
    pub fn poll_results(&mut self) {
        while let Ok((path, branch)) = self.result_rx.try_recv() {
            self.cache.insert(
                path,
                CacheEntry {
                    branch,
                    updated_at: Instant::now(),
                    in_flight: false,
                },
            );
        }
    }

    /// Devuelve la rama en cache para `dir` y programa una actualizacion asincrona si caduco.
    pub fn branch_for(&mut self, dir: &Path) -> Option<&str> {
        let key = dir.to_path_buf();
        let needs_refresh = match self.cache.get(&key) {
            Some(entry) => !entry.in_flight && entry.updated_at.elapsed() >= REFRESH_TTL,
            None => true,
        };

        if needs_refresh {
            if let Some(tx) = &self.query_tx {
                let entry = self.cache.entry(key.clone()).or_insert_with(|| CacheEntry {
                    branch: None,
                    updated_at: Instant::now() - REFRESH_TTL,
                    in_flight: false,
                });
                entry.in_flight = true;
                let _ = tx.send(key.clone());
            }
        }

        self.cache.get(dir).and_then(|e| e.branch.as_deref())
    }

    /// Fuerza refresco inmediato de la rama para `dir` (ej. tras ejecutar un comando git).
    pub fn invalidate(&mut self, dir: &Path) {
        if let Some(entry) = self.cache.get_mut(dir) {
            entry.updated_at = Instant::now() - REFRESH_TTL;
        }
    }
}

impl Drop for GitInfoWorker {
    fn drop(&mut self) {
        self.query_tx.take();
    }
}

/// Ejecuta `git` en `dir` (de forma silenciosa en Windows) para detectar la rama activa.
pub fn detect_git_branch(dir: &Path) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }

    if let Some(branch) = run_git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        if branch == "HEAD" {
            // HEAD desacoplado: mostrar hash corto
            if let Some(sha) = run_git(dir, &["rev-parse", "--short", "HEAD"]) {
                return Some(format!("detached@{sha}"));
            }
        }
        return Some(branch);
    }

    // Repositorio recien inicializado sin commits todavia
    if let Some(unborn) = run_git(dir, &["symbolic-ref", "--short", "HEAD"]) {
        return Some(unborn);
    }

    None
}

fn run_git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_git_temp_dir_returns_none() {
        let non_git = std::env::temp_dir().join("cli_rust_non_git_probe_dir_check");
        let _ = std::fs::create_dir_all(&non_git);
        let res = detect_git_branch(&non_git);
        let _ = std::fs::remove_dir(&non_git);
        assert_eq!(res, None);
    }
}
