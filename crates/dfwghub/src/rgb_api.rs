//! Serveur HTTP/1.1 local (loopback `127.0.0.1` uniquement, zéro dépendance)
//! permettant aux agents IA, scripts de build et outils externes de piloter
//! l'éclairage RGB de la souris via des signaux temporaires prioritaires.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::engine::{ActiveSignalInfo, Command, EngineHandle, RgbApiStatus};
use crate::model::{
    self, CustomRgbPreset, RESERVED_SIGNAL_ACTIONS, RgbSignal, SIGNAL_PRESET_NAMES, SignalEffect,
    normalize_preset_name, parse_color_name_or_hex, signal_preset, signal_preset_description,
};

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;

pub struct RgbApiHandle {
    pub port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RgbApiHandle {
    pub fn start(
        engine: EngineHandle,
        port: u16,
        token: Option<String>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|err| format!("écoute 127.0.0.1:{port} impossible : {err}"))?;
        let bound_port = listener
            .local_addr()
            .map(|addr| addr.port())
            .unwrap_or(port);
        listener
            .set_nonblocking(true)
            .map_err(|err| format!("set_nonblocking : {err}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let engine_status = engine.clone();
        engine_status.send(Command::SetRgbApiStatus(RgbApiStatus {
            enabled: true,
            listening: true,
            port: bound_port,
            error: None,
        }));
        let clean_token = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let handle = thread::Builder::new()
            .name("dfwghub-rgb-api".to_string())
            .spawn(move || {
                while !stop_worker.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
                            let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));
                            let _ = handle_connection(
                                &mut stream,
                                &engine,
                                bound_port,
                                clean_token.as_deref(),
                            );
                            let _ = stream.shutdown(Shutdown::Both);
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => {
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            })
            .map_err(|err| format!("démarrage thread API RGB : {err}"))?;
        Ok(Self {
            port: bound_port,
            stop,
            thread: Some(handle),
        })
    }

    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for RgbApiHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Envoie une requête HTTP/1.1 locale à `127.0.0.1:<port>` (utilisé par la CLI).
pub fn send_local_request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|err| format!("DFWGHub injoignable sur 127.0.0.1:{port} ({err})"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) {
        req.push_str(&format!("X-DFWGHub-Token: {tok}\r\n"));
    }
    if !payload.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    req.push_str(payload);
    stream
        .write_all(req.as_bytes())
        .map_err(|err| format!("envoi HTTP : {err}"))?;
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    let text = String::from_utf8_lossy(&resp);
    let (head, resp_body) = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    Ok((status, resp_body.to_string()))
}

struct ParsedRequest {
    method: String,
    path: String,
    auth_token: Option<String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Result<ParsedRequest, (u16, &'static str)> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err((431, "en-têtes HTTP trop volumineux"));
        }
        let n = stream.read(&mut chunk).map_err(|_| (400, "lecture HTTP échouée"))?;
        if n == 0 {
            return Err((400, "requête HTTP vide"));
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let header_bytes = &buf[..header_end];
    let header_str = std::str::from_utf8(header_bytes).map_err(|_| (400, "en-têtes non UTF-8"))?;
    let body_start = if buf[header_end..].starts_with(b"\r\n\r\n") {
        header_end + 4
    } else {
        header_end + 2
    };
    let mut lines = header_str.split(['\r', '\n']).filter(|l| !l.is_empty());
    let request_line = lines.next().ok_or((400, "ligne de requête manquante"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or((400, "méthode manquante"))?.to_ascii_uppercase();
    let raw_target = parts.next().ok_or((400, "chemin manquant"))?;
    let path = raw_target.split('?').next().unwrap_or(raw_target).to_string();

    let mut content_length = 0usize;
    let mut expect_continue = false;
    let mut auth_token = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let key = name.trim().to_ascii_lowercase();
        let val = value.trim();
        if key == "content-length" {
            content_length = val.parse::<usize>().map_err(|_| (400, "Content-Length invalide"))?;
            if content_length > MAX_REQUEST_BYTES {
                return Err((413, "corps de requête trop volumineux"));
            }
        } else if key == "expect" && val.to_ascii_lowercase().contains("100-continue") {
            expect_continue = true;
        } else if key == "x-dfwghub-token" {
            auth_token = Some(val.to_string());
        } else if key == "authorization" {
            if let Some(bearer) = val.strip_prefix("Bearer ").or_else(|| val.strip_prefix("bearer ")) {
                auth_token = Some(bearer.trim().to_string());
            }
        }
    }

    let mut body = buf[body_start..].to_vec();
    if expect_continue && content_length > 0 && body.len() < content_length {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        let _ = stream.flush();
    }
    while body.len() < content_length {
        let remaining = (content_length - body.len()).min(chunk.len());
        let n = stream
            .read(&mut chunk[..remaining])
            .map_err(|_| (400, "corps HTTP incomplet"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    if body.len() > content_length {
        body.truncate(content_length);
    }

    Ok(ParsedRequest {
        method,
        path,
        auth_token,
        body,
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some(pos);
    }
    buf.windows(2).position(|w| w == b"\n\n")
}

fn write_json(stream: &mut TcpStream, status: u16, reason: &str, body: &impl Serialize) {
    let payload = serde_json::to_string(body).unwrap_or_else(|_| "{}".to_string());
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn write_err(stream: &mut TcpStream, status: u16, reason: &str, message: &str) {
    #[derive(Serialize)]
    struct ErrBody<'a> {
        ok: bool,
        error: &'a str,
    }
    write_json(stream, status, reason, &ErrBody { ok: false, error: message });
}

#[derive(Debug, Deserialize, Default)]
struct SignalPayload {
    id: Option<String>,
    source: Option<String>,
    label: Option<String>,
    color: Option<serde_json::Value>,
    secondary_color: Option<serde_json::Value>,
    effect: Option<String>,
    speed_ms: Option<u32>,
    brightness: Option<u8>,
    duration_ms: Option<u64>,
    priority: Option<i32>,
    progress: Option<f32>,
    leds: Option<[[u8; 3]; 8]>,
}

#[derive(Debug, Deserialize, Default)]
struct ClearPayload {
    id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CustomPresetPayload {
    name: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    color: Option<serde_json::Value>,
    #[serde(default)]
    secondary_color: Option<serde_json::Value>,
    #[serde(default)]
    effect: Option<String>,
    #[serde(default)]
    speed_ms: Option<u32>,
    #[serde(default)]
    brightness: Option<u8>,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    priority: Option<i32>,
    #[serde(default)]
    leds: Option<[[u8; 3]; 8]>,
}

#[derive(Serialize)]
struct DeviceSummary {
    name: String,
    simulated: bool,
    battery_pct: Option<u8>,
    has_rgb: bool,
}

#[derive(Serialize)]
struct PresetInfo {
    name: String,
    label: String,
    description: String,
    builtin: bool,
    effect: SignalEffect,
    color: String,
    secondary_color: Option<String>,
    speed_ms: u32,
    brightness: u8,
    duration_ms: Option<u64>,
    priority: i32,
    has_leds: bool,
}

fn collect_presets(custom: &[CustomRgbPreset]) -> Vec<PresetInfo> {
    let mut presets = Vec::new();
    for &name in SIGNAL_PRESET_NAMES {
        if custom.iter().any(|p| p.name == name) {
            continue;
        }
        if let Some(sig) = signal_preset(name) {
            presets.push(PresetInfo {
                name: name.to_string(),
                label: sig.display_label(),
                description: signal_preset_description(name).to_string(),
                builtin: true,
                effect: sig.effect,
                color: model::format_rgb(sig.color),
                secondary_color: sig.secondary_color.map(model::format_rgb),
                speed_ms: sig.speed_ms,
                brightness: sig.brightness,
                duration_ms: sig.duration_ms,
                priority: sig.priority,
                has_leds: sig.leds.is_some(),
            });
        }
    }
    for p in custom {
        presets.push(PresetInfo {
            name: p.name.clone(),
            label: p.display_label(),
            description: p.description.clone(),
            builtin: false,
            effect: p.effect,
            color: model::format_rgb(p.color),
            secondary_color: p.secondary_color.map(model::format_rgb),
            speed_ms: p.speed_ms,
            brightness: p.brightness,
            duration_ms: p.duration_ms,
            priority: p.priority,
            has_leds: p.leds.is_some(),
        });
    }
    presets
}

fn build_device_summaries(shared: &crate::engine::SharedState) -> Vec<DeviceSummary> {
    shared
        .snapshots
        .iter()
        .map(|snap| DeviceSummary {
            name: if snap.name.trim().is_empty() {
                snap.product_name.clone()
            } else {
                snap.name.clone()
            },
            simulated: snap.simulated,
            battery_pct: snap.battery.as_ref().and_then(|b| b.percentage),
            has_rgb: snap.rgb.is_some(),
        })
        .collect()
}

fn parse_json_color(value: &serde_json::Value) -> Result<[u8; 3], String> {
    match value {
        serde_json::Value::String(s) => parse_color_name_or_hex(s)
            .ok_or_else(|| format!("couleur invalide : « {s} »")),
        serde_json::Value::Array(arr) if arr.len() == 3 => {
            let r = arr[0].as_u64().ok_or("composante R invalide")?;
            let g = arr[1].as_u64().ok_or("composante G invalide")?;
            let b = arr[2].as_u64().ok_or("composante B invalide")?;
            if r > 255 || g > 255 || b > 255 {
                return Err("composantes RGB hors plage 0..=255".to_string());
            }
            Ok([r as u8, g as u8, b as u8])
        }
        _ => Err("couleur attendue : nom, #RRGGBB ou [r, g, b]".to_string()),
    }
}

fn apply_payload(base: &mut RgbSignal, payload: SignalPayload) -> Result<(), String> {
    if let Some(id) = payload.id {
        base.id = id;
    }
    if let Some(source) = payload.source {
        base.source = source;
    }
    if let Some(label) = payload.label {
        base.label = Some(label);
    }
    if let Some(color) = payload.color {
        base.color = parse_json_color(&color)?;
    }
    if let Some(sec) = payload.secondary_color {
        base.secondary_color = Some(parse_json_color(&sec)?);
    }
    if let Some(effect_raw) = payload.effect {
        base.effect = SignalEffect::parse(&effect_raw)
            .ok_or_else(|| format!("effet inconnu : « {effect_raw} »"))?;
    }
    if let Some(speed) = payload.speed_ms {
        base.speed_ms = speed;
    }
    if let Some(bright) = payload.brightness {
        base.brightness = bright;
    }
    if let Some(dur) = payload.duration_ms {
        base.duration_ms = if dur == 0 { None } else { Some(dur) };
    }
    if let Some(prio) = payload.priority {
        base.priority = prio;
    }
    if let Some(prog) = payload.progress {
        base.progress = Some(prog);
    }
    if let Some(leds) = payload.leds {
        base.leds = Some(leds);
    }
    Ok(())
}

fn handle_connection(
    stream: &mut TcpStream,
    engine: &EngineHandle,
    port: u16,
    expected_token: Option<&str>,
) -> Result<(), String> {
    let req = match read_request(stream) {
        Ok(req) => req,
        Err((status, msg)) => {
            write_err(stream, status, "Bad Request", msg);
            return Ok(());
        }
    };

    if let Some(expected) = expected_token {
        let provided = req.auth_token.as_deref().unwrap_or("");
        if provided != expected {
            write_err(stream, 401, "Unauthorized", "jeton API manquant ou invalide");
            return Ok(());
        }
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/v1/status") => {
            let shared = engine.snapshot_shared();
            #[derive(Serialize)]
            struct StatusResp {
                ok: bool,
                api_port: u16,
                active_profile: String,
                active_signal: Option<ActiveSignalInfo>,
                devices: Vec<DeviceSummary>,
            }
            let devices = build_device_summaries(&shared);
            write_json(
                stream,
                200,
                "OK",
                &StatusResp {
                    ok: true,
                    api_port: port,
                    active_profile: shared.active_profile,
                    active_signal: shared.active_signal,
                    devices,
                },
            );
        }
        ("GET", "/api/v1/rgb/capabilities") => {
            let shared = engine.snapshot_shared();
            #[derive(Serialize)]
            struct EffectInfo {
                name: &'static str,
                label: &'static str,
                description: &'static str,
                uses_speed_ms: bool,
                uses_secondary_color: bool,
                uses_progress: bool,
            }
            #[derive(Serialize)]
            struct EndpointInfo {
                method: &'static str,
                path: &'static str,
                description: &'static str,
            }
            #[derive(Serialize)]
            struct CapabilitiesResp {
                ok: bool,
                api_version: &'static str,
                base_url: String,
                auth_required: bool,
                cli_binary: &'static str,
                active_profile: String,
                active_signal: Option<ActiveSignalInfo>,
                devices: Vec<DeviceSummary>,
                effects: Vec<EffectInfo>,
                color_formats: Vec<&'static str>,
                presets: Vec<PresetInfo>,
                endpoints: Vec<EndpointInfo>,
            }
            let effects = vec![
                EffectInfo {
                    name: "solid",
                    label: "Fixe",
                    description: "Couleur fixe uniforme sur les 8 LEDs",
                    uses_speed_ms: false,
                    uses_secondary_color: false,
                    uses_progress: false,
                },
                EffectInfo {
                    name: "blink",
                    label: "Clignotement",
                    description: "Alterne brutalement entre color et secondary_color/éteint",
                    uses_speed_ms: true,
                    uses_secondary_color: true,
                    uses_progress: false,
                },
                EffectInfo {
                    name: "flash",
                    label: "Flash",
                    description: "Double flash rapide puis pause",
                    uses_speed_ms: true,
                    uses_secondary_color: true,
                    uses_progress: false,
                },
                EffectInfo {
                    name: "pulse",
                    label: "Pulsation",
                    description: "Respiration douce entre secondary_color/éteint et color",
                    uses_speed_ms: true,
                    uses_secondary_color: true,
                    uses_progress: false,
                },
                EffectInfo {
                    name: "wave",
                    label: "Vague",
                    description: "Balayage animé le long des 8 LEDs",
                    uses_speed_ms: true,
                    uses_secondary_color: true,
                    uses_progress: false,
                },
                EffectInfo {
                    name: "progress",
                    label: "Progression",
                    description: "Barre de progression sur les 8 LEDs (progress: 0.0..=1.0)",
                    uses_speed_ms: false,
                    uses_secondary_color: true,
                    uses_progress: true,
                },
            ];
            let endpoints = vec![
                EndpointInfo { method: "GET", path: "/api/v1/status", description: "État du serveur, profil, signal actif et souris" },
                EndpointInfo { method: "GET", path: "/api/v1/rgb/capabilities", description: "Manifeste complet de découverte pour agents IA" },
                EndpointInfo { method: "GET", path: "/api/v1/rgb/presets", description: "Liste des préréglages intégrés et personnalisés" },
                EndpointInfo { method: "POST", path: "/api/v1/rgb/presets", description: "Crée ou met à jour un préréglage personnalisé persistant" },
                EndpointInfo { method: "DELETE", path: "/api/v1/rgb/presets/<name>", description: "Supprime un préréglage personnalisé" },
                EndpointInfo { method: "POST", path: "/api/v1/rgb/preset/<name>", description: "Active un préréglage (surcharges JSON optionnelles)" },
                EndpointInfo { method: "POST", path: "/api/v1/rgb/signal", description: "Envoie un signal RGB libre (couleur, effet, durée, priorité)" },
                EndpointInfo { method: "POST", path: "/api/v1/rgb/leds", description: "Pilote directement les 8 LEDs ([[r,g,b], ...])" },
                EndpointInfo { method: "DELETE", path: "/api/v1/rgb/signal[/<id>]", description: "Efface un signal précis ou tous les signaux actifs" },
                EndpointInfo { method: "POST", path: "/api/v1/rgb/clear", description: "Équivalent POST pour effacer un ou tous les signaux" },
            ];
            let devices = build_device_summaries(&shared);
            let presets = collect_presets(&shared.custom_presets);
            write_json(
                stream,
                200,
                "OK",
                &CapabilitiesResp {
                    ok: true,
                    api_version: "1",
                    base_url: format!("http://127.0.0.1:{port}"),
                    auth_required: expected_token.is_some(),
                    cli_binary: "DFWGHub",
                    active_profile: shared.active_profile,
                    active_signal: shared.active_signal,
                    devices,
                    effects,
                    color_formats: vec![
                        "#RRGGBB",
                        "[r,g,b]",
                        "red|green|blue|cyan|yellow|orange|purple|pink|white|off (alias FR: rouge, vert, bleu, jaune, ambre, violet, rose, blanc, noir, eteint)",
                    ],
                    presets,
                    endpoints,
                },
            );
        }
        ("GET", "/api/v1/rgb/presets") => {
            let shared = engine.snapshot_shared();
            #[derive(Serialize)]
            struct PresetsResp {
                ok: bool,
                presets: Vec<PresetInfo>,
            }
            let presets = collect_presets(&shared.custom_presets);
            write_json(stream, 200, "OK", &PresetsResp { ok: true, presets });
        }
        ("POST", "/api/v1/rgb/presets") => {
            let payload: CustomPresetPayload = match serde_json::from_slice(&req.body) {
                Ok(p) => p,
                Err(err) => {
                    write_err(stream, 400, "Bad Request", &format!("JSON invalide : {err}"));
                    return Ok(());
                }
            };
            let slug = normalize_preset_name(&payload.name);
            if slug.is_empty() {
                write_err(stream, 400, "Bad Request", "nom de préréglage invalide");
                return Ok(());
            }
            if RESERVED_SIGNAL_ACTIONS.contains(&slug.as_str()) {
                write_err(stream, 400, "Bad Request", &format!("nom réservé : « {slug} »"));
                return Ok(());
            }
            let color = match payload.color {
                Some(ref val) => match parse_json_color(val) {
                    Ok(c) => c,
                    Err(err) => {
                        write_err(stream, 400, "Bad Request", &err);
                        return Ok(());
                    }
                },
                None => [255, 102, 0],
            };
            let secondary_color = match payload.secondary_color {
                Some(ref val) => match parse_json_color(val) {
                    Ok(c) => Some(c),
                    Err(err) => {
                        write_err(stream, 400, "Bad Request", &err);
                        return Ok(());
                    }
                },
                None => None,
            };
            let effect = match payload.effect {
                Some(ref raw) => match SignalEffect::parse(raw) {
                    Some(e) => e,
                    None => {
                        write_err(stream, 400, "Bad Request", &format!("effet inconnu : « {raw} »"));
                        return Ok(());
                    }
                },
                None => SignalEffect::Pulse,
            };
            let preset = CustomRgbPreset {
                name: slug,
                label: payload.label.unwrap_or_default(),
                description: payload.description.unwrap_or_default(),
                color,
                secondary_color,
                effect,
                speed_ms: payload.speed_ms.unwrap_or(500),
                brightness: payload.brightness.unwrap_or(100),
                duration_ms: payload.duration_ms.filter(|&d| d > 0),
                priority: payload.priority.unwrap_or(55),
                leds: payload.leds,
            }
            .normalized();
            engine.send(Command::UpsertCustomPreset(preset.clone()));
            #[derive(Serialize)]
            struct UpsertResp {
                ok: bool,
                preset: CustomRgbPreset,
            }
            write_json(stream, 200, "OK", &UpsertResp { ok: true, preset });
        }
        ("DELETE", path) if path.starts_with("/api/v1/rgb/presets/") => {
            let raw = &path["/api/v1/rgb/presets/".len()..];
            let slug = normalize_preset_name(raw);
            let exists = {
                let shared = engine.snapshot_shared();
                shared.custom_presets.iter().any(|p| p.name == slug)
            };
            if !exists {
                write_err(
                    stream,
                    404,
                    "Not Found",
                    &format!("préréglage personnalisé introuvable : « {raw} »"),
                );
                return Ok(());
            }
            engine.send(Command::RemoveCustomPreset(slug.clone()));
            write_json(
                stream,
                200,
                "OK",
                &serde_json::json!({ "ok": true, "deleted": slug }),
            );
        }
        ("POST", path) if path.starts_with("/api/v1/rgb/preset/") => {
            let name = &path["/api/v1/rgb/preset/".len()..];
            let slug = normalize_preset_name(name);
            let custom_match = {
                let shared = engine.snapshot_shared();
                shared
                    .custom_presets
                    .iter()
                    .find(|p| p.name == slug)
                    .map(CustomRgbPreset::to_signal)
            };
            let Some(mut signal) = custom_match.or_else(|| signal_preset(name)) else {
                write_err(stream, 404, "Not Found", &format!("préréglage inconnu : « {name} »"));
                return Ok(());
            };
            if !req.body.is_empty() {
                match serde_json::from_slice::<SignalPayload>(&req.body) {
                    Ok(payload) => {
                        if let Err(err) = apply_payload(&mut signal, payload) {
                            write_err(stream, 400, "Bad Request", &err);
                            return Ok(());
                        }
                    }
                    Err(err) => {
                        write_err(stream, 400, "Bad Request", &format!("JSON invalide : {err}"));
                        return Ok(());
                    }
                }
            }
            let normalized = signal.normalized();
            let id = normalized.id.clone();
            engine.send(Command::SetRgbSignal(normalized));
            #[derive(Serialize)]
            struct OkResp {
                ok: bool,
                id: String,
            }
            write_json(stream, 200, "OK", &OkResp { ok: true, id });
        }
        ("POST", "/api/v1/rgb/signal") | ("POST", "/api/v1/rgb/leds") => {
            let payload: SignalPayload = match serde_json::from_slice(&req.body) {
                Ok(p) => p,
                Err(err) => {
                    write_err(stream, 400, "Bad Request", &format!("JSON invalide : {err}"));
                    return Ok(());
                }
            };
            let mut signal = RgbSignal::default();
            if let Err(err) = apply_payload(&mut signal, payload) {
                write_err(stream, 400, "Bad Request", &err);
                return Ok(());
            }
            let normalized = signal.normalized();
            let id = normalized.id.clone();
            engine.send(Command::SetRgbSignal(normalized));
            #[derive(Serialize)]
            struct OkResp {
                ok: bool,
                id: String,
            }
            write_json(stream, 200, "OK", &OkResp { ok: true, id });
        }
        ("DELETE", "/api/v1/rgb/signal") => {
            engine.send(Command::ClearRgbSignal(None));
            write_json(stream, 200, "OK", &serde_json::json!({ "ok": true }));
        }
        ("DELETE", path) if path.starts_with("/api/v1/rgb/signal/") => {
            let id = path["/api/v1/rgb/signal/".len()..].trim();
            let target = (!id.is_empty()).then(|| id.to_string());
            engine.send(Command::ClearRgbSignal(target));
            write_json(stream, 200, "OK", &serde_json::json!({ "ok": true }));
        }
        ("POST", "/api/v1/rgb/clear") => {
            let id = if req.body.is_empty() {
                None
            } else {
                serde_json::from_slice::<ClearPayload>(&req.body)
                    .ok()
                    .and_then(|p| p.id)
                    .filter(|s| !s.trim().is_empty())
            };
            engine.send(Command::ClearRgbSignal(id));
            write_json(stream, 200, "OK", &serde_json::json!({ "ok": true }));
        }
        _ => write_err(stream, 404, "Not Found", "route inconnue"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{self, EnginePhase};
    use crate::model::Config;

    fn test_engine() -> EngineHandle {
        let handle = engine::spawn(true, Config::default());
        assert!(engine::wait_until(&handle, Duration::from_secs(10), |s| {
            s.phase == EnginePhase::Ready
        }));
        handle
    }

    #[test]
    fn http_api_status_preset_signal_clear_and_auth() {
        let engine = test_engine();
        let api = RgbApiHandle::start(engine.clone(), 0, None).unwrap();
        let port = api.port;

        // GET /api/v1/status
        let (code, body) = send_local_request(port, "GET", "/api/v1/status", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(body.contains("\"ok\":true"));

        // POST /api/v1/rgb/preset/attention
        let (code, body) =
            send_local_request(port, "POST", "/api/v1/rgb/preset/attention", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("attention")
        }));

        // POST /api/v1/rgb/signal custom color name
        let payload = r##"{"id":"build","source":"cargo","color":"green","effect":"solid","priority":120}"##;
        let (code, body) =
            send_local_request(port, "POST", "/api/v1/rgb/signal", None, Some(payload)).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("build")
        }));

        // DELETE /api/v1/rgb/signal
        let (code, body) =
            send_local_request(port, "DELETE", "/api/v1/rgb/signal", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.active_signal.is_none()
        }));

        api.shutdown();

        // Auth token check
        let auth_api = RgbApiHandle::start(engine.clone(), 0, Some("secret123".into())).unwrap();
        let (code_unauth, _) =
            send_local_request(auth_api.port, "GET", "/api/v1/status", None, None).unwrap();
        assert_eq!(code_unauth, 401);
        let (code_ok, _) =
            send_local_request(auth_api.port, "GET", "/api/v1/status", Some("secret123"), None)
                .unwrap();
        assert_eq!(code_ok, 200);
        auth_api.shutdown();

        engine.shutdown();
    }

    #[test]
    fn http_api_capabilities_and_custom_presets_crud() {
        let engine = test_engine();
        let api = RgbApiHandle::start(engine.clone(), 0, None).unwrap();
        let port = api.port;

        // GET /api/v1/rgb/capabilities
        let (code, body) =
            send_local_request(port, "GET", "/api/v1/rgb/capabilities", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(body.contains("\"effects\""));
        assert!(body.contains("\"presets\""));
        assert!(body.contains("\"endpoints\""));

        // Reserved name rejected
        let bad = r##"{"name":"clear","color":"red","effect":"solid"}"##;
        let (code, _) =
            send_local_request(port, "POST", "/api/v1/rgb/presets", None, Some(bad)).unwrap();
        assert_eq!(code, 400);

        // Create custom preset
        let create = r##"{"name":"deploy","label":"Déploiement","description":"Déploiement en cours","color":"#FF6600","effect":"pulse","duration_ms":8000,"priority":85}"##;
        let (code, body) =
            send_local_request(port, "POST", "/api/v1/rgb/presets", None, Some(create)).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.custom_presets.iter().any(|p| p.name == "deploy")
        }));

        // GET /api/v1/rgb/presets lists custom preset
        let (code, body) =
            send_local_request(port, "GET", "/api/v1/rgb/presets", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(body.contains("\"deploy\""));
        assert!(body.contains("\"builtin\":false"));

        // Trigger custom preset
        let (code, body) =
            send_local_request(port, "POST", "/api/v1/rgb/preset/deploy", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("deploy")
        }));

        // Delete custom preset
        let (code, body) =
            send_local_request(port, "DELETE", "/api/v1/rgb/presets/deploy", None, None).unwrap();
        assert_eq!(code, 200, "body={body}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.custom_presets.is_empty()
        }));

        // Deleting again returns 404
        let (code, _) =
            send_local_request(port, "DELETE", "/api/v1/rgb/presets/deploy", None, None).unwrap();
        assert_eq!(code, 404);

        api.shutdown();
        engine.shutdown();
    }

    #[test]
    fn http_api_handles_expect_100_continue() {
        let engine = test_engine();
        let api = RgbApiHandle::start(engine.clone(), 0, None).unwrap();
        let port = api.port;

        let payload = r##"{"source":"ps51","label":"Test 100-continue"}"##;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let head = format!(
            "POST /api/v1/rgb/preset/done HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nExpect: 100-continue\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.flush().unwrap();

        let mut cont = [0u8; 25];
        stream.read_exact(&mut cont).unwrap();
        assert_eq!(&cont, b"HTTP/1.1 100 Continue\r\n\r\n");

        stream.write_all(payload.as_bytes()).unwrap();
        stream.flush().unwrap();

        let mut resp = Vec::new();
        let _ = stream.read_to_end(&mut resp);
        let text = String::from_utf8_lossy(&resp);
        assert!(text.starts_with("HTTP/1.1 200 OK"), "resp={text}");
        assert!(text.contains("\"ok\":true"), "resp={text}");
        assert!(engine::wait_until(&engine, Duration::from_secs(5), |s| {
            s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("done")
        }));

        api.shutdown();
        engine.shutdown();
    }
}
