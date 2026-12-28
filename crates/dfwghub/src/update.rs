//! Mise à jour intégrée : interroge la dernière release GitHub du dépôt
//! configuré, télécharge l'exécutable portable et remplace DFWGHub sur place.
//!
//! Windows uniquement (WinHTTP) ; ailleurs, la vérification renvoie une erreur
//! explicite. Aucune signature n'est vérifiée : l'exécutable provient de la
//! release GitHub du dépôt configuré et HTTPS protège le transport.

use std::cmp::Ordering as CmpOrdering;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;

/// Dépôt GitHub (« propriétaire/dépôt ») publiant les releases, utilisé quand
/// `update_repo` n'est pas défini dans la configuration. Vide : non configuré.
pub const DEFAULT_UPDATE_REPO: &str = "";
/// Variable d'environnement prioritaire sur `DEFAULT_UPDATE_REPO`.
pub const UPDATE_REPO_ENV: &str = "DFWGHUB_UPDATE_REPO";
/// Identifiant de build injecté par la CI (ex. « 0.1.0-build.12 ») ; vide pour
/// une compilation locale.
pub const BUILD_ID: &str = match option_env!("DFWGHUB_BUILD_ID") {
    Some(id) => id,
    None => "",
};

/// Taille minimale plausible d'un exécutable DFWGHub (garde-fou de téléchargement).
const MIN_EXE_SIZE: u64 = 4 * 1024 * 1024;
const USER_AGENT: &str = "DFWGHub";
const API_BASE: &str = "https://api.github.com/repos";

/// Release distante retenue par la vérification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Étiquette brute de la release (ex. « v0.1.0-build.12 »).
    pub tag: String,
    /// Version sans le « v » initial (ex. « 0.1.0-build.12 »).
    pub version: String,
    pub notes: String,
    pub page_url: String,
    pub asset_url: String,
    pub asset_name: String,
    pub asset_size: u64,
    pub published_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Pas encore vérifié.
    Idle,
    /// Aucun dépôt GitHub configuré.
    NotConfigured,
    Checking,
    UpToDate { latest: String },
    Available(ReleaseInfo),
    Downloading { version: String, received: u64, total: u64 },
    /// Nouvelle version en place ; l'interface va quitter pour redémarrer.
    Ready { version: String },
    /// Le nouvel exécutable a été lancé : l'interface doit quitter.
    Restarting,
    Error { message: String },
}

static STATUS: Mutex<UpdateStatus> = Mutex::new(UpdateStatus::Idle);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Dernier état connu de la mise à jour (lu par l'interface toutes les 250 ms).
pub fn status() -> UpdateStatus {
    STATUS.lock().map(|slot| slot.clone()).unwrap_or(UpdateStatus::Idle)
}

fn set_status(status: UpdateStatus) {
    if let Ok(mut slot) = STATUS.lock() {
        *slot = status;
    }
}

fn error(message: impl Into<String>) -> UpdateStatus {
    UpdateStatus::Error { message: message.into() }
}

/// Version compilée, lisible : identifiant de build CI ou version locale.
pub fn version_label() -> String {
    if BUILD_ID.is_empty() {
        format!("{} (build local)", env!("CARGO_PKG_VERSION"))
    } else {
        BUILD_ID.to_string()
    }
}

fn current_build_id() -> &'static str {
    if BUILD_ID.is_empty() {
        env!("CARGO_PKG_VERSION")
    } else {
        BUILD_ID
    }
}

/// Normalise une saisie en « propriétaire/dépôt » GitHub. Accepte aussi une
/// URL `https://github.com/propriétaire/dépôt...`. Renvoie `None` si invalide.
pub fn normalize_repo(input: &str) -> Option<String> {
    let mut text = input.trim();
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "https://www.github.com/",
        "github.com/",
    ] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest;
            break;
        }
    }
    let text = text.trim_matches('/');
    let mut parts = text.split('/');
    let owner = parts.next()?.trim();
    let name = parts
        .next()?
        .trim()
        .trim_end_matches(".git")
        .trim_end_matches('/');
    let valid = |part: &str| {
        !part.is_empty()
            && part.len() <= 64
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !valid(owner) || !valid(name) {
        return None;
    }
    Some(format!("{owner}/{name}"))
}

/// Dépôt effectif : configuration, puis variable d'environnement, puis constante.
pub fn resolve_repo(configured: Option<&str>) -> Option<String> {
    if let Some(repo) = configured.and_then(normalize_repo) {
        return Some(repo);
    }
    if let Ok(env) = std::env::var(UPDATE_REPO_ENV) {
        if let Some(repo) = normalize_repo(&env) {
            return Some(repo);
        }
    }
    normalize_repo(DEFAULT_UPDATE_REPO)
}

/// Découpe « v0.1.0-build.12 » en ((0, 1, 0), Some(12)).
fn parse_build_id(text: &str) -> (Vec<u64>, Option<u64>) {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let (version, build) = match text.split_once("-build.") {
        Some((version, number)) => (version, number.trim().parse::<u64>().ok()),
        None => (text, None),
    };
    let parts = version
        .split('.')
        .map(|part| part.trim().parse::<u64>().unwrap_or(0))
        .collect();
    (parts, build)
}

/// Vrai si la release distante est plus récente que le build courant. Une
/// release plus ancienne (ou identique) n'est jamais proposée : pas de retour
/// en arrière accidentel.
pub fn is_newer(remote_tag: &str, current: &str) -> bool {
    let (remote_version, remote_build) = parse_build_id(remote_tag);
    let (current_version, current_build) = parse_build_id(current);
    match remote_version.cmp(&current_version) {
        CmpOrdering::Greater => true,
        CmpOrdering::Less => false,
        CmpOrdering::Equal => match (remote_build, current_build) {
            (None, None) => false,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(remote), Some(local)) => remote > local,
        },
    }
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn pick_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    assets.iter().find(|asset| {
        let name = asset.name.to_ascii_lowercase();
        name.starts_with("dfwghub-") && name.ends_with("-portable.exe") && !name.contains("setup")
    })
}

/// Analyse la réponse JSON de l'API « dernière release » et décide de l'état.
fn interpret_release(repo: &str, body: &[u8], current: &str) -> UpdateStatus {
    let release: GithubRelease = match serde_json::from_slice(body) {
        Ok(release) => release,
        Err(err) => return error(format!("réponse GitHub illisible : {err}")),
    };
    if release.tag_name.trim().is_empty() || release.draft {
        return error(format!("le dépôt « {repo} » n'a pas de release publiée."));
    }
    if !is_newer(&release.tag_name, current) {
        return UpdateStatus::UpToDate { latest: release.tag_name };
    }
    let Some(asset) = pick_asset(&release.assets) else {
        return error(format!(
            "la release {} ne contient pas d'exécutable portable (DFWGHub-…-portable.exe).",
            release.tag_name
        ));
    };
    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    UpdateStatus::Available(ReleaseInfo {
        tag: release.tag_name.trim().to_string(),
        version,
        notes: release.body,
        page_url: release.html_url,
        asset_url: asset.browser_download_url.clone(),
        asset_name: asset.name.clone(),
        asset_size: asset.size,
        published_at: release.published_at,
    })
}

fn check_blocking(repo: &str) -> UpdateStatus {
    let url = format!("{API_BASE}/{repo}/releases/latest");
    let response = match http::get(&url, &[("Accept", "application/vnd.github+json")]) {
        Ok(response) => response,
        Err(err) => return error(err),
    };
    match response.status {
        200 => interpret_release(repo, &response.body, current_build_id()),
        404 => error(format!(
            "dépôt « {repo} » introuvable ou sans release publiée (HTTP 404). Vérifiez « propriétaire/dépôt »."
        )),
        403 | 429 => error(format!(
            "limite de l'API GitHub atteinte (HTTP {}). Réessayez dans quelques minutes.",
            response.status
        )),
        other => error(format!("réponse inattendue de GitHub (HTTP {other}).")),
    }
}

/// Lance la vérification en arrière-plan (sans bloquer l'interface).
pub fn check_async(configured_repo: Option<&str>) {
    let Some(repo) = resolve_repo(configured_repo) else {
        set_status(UpdateStatus::NotConfigured);
        return;
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    set_status(UpdateStatus::Checking);
    let spawned = std::thread::Builder::new()
        .name("dfwghub-update-check".to_string())
        .spawn(move || {
            let result = check_blocking(&repo);
            set_status(result);
            BUSY.store(false, Ordering::SeqCst);
        });
    if let Err(err) = spawned {
        BUSY.store(false, Ordering::SeqCst);
        set_status(error(format!(
            "démarrage de la vérification impossible : {err}"
        )));
    }
}

/// Vrai si une vérification ou un téléchargement est en cours.
pub fn is_busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

/// Télécharge et installe la release actuellement proposée, puis relance
/// DFWGHub. L'interface quitte dès que le statut passe à `Restarting`.
pub fn install_async() {
    let UpdateStatus::Available(release) = status() else {
        return;
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    set_status(UpdateStatus::Downloading {
        version: release.version.clone(),
        received: 0,
        total: release.asset_size,
    });
    let spawned = std::thread::Builder::new()
        .name("dfwghub-update-install".to_string())
        .spawn(move || {
            let outcome = install_blocking(&release);
            set_status(outcome);
            BUSY.store(false, Ordering::SeqCst);
        });
    if let Err(err) = spawned {
        BUSY.store(false, Ordering::SeqCst);
        set_status(error(format!(
            "démarrage du téléchargement impossible : {err}"
        )));
    }
}

fn install_blocking(release: &ReleaseInfo) -> UpdateStatus {
    let current = match std::env::current_exe() {
        Ok(path) => path,
        Err(err) => return error(format!("chemin de l'exécutable introuvable : {err}")),
    };
    let target = std::env::temp_dir().join(format!("dfwghub-update-{}.exe", std::process::id()));
    let expected = release.asset_size;
    let version = release.version.clone();
    let progress_version = version.clone();
    let progress = move |received: u64, total: u64| {
        let total = if total > 0 { total } else { expected };
        set_status(UpdateStatus::Downloading {
            version: progress_version.clone(),
            received,
            total,
        });
    };
    if let Err(err) = http::download(&release.asset_url, &target, &progress) {
        let _ = std::fs::remove_file(&target);
        return error(err);
    }
    let size = match std::fs::metadata(&target) {
        Ok(meta) => meta.len(),
        Err(err) => {
            let _ = std::fs::remove_file(&target);
            return error(format!("fichier téléchargé illisible : {err}"));
        }
    };
    if size < MIN_EXE_SIZE || (expected > 0 && size != expected) {
        let _ = std::fs::remove_file(&target);
        return error(format!(
            "téléchargement incomplet ou invalide ({size} octets reçus, {expected} attendus)."
        ));
    }
    if !looks_like_exe(&target) {
        let _ = std::fs::remove_file(&target);
        return error("le fichier téléchargé n'est pas un exécutable Windows valide.".to_string());
    }
    // Remplacement sur place : l'exécutable en cours peut être renommé sous
    // Windows, ce qui libère son chemin pour la nouvelle version.
    let old = current.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    if let Err(err) = std::fs::rename(&current, &old) {
        let _ = std::fs::remove_file(&target);
        return error(format!("remplacement de l'exécutable impossible : {err}"));
    }
    if let Err(err) = std::fs::copy(&target, &current) {
        let _ = std::fs::rename(&old, &current);
        let _ = std::fs::remove_file(&target);
        return error(format!("copie de la nouvelle version impossible : {err}"));
    }
    let _ = std::fs::remove_file(&target);
    set_status(UpdateStatus::Ready { version: version.clone() });
    match std::process::Command::new(&current).spawn() {
        Ok(_) => UpdateStatus::Restarting,
        Err(err) => {
            // Retour à la version précédente : rien n'est perdu.
            let _ = std::fs::remove_file(&current);
            let _ = std::fs::rename(&old, &current);
            error(format!("lancement de la nouvelle version impossible : {err}"))
        }
    }
}

fn looks_like_exe(path: &Path) -> bool {
    use std::io::Read as _;
    let mut header = [0u8; 2];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map(|_| &header == b"MZ")
        .unwrap_or(false)
}

/// Supprime, après un redémarrage, l'ancien exécutable renommé `*.exe.old`.
/// À appeler une fois au démarrage de l'interface.
pub fn cleanup_leftover() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let old = current.with_extension("exe.old");
    if !old.exists() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("dfwghub-update-cleanup".to_string())
        .spawn(move || {
            // L'ancien processus peut mettre quelques instants à se terminer.
            for _ in 0..20 {
                if std::fs::remove_file(&old).is_ok() || !old.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
}

// ----------------------------------------------------------------------
// Transport HTTP (WinHTTP sous Windows, erreur explicite ailleurs)
// ----------------------------------------------------------------------

struct HttpResponse {
    status: u32,
    body: Vec<u8>,
}

#[cfg(windows)]
mod http {
    use std::ffi::c_void;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE,
    };

    use super::{HttpResponse, USER_AGENT};

    const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_error(context: &str) -> String {
        let code = unsafe { GetLastError() };
        format!("{context} (erreur Windows {code})")
    }

    /// Ferme un handle WinHTTP en fin de portée.
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }

    /// Exécute une requête GET HTTPS. `on_chunk` reçoit le corps au fil de
    /// l'eau (annuler en renvoyant une erreur). Le corps complet n'est
    /// accumulé que si `collect` est vrai.
    fn perform(
        url: &str,
        headers: &[(&str, &str)],
        collect: bool,
        on_status: &dyn Fn(u32),
        on_chunk: &mut dyn FnMut(&[u8], u64) -> Result<(), String>,
    ) -> Result<(u32, Vec<u8>), String> {
        let Some(rest) = url.strip_prefix("https://") else {
            return Err(format!("URL non sécurisée refusée : {url}"));
        };
        let (host, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        if host.is_empty() {
            return Err(format!("URL invalide : {url}"));
        }
        let agent = wide(USER_AGENT);
        let host_w = wide(host);
        let path_w = wide(path);
        let verb_w = wide("GET");

        unsafe {
            let session = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            );
            if session.is_null() {
                return Err(last_error("WinHTTP indisponible"));
            }
            let session_guard = Handle(session);
            let _ = WinHttpSetTimeouts(session, 10_000, 15_000, 30_000, 30_000);
            let connect = WinHttpConnect(
                session_guard.0,
                host_w.as_ptr(),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            );
            if connect.is_null() {
                return Err(last_error("connexion au serveur de mise à jour impossible"));
            }
            let connect_guard = Handle(connect);
            let request = WinHttpOpenRequest(
                connect_guard.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            );
            if request.is_null() {
                return Err(last_error("requête de mise à jour impossible"));
            }
            let request_guard = Handle(request);
            let request = request_guard.0;

            for (name, value) in headers {
                let line = wide(&format!("{name}: {value}"));
                WinHttpAddRequestHeaders(
                    request,
                    line.as_ptr(),
                    u32::MAX,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                );
            }
            if WinHttpSendRequest(request, null(), 0, null(), 0, 0, 0) == 0 {
                return Err(last_error("envoi de la requête de mise à jour impossible"));
            }
            if WinHttpReceiveResponse(request, null_mut()) == 0 {
                return Err(last_error(
                    "aucune réponse du serveur de mise à jour (connexion ou certificat)",
                ));
            }
            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast::<c_void>(),
                &mut status_len,
                null_mut(),
            ) == 0
            {
                return Err(last_error("statut HTTP illisible"));
            }
            let mut total: u32 = 0;
            let mut total_len = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut total as *mut u32).cast::<c_void>(),
                &mut total_len,
                null_mut(),
            );
            let total = total as u64;
            on_status(status);

            let mut body = Vec::new();
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                let mut available: u32 = 0;
                if WinHttpQueryDataAvailable(request, &mut available) == 0 {
                    return Err(last_error("lecture de la réponse interrompue"));
                }
                if available == 0 {
                    break;
                }
                let to_read = available.min(buffer.len() as u32);
                let mut read: u32 = 0;
                if WinHttpReadData(
                    request,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    to_read,
                    &mut read,
                ) == 0
                {
                    return Err(last_error("lecture de la réponse interrompue"));
                }
                if read == 0 {
                    break;
                }
                let chunk = &buffer[..read as usize];
                on_chunk(chunk, total)?;
                if collect {
                    body.extend_from_slice(chunk);
                }
            }
            Ok((status, body))
        }
    }

    pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, String> {
        let (status, body) = perform(url, headers, true, &|_| {}, &mut |_, _| Ok(()))?;
        Ok(HttpResponse { status, body })
    }

    /// Télécharge `url` dans `dest` (remplacé s'il existe). `progress` reçoit
    /// (octets reçus, taille totale ou 0). Échoue si le serveur ne répond pas 200.
    pub fn download(url: &str, dest: &Path, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
        use std::cell::Cell;
        use std::io::Write as _;

        let status_seen = Cell::new(0u32);
        let mut file: Option<std::fs::File> = None;
        let mut received: u64 = 0;
        let result = perform(
            url,
            &[("Accept", "application/octet-stream")],
            false,
            &|status| status_seen.set(status),
            &mut |chunk, total| {
                let status = status_seen.get();
                if status != 200 {
                    return Err("__status__".to_string());
                }
                if file.is_none() {
                    file = Some(std::fs::File::create(dest).map_err(|err| {
                        format!("création du fichier temporaire impossible : {err}")
                    })?);
                }
                let Some(handle) = file.as_mut() else {
                    return Err("fichier temporaire indisponible".to_string());
                };
                handle
                    .write_all(chunk)
                    .map_err(|err| format!("écriture du téléchargement impossible : {err}"))?;
                received += chunk.len() as u64;
                progress(received, total);
                Ok(())
            },
        );
        let status = status_seen.get();
        if status != 0 && status != 200 {
            return Err(format!(
                "le serveur a refusé le téléchargement (HTTP {status})."
            ));
        }
        result.map(|_| ())
    }
}

#[cfg(not(windows))]
mod http {
    use std::path::Path;

    use super::HttpResponse;

    pub fn get(_url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse, String> {
        Err("la mise à jour intégrée n'est disponible que sous Windows.".to_string())
    }

    pub fn download(_url: &str, _dest: &Path, _progress: &dyn Fn(u64, u64)) -> Result<(), String> {
        Err("la mise à jour intégrée n'est disponible que sous Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_repo_accepts_slug_and_urls() {
        assert_eq!(normalize_repo(" noah/DFWGHub ").as_deref(), Some("noah/DFWGHub"));
        assert_eq!(
            normalize_repo("https://github.com/noah/DFWGHub.git").as_deref(),
            Some("noah/DFWGHub")
        );
        assert_eq!(
            normalize_repo("https://github.com/noah/DFWGHub/releases").as_deref(),
            Some("noah/DFWGHub")
        );
        assert_eq!(normalize_repo(""), None);
        assert_eq!(normalize_repo("noah"), None);
        assert_eq!(normalize_repo("noah/dfw ghub"), None);
        assert_eq!(normalize_repo("noah/.."), None);
        assert_eq!(normalize_repo("https://gitlab.com/a/b"), None);
    }

    #[test]
    fn newer_only_when_remote_build_is_greater() {
        assert!(is_newer("v0.1.0-build.12", "0.1.0-build.11"));
        assert!(is_newer("v0.1.0-build.11", "0.1.0"), "un build local sans identifiant est antérieur");
        assert!(is_newer("v0.2.0-build.1", "0.1.0-build.99"));
        assert!(!is_newer("v0.1.0-build.10", "0.1.0-build.11"));
        assert!(!is_newer("v0.1.0-build.11", "0.1.0-build.11"));
        assert!(!is_newer("v0.0.9-build.50", "0.1.0-build.1"));
        assert!(!is_newer("v0.1.0", "0.1.0-build.11"));
    }

    #[test]
    fn release_json_with_portable_asset_is_available() {
        let json = br#"{
            "tag_name": "v0.1.0-build.12",
            "body": "Notes",
            "html_url": "https://github.com/a/b/releases/tag/v0.1.0-build.12",
            "published_at": "2026-01-01T00:00:00Z",
            "draft": false,
            "assets": [
                {"name": "DFWGHub-Setup-0.1.0-build.12.exe", "browser_download_url": "https://x/setup", "size": 6},
                {"name": "DFWGHub-0.1.0-build.12-portable.exe", "browser_download_url": "https://x/portable", "size": 20}
            ]
        }"#;
        match interpret_release("a/b", json, "0.1.0-build.11") {
            UpdateStatus::Available(info) => {
                assert_eq!(info.version, "0.1.0-build.12");
                assert_eq!(info.asset_url, "https://x/portable");
                assert_eq!(info.asset_size, 20);
            }
            other => panic!("état inattendu : {other:?}"),
        }
        assert_eq!(
            interpret_release("a/b", json, "0.1.0-build.12"),
            UpdateStatus::UpToDate { latest: "v0.1.0-build.12".to_string() }
        );
    }

    #[test]
    fn release_without_portable_asset_is_an_error() {
        let json = br#"{"tag_name": "v9.0.0", "assets": [{"name": "DFWGHub-Setup-9.0.0.exe", "browser_download_url": "https://x", "size": 1}]}"#;
        assert!(matches!(interpret_release("a/b", json, "0.1.0"), UpdateStatus::Error { .. }));
        assert!(matches!(interpret_release("a/b", b"pas du json", "0.1.0"), UpdateStatus::Error { .. }));
    }

    /// Test réseau réel (WinHTTP + JSON GitHub) : à lancer avec `-- --ignored`.
    #[test]
    #[ignore = "réseau : interroge l'API GitHub"]
    fn network_check_reaches_github() {
        match check_blocking("cli/cli") {
            UpdateStatus::Available(info) => {
                assert!(!info.asset_url.is_empty());
                assert!(info.asset_url.starts_with("https://"));
            }
            UpdateStatus::UpToDate { .. } => {}
            // Une release sans exécutable portable est l'erreur attendue pour un
            // dépôt tiers ; une limite d'API ou une panne réseau est signalée.
            UpdateStatus::Error { message } => {
                assert!(
                    message.contains("portable") || message.contains("limite"),
                    "erreur inattendue : {message}"
                );
            }
            other => panic!("état inattendu : {other:?}"),
        }
    }

    /// Test réseau réel : un dépôt inexistant doit produire un message clair.
    #[test]
    #[ignore = "réseau : interroge l'API GitHub"]
    fn network_missing_repo_reports_404() {
        match check_blocking("dfw-test/dfwghub-inexistant-0000") {
            UpdateStatus::Error { message } => {
                assert!(
                    message.contains("HTTP 404") || message.contains("limite"),
                    "erreur inattendue : {message}"
                );
            }
            other => panic!("état inattendu : {other:?}"),
        }
    }
}