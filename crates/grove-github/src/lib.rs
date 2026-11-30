//! GitHub: login OAuth (device flow, sin secreto en el binario) y consulta de usuario.
//! El token vive en el llavero del sistema, nunca en disco plano.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

const API: &str = "https://api.github.com";
const HOST: &str = "https://github.com";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval: u32,
    pub expires_in: u32,
}

#[derive(Debug, PartialEq)]
pub enum Poll {
    Pending,
    SlowDown,
    Done(Session),
}

/// Lo que se guarda en el llavero. `refresh`/`expires_at` solo existen si la app de GitHub tiene tokens con expiración.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    pub access: String,
    pub refresh: Option<String>,
    pub expires_at: Option<u64>,
    pub client_id: String,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn session_from(r: &serde_json::Value, client_id: &str) -> Option<Session> {
    Some(Session {
        access: r["access_token"].as_str()?.into(),
        refresh: r["refresh_token"].as_str().map(Into::into),
        expires_at: r["expires_in"].as_u64().map(|e| now() + e),
        client_id: client_id.into(),
    })
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct User {
    pub login: String,
    pub avatar_url: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into()
}

pub fn device_start(client_id: &str) -> Result<DeviceCode> {
    let r = agent()
        .post(format!("{HOST}/login/device/code"))
        .header("Accept", "application/json")
        .send_form([("client_id", client_id), ("scope", "repo read:user workflow")])
        .context("sin conexión con GitHub")?
        .body_mut()
        .read_json::<serde_json::Value>()?;
    if let Some(e) = r["error_description"].as_str().or(r["error"].as_str()) {
        bail!("{e}");
    }
    Ok(serde_json::from_value(r)?)
}

pub fn device_poll(client_id: &str, device_code: &str) -> Result<Poll> {
    let r = agent()
        .post(format!("{HOST}/login/oauth/access_token"))
        .header("Accept", "application/json")
        .send_form([
            ("client_id", client_id),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])?
        .body_mut()
        .read_json::<serde_json::Value>()?;
    parse_poll(&r, client_id)
}

fn parse_poll(r: &serde_json::Value, client_id: &str) -> Result<Poll> {
    if let Some(s) = session_from(r, client_id) {
        return Ok(Poll::Done(s));
    }
    match r["error"].as_str() {
        Some("authorization_pending") => Ok(Poll::Pending),
        Some("slow_down") => Ok(Poll::SlowDown),
        Some("expired_token") => bail!("el código expiró, inicia sesión otra vez"),
        Some("access_denied") => bail!("autorización rechazada"),
        Some(e) => bail!("{e}"),
        None => bail!("respuesta inesperada de GitHub"),
    }
}

pub fn user(token: &str) -> Result<User> {
    let mut r = agent()
        .get(format!("{API}/user"))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "grove")
        .call()?;
    if r.status() == 401 {
        bail!("token inválido o revocado");
    }
    Ok(r.body_mut().read_json()?)
}

pub enum Avatar {
    Url(String),
    /// El commit existe pero su autor no está vinculado a una cuenta de GitHub.
    NoAccount,
    /// GitHub no conoce ese sha (commit local sin publicar): probar con otro del mismo autor.
    Missing,
}

/// Foto del autor de un commit según GitHub (login real, sin enviar correos).
pub fn commit_avatar(token: &str, owner: &str, repo: &str, sha: &str) -> Result<Avatar> {
    if sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("sha no válido");
    }
    let mut r = agent()
        .get(format!("{API}/repos/{owner}/{repo}/commits/{sha}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "grove")
        .call()?;
    match r.status().as_u16() {
        200 => {}
        422 => return Ok(Avatar::Missing), // "No commit found for SHA": aún no está en GitHub
        404 | 403 => bail!("GitHub no deja leer {owner}/{repo} con esta sesión: tu cuenta no tiene acceso al repo, o su organización exige aprobar la OAuth App"),
        c => bail!("GitHub respondió {c} al pedir la foto del autor"),
    }
    let v: serde_json::Value = r.body_mut().read_json()?;
    Ok(v["author"]["avatar_url"].as_str().map_or(Avatar::NoAccount, |u| Avatar::Url(u.into())))
}

/// ¿Es privado el repo? Con token, el campo `private` de la API. Sin token, GitHub responde 404 a los
/// privados, y no se puede distinguir de "no existe": solo se afirma `Some(false)` si la API contesta 200.
pub fn repo_private(token: Option<&str>, owner: &str, repo: &str) -> Option<bool> {
    let mut req = agent().get(format!("{API}/repos/{owner}/{repo}")).header("User-Agent", "grove");
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let mut r = req.call().ok()?;
    if r.status().as_u16() != 200 {
        return None;
    }
    let v: serde_json::Value = r.body_mut().read_json().ok()?;
    v["private"].as_bool()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RepoInfo {
    pub full_name: String,
    pub name: String,
    pub private: bool,
    pub clone_url: String,
}

/// Repos a los que tienes acceso (propios, colaborador y de organizaciones), recientes primero.
/// Limitación: tope de 300 repos (3 páginas); habría que filtrar en el servidor para cuentas con más.
pub fn list_repos(token: &str) -> Result<Vec<RepoInfo>> {
    let mut out = Vec::new();
    for page in 1..=3 {
        let mut r = agent()
            .get(format!("{API}/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member&page={page}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "grove")
            .call()?;
        if !r.status().is_success() {
            bail!("GitHub respondió {} al listar tus repositorios", r.status().as_u16());
        }
        let v: Vec<RepoInfo> = r.body_mut().read_json()?;
        let n = v.len();
        out.extend(v);
        if n < 100 {
            break;
        }
    }
    Ok(out)
}

// ---- Pull Requests ----

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Pr {
    pub number: u32,
    pub title: String,
    pub author: String,
    pub avatar_url: String,
    pub head: String,
    pub base: String,
    pub draft: bool,
    /// "open" | "closed" | "merged"
    pub state: String,
    pub updated_at: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PrFile {
    pub path: String,
    /// "added" | "removed" | "modified" | "renamed"...
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    /// Hunks del diff; `None` en binarios o diffs enormes.
    pub patch: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PrDetail {
    pub pr: Pr,
    pub body: String,
    /// `None` mientras GitHub aún lo calcula.
    pub mergeable: Option<bool>,
    pub mergeable_state: String,
    pub commits: u32,
    pub head_sha: String,
    pub files: Vec<PrFile>,
}

/// Llamada JSON a la API. Los errores devuelven el `message` de GitHub (más el primer detalle), que es legible.
fn api(method: &str, token: &str, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value> {
    let url = format!("{API}{path}");
    let a = agent();
    let auth = format!("Bearer {token}");
    macro_rules! h {
        ($r:expr) => {
            $r.header("Authorization", &auth).header("User-Agent", "grove").header("Accept", "application/vnd.github+json")
        };
    }
    let mut r = match (method, body) {
        ("GET", _) => h!(a.get(&url)).call(),
        ("POST", Some(b)) => h!(a.post(&url)).send_json(b),
        ("POST", None) => h!(a.post(&url)).send_empty(),
        ("PUT", Some(b)) => h!(a.put(&url)).send_json(b),
        ("PATCH", Some(b)) => h!(a.patch(&url)).send_json(b),
        _ => bail!("llamada a la API no válida"),
    }
    .context("sin conexión con GitHub")?;
    let status = r.status();
    let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
    if !status.is_success() {
        let m = v["message"].as_str().unwrap_or("error de GitHub");
        let d = v["errors"][0]["message"].as_str().map(|d| format!(": {d}")).unwrap_or_default();
        bail!("GitHub ({}): {m}{d}", status.as_u16());
    }
    Ok(v)
}

fn parse_pr(v: &serde_json::Value) -> Pr {
    let s = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    let merged = !v["merged_at"].is_null();
    Pr {
        number: v["number"].as_u64().unwrap_or(0) as u32,
        title: s(&v["title"]),
        author: s(&v["user"]["login"]),
        avatar_url: s(&v["user"]["avatar_url"]),
        head: s(&v["head"]["ref"]),
        base: s(&v["base"]["ref"]),
        draft: v["draft"].as_bool().unwrap_or(false),
        state: if merged { "merged".into() } else { s(&v["state"]) },
        updated_at: s(&v["updated_at"]),
        url: s(&v["html_url"]),
    }
}

/// `state`: "open" | "closed" | "all".
pub fn pr_list(token: &str, owner: &str, repo: &str, state: &str) -> Result<Vec<Pr>> {
    if !["open", "closed", "all"].contains(&state) {
        bail!("estado no válido");
    }
    let v = api("GET", token, &format!("/repos/{owner}/{repo}/pulls?state={state}&per_page=50&sort=updated&direction=desc"), None)?;
    Ok(v.as_array().map(|a| a.iter().map(parse_pr).collect()).unwrap_or_default())
}

pub fn pr_detail(token: &str, owner: &str, repo: &str, number: u32) -> Result<PrDetail> {
    let v = api("GET", token, &format!("/repos/{owner}/{repo}/pulls/{number}"), None)?;
    let f = api("GET", token, &format!("/repos/{owner}/{repo}/pulls/{number}/files?per_page=100"), None)?;
    let files = f
        .as_array()
        .map(|a| {
            a.iter()
                .map(|x| PrFile {
                    path: x["filename"].as_str().unwrap_or_default().into(),
                    status: x["status"].as_str().unwrap_or("modified").into(),
                    additions: x["additions"].as_u64().unwrap_or(0) as u32,
                    deletions: x["deletions"].as_u64().unwrap_or(0) as u32,
                    patch: x["patch"].as_str().map(Into::into),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(PrDetail {
        pr: parse_pr(&v),
        body: v["body"].as_str().unwrap_or_default().into(),
        mergeable: v["mergeable"].as_bool(),
        mergeable_state: v["mergeable_state"].as_str().unwrap_or("unknown").into(),
        commits: v["commits"].as_u64().unwrap_or(0) as u32,
        head_sha: v["head"]["sha"].as_str().unwrap_or_default().into(),
        files,
    })
}

pub struct NewPr<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub head: &'a str,
    pub base: &'a str,
    pub draft: bool,
}

pub fn pr_create(token: &str, owner: &str, repo: &str, n: &NewPr) -> Result<Pr> {
    let NewPr { title, body, head, base, draft } = *n;
    if title.trim().is_empty() {
        bail!("el título no puede estar vacío");
    }
    let v = api(
        "POST",
        token,
        &format!("/repos/{owner}/{repo}/pulls"),
        Some(serde_json::json!({ "title": title.trim(), "body": body, "head": head, "base": base, "draft": draft })),
    )?;
    Ok(parse_pr(&v))
}

/// `method`: "merge" | "squash" | "rebase".
pub fn pr_merge(token: &str, owner: &str, repo: &str, number: u32, method: &str) -> Result<()> {
    if !["merge", "squash", "rebase"].contains(&method) {
        bail!("método de fusión no válido");
    }
    api("PUT", token, &format!("/repos/{owner}/{repo}/pulls/{number}/merge"), Some(serde_json::json!({ "merge_method": method }))).map(drop)
}

pub fn pr_close(token: &str, owner: &str, repo: &str, number: u32) -> Result<()> {
    api("PATCH", token, &format!("/repos/{owner}/{repo}/pulls/{number}"), Some(serde_json::json!({ "state": "closed" }))).map(drop)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Check {
    pub name: String,
    /// "success" | "failure" | "pending" | "neutral"
    pub state: String,
    pub url: String,
}

fn check_state(status: &str, conclusion: Option<&str>) -> &'static str {
    if status != "completed" {
        return "pending";
    }
    match conclusion {
        Some("success") => "success",
        Some("failure" | "timed_out" | "cancelled" | "action_required" | "startup_failure") => "failure",
        _ => "neutral",
    }
}

/// Checks de CI de un commit (GitHub Actions y apps de checks).
pub fn pr_checks(token: &str, owner: &str, repo: &str, sha: &str) -> Result<Vec<Check>> {
    if !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("sha no válido");
    }
    let v = api("GET", token, &format!("/repos/{owner}/{repo}/commits/{sha}/check-runs?per_page=100"), None)?;
    Ok(v["check_runs"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| Check {
                    name: c["name"].as_str().unwrap_or_default().into(),
                    state: check_state(c["status"].as_str().unwrap_or(""), c["conclusion"].as_str()).into(),
                    url: c["html_url"].as_str().unwrap_or_default().into(),
                })
                .collect()
        })
        .unwrap_or_default())
}

fn failed_run_ids_from(v: &serde_json::Value) -> Vec<u64> {
    v["workflow_runs"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .filter(|run| {
                    matches!(
                        run["conclusion"].as_str(),
                        Some("failure" | "timed_out" | "cancelled" | "startup_failure")
                    )
                })
                .filter_map(|run| run["id"].as_u64())
                .collect()
        })
        .unwrap_or_default()
}

/// Re-lanza los jobs fallidos de los workflow runs de GitHub Actions asociados a `sha`.
pub fn rerun_failed_runs(token: &str, owner: &str, repo: &str, sha: &str) -> Result<u32> {
    if sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("sha no válido");
    }
    let v = api(
        "GET",
        token,
        &format!("/repos/{owner}/{repo}/actions/runs?head_sha={sha}&per_page=20"),
        None,
    )?;
    let run_ids = failed_run_ids_from(&v);
    let mut rerun_count: u32 = 0;
    for run_id in run_ids {
        api(
            "POST",
            token,
            &format!("/repos/{owner}/{repo}/actions/runs/{run_id}/rerun-failed-jobs"),
            None,
        )?;
        rerun_count = rerun_count.saturating_add(1);
    }
    Ok(rerun_count)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Comment {
    pub author: String,
    pub avatar_url: String,
    pub body: String,
    pub created_at: String,
}

pub fn pr_comments(token: &str, owner: &str, repo: &str, number: u32) -> Result<Vec<Comment>> {
    let v = api("GET", token, &format!("/repos/{owner}/{repo}/issues/{number}/comments?per_page=100"), None)?;
    Ok(v.as_array().map(|a| a.iter().map(parse_comment).collect()).unwrap_or_default())
}

fn parse_comment(c: &serde_json::Value) -> Comment {
    let s = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    Comment { author: s(&c["user"]["login"]), avatar_url: s(&c["user"]["avatar_url"]), body: s(&c["body"]), created_at: s(&c["created_at"]) }
}

pub fn pr_comment(token: &str, owner: &str, repo: &str, number: u32, body: &str) -> Result<Comment> {
    if body.trim().is_empty() {
        bail!("el comentario no puede estar vacío");
    }
    let v = api("POST", token, &format!("/repos/{owner}/{repo}/issues/{number}/comments"), Some(serde_json::json!({ "body": body })))?;
    Ok(parse_comment(&v))
}

/// Crea un repo en tu cuenta y devuelve (full_name, clone_url).
/// Limitación: solo cuenta personal, no organizaciones.
pub fn create_repo(token: &str, name: &str, description: &str, private: bool) -> Result<(String, String)> {
    let v = api("POST", token, "/user/repos", Some(serde_json::json!({ "name": name.trim(), "description": description, "private": private })))?;
    Ok((v["full_name"].as_str().unwrap_or_default().into(), v["clone_url"].as_str().unwrap_or_default().into()))
}

/// Rama por defecto del repo (base habitual de un PR).
pub fn default_branch(token: &str, owner: &str, repo: &str) -> Result<String> {
    let v = api("GET", token, &format!("/repos/{owner}/{repo}"), None)?;
    Ok(v["default_branch"].as_str().unwrap_or("main").into())
}

fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("grove", "github.com")?)
}

// Caché en memoria: el token se pide en cada fetch/push/PR y el llavero de macOS puede tardar segundos en frío.
// `None` = aún no leído; `Some(None)` = no hay sesión.
static TOKEN: std::sync::Mutex<Option<Option<Session>>> = std::sync::Mutex::new(None);

pub fn save_session(s: &Session) -> Result<()> {
    entry()?.set_password(&serde_json::to_string(s)?)?;
    *TOKEN.lock().unwrap() = Some(Some(s.clone()));
    Ok(())
}

/// Renueva con el refresh token. GitHub lo rota: el nuevo refresh token reemplaza al anterior y hay que guardarlo.
fn refresh(s: &Session, refresh_token: &str) -> Result<Session> {
    let r = agent()
        .post(format!("{HOST}/login/oauth/access_token"))
        .header("Accept", "application/json")
        .send_form([("client_id", s.client_id.as_str()), ("grant_type", "refresh_token"), ("refresh_token", refresh_token)])
        .context("sin conexión con GitHub")?
        .body_mut()
        .read_json::<serde_json::Value>()?;
    match session_from(&r, &s.client_id) {
        Some(n) => Ok(n),
        None => bail!("sesión expirada: {}", r["error"].as_str().unwrap_or("respuesta inesperada")),
    }
}

/// El lock se mantiene durante la lectura y la renovación: los pedidos simultáneos esperan una sola vez.
pub fn load_token() -> Option<String> {
    let mut c = TOKEN.lock().unwrap();
    if c.is_none() {
        match entry().ok()?.get_password() {
            // Un valor que no es JSON es un token de versiones anteriores: sin expiración conocida.
            Ok(t) => *c = Some(Some(serde_json::from_str(&t).unwrap_or(Session { access: t, refresh: None, expires_at: None, client_id: String::new() }))),
            Err(keyring::Error::NoEntry) => *c = Some(None),
            Err(_) => return None, // llavero bloqueado o permiso denegado: se reintenta en la próxima llamada
        }
    }
    let s = c.clone().flatten()?;
    if let (Some(exp), Some(rt)) = (s.expires_at, s.refresh.as_deref()) {
        if exp <= now() + 60 {
            match refresh(&s, rt) {
                Ok(n) => {
                    let _ = entry().and_then(|e| Ok(e.set_password(&serde_json::to_string(&n)?)?));
                    *c = Some(Some(n.clone()));
                    return Some(n.access);
                }
                // Sin red se devuelve el token vencido y se reintenta luego; un rechazo real cierra la sesión.
                Err(e) if e.to_string().starts_with("sesión expirada") => {
                    let _ = entry().map(|e| e.delete_credential());
                    *c = Some(None);
                    return None;
                }
                Err(_) => {}
            }
        }
    }
    Some(s.access)
}

pub fn logout() -> Result<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {
            *TOKEN.lock().unwrap() = Some(None);
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pr_parsing() {
        let v = json!({"number":7,"title":"t","user":{"login":"u","avatar_url":"a"},"head":{"ref":"h"},"base":{"ref":"main"},
            "draft":true,"state":"closed","merged_at":"2026-01-01T00:00:00Z","updated_at":"x","html_url":"https://github.com/o/r/pull/7"});
        let p = parse_pr(&v);
        assert_eq!((p.number, p.author.as_str(), p.head.as_str(), p.state.as_str(), p.draft), (7, "u", "h", "merged", true));
        assert!(pr_list("t", "o", "r", "x; y").is_err());
        assert!(pr_merge("t", "o", "r", 1, "yolo").is_err());
        assert!(pr_create("t", "o", "r", &NewPr { title: "  ", body: "", head: "h", base: "b", draft: false }).is_err());
    }

    #[test]
    fn checks_and_comments() {
        assert_eq!(check_state("in_progress", None), "pending");
        assert_eq!(check_state("completed", Some("success")), "success");
        assert_eq!(check_state("completed", Some("timed_out")), "failure");
        assert_eq!(check_state("completed", Some("skipped")), "neutral");
        assert!(pr_checks("t", "o", "r", "x; rm").is_err());
        assert!(pr_comment("t", "o", "r", 1, " ").is_err());
        let c = parse_comment(&json!({"user":{"login":"u","avatar_url":"a"},"body":"hola","created_at":"d"}));
        assert_eq!((c.author.as_str(), c.body.as_str()), ("u", "hola"));
    }

    #[test]
    fn poll_states() {
        assert_eq!(parse_poll(&json!({"error":"authorization_pending"}), "c").unwrap(), Poll::Pending);
        assert_eq!(parse_poll(&json!({"error":"slow_down"}), "c").unwrap(), Poll::SlowDown);
        assert_eq!(parse_poll(&json!({"access_token":"t","refresh_token":"r","expires_in":10}), "c").unwrap(), Poll::Done(Session { access: "t".into(), refresh: Some("r".into()), expires_at: Some(now() + 10), client_id: "c".into() }));
        assert!(parse_poll(&json!({"error":"expired_token"}), "c").is_err());
        assert!(parse_poll(&json!({"error":"access_denied"}), "c").is_err());
    }

    #[test]
    fn failed_runs_extraction_and_sha_validation() {
        let payload = json!({
            "workflow_runs": [
                { "id": 101, "conclusion": "success" },
                { "id": 102, "conclusion": "failure" },
                { "id": 103, "conclusion": "timed_out" },
                { "id": 104, "conclusion": "cancelled" },
                { "id": 105, "conclusion": "startup_failure" },
                { "id": 106, "conclusion": "skipped" },
                { "id": 107, "conclusion": null }
            ]
        });
        assert_eq!(failed_run_ids_from(&payload), vec![102, 103, 104, 105]);
        assert_eq!(failed_run_ids_from(&json!({})), Vec::<u64>::new());

        assert!(rerun_failed_runs("t", "o", "r", "").is_err());
        assert!(rerun_failed_runs("t", "o", "r", "deadbeef; rm -rf").is_err());
        assert!(rerun_failed_runs("t", "o", "r", "not-hex!").is_err());
    }
}
