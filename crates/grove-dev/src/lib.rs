//! Capacidades de entorno, guardia pre-commit de secretos, ejecutor seguro de tareas por worktree
//! y detección nativa de puertos locales. Crate Rust puro sin acoplamiento a Tauri.

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_MANIFEST_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ENV_BYTES: u64 = 512 * 1024;
const MAX_SCAN_BYTES: u64 = 512 * 1024;
const MAX_OUTPUT_CHUNK_BYTES: usize = 8 * 1024;
const ENV_TEMPLATES: &[&str] = &[".env.example", ".env.sample", ".env.template"];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ============================================================================
// Tipos públicos: Inspección de entorno
// ============================================================================

/// Estado de paridad entre la plantilla `.env.*` y `.env` sin exponer valores.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct EnvStatus {
    pub has_env: bool,
    pub template: Option<String>,
    pub missing_keys: Vec<String>,
    pub empty_keys: Vec<String>,
}

/// Tarea segura resuelta desde los manifiestos del worktree.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct DevTask {
    pub id: String,
    pub label: String,
    pub stack: String,
    pub command_preview: String,
}

/// Metadatos detectados para proyectos Node / JS / Deno.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct NodeInfo {
    pub manager: String,
    pub lockfiles: Vec<String>,
    pub scripts: Vec<String>,
    pub has_dependencies: bool,
    pub missing_node_modules: bool,
    pub is_workspace: bool,
}

/// Metadatos detectados para proyectos Rust (`Cargo.toml`).
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct RustInfo {
    pub has_bin: bool,
    pub is_workspace: bool,
}

/// Metadatos detectados para proyectos Python (`pyproject.toml` / `requirements.txt`).
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct PythonInfo {
    pub manager: String,
    pub missing_venv: bool,
}

/// Reporte consolidado del entorno de un worktree.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct EnvReport {
    pub worktree: String,
    pub stacks: Vec<String>,
    pub node: Option<NodeInfo>,
    pub rust: Option<RustInfo>,
    pub python: Option<PythonInfo>,
    pub tasks: Vec<DevTask>,
    pub env: EnvStatus,
}

// ============================================================================
// Tipos públicos: Guardia pre-commit de secretos
// ============================================================================

/// Hallazgo de archivo sensible o posible secreto sin incluir el fragmento secreto.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct SecretFinding {
    pub path: String,
    pub line: u32,
    pub rule: String,
    pub description: String,
}

// ============================================================================
// Tipos públicos: Ejecutor de tareas (`DevRunner`)
// ============================================================================

/// Instantánea de una ejecución activa o recién iniciada.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct DevRunInfo {
    pub run_id: u64,
    pub task_id: String,
    pub label: String,
    pub worktree: String,
    pub pid: u32,
    pub started_at: u64,
    pub urls: Vec<String>,
}

/// Evento incremental de salida sanitizada (`stdout` / `stderr`).
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct DevOutputEvent {
    pub run_id: u64,
    pub task_id: String,
    pub worktree: String,
    pub stream: String,
    pub chunk: String,
    pub urls: Vec<String>,
}

/// Evento emitido al finalizar un proceso gestionado por `DevRunner`.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct DevExitEvent {
    pub run_id: u64,
    pub task_id: String,
    pub worktree: String,
    pub code: Option<i32>,
    pub success: bool,
}

// ============================================================================
// Tipos públicos: Puertos locales (`list_local_ports` / `DevRunner::local_ports`)
// ============================================================================

/// Puerto TCP local en estado `LISTEN` detectado de forma nativa.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, specta::Type)]
pub struct LocalPort {
    pub port: u16,
    pub pid: u32,
    pub address: String,
    pub process_name: Option<String>,
    pub managed_run_id: Option<u64>,
    pub managed_task_id: Option<String>,
    pub url: String,
}

/// Callbacks emitidos por `DevRunner` para desacoplar la capa de eventos (Tauri u otra).
#[derive(Clone)]
pub struct DevHooks {
    pub on_output: Arc<dyn Fn(DevOutputEvent) + Send + Sync>,
    pub on_exit: Arc<dyn Fn(DevExitEvent) + Send + Sync>,
}

impl Default for DevHooks {
    fn default() -> Self {
        Self {
            on_output: Arc::new(|_| {}),
            on_exit: Arc::new(|_| {}),
        }
    }
}

// ============================================================================
// Helpers de rutas y validación
// ============================================================================

fn canonicalize_worktree(worktree: &Path) -> Result<PathBuf> {
    let canon = std::fs::canonicalize(worktree)
        .with_context(|| format!("worktree inválido: {}", worktree.display()))?;
    if !canon.is_dir() {
        bail!("la ruta del worktree no es un directorio: {}", canon.display());
    }
    Ok(canon)
}

/// Valida que `rel_path` sea relativa, no vacía, sin NUL y con solo componentes `Component::Normal`.
fn is_valid_rel_path(rel_path: &str) -> bool {
    if rel_path.is_empty() || rel_path.contains('\0') {
        return false;
    }
    let mut has_component = false;
    for comp in Path::new(rel_path).components() {
        match comp {
            Component::Normal(_) => has_component = true,
            _ => return false,
        }
    }
    has_component
}

/// Comprueba que `candidate` (si existe) sea un archivo regular dentro de `worktree_canon`
/// y que ningún symlink escape fuera de `worktree_canon`.
fn resolve_regular_file_inside(worktree_canon: &Path, candidate: &Path) -> Result<Option<PathBuf>> {
    let meta = match std::fs::symlink_metadata(candidate) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("error al inspeccionar {}", candidate.display())),
    };
    if meta.file_type().is_symlink() {
        let resolved = std::fs::canonicalize(candidate)
            .with_context(|| format!("symlink inválido en {}", candidate.display()))?;
        if !resolved.starts_with(worktree_canon) {
            bail!("ruta symlink fuera del worktree: {}", candidate.display());
        }
        let target_meta = std::fs::metadata(&resolved)?;
        if !target_meta.is_file() {
            return Ok(None);
        }
        return Ok(Some(resolved));
    }
    if !meta.is_file() {
        return Ok(None);
    }
    let resolved = std::fs::canonicalize(candidate)
        .with_context(|| format!("error al canonicalizar {}", candidate.display()))?;
    if !resolved.starts_with(worktree_canon) {
        bail!("archivo fuera del worktree: {}", candidate.display());
    }
    Ok(Some(resolved))
}

fn read_bounded_utf8(path: &Path, max_bytes: u64) -> Result<Option<String>> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() || meta.len() > max_bytes {
        return Ok(None);
    }
    let bytes = std::fs::read(path)?;
    if bytes.contains(&0) {
        return Ok(None);
    }
    match String::from_utf8(bytes) {
        Ok(s) => Ok(Some(s)),
        Err(_) => Ok(None),
    }
}

fn is_safe_script_name(name: &str) -> bool {
    static SCRIPT_RE: OnceLock<Regex> = OnceLock::new();
    let re = SCRIPT_RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9:_.-]{1,64}$").expect("regex válido"));
    if !re.is_match(name) {
        return false;
    }
    !name
        .chars()
        .any(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '!' | '(' | ')' | ';' | '"' | '\'' | '\n' | '\r'))
}

fn is_safe_cli_arg(arg: &str) -> bool {
    !arg.is_empty()
        && arg.bytes().all(|b| {
            matches!(
                b,
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b':' | b'_' | b'.' | b'/' | b'=' | b'-'
            )
        })
}

// ============================================================================
// 1. Inspección de Entorno por Worktree (`inspect` e `init_env`)
// ============================================================================

/// Extrae solo nombres de clave y estado vacío/no-vacío de un archivo `.env*`.
/// Nunca almacena ni devuelve los valores.
fn parse_env_keys(content: &str) -> Vec<(String, bool)> {
    let mut keys = Vec::new();
    for raw_line in content.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("export ") {
            line = rest.trim_start();
        } else if let Some(rest) = line.strip_prefix("export\t") {
            line = rest.trim_start();
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        let val = raw_val.trim();
        let is_empty = val.is_empty()
            || val == "\"\""
            || val == "''"
            || val.starts_with('#');
        keys.push((key.to_string(), is_empty));
    }
    keys
}

fn inspect_env_status(worktree_canon: &Path) -> Result<EnvStatus> {
    let mut template_name: Option<String> = None;
    let mut template_keys: Vec<String> = Vec::new();

    for &candidate in ENV_TEMPLATES {
        let p = worktree_canon.join(candidate);
        if let Some(resolved) = resolve_regular_file_inside(worktree_canon, &p)? {
            template_name = Some(candidate.to_string());
            if let Some(text) = read_bounded_utf8(&resolved, MAX_ENV_BYTES)? {
                let mut seen = HashSet::new();
                for (k, _) in parse_env_keys(&text) {
                    if seen.insert(k.clone()) {
                        template_keys.push(k);
                    }
                }
            }
            break;
        }
    }

    let env_candidate = worktree_canon.join(".env");
    let env_resolved = resolve_regular_file_inside(worktree_canon, &env_candidate)?;
    let has_env = env_resolved.is_some();

    let mut missing_keys = Vec::new();
    let mut empty_keys = Vec::new();

    if let Some(env_path) = env_resolved {
        let mut present: BTreeMap<String, bool> = BTreeMap::new();
        let mut ordered_empty = Vec::new();
        let mut seen_empty = HashSet::new();
        if let Some(text) = read_bounded_utf8(&env_path, MAX_ENV_BYTES)? {
            for (k, is_empty) in parse_env_keys(&text) {
                if is_empty && seen_empty.insert(k.clone()) {
                    ordered_empty.push(k.clone());
                } else if !is_empty {
                    ordered_empty.retain(|x| x != &k);
                }
                present.insert(k, is_empty);
            }
        }
        for k in &template_keys {
            if !present.contains_key(k) {
                missing_keys.push(k.clone());
            }
        }
        empty_keys = ordered_empty;
    } else {
        missing_keys = template_keys;
    }

    Ok(EnvStatus {
        has_env,
        template: template_name,
        missing_keys,
        empty_keys,
    })
}

fn detect_lockfiles(worktree_canon: &Path) -> Vec<(&'static str, &'static str)> {
    const LOCKS: &[(&str, &str)] = &[
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("bun.lock", "bun"),
        ("deno.lock", "deno"),
        ("package-lock.json", "npm"),
        ("npm-shrinkwrap.json", "npm"),
    ];
    let mut out = Vec::new();
    for &(file, mgr) in LOCKS {
        if worktree_canon.join(file).is_file() {
            out.push((file, mgr));
        }
    }
    out
}

fn has_non_empty_object(pkg: &serde_json::Value, key: &str) -> bool {
    pkg.get(key)
        .and_then(|v| v.as_object())
        .is_some_and(|obj| !obj.is_empty())
}

fn inspect_node_and_deno(
    worktree_canon: &Path,
    stacks: &mut Vec<String>,
    tasks: &mut Vec<DevTask>,
) -> Result<Option<NodeInfo>> {
    let pkg_path = worktree_canon.join("package.json");
    let pkg_file = resolve_regular_file_inside(worktree_canon, &pkg_path)?;
    let deno_json = resolve_regular_file_inside(worktree_canon, &worktree_canon.join("deno.json"))?
        .or(resolve_regular_file_inside(worktree_canon, &worktree_canon.join("deno.jsonc"))?);

    let detected_locks = detect_lockfiles(worktree_canon);
    let lockfiles: Vec<String> = detected_locks.iter().map(|(f, _)| (*f).to_string()).collect();

    if pkg_file.is_none() && deno_json.is_none() && detected_locks.is_empty() {
        return Ok(None);
    }

    let pkg_json: Option<serde_json::Value> = match &pkg_file {
        Some(p) => read_bounded_utf8(p, MAX_MANIFEST_BYTES)?
            .and_then(|s| serde_json::from_str(&s).ok()),
        None => None,
    };

    let declared_pm = pkg_json
        .as_ref()
        .and_then(|v| v.get("packageManager"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.split('@').next())
        .filter(|m| matches!(*m, "npm" | "pnpm" | "yarn" | "bun"))
        .map(str::to_string);

    let manager = if let Some(pm) = declared_pm {
        pm
    } else if let Some((_, mgr)) = detected_locks.first() {
        (*mgr).to_string()
    } else if deno_json.is_some() {
        "deno".to_string()
    } else {
        "npm".to_string()
    };

    let mut scripts = Vec::new();
    let mut has_dependencies = false;
    let mut missing_node_modules = false;
    let mut is_workspace = worktree_canon.join("pnpm-workspace.yaml").is_file();

    if let Some(pkg) = &pkg_json {
        stacks.push("node".to_string());
        has_dependencies =
            has_non_empty_object(pkg, "dependencies") || has_non_empty_object(pkg, "devDependencies");
        missing_node_modules = has_dependencies && !worktree_canon.join("node_modules").is_dir();
        if pkg.get("workspaces").is_some_and(|w| !w.is_null()) {
            is_workspace = true;
        }
        if let Some(obj) = pkg.get("scripts").and_then(|s| s.as_object()) {
            for k in obj.keys() {
                if is_safe_script_name(k) {
                    scripts.push(k.clone());
                    let cmd_mgr = if manager == "deno" { "npm" } else { manager.as_str() };
                    tasks.push(DevTask {
                        id: format!("script:{k}"),
                        label: format!("{cmd_mgr} run {k}"),
                        stack: "node".to_string(),
                        command_preview: format!("{cmd_mgr} run {k}"),
                    });
                }
            }
        }
        if missing_node_modules {
            tasks.push(DevTask {
                id: "install".to_string(),
                label: format!("{manager} install"),
                stack: "node".to_string(),
                command_preview: format!("{manager} install"),
            });
        }
    }

    if let Some(deno_path) = deno_json {
        if !stacks.iter().any(|s| s == "deno") {
            stacks.push("deno".to_string());
        }
        if let Some(text) = read_bounded_utf8(&deno_path, MAX_MANIFEST_BYTES)?
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(obj) = val.get("tasks").and_then(|t| t.as_object())
        {
            for k in obj.keys() {
                if is_safe_script_name(k) {
                    tasks.push(DevTask {
                        id: format!("task:{k}"),
                        label: format!("deno task {k}"),
                        stack: "deno".to_string(),
                        command_preview: format!("deno task {k}"),
                    });
                }
            }
        }
    }

    Ok(Some(NodeInfo {
        manager,
        lockfiles,
        scripts,
        has_dependencies,
        missing_node_modules,
        is_workspace,
    }))
}

fn inspect_rust(
    worktree_canon: &Path,
    stacks: &mut Vec<String>,
    tasks: &mut Vec<DevTask>,
) -> Result<Option<RustInfo>> {
    let cargo_path = worktree_canon.join("Cargo.toml");
    let Some(cargo_resolved) = resolve_regular_file_inside(worktree_canon, &cargo_path)? else {
        return Ok(None);
    };
    stacks.push("rust".to_string());

    let parsed: Option<toml::Value> = read_bounded_utf8(&cargo_resolved, MAX_MANIFEST_BYTES)?
        .and_then(|s| toml::from_str(&s).ok());
    let is_workspace = parsed
        .as_ref()
        .and_then(|v| v.get("workspace"))
        .is_some();
    let has_bin_toml = parsed
        .as_ref()
        .and_then(|v| v.get("bin"))
        .and_then(|b| b.as_array())
        .is_some_and(|a| !a.is_empty());
    let has_bin = worktree_canon.join("src/main.rs").is_file() || has_bin_toml;

    for (id, sub) in [
        ("cargo:check", "check"),
        ("cargo:test", "test"),
        ("cargo:clippy", "clippy"),
        ("cargo:build", "build"),
    ] {
        tasks.push(DevTask {
            id: id.to_string(),
            label: format!("cargo {sub}"),
            stack: "rust".to_string(),
            command_preview: format!("cargo {sub}"),
        });
    }
    if has_bin {
        tasks.push(DevTask {
            id: "cargo:run".to_string(),
            label: "cargo run".to_string(),
            stack: "rust".to_string(),
            command_preview: "cargo run".to_string(),
        });
    }

    Ok(Some(RustInfo {
        has_bin,
        is_workspace,
    }))
}

/// Objetivos de `Makefile` y scripts ejecutables `scripts/*.sh` en la raíz (típico de backends).
/// shortcut: solo la raíz del worktree y solo Unix (bit de ejecución), subir de nivel si hay monorepos.
fn inspect_make_and_shell(worktree_canon: &Path, stacks: &mut Vec<String>, tasks: &mut Vec<DevTask>) -> Result<()> {
    const MAX_ENTRIES: usize = 100;
    let mut seen = HashSet::new();
    if let Some(mk) = resolve_regular_file_inside(worktree_canon, &worktree_canon.join("Makefile"))?
        && let Some(text) = read_bounded_utf8(&mk, MAX_MANIFEST_BYTES)?
    {
        for line in text.lines() {
            // `name:` sin tabulación inicial; se descartan `:=`, reglas patrón (`%`) y especiales (`.PHONY`).
            let Some((name, rest)) = line.split_once(':') else { continue };
            if rest.starts_with('=') || name.starts_with('.') || !is_safe_script_name(name) || !seen.insert(name.to_string()) {
                continue;
            }
            if seen.len() > MAX_ENTRIES {
                break;
            }
            tasks.push(DevTask {
                id: format!("make:{name}"),
                label: format!("make {name}"),
                stack: "make".to_string(),
                command_preview: format!("make {name}"),
            });
        }
        if !seen.is_empty() {
            stacks.push("make".to_string());
        }
    }

    #[cfg(unix)]
    if let Ok(rd) = std::fs::read_dir(worktree_canon.join("scripts")) {
        use std::os::unix::fs::PermissionsExt;
        let mut names: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".sh") && is_safe_script_name(n))
            .filter(|n| {
                resolve_regular_file_inside(worktree_canon, &worktree_canon.join("scripts").join(n))
                    .ok()
                    .flatten()
                    .and_then(|f| std::fs::metadata(f).ok())
                    .is_some_and(|m| m.permissions().mode() & 0o111 != 0)
            })
            .collect();
        names.sort();
        names.truncate(MAX_ENTRIES);
        if !names.is_empty() {
            stacks.push("shell".to_string());
        }
        for n in names {
            tasks.push(DevTask {
                id: format!("sh:{n}"),
                label: format!("scripts/{n}"),
                stack: "shell".to_string(),
                command_preview: format!("./scripts/{n}"),
            });
        }
    }
    Ok(())
}

fn inspect_python(
    worktree_canon: &Path,
    stacks: &mut Vec<String>,
    tasks: &mut Vec<DevTask>,
) -> Result<Option<PythonInfo>> {
    let has_pyproject =
        resolve_regular_file_inside(worktree_canon, &worktree_canon.join("pyproject.toml"))?
            .is_some();
    let has_requirements =
        resolve_regular_file_inside(worktree_canon, &worktree_canon.join("requirements.txt"))?
            .is_some();
    if !has_pyproject && !has_requirements {
        return Ok(None);
    }

    stacks.push("python".to_string());
    let has_uv_lock =
        resolve_regular_file_inside(worktree_canon, &worktree_canon.join("uv.lock"))?.is_some();
    let manager = if has_uv_lock { "uv" } else { "python" }.to_string();
    let missing_venv =
        !worktree_canon.join(".venv").is_dir() && !worktree_canon.join("venv").is_dir();

    if manager == "uv" && has_pyproject {
        tasks.push(DevTask {
            id: "uv:sync".to_string(),
            label: "uv sync".to_string(),
            stack: "python".to_string(),
            command_preview: "uv sync".to_string(),
        });
    }

    Ok(Some(PythonInfo {
        manager,
        missing_venv,
    }))
}

/// Inspecciona el entorno, gestores, scripts seguros y paridad `.env` de un worktree.
pub fn inspect(worktree: &Path) -> Result<EnvReport> {
    let worktree_canon = canonicalize_worktree(worktree)?;
    let mut stacks = Vec::new();
    let mut tasks = Vec::new();

    let node = inspect_node_and_deno(&worktree_canon, &mut stacks, &mut tasks)?;
    let rust = inspect_rust(&worktree_canon, &mut stacks, &mut tasks)?;
    let python = inspect_python(&worktree_canon, &mut stacks, &mut tasks)?;
    inspect_make_and_shell(&worktree_canon, &mut stacks, &mut tasks)?;
    let env = inspect_env_status(&worktree_canon)?;

    Ok(EnvReport {
        worktree: worktree_canon.to_string_lossy().into_owned(),
        stacks,
        node,
        rust,
        python,
        tasks,
        env,
    })
}

/// Copia la plantilla `.env.*` a `.env` únicamente si `.env` no existe aún y ambas rutas
/// son archivos regulares dentro del worktree (sin symlinks que escapen del worktree).
pub fn init_env(worktree: &Path) -> Result<String> {
    let worktree_canon = canonicalize_worktree(worktree)?;
    let env_dest = worktree_canon.join(".env");

    match std::fs::symlink_metadata(&env_dest) {
        Ok(_) => bail!(".env ya existe en el worktree"),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e).context("no se pudo comprobar .env"),
    }

    for &candidate in ENV_TEMPLATES {
        let src = worktree_canon.join(candidate);
        let meta = match std::fs::symlink_metadata(&src) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("error al leer {candidate}")),
        };
        if meta.file_type().is_symlink() {
            let resolved = std::fs::canonicalize(&src)?;
            if !resolved.starts_with(&worktree_canon) {
                bail!("la plantilla {candidate} es un symlink fuera del worktree");
            }
            if !std::fs::metadata(&resolved)?.is_file() {
                continue;
            }
        } else if !meta.is_file() {
            continue;
        }

        let resolved_src = std::fs::canonicalize(&src)?;
        if !resolved_src.starts_with(&worktree_canon) {
            bail!("la plantilla {candidate} está fuera del worktree");
        }
        let src_meta = std::fs::metadata(&resolved_src)?;
        if src_meta.len() > MAX_ENV_BYTES {
            bail!("la plantilla {candidate} excede el tamaño permitido");
        }
        let bytes = std::fs::read(&resolved_src)?;
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&env_dest)
            .context("no se pudo crear .env")?;
        out.write_all(&bytes)?;
        out.flush()?;
        return Ok(candidate.to_string());
    }

    bail!("no se encontró ninguna plantilla (.env.example, .env.sample o .env.template)")
}

// ============================================================================
// 2. Guardia Pre-Commit de Secretos y Archivos Sensibles
// ============================================================================

/// Devuelve `true` si la ruta relativa corresponde a un archivo sensible por nombre/extensión.
pub fn is_sensitive_path(rel_path: &str) -> bool {
    if !is_valid_rel_path(rel_path) {
        return false;
    }
    let Some(base) = Path::new(rel_path).file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = base.to_ascii_lowercase();

    if lower == ".env" || lower.starts_with(".env.") {
        let is_safe_template = [".example", ".sample", ".template", ".dist"]
            .iter()
            .any(|ext| lower.ends_with(ext));
        return !is_safe_template;
    }

    if [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        return true;
    }

    if lower.starts_with("id_rsa") || lower.starts_with("id_ed25519") {
        return true;
    }

    if (lower.contains("firebase-adminsdk") && lower.ends_with(".json"))
        || lower == "credentials.json"
    {
        return true;
    }

    false
}

struct SecretRule {
    id: &'static str,
    description: &'static str,
    re: Regex,
}

fn content_rules() -> &'static [SecretRule] {
    static RULES: OnceLock<Vec<SecretRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            SecretRule {
                id: "aws-access-key",
                description: "Posible clave de acceso de AWS (AKIA...)",
                re: Regex::new(r"\bAKIA[0-9A-Z]{16}\b").expect("regex válido"),
            },
            SecretRule {
                id: "github-token",
                description: "Posible token personal o de aplicación de GitHub",
                re: Regex::new(r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{22,})\b")
                    .expect("regex válido"),
            },
            SecretRule {
                id: "stripe-live-secret",
                description: "Posible clave secreta de producción de Stripe",
                re: Regex::new(r"\bsk_live_[0-9A-Za-z]{24,}\b").expect("regex válido"),
            },
            SecretRule {
                id: "slack-token",
                description: "Posible token de API de Slack",
                re: Regex::new(r"\bxox[abprs]-[0-9A-Za-z-]{10,}\b").expect("regex válido"),
            },
            SecretRule {
                id: "google-api-key",
                description: "Posible clave de API de Google",
                re: Regex::new(r"\bAIza[0-9A-Za-z_-]{35}\b").expect("regex válido"),
            },
            SecretRule {
                id: "google-service-account",
                description: "Posible archivo JSON de cuenta de servicio de Google",
                re: Regex::new(r#""type"\s*:\s*"service_account""#).expect("regex válido"),
            },
            SecretRule {
                id: "private-key-pem",
                description: "Posible bloque de clave privada PEM",
                re: Regex::new(r"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY(?: BLOCK)?-----")
                    .expect("regex válido"),
            },
        ]
    })
}

fn is_ignored_scan_dir(rel_path: &str) -> bool {
    Path::new(rel_path).components().any(|c| {
        matches!(c, Component::Normal(s) if s == "node_modules" || s == "target")
    })
}

/// Escanea una lista de rutas relativas del worktree en busca de nombres sensibles y
/// patrones de secretos en archivos de texto UTF-8 (`<= 512 KB`). Nunca expone el secreto.
pub fn scan_secrets(worktree: &Path, files: &[String]) -> Result<Vec<SecretFinding>> {
    let worktree_canon = canonicalize_worktree(worktree)?;
    let mut findings = Vec::new();
    let rules = content_rules();

    for rel in files {
        if !is_valid_rel_path(rel) {
            bail!("ruta relativa inválida: {rel}");
        }
        if is_ignored_scan_dir(rel) {
            continue;
        }

        if is_sensitive_path(rel) {
            findings.push(SecretFinding {
                path: rel.clone(),
                line: 0,
                rule: "sensitive-file".to_string(),
                description: "Archivo sensible por nombre o extensión".to_string(),
            });
        }

        let candidate = worktree_canon.join(rel);
        let Some(resolved) = resolve_regular_file_inside(&worktree_canon, &candidate)? else {
            continue;
        };
        let Some(text) = read_bounded_utf8(&resolved, MAX_SCAN_BYTES)? else {
            continue;
        };

        for (idx, line) in text.lines().enumerate() {
            let line_no = (idx + 1).min(u32::MAX as usize) as u32;
            for rule in rules {
                if rule.re.is_match(line) {
                    findings.push(SecretFinding {
                        path: rel.clone(),
                        line: line_no,
                        rule: rule.id.to_string(),
                        description: rule.description.to_string(),
                    });
                }
            }
        }
    }

    Ok(findings)
}

// ============================================================================
// 3. Ejecutor Seguro de Tareas por Worktree (`DevRunner`)
// ============================================================================

struct ResolvedCommand {
    program: String,
    args: Vec<String>,
    label: String,
}

fn resolve_task_command(worktree: &Path, task_id: &str) -> Result<(EnvReport, ResolvedCommand)> {
    let report = inspect(worktree)?;

    if task_id == "install" {
        let Some(node) = &report.node else {
            bail!("la tarea `install` no aplica a este worktree");
        };
        let mgr = node.manager.clone();
        if !matches!(mgr.as_str(), "npm" | "pnpm" | "yarn" | "bun" | "deno") {
            bail!("gestor no soportado: {mgr}");
        }
        return Ok((
            report,
            ResolvedCommand {
                label: format!("{mgr} install"),
                program: mgr,
                args: vec!["install".to_string()],
            },
        ));
    }

    if let Some(script_name) = task_id.strip_prefix("script:") {
        let Some(node) = &report.node else {
            bail!("no hay proyecto Node en este worktree");
        };
        if !is_safe_script_name(script_name) || !node.scripts.iter().any(|s| s == script_name) {
            bail!("script no autorizado o inexistente: {script_name}");
        }
        let mgr = if node.manager == "deno" {
            "npm".to_string()
        } else {
            node.manager.clone()
        };
        return Ok((
            report,
            ResolvedCommand {
                label: format!("{mgr} run {script_name}"),
                program: mgr,
                args: vec!["run".to_string(), script_name.to_string()],
            },
        ));
    }

    if let Some(deno_task) = task_id.strip_prefix("task:") {
        if !is_safe_script_name(deno_task)
            || !report.tasks.iter().any(|t| t.id == task_id && t.stack == "deno")
        {
            bail!("tarea Deno no autorizada o inexistente: {deno_task}");
        }
        return Ok((
            report,
            ResolvedCommand {
                label: format!("deno task {deno_task}"),
                program: "deno".to_string(),
                args: vec!["task".to_string(), deno_task.to_string()],
            },
        ));
    }

    if let Some(cargo_sub) = task_id.strip_prefix("cargo:") {
        let Some(rust) = &report.rust else {
            bail!("no hay Cargo.toml en este worktree");
        };
        let allowed = match cargo_sub {
            "check" | "test" | "clippy" | "build" => true,
            "run" => rust.has_bin,
            _ => false,
        };
        if !allowed {
            bail!("subcomando Cargo no autorizado o sin binario: {cargo_sub}");
        }
        return Ok((
            report,
            ResolvedCommand {
                label: format!("cargo {cargo_sub}"),
                program: "cargo".to_string(),
                args: vec![cargo_sub.to_string()],
            },
        ));
    }

    if task_id == "uv:sync" {
        let Some(py) = &report.python else {
            bail!("no hay proyecto Python en este worktree");
        };
        if py.manager != "uv" || !report.tasks.iter().any(|t| t.id == "uv:sync") {
            bail!("`uv:sync` no aplica a este worktree");
        }
        return Ok((
            report,
            ResolvedCommand {
                label: "uv sync".to_string(),
                program: "uv".to_string(),
                args: vec!["sync".to_string()],
            },
        ));
    }

    if let Some(target) = task_id.strip_prefix("make:") {
        if !is_safe_script_name(target) || !report.tasks.iter().any(|t| t.id == task_id) {
            bail!("objetivo make no autorizado o inexistente: {target}");
        }
        return Ok((
            report,
            ResolvedCommand {
                label: format!("make {target}"),
                program: "make".to_string(),
                args: vec![target.to_string()],
            },
        ));
    }

    if let Some(name) = task_id.strip_prefix("sh:") {
        if !is_safe_script_name(name) || !report.tasks.iter().any(|t| t.id == task_id) {
            bail!("script no autorizado o inexistente: {name}");
        }
        // Ruta absoluta dentro del worktree ya validado por `inspect` (sin symlinks que escapen).
        let path = Path::new(&report.worktree).join("scripts").join(name);
        return Ok((
            report,
            ResolvedCommand {
                label: format!("scripts/{name}"),
                program: path.to_string_lossy().into_owned(),
                args: vec![],
            },
        ));
    }

    bail!("task_id desconocido o no autorizado: {task_id}")
}

#[cfg(windows)]
fn resolve_program_for_os(program: &str) -> PathBuf {
    if matches!(program, "npm" | "pnpm" | "yarn")
        && let Some(path_var) = std::env::var_os("PATH")
    {
        for dir in std::env::split_paths(&path_var) {
            let exe = dir.join(format!("{program}.exe"));
            if exe.is_file() {
                return exe;
            }
            let cmd = dir.join(format!("{program}.cmd"));
            if cmd.is_file() {
                return cmd;
            }
        }
        return PathBuf::from(format!("{program}.cmd"));
    }
    PathBuf::from(program)
}

#[cfg(not(windows))]
fn resolve_program_for_os(program: &str) -> PathBuf {
    PathBuf::from(program)
}

fn build_safe_command(worktree_canon: &Path, cmd: &ResolvedCommand) -> Result<Command> {
    for arg in &cmd.args {
        if !is_safe_cli_arg(arg) {
            bail!("argumento rechazado por política de seguridad: {arg}");
        }
    }
    let exe = resolve_program_for_os(&cmd.program);
    let mut c = Command::new(exe);
    c.args(&cmd.args)
        .current_dir(worktree_canon)
        .env("CI", "false")
        .env("FORCE_COLOR", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }

    Ok(c)
}

/// Elimina secuencias ANSI CSI/OSC y caracteres de control residuales.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == 0x1B {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'[' => {
                    // Secuencia CSI: parámetros 0x30..=0x3F, intermedios 0x20..=0x2F, final 0x40..=0x7E
                    i += 1;
                    while i < bytes.len() && !(0x40..=0x7E).contains(&bytes[i]) {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                }
                b']' => {
                    // Secuencia OSC: termina en BEL (0x07) o ST (\x1b\)
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1B && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                _ => {
                    // Escape corto de 2 bytes
                    i += 1;
                }
            }
        } else {
            let ch_start = i;
            let ch = input[ch_start..].chars().next().expect("UTF-8 válido");
            i += ch.len_utf8();
            out.push(ch);
        }
    }

    out
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// Extrae URLs locales (`http://localhost:<puerto>` o `http://127.0.0.1:<puerto>`) con puerto `1024..=65535`.
pub fn extract_local_urls(text: &str) -> Vec<String> {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let re = URL_RE.get_or_init(|| {
        Regex::new(r"http://(localhost|127\.0\.0\.1):(\d+)(?:[^\d]|$)").expect("regex válido")
    });

    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    for cap in re.captures_iter(text) {
        let host = &cap[1];
        if let Ok(port) = cap[2].parse::<u32>()
            && (1024..=65535).contains(&port)
        {
            let url = format!("http://{host}:{port}");
            if seen.insert(url.clone()) {
                urls.push(url);
            }
        }
    }
    urls
}

fn kill_process_tree(pid: u32) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let status = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("no se pudo ejecutar taskkill")?;
        let _ = status;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let status = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("no se pudo ejecutar kill")?;
        let _ = status;
        Ok(())
    }
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Default)]
struct RunnerState {
    runs: HashMap<u64, DevRunInfo>,
}

/// Gestor concurrente de procesos de desarrollo por `(worktree_canon, task_id)`.
pub struct DevRunner {
    next_id: AtomicU64,
    state: Arc<Mutex<RunnerState>>,
    hooks: DevHooks,
}

impl Default for DevRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl DevRunner {
    pub fn new() -> Self {
        Self::with_hooks(DevHooks::default())
    }

    pub fn with_hooks(hooks: DevHooks) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            state: Arc::new(Mutex::new(RunnerState::default())),
            hooks,
        }
    }

    /// Inicia una tarea segura previamente verificada releyendo el worktree desde disco.
    pub fn start_task(&self, worktree: &Path, task_id: &str) -> Result<DevRunInfo> {
        self.start_task_with_hooks(worktree, task_id, self.hooks.clone())
    }

    /// Inicia una tarea usando callbacks específicos para esta ejecución.
    pub fn start_task_with_hooks(
        &self,
        worktree: &Path,
        task_id: &str,
        hooks: DevHooks,
    ) -> Result<DevRunInfo> {
        let (report, resolved) = resolve_task_command(worktree, task_id)?;
        let worktree_canon = PathBuf::from(&report.worktree);
        let mut cmd = build_safe_command(&worktree_canon, &resolved)?;

        let mut child = cmd
            .spawn()
            .with_context(|| format!("no se pudo iniciar `{}`", resolved.label))?;
        let pid = child.id();
        let run_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let started_at = now_epoch_secs();

        let info = DevRunInfo {
            run_id,
            task_id: task_id.to_string(),
            label: resolved.label,
            worktree: report.worktree.clone(),
            pid,
            started_at,
            urls: Vec::new(),
        };

        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.runs.insert(run_id, info.clone());
        }

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let t_out = stdout.map(|s| {
            spawn_stream_reader(
                s,
                "stdout",
                run_id,
                task_id.to_string(),
                report.worktree.clone(),
                Arc::clone(&self.state),
                Arc::clone(&hooks.on_output),
            )
        });
        let t_err = stderr.map(|s| {
            spawn_stream_reader(
                s,
                "stderr",
                run_id,
                task_id.to_string(),
                report.worktree.clone(),
                Arc::clone(&self.state),
                Arc::clone(&hooks.on_output),
            )
        });

        let state_ref = Arc::clone(&self.state);
        let task_owned = task_id.to_string();
        let worktree_owned = report.worktree;
        let on_exit = Arc::clone(&hooks.on_exit);

        std::thread::spawn(move || {
            if let Some(h) = t_out {
                let _ = h.join();
            }
            if let Some(h) = t_err {
                let _ = h.join();
            }
            let status = child.wait().ok();
            let code = status.and_then(|s| s.code());
            let success = status.is_some_and(|s| s.success());

            {
                let mut st = state_ref.lock().unwrap_or_else(|e| e.into_inner());
                st.runs.remove(&run_id);
            }

            (on_exit)(DevExitEvent {
                run_id,
                task_id: task_owned,
                worktree: worktree_owned,
                code,
                success,
            });
        });

        Ok(info)
    }

    /// Devuelve todas las ejecuciones activas actualmente.
    pub fn list_runs(&self) -> Vec<DevRunInfo> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<DevRunInfo> = st.runs.values().cloned().collect();
        out.sort_by_key(|r| r.run_id);
        out
    }

    /// Devuelve las ejecuciones activas asociadas a un worktree específico.
    pub fn runs_for_worktree(&self, worktree: &Path) -> Result<Vec<DevRunInfo>> {
        let canon = canonicalize_worktree(worktree)?;
        let wt_str = canon.to_string_lossy();
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<DevRunInfo> = st
            .runs
            .values()
            .filter(|r| r.worktree == wt_str)
            .cloned()
            .collect();
        out.sort_by_key(|r| r.run_id);
        Ok(out)
    }

    /// Detiene el árbol de procesos asociado a `run_id` y lo retira del registro activo.
    pub fn stop_task(&self, run_id: u64) -> Result<()> {
        let removed = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.runs.remove(&run_id)
        };
        if let Some(run) = removed {
            kill_process_tree(run.pid)?;
        }
        Ok(())
    }

    /// Detiene todos los procesos activos gestionados por este `DevRunner`.
    pub fn stop_all(&self) -> Result<()> {
        let active: Vec<DevRunInfo> = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.runs.drain().map(|(_, v)| v).collect()
        };
        for run in active {
            let _ = kill_process_tree(run.pid);
        }
        Ok(())
    }

    /// Lista puertos TCP locales en `LISTEN`, priorizando los asociados al `worktree` indicado.
    pub fn local_ports(&self, worktree: Option<&Path>) -> Result<Vec<LocalPort>> {
        let runs = match worktree {
            Some(wt) => self.runs_for_worktree(wt)?,
            None => self.list_runs(),
        };
        list_local_ports(&runs)
    }
}

impl Drop for DevRunner {
    fn drop(&mut self) {
        let _ = self.stop_all();
    }
}

fn spawn_stream_reader<R: Read + Send + 'static>(
    mut reader: R,
    stream_name: &'static str,
    run_id: u64,
    task_id: String,
    worktree: String,
    state: Arc<Mutex<RunnerState>>,
    on_output: Arc<dyn Fn(DevOutputEvent) + Send + Sync>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let clean = truncate_utf8(&strip_ansi(&raw), MAX_OUTPUT_CHUNK_BYTES);
                    if clean.is_empty() {
                        continue;
                    }
                    let urls = extract_local_urls(&clean);
                    if !urls.is_empty() {
                        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(run) = st.runs.get_mut(&run_id) {
                            for u in &urls {
                                if !run.urls.contains(u) {
                                    run.urls.push(u.clone());
                                }
                            }
                        }
                    }
                    (on_output)(DevOutputEvent {
                        run_id,
                        task_id: task_id.clone(),
                        worktree: worktree.clone(),
                        stream: stream_name.to_string(),
                        chunk: clean,
                        urls,
                    });
                }
                Err(_) => break,
            }
        }
    })
}

// ============================================================================
// 4. Escaneo nativo de Puertos Locales (`list_local_ports`)
// ============================================================================

#[cfg(windows)]
mod win_ports {
    use super::{DevRunInfo, LocalPort};
    use anyhow::{Context, Result, bail};
    use std::collections::{HashMap, HashSet};
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE, INVALID_HANDLE_VALUE, NO_ERROR,
    };
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID,
        MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };

    const MAX_TABLE_RETRIES: usize = 4;

    struct ProcessHandle(HANDLE);

    impl Drop for ProcessHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` es un HANDLE válido devuelto por `OpenProcess` y se cierra una única vez.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn resolve_process_name(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        // SAFETY: `OpenProcess` solo recibe flags enteros y un PID; devuelve NULL si falla o se deniega el acceso.
        let raw_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw_handle.is_null() || raw_handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let handle = ProcessHandle(raw_handle);

        let mut cap = 1024usize;
        for _ in 0..2 {
            let mut buf = vec![0u16; cap];
            let mut len = u32::try_from(buf.len()).ok()?;
            // SAFETY: `handle.0` es un HANDLE de proceso válido, `buf.as_mut_ptr()` apunta a un buffer writable
            // de exactamente `len` unidades `u16`, y `&mut len` es un puntero válido.
            let ok = unsafe {
                QueryFullProcessImageNameW(
                    handle.0,
                    PROCESS_NAME_WIN32,
                    buf.as_mut_ptr(),
                    &mut len,
                )
            };
            if ok != 0 {
                let used = (len as usize).min(buf.len());
                let full_path = String::from_utf16_lossy(&buf[..used]);
                return Path::new(&full_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            let err = std::io::Error::last_os_error().raw_os_error();
            if err == Some(ERROR_INSUFFICIENT_BUFFER as i32) && cap < 32_768 {
                cap = 32_768;
                continue;
            }
            return None;
        }
        None
    }

    fn query_raw_tcp_table(af: u32) -> Result<(Vec<u64>, usize)> {
        let mut size: u32 = 0;
        // SAFETY: Con `pTcpTable = null` y `size = 0`, `GetExtendedTcpTable` no escribe en el puntero de tabla
        // y solo escribe en `&mut size` el tamaño requerido en bytes.
        let probe = unsafe {
            GetExtendedTcpTable(
                std::ptr::null_mut(),
                &mut size,
                0,
                af,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if probe == NO_ERROR && size == 0 {
            return Ok((Vec::new(), 0));
        }
        if probe != ERROR_INSUFFICIENT_BUFFER && probe != NO_ERROR {
            bail!("GetExtendedTcpTable falló al consultar tamaño (af={af}, err={probe})");
        }
        if size == 0 {
            return Ok((Vec::new(), 0));
        }

        for _ in 0..MAX_TABLE_RETRIES {
            let word_len = (size as usize).div_ceil(std::mem::size_of::<u64>()).max(1);
            let mut buf = vec![0u64; word_len];
            let mut buf_bytes = u32::try_from(std::mem::size_of_val(buf.as_slice()))
                .context("la tabla TCP excede u32::MAX bytes")?;

            // SAFETY: `buf.as_mut_ptr()` apunta a un buffer alineado a 8 bytes (>= 4 bytes requeridos por
            // las tablas MIB_TCP*TABLE_OWNER_PID) con capacidad writable exacta de `buf_bytes` bytes.
            let rc = unsafe {
                GetExtendedTcpTable(
                    buf.as_mut_ptr().cast(),
                    &mut buf_bytes,
                    0,
                    af,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if rc == NO_ERROR {
                let valid = (buf_bytes as usize).min(std::mem::size_of_val(buf.as_slice()));
                return Ok((buf, valid));
            }
            if rc == ERROR_INSUFFICIENT_BUFFER {
                size = buf_bytes.max(size);
                continue;
            }
            bail!("GetExtendedTcpTable falló (af={af}, err={rc})");
        }

        bail!("GetExtendedTcpTable superó el máximo de reintentos (af={af})")
    }

    fn tcp_table_rows<Row: Copy>(
        buf: &[u64],
        valid_bytes: usize,
        table_offset: usize,
    ) -> Result<Vec<Row>> {
        if buf.is_empty() || valid_bytes < std::mem::size_of::<u32>() {
            return Ok(Vec::new());
        }
        let max_bytes = valid_bytes.min(std::mem::size_of_val(buf));
        let base_ptr = buf.as_ptr().cast::<u8>();

        // SAFETY: `max_bytes >= size_of::<u32>()` y `buf` está alineado a 8 bytes (>= 4),
        // por lo que leer `dwNumEntries` al inicio del buffer es válido y alineado.
        let num_entries = unsafe { std::ptr::read(base_ptr.cast::<u32>()) } as usize;
        if num_entries == 0 {
            return Ok(Vec::new());
        }

        let row_bytes = num_entries
            .checked_mul(std::mem::size_of::<Row>())
            .context("overflow al dimensionar filas TCP")?;
        let end_offset = table_offset
            .checked_add(row_bytes)
            .context("overflow al calcular fin de tabla TCP")?;
        if end_offset > max_bytes {
            bail!("tabla TCP truncada: requiere {end_offset} bytes, disponibles {max_bytes}");
        }

        // SAFETY: `table_offset` es el desplazamiento del campo `table`, `end_offset <= max_bytes`
        // garantiza que los `num_entries` elementos caben dentro de `buf`, y comprobamos alineación.
        let rows_addr = unsafe { base_ptr.add(table_offset) };
        if !(rows_addr as usize).is_multiple_of(std::mem::align_of::<Row>()) {
            bail!("alineación inválida para fila TCP");
        }
        // SAFETY: puntero alineado, rango completo válido dentro de `buf` y `Row: Copy`.
        let rows = unsafe { std::slice::from_raw_parts(rows_addr.cast::<Row>(), num_entries) };
        Ok(rows.to_vec())
    }

    #[allow(clippy::too_many_arguments)]
    fn push_port_entry(
        port: u16,
        pid: u32,
        address: String,
        run_by_pid: &HashMap<u32, &DevRunInfo>,
        proc_cache: &mut HashMap<u32, Option<String>>,
        seen: &mut HashSet<(u16, u32, String)>,
        out: &mut Vec<LocalPort>,
    ) {
        if !(1024..=65535).contains(&port) {
            return;
        }
        if !seen.insert((port, pid, address.clone())) {
            return;
        }
        let process_name = proc_cache
            .entry(pid)
            .or_insert_with(|| resolve_process_name(pid))
            .clone();
        let run = run_by_pid.get(&pid).copied();
        out.push(LocalPort {
            port,
            pid,
            address,
            process_name,
            managed_run_id: run.map(|r| r.run_id),
            managed_task_id: run.map(|r| r.task_id.clone()),
            url: format!("http://localhost:{port}"),
        });
    }

    pub(super) fn list_local_ports_win(runs: &[DevRunInfo]) -> Result<Vec<LocalPort>> {
        let mut run_by_pid: HashMap<u32, &DevRunInfo> = HashMap::with_capacity(runs.len());
        for run in runs {
            run_by_pid.entry(run.pid).or_insert(run);
        }

        let mut proc_cache: HashMap<u32, Option<String>> = HashMap::new();
        let mut seen: HashSet<(u16, u32, String)> = HashSet::new();
        let mut out = Vec::new();

        let (v4_buf, v4_valid) = query_raw_tcp_table(AF_INET as u32)?;
        let v4_rows: Vec<MIB_TCPROW_OWNER_PID> = tcp_table_rows(
            &v4_buf,
            v4_valid,
            std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table),
        )?;
        for row in v4_rows {
            if row.dwState != MIB_TCP_STATE_LISTEN as u32 {
                continue;
            }
            let ip = Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes());
            if ip != Ipv4Addr::LOCALHOST && ip != Ipv4Addr::UNSPECIFIED {
                continue;
            }
            let port = u16::from_be(row.dwLocalPort as u16);
            push_port_entry(
                port,
                row.dwOwningPid,
                ip.to_string(),
                &run_by_pid,
                &mut proc_cache,
                &mut seen,
                &mut out,
            );
        }

        let (v6_buf, v6_valid) = query_raw_tcp_table(AF_INET6 as u32)?;
        let v6_rows: Vec<MIB_TCP6ROW_OWNER_PID> = tcp_table_rows(
            &v6_buf,
            v6_valid,
            std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
        )?;
        for row in v6_rows {
            if row.dwState != MIB_TCP_STATE_LISTEN as u32 {
                continue;
            }
            let ip = Ipv6Addr::from(row.ucLocalAddr);
            if ip != Ipv6Addr::LOCALHOST && ip != Ipv6Addr::UNSPECIFIED {
                continue;
            }
            let port = u16::from_be(row.dwLocalPort as u16);
            push_port_entry(
                port,
                row.dwOwningPid,
                ip.to_string(),
                &run_by_pid,
                &mut proc_cache,
                &mut seen,
                &mut out,
            );
        }

        out.sort_by(|a, b| {
            (a.managed_run_id.is_none(), a.port, a.pid, &a.address)
                .cmp(&(b.managed_run_id.is_none(), b.port, b.pid, &b.address))
        });
        Ok(out)
    }
}

/// Lista los puertos TCP locales en estado `LISTEN` (1024..=65535) cruzados con `runs`.
pub fn list_local_ports(runs: &[DevRunInfo]) -> Result<Vec<LocalPort>> {
    #[cfg(windows)]
    {
        win_ports::list_local_ports_win(runs)
    }
    #[cfg(not(windows))]
    {
        let _ = runs;
        Ok(Vec::new())
    }
}

// ============================================================================
// Tests unitarios
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(1);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let base = std::env::temp_dir().join(format!(
                "grove-dev-test-{}-{}-{}",
                name,
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).unwrap();
            Self { path: base }
        }

        fn write(&self, rel: &str, content: &str) {
            let p = self.path.join(rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, content).unwrap();
        }

        fn write_bytes(&self, rel: &str, bytes: &[u8]) {
            let p = self.path.join(rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, bytes).unwrap();
        }

        fn mkdir(&self, rel: &str) {
            std::fs::create_dir_all(self.path.join(rel)).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn inspect_node_scripts_manager_workspace_and_missing_deps() {
        let dir = TempDir::new("node");
        dir.write("pnpm-lock.yaml", "lockfileVersion: '9.0'\n");
        dir.write(
            "package.json",
            r#"{
                "name": "demo",
                "workspaces": ["apps/*"],
                "dependencies": { "solid-js": "^1.9.0" },
                "scripts": {
                    "dev": "vite",
                    "build:prod": "vite build",
                    "bad&cmd": "echo pwn",
                    "bad;semi": "echo pwn",
                    "bad|pipe": "echo pwn"
                }
            }"#,
        );

        let report = inspect(&dir.path).unwrap();
        assert!(report.stacks.contains(&"node".to_string()));
        let node = report.node.expect("debe detectar Node");
        assert_eq!(node.manager, "pnpm");
        assert_eq!(node.lockfiles, vec!["pnpm-lock.yaml".to_string()]);
        assert!(node.has_dependencies);
        assert!(node.missing_node_modules);
        assert!(node.is_workspace);
        assert_eq!(node.scripts, vec!["build:prod".to_string(), "dev".to_string()]);

        let task_ids: Vec<&str> = report.tasks.iter().map(|t| t.id.as_str()).collect();
        assert!(task_ids.contains(&"script:dev"));
        assert!(task_ids.contains(&"script:build:prod"));
        assert!(task_ids.contains(&"install"));
        assert!(!task_ids.iter().any(|id| id.contains("bad")));
    }

    #[test]
    fn inspect_node_package_manager_overrides_lockfile_and_detects_bun_deno() {
        let dir = TempDir::new("node-pm");
        dir.write("package-lock.json", "{}");
        dir.write(
            "package.json",
            r#"{
                "packageManager": "yarn@4.5.0",
                "scripts": { "test": "vitest" }
            }"#,
        );
        let r = inspect(&dir.path).unwrap();
        assert_eq!(r.node.unwrap().manager, "yarn");

        let deno_dir = TempDir::new("deno");
        deno_dir.write("deno.json", r#"{ "tasks": { "start": "deno run main.ts", "bad$": "x" } }"#);
        let dr = inspect(&deno_dir.path).unwrap();
        assert!(dr.stacks.contains(&"deno".to_string()));
        assert_eq!(dr.node.unwrap().manager, "deno");
        assert!(dr.tasks.iter().any(|t| t.id == "task:start"));
        assert!(!dr.tasks.iter().any(|t| t.id.contains("bad")));
    }

    #[cfg(unix)]
    #[test]
    fn inspect_detecta_makefile_y_scripts_ejecutables() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("make_sh");
        dir.write("Makefile", ".PHONY: up\nup: db\n\techo hi\nVAR := x\n%.o: %.c\ntest-auth:\n");
        dir.write("scripts/a.sh", "#!/bin/sh\n");
        dir.write("scripts/noexec.sh", "#!/bin/sh\n");
        std::fs::set_permissions(dir.path.join("scripts/a.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let ids: Vec<_> = inspect(&dir.path).unwrap().tasks.into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["make:up", "make:test-auth", "sh:a.sh"]);
    }

    #[test]
    fn inspect_rust_and_python() {
        let dir = TempDir::new("rust-py");
        dir.write(
            "Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"app\"\n",
        );
        dir.write("pyproject.toml", "[project]\nname = \"py\"\n");
        dir.write("uv.lock", "version = 1\n");

        let report = inspect(&dir.path).unwrap();
        assert!(report.stacks.contains(&"rust".to_string()));
        assert!(report.stacks.contains(&"python".to_string()));
        let rust = report.rust.unwrap();
        assert!(rust.has_bin);
        assert!(!rust.is_workspace);
        let task_ids: Vec<&str> = report.tasks.iter().map(|t| t.id.as_str()).collect();
        for expected in ["cargo:check", "cargo:test", "cargo:clippy", "cargo:build", "cargo:run", "uv:sync"] {
            assert!(task_ids.contains(&expected), "falta {expected}");
        }
        let py = report.python.unwrap();
        assert_eq!(py.manager, "uv");
        assert!(py.missing_venv);

        // Con .venv y sin bin en otro repo Rust
        let lib_dir = TempDir::new("rust-lib");
        lib_dir.write("Cargo.toml", "[workspace]\nmembers = []\n");
        lib_dir.write("requirements.txt", "pytest\n");
        lib_dir.mkdir(".venv");
        let lr = inspect(&lib_dir.path).unwrap();
        assert!(lr.rust.as_ref().unwrap().is_workspace);
        assert!(!lr.rust.as_ref().unwrap().has_bin);
        assert!(!lr.tasks.iter().any(|t| t.id == "cargo:run"));
        assert_eq!(lr.python.as_ref().unwrap().manager, "python");
        assert!(!lr.python.as_ref().unwrap().missing_venv);
    }

    #[test]
    fn env_parity_never_exposes_values_and_init_env_works() {
        let dir = TempDir::new("env");
        dir.write(
            ".env.example",
            "# Comentario\nDB_URL=postgres://example\nAPI_SECRET=\nexport PORT=3000\n",
        );
        let before = inspect(&dir.path).unwrap();
        assert!(!before.env.has_env);
        assert_eq!(before.env.template.as_deref(), Some(".env.example"));
        assert_eq!(
            before.env.missing_keys,
            vec!["DB_URL".to_string(), "API_SECRET".to_string(), "PORT".to_string()]
        );
        assert!(before.env.empty_keys.is_empty());

        let copied_from = init_env(&dir.path).unwrap();
        assert_eq!(copied_from, ".env.example");
        assert!(init_env(&dir.path).is_err(), "no debe sobrescribir .env existente");

        // Sobrescribimos .env con un secreto real para verificar cero exposición
        dir.write(
            ".env",
            "DB_URL=super_secret_password_123\nAPI_SECRET=\"\"\n",
        );
        let after = inspect(&dir.path).unwrap();
        assert!(after.env.has_env);
        assert_eq!(after.env.missing_keys, vec!["PORT".to_string()]);
        assert_eq!(after.env.empty_keys, vec!["API_SECRET".to_string()]);

        let serialized = serde_json::to_string(&after).unwrap();
        assert!(!serialized.contains("super_secret_password_123"));
        assert!(!serialized.contains("postgres://example"));
    }

    #[test]
    fn secrets_guard_detects_all_rules_and_excludes_safe_files_and_binaries() {
        assert!(is_sensitive_path(".env"));
        assert!(is_sensitive_path("apps/web/.env.production"));
        assert!(!is_sensitive_path(".env.example"));
        assert!(!is_sensitive_path(".env.sample"));
        assert!(!is_sensitive_path(".env.template"));
        assert!(!is_sensitive_path(".env.dist"));
        assert!(is_sensitive_path("certs/server.pem"));
        assert!(is_sensitive_path("certs/priv.key"));
        assert!(is_sensitive_path("cert.p12"));
        assert!(is_sensitive_path("cert.pfx"));
        assert!(is_sensitive_path("app.keystore"));
        assert!(is_sensitive_path("app.jks"));
        assert!(is_sensitive_path(".ssh/id_rsa"));
        assert!(is_sensitive_path(".ssh/id_ed25519_work"));
        assert!(is_sensitive_path("keys/my-firebase-adminsdk-123.json"));
        assert!(is_sensitive_path("credentials.json"));
        assert!(!is_sensitive_path("../.env"));

        let dir = TempDir::new("secrets");
        let aws = ["AKIA", "1234567890ABCDEF"].concat();
        let ghp = ["ghp_", &"a1B2c3D4e5".repeat(3)].concat();
        let pat = ["github_pat_", &"x9Y8z7W6v5_".repeat(2)].concat();
        let stripe = ["sk_live_", "0123456789abcdefABCDEF12"].concat();
        let slack = ["xoxb-", "1234567890-abcdef"].concat();
        let gapi = ["AIza", "SyA1234567890_-abcdefghijklmnopqrst"].concat();
        let pem_begin = ["-----BEGIN ", "RSA PRIVATE KEY-----"].concat();

        dir.write(".env", "SECRET=1\n");
        dir.write(".env.example", "SECRET=placeholder\n");
        dir.write(
            "src/leaks.txt",
            &format!(
                "aws={aws}\nghp={ghp}\npat={pat}\nstripe={stripe}\nslack={slack}\ngapi={gapi}\n{{\"type\": \"service_account\"}}\n{pem_begin}\n"
            ),
        );
        dir.write_bytes(
            "assets/bin.dat",
            format!("bin\0{aws}\n").as_bytes(),
        );
        dir.write("node_modules/pkg/leaks.txt", &format!("{aws}\n"));
        dir.write("target/debug/leaks.txt", &format!("{aws}\n"));

        let files = vec![
            ".env".to_string(),
            ".env.example".to_string(),
            "src/leaks.txt".to_string(),
            "assets/bin.dat".to_string(),
            "node_modules/pkg/leaks.txt".to_string(),
            "target/debug/leaks.txt".to_string(),
        ];

        let findings = scan_secrets(&dir.path, &files).unwrap();
        let rules: Vec<&str> = findings.iter().map(|f| f.rule.as_str()).collect();
        assert!(rules.contains(&"sensitive-file"));
        assert!(rules.contains(&"aws-access-key"));
        assert!(rules.contains(&"github-token"));
        assert!(rules.contains(&"stripe-live-secret"));
        assert!(rules.contains(&"slack-token"));
        assert!(rules.contains(&"google-api-key"));
        assert!(rules.contains(&"google-service-account"));
        assert!(rules.contains(&"private-key-pem"));

        // .env.example, binario con NUL, node_modules y target deben ser excluidos
        assert!(!findings.iter().any(|f| f.path == ".env.example"));
        assert!(!findings.iter().any(|f| f.path == "assets/bin.dat"));
        assert!(!findings.iter().any(|f| f.path.starts_with("node_modules/")));
        assert!(!findings.iter().any(|f| f.path.starts_with("target/")));

        // Jamás expone el secreto en el hallazgo
        let dump = serde_json::to_string(&findings).unwrap();
        assert!(!dump.contains(&aws));
        assert!(!dump.contains(&ghp));
        assert!(!dump.contains(&stripe));
        assert!(!dump.contains(&slack));
        assert!(!dump.contains(&gapi));

        // Rechaza traversal
        assert!(scan_secrets(&dir.path, &["../secret.txt".to_string()]).is_err());
    }

    #[test]
    fn ansi_and_url_helpers_work() {
        let dirty = "\x1b[32mReady\x1b[0m \x1b]0;Title\x07http://localhost:5173/ http://127.0.0.1:8080 http://localhost:80";
        let clean = strip_ansi(dirty);
        assert_eq!(clean, "Ready http://localhost:5173/ http://127.0.0.1:8080 http://localhost:80");
        let urls = extract_local_urls(&clean);
        assert_eq!(
            urls,
            vec![
                "http://localhost:5173".to_string(),
                "http://127.0.0.1:8080".to_string()
            ]
        );
    }

    #[test]
    fn runner_executes_captures_output_urls_and_stops_waiting_process() {
        let dir = TempDir::new("runner");
        dir.write(
            "Cargo.toml",
            "[package]\nname = \"runner_probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        dir.write(
            "src/main.rs",
            r#"
use std::io::Write;
fn main() {
    println!("\x1b[32mServer listening on http://localhost:5173/\x1b[0m");
    let _ = std::io::stdout().flush();
    std::thread::sleep(std::time::Duration::from_secs(30));
}
"#,
        );

        let (out_tx, out_rx) = mpsc::channel::<DevOutputEvent>();
        let (exit_tx, exit_rx) = mpsc::channel::<DevExitEvent>();

        let runner = DevRunner::with_hooks(DevHooks {
            on_output: Arc::new(move |ev| {
                let _ = out_tx.send(ev);
            }),
            on_exit: Arc::new(move |ev| {
                let _ = exit_tx.send(ev);
            }),
        });

        // Comando no autorizado debe fallar
        assert!(runner.start_task(&dir.path, "rm -rf /").is_err());

        let info = runner.start_task(&dir.path, "cargo:run").unwrap();
        assert!(info.pid > 0);
        assert_eq!(info.task_id, "cargo:run");
        assert!(!runner.list_runs().is_empty());

        let mut saw_url = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            match out_rx.recv_timeout(remaining) {
                Ok(ev) => {
                    assert!(!ev.chunk.contains('\x1b'));
                    if ev.urls.contains(&"http://localhost:5173".to_string()) {
                        saw_url = true;
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        assert!(saw_url, "debe detectar URL localhost:5173 desde stdout");

        let runs = runner.runs_for_worktree(&dir.path).unwrap();
        assert_eq!(runs.len(), 1);
        assert!(runs[0].urls.contains(&"http://localhost:5173".to_string()));

        runner.stop_task(info.run_id).unwrap();
        assert!(runner.list_runs().is_empty());

        let exit_ev = exit_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("debe emitir DevExitEvent al detener");
        assert_eq!(exit_ev.run_id, info.run_id);
        assert!(!exit_ev.success);
    }

    #[test]
    fn list_local_ports_detects_bound_loopback_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let my_pid = std::process::id();

        let ports = list_local_ports(&[]).unwrap();

        #[cfg(windows)]
        {
            let found = ports
                .iter()
                .find(|p| p.port == port && p.pid == my_pid && p.address == "127.0.0.1")
                .expect("debe detectar el puerto y PID del TcpListener local");
            assert_eq!(found.url, format!("http://localhost:{port}"));
            assert!(found.process_name.is_some());
            assert_eq!(found.managed_run_id, None);
            assert_eq!(found.managed_task_id, None);

            let mut seen = std::collections::HashSet::new();
            for entry in &ports {
                assert!((1024..=65535).contains(&entry.port));
                assert!(matches!(
                    entry.address.as_str(),
                    "127.0.0.1" | "0.0.0.0" | "::1" | "::"
                ));
                assert!(seen.insert((entry.port, entry.pid, entry.address.clone())));
            }

            let synthetic_run = DevRunInfo {
                run_id: 99,
                task_id: "script:dev".to_string(),
                label: "npm run dev".to_string(),
                worktree: ".".to_string(),
                pid: my_pid,
                started_at: 0,
                urls: Vec::new(),
            };
            let matched = list_local_ports(&[synthetic_run]).unwrap();
            let first = matched.first().expect("debe tener al menos nuestro puerto");
            assert_eq!(first.managed_run_id, Some(99));
            assert_eq!(first.managed_task_id.as_deref(), Some("script:dev"));
            assert!(matched.iter().any(|p| p.port == port && p.managed_run_id == Some(99)));

            let runner = DevRunner::new();
            let dir = TempDir::new("ports-wt");
            assert!(runner.local_ports(None).unwrap().iter().any(|p| p.port == port && p.pid == my_pid));
            assert!(runner.local_ports(Some(&dir.path)).unwrap().iter().any(|p| p.port == port && p.pid == my_pid));
        }

        #[cfg(not(windows))]
        {
            let _ = (port, my_pid);
            assert!(ports.is_empty());
        }

        drop(listener);
    }
}
