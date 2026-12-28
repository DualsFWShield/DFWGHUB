use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use logi_hid::{BatteryInfo, DeviceSnapshot};
use serde::{Deserialize, Serialize};

use crate::devops::{discover_devices, ManagedDevice};
use crate::model::{self, Binding, Config, MacroDef, DEFAULT_PROFILE};
use crate::platform::{self, MouseButton};
use crate::slots;

const MAX_LOGS: usize = 400;
/// Intervalle de relecture de la batterie (l'icône de notification est mise à jour en direct).
const BATTERY_POLL_INTERVAL: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Info,
    Ok,
    Warn,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Ok => "OK",
            LogLevel::Warn => "AVERT.",
            LogLevel::Error => "ERREUR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub seq: u64,
    pub time: String,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePhase {
    Discovering,
    Ready,
}

/// État partagé entre le moteur et l'interface (ou la commande run).
#[derive(Debug, Clone)]
pub struct SharedState {
    pub snapshots: Vec<DeviceSnapshot>,
    pub logs: VecDeque<LogEntry>,
    pub next_seq: u64,
    pub status: String,
    pub phase: EnginePhase,
    pub active_profile: String,
    pub foreground_exe: Option<String>,
    pub hooks_active: bool,
    pub hooks_error: Option<String>,
    /// Remap universel actif (mode hôte + espion 0x8110 : les 11 boutons sont pilotés).
    pub remap_active: bool,
    /// Périphérique piloté par le remap universel.
    pub remap_device: Option<usize>,
    /// Dernière erreur d'activation du remap universel (effacée au succès).
    pub remap_error: Option<String>,
    /// Sonde de test (mappage + mode relus sur le périphérique simulé).
    #[cfg(test)]
    pub test_probe: Option<TestProbe>,
}

/// Relevé de test du périphérique piloté (compilé uniquement sous `cargo test`).
#[cfg(test)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestProbe {
    pub mapping: Vec<u8>,
    pub mode: Option<u8>,
}

impl SharedState {
    fn new(active_profile: String) -> Self {
        Self {
            snapshots: Vec::new(),
            logs: VecDeque::new(),
            next_seq: 0,
            status: "Démarrage…".to_string(),
            phase: EnginePhase::Discovering,
            active_profile,
            foreground_exe: None,
            hooks_active: false,
            hooks_error: None,
            remap_active: false,
            remap_device: None,
            remap_error: None,
            #[cfg(test)]
            test_probe: None,
        }
    }
}

/// Instantané des liaisons lu par le hook souris (thread séparé).
#[derive(Debug, Clone, Default)]
pub struct RoutingState {
    pub enabled: bool,
    pub bindings: BTreeMap<u16, Binding>,
    pub macros: Vec<MacroDef>,
    /// Vrai quand le remap universel est actif : les canaux souris X1/X2/clic
    /// molette transportent alors les emplacements G8/G7/G9 (voir `slots`).
    pub host_remap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostAction {
    DpiCycle,
    SmartShiftToggle,
    ProfileNext,
}

/// Commandes envoyées au thread moteur.
pub enum Command {
    Refresh,
    /// Arrête le moteur après avoir rendu le matériel (remap universel désactivé).
    Shutdown,
    UpdateConfig(Box<Config>),
    ForegroundExe(String),
    HostAction(HostAction),
    /// Appui ou relâchement d'un emplacement de bouton (1 à 11), émis par le
    /// hook souris (canaux X1/X2/clic molette) quand le remap universel est actif.
    ButtonEvent { slot: u8, down: bool },
    SetDpi { device: usize, dpi: u16 },
    SetReportRate { device: usize, hz: u32 },
    SetSmartShift { device: usize, mode: u8, threshold: u8 },
    SetOnboard { device: usize, profile: Option<u8> },
    SetRgb { device: usize, zone: u8, color: [u8; 3] },
    ReleaseRgb { device: usize },
    ApplyProfile { device: usize, name: String },
    /// Message libre à ajouter au journal (retour d'action de l'interface).
    HostNotice { level: LogLevel, message: String },
    /// Test : simule une notification de l'espion (masque d'emplacements).
    #[cfg(test)]
    TestSpyMask(u16),
    /// Test : relit le mappage et le mode du périphérique piloté.
    #[cfg(test)]
    TestProbe,
}

#[derive(Clone)]
pub struct EngineHandle {
    pub tx: Sender<Command>,
    pub shared: Arc<Mutex<SharedState>>,
    pub routing: Arc<RwLock<RoutingState>>,
    /// Signalé par le moteur une fois le matériel rendu (fin de la boucle).
    done: Arc<(Mutex<bool>, Condvar)>,
}

impl EngineHandle {
    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }

    pub fn snapshot_shared(&self) -> SharedState {
        self.shared.lock().unwrap().clone()
    }

    /// Arrête le moteur et attend qu'il ait rendu le matériel : le remap
    /// universel est désactivé (espion arrêté, mappage usine, mode d'origine
    /// restauré) avant que le processus ne se termine. Attente bornée à 6 s
    /// pour ne jamais bloquer indéfiniment si la souris ne répond plus.
    pub fn shutdown(&self) {
        let _ = self.tx.send(Command::Shutdown);
        let (lock, ready) = &*self.done;
        let mut done = lock.lock().unwrap_or_else(|poison| poison.into_inner());
        let deadline = Instant::now() + Duration::from_secs(6);
        while !*done {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (guard, timeout) = ready
                .wait_timeout(done, remaining)
                .unwrap_or_else(|poison| poison.into_inner());
            done = guard;
            if timeout.timed_out() {
                break;
            }
        }
    }
}

/// Démarre le moteur (découverte + boucle de commandes) dans un thread dédié.
pub fn spawn(demo: bool, mut config: Config) -> EngineHandle {
    config.normalize();
    let active = config.active_profile.clone();
    let shared = Arc::new(Mutex::new(SharedState::new(active.clone())));
    let routing = Arc::new(RwLock::new(RoutingState {
        enabled: config.routing_enabled,
        bindings: config.profile(&active).map(|p| p.buttons.clone()).unwrap_or_default(),
        macros: config.macros.clone(),
        host_remap: false,
    }));
    let (tx, rx) = mpsc::channel();
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_shared = Arc::clone(&shared);
    let worker_routing = Arc::clone(&routing);
    let worker_done = Arc::clone(&done);
    let _ = thread::Builder::new()
        .name("ghub-engine".to_string())
        .spawn(move || {
            let mut worker = Worker {
                demo,
                active_profile: active,
                config,
                devices: Vec::new(),
                manual_dpi_stage: HashMap::new(),
                shared: worker_shared,
                routing: worker_routing,
                remap: None,
                done: worker_done,
            };
            worker.run(rx);
        });
    EngineHandle { tx, shared, routing, done }
}

fn utc_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day = secs % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

struct Worker {
    demo: bool,
    config: Config,
    devices: Vec<ManagedDevice>,
    active_profile: String,
    /// Palier courant par périphérique pour l'action « Palier DPI suivant ».
    manual_dpi_stage: HashMap<usize, usize>,
    shared: Arc<Mutex<SharedState>>,
    routing: Arc<RwLock<RoutingState>>,
    /// Session de remap universel en cours (mode hôte + espion 0x8110).
    remap: Option<RemapSession>,
    /// Signalé quand la boucle s'achève et que le matériel a été rendu.
    done: Arc<(Mutex<bool>, Condvar)>,
}

/// Mode à restaurer sur le périphérique quand le remap universel s'arrête.
#[derive(Debug, Clone)]
enum RestoreMode {
    /// Mode hôte avec le mappage usine (1, 2, … 11).
    Host,
    /// Mode embarqué avec le profil actif mémorisé.
    Onboard(Option<u8>),
}

/// Action maintenue par un bouton enfoncé (relâchée au relâchement du bouton,
/// ou à l'arrêt du remap pour ne jamais laisser une touche coincée).
#[derive(Debug, Clone)]
enum HeldAction {
    Key { vk: u16, ctrl: bool, alt: bool, shift: bool, win: bool },
    Mouse(MouseButton),
    DpiShift,
}

/// Session de remap universel : un périphérique en mode hôte dont le mappage
/// 0x8110 est personnalisé, espion démarré.
struct RemapSession {
    device: usize,
    spy_index: u8,
    restore: RestoreMode,
    /// Dernier masque d'emplacements vu dans les notifications de l'espion.
    prev_mask: u16,
    /// Actions actuellement maintenues, par emplacement.
    held: BTreeMap<u8, HeldAction>,
    /// DPI à restaurer quand le maintenir DPI Shift est relâché.
    shift_saved_dpi: Option<u16>,
}

impl Worker {
    fn log(&self, level: LogLevel, message: impl Into<String>) {
        let message = message.into();
        let mut shared = self.shared.lock().unwrap();
        let seq = shared.next_seq;
        shared.next_seq += 1;
        shared.logs.push_back(LogEntry {
            seq,
            time: utc_hms(),
            level,
            message: message.clone(),
        });
        while shared.logs.len() > MAX_LOGS {
            shared.logs.pop_front();
        }
        shared.status = message;
    }

    #[allow(dead_code)]
    fn is_ready(&self) -> bool {
        self.shared.lock().unwrap().phase == EnginePhase::Ready
    }

    fn sync_routing(&self) {
        let bindings = self
            .config
            .profile(&self.active_profile)
            .map(|p| p.buttons.clone())
            .unwrap_or_default();
        let mut routing = self.routing.write().unwrap();
        routing.enabled = self.config.routing_enabled;
        routing.bindings = bindings;
        routing.macros = self.config.macros.clone();
    }

    fn run(&mut self, rx: Receiver<Command>) {
        self.sync_routing();
        self.rescan();
        let mut next_battery_poll = Instant::now() + BATTERY_POLL_INTERVAL;
        'commands: loop {
            if Instant::now() >= next_battery_poll {
                next_battery_poll = Instant::now() + BATTERY_POLL_INTERVAL;
                self.refresh_batteries();
            }
            if self.remap.is_some() {
                // Remap universel actif : on traite les commandes sans bloquer
                // puis on sonde l'espion de boutons (G9/G8/G7 arrivent par le
                // hook souris sous forme de Command::ButtonEvent dans la file).
                while let Ok(command) = rx.try_recv() {
                    if matches!(command, Command::Shutdown) {
                        break 'commands;
                    }
                    self.handle(command);
                }
                if self.remap.is_some() {
                    self.poll_spy(10);
                }
            } else {
                match rx.recv_timeout(Duration::from_millis(150)) {
                    Ok(Command::Shutdown) => break,
                    Ok(command) => {
                        self.handle(command);
                        while let Ok(command) = rx.try_recv() {
                            if matches!(command, Command::Shutdown) {
                                break 'commands;
                            }
                            self.handle(command);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        // Toujours rendre la souris avant de sortir : sans cela, un arrêt
        // brutal laisserait le mode hôte et le mappage muet en place.
        self.deactivate_remap("arrêt du moteur");
        #[cfg(test)]
        self.capture_test_probe();
        let (lock, ready) = &*self.done;
        if let Ok(mut done) = lock.lock() {
            *done = true;
        }
        ready.notify_all();
    }

    /// Relit le mappage et le mode du premier périphérique qui expose le
    /// mappage de boutons (sonde des tests uniquement).
    #[cfg(test)]
    fn capture_test_probe(&mut self) {
        let probe = self.devices.iter_mut().find_map(|dev| {
            let mapping = dev.ops.spy_mapping().ok()?;
            if mapping.is_empty() {
                return None;
            }
            let mode = dev.ops.onboard_mode_code().ok().flatten();
            Some(TestProbe { mapping, mode })
        });
        self.shared.lock().unwrap().test_probe = probe;
    }

    fn rescan(&mut self) {
        // Le remap universel doit rendre le matériel avant que ses handles ne
        // soient remplacés (sinon la souris resterait en mode hôte + mappage muet).
        if self.remap.is_some() {
            self.deactivate_remap("recherche de périphériques");
        }
        {
            let mut shared = self.shared.lock().unwrap();
            shared.phase = EnginePhase::Discovering;
        }
        let mut devices = discover_devices(self.demo);
        let snapshots: Vec<DeviceSnapshot> = devices.iter_mut().map(|d| d.ops.snapshot()).collect();
        self.devices = devices;
        self.manual_dpi_stage.clear();
        let count = snapshots.len();
        {
            let mut shared = self.shared.lock().unwrap();
            shared.snapshots = snapshots;
            shared.phase = EnginePhase::Ready;
        }
        if count == 0 {
            self.log(
                LogLevel::Warn,
                if self.demo {
                    "Aucun périphérique simulé disponible.".to_string()
                } else {
                    "Aucun périphérique HID++ 2.0 détecté. Vérifiez que la souris est allumée et connectée, ou lancez avec --demo."
                        .to_string()
                },
            );
        } else if self.demo {
            self.log(LogLevel::Ok, format!("{count} périphérique(s) simulé(s) prêt(s) (mode démo)."));
        } else {
            self.log(LogLevel::Ok, format!("{count} périphérique(s) HID++ 2.0 prêt(s)."));
        }
        self.sync_remap();
    }

    /// Relit la batterie de chaque périphérique. Les erreurs sont ignorées :
    /// une souris en veille profond ne répond pas et l'on conserve alors la
    /// dernière valeur connue.
    fn refresh_batteries(&mut self) {
        let mut fresh: Vec<(usize, BatteryInfo)> = Vec::new();
        for (index, dev) in self.devices.iter_mut().enumerate() {
            if let Ok(Some(info)) = dev.ops.battery() {
                fresh.push((index, info));
            }
        }
        if fresh.is_empty() {
            return;
        }
        let mut shared = self.shared.lock().unwrap();
        for (index, info) in fresh {
            if let Some(snapshot) = shared.snapshots.get_mut(index) {
                if snapshot.battery.as_ref() != Some(&info) {
                    snapshot.battery = Some(info);
                }
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            // Intercepté par la boucle principale de Worker::run.
            Command::Shutdown => {}
            Command::Refresh => self.rescan(),
            Command::UpdateConfig(config) => self.update_config(*config),
            Command::ForegroundExe(exe) => self.handle_foreground(exe),
            Command::HostAction(action) => self.host_action(action),
            Command::ButtonEvent { slot, down } => {
                if self.remap.is_some() {
                    self.on_button_event(slot, down);
                }
            }
            #[cfg(test)]
            Command::TestSpyMask(mask) => {
                if self.remap.is_some() {
                    self.on_spy_mask(mask);
                }
            }
            #[cfg(test)]
            Command::TestProbe => self.capture_test_probe(),
            Command::SetDpi { device, dpi } => {
                self.manual_dpi_stage.remove(&device);
                self.op_set_dpi(device, dpi);
            }
            Command::SetReportRate { device, hz } => self.op_set_report_rate(device, hz),
            Command::SetSmartShift { device, mode, threshold } => {
                self.op_set_smart_shift(device, mode, threshold)
            }
            Command::SetOnboard { device, profile } => self.op_set_onboard(device, profile),
            Command::SetRgb { device, zone, color } => self.op_set_rgb(device, zone, color),
            Command::ReleaseRgb { device } => self.op_release_rgb(device),
            Command::ApplyProfile { device, name } => {
                self.switch_profile(&name, true);
                if device != 0 && self.config.profile(&name).is_some() {
                    self.apply_profile_to(device, &name);
                }
            }
            Command::HostNotice { level, message } => self.log(level, message),
        }
    }

    fn update_config(&mut self, mut config: Config) {
        config.normalize();
        self.config = config;
        if self.config.profile(&self.active_profile).is_none() {
            self.active_profile = DEFAULT_PROFILE.to_string();
            self.config.active_profile = self.active_profile.clone();
            self.shared.lock().unwrap().active_profile = self.active_profile.clone();
        }
        self.sync_routing();
        // Active, met à jour ou arrête le remap universel selon l'interrupteur
        // « Activer les remappings » (les liaisons sont relues à chaque appui).
        self.sync_remap();
        if self.config.auto_switch {
            let current = self.shared.lock().unwrap().foreground_exe.clone();
            if let Some(exe) = current {
                self.handle_foreground(exe);
            }
        }
    }

    fn handle_foreground(&mut self, exe: String) {
        {
            let mut shared = self.shared.lock().unwrap();
            shared.foreground_exe = Some(exe.clone());
        }
        if !self.config.auto_switch {
            return;
        }
        let profile_name = self.config.profile_for_exe(&exe).name.clone();
        if profile_name != self.active_profile {
            self.log(
                LogLevel::Info,
                format!("Application au premier plan : {exe} → profil « {profile_name} »"),
            );
            self.switch_profile(&profile_name, true);
        }
    }

    /// Rend un profil actif : liaisons de boutons + réglages matériels (périphérique 0).
    fn switch_profile(&mut self, name: &str, apply_hardware: bool) {
        if self.config.profile(name).is_none() {
            self.log(LogLevel::Error, format!("Profil inconnu : « {name} »"));
            return;
        }
        let changed = self.active_profile != name;
        self.active_profile = name.to_string();
        self.config.active_profile = name.to_string();
        {
            let mut shared = self.shared.lock().unwrap();
            shared.active_profile = name.to_string();
        }
        self.sync_routing();
        if changed {
            self.log(LogLevel::Ok, format!("Profil actif : « {name} »"));
        }
        if apply_hardware {
            self.apply_profile_to(0, name);
        }
    }

    fn apply_profile_to(&mut self, device: usize, name: &str) {
        let Some(profile) = self.config.profile(name).cloned() else {
            return;
        };
        if self.devices.get(device).is_none() {
            self.log(
                LogLevel::Warn,
                "Aucun périphérique disponible pour appliquer les réglages du profil.",
            );
            return;
        }
        let mut applied = 0;
        if let Some(dpi) = profile.dpi {
            self.manual_dpi_stage.remove(&device);
            self.op_set_dpi(device, dpi);
            applied += 1;
        }
        if let Some(hz) = profile.report_rate_hz {
            self.op_set_report_rate(device, hz);
            applied += 1;
        }
        if let Some(shift) = profile.smart_shift {
            self.op_set_smart_shift(device, shift.mode, shift.threshold);
            applied += 1;
        }
        if applied == 0 {
            self.log(
                LogLevel::Info,
                format!("Profil « {name} » : aucun réglage matériel défini (liaisons de boutons seules)."),
            );
        }
    }

    fn host_action(&mut self, action: HostAction) {
        match action {
            HostAction::DpiCycle => self.dpi_step(1),
            HostAction::SmartShiftToggle => self.toggle_smart_shift(),
            HostAction::ProfileNext => {
                let next = self.config.next_profile_name(&self.active_profile);
                self.switch_profile(&next, true);
            }
        }
    }

    /// Palier DPI suivant (`delta > 0`) ou précédent (`delta < 0`) dans la liste
    /// de cyclage configurée. Premier appui vers le bas : dernier palier.
    fn dpi_step(&mut self, delta: i8) {
        let Some(key) = self.devices.first().map(|d| d.descriptor.key()) else {
            self.log(LogLevel::Warn, "Palier DPI : aucun périphérique.");
            return;
        };
        let stages = self
            .config
            .devices
            .get(&key)
            .map(|settings| settings.dpi_stages.clone())
            .unwrap_or_default();
        if stages.is_empty() {
            self.log(
                LogLevel::Warn,
                "Aucun palier DPI configuré (onglet Capteurs → Paliers de cyclage).",
            );
            return;
        }
        // Premier appui vers le haut : premier palier configuré ; ensuite :
        // palier suivant en boucle. Vers le bas : dernier palier d'abord.
        let len = stages.len();
        let next = match self.manual_dpi_stage.get(&0).copied() {
            Some(current) if delta >= 0 => (current + (delta as usize).max(1)) % len,
            Some(current) => (current + len - ((-delta) as usize % len)) % len,
            None if delta >= 0 => 0,
            None => len - 1,
        };
        self.manual_dpi_stage.insert(0, next);
        self.op_set_dpi(0, stages[next]);
    }

    fn toggle_smart_shift(&mut self) {
        let Some(shift) = self
            .shared
            .lock()
            .unwrap()
            .snapshots
            .first()
            .and_then(|s| s.smart_shift.clone())
        else {
            self.log(LogLevel::Warn, "Basculer SmartShift : aucun périphérique compatible.");
            return;
        };
        let mode = if shift.mode == 1 { 2 } else { 1 };
        self.op_set_smart_shift(0, mode, shift.threshold);
    }

    // ------------------------------------------------------------------
    // Remap universel : mode hôte + mappage 0x8110 + espion de boutons
    // ------------------------------------------------------------------

    /// Met à jour l'état publié (hook souris + interface) du remap universel.
    fn publish_remap(&self) {
        let active = self.remap.is_some();
        self.routing.write().unwrap().host_remap = active;
        let mut shared = self.shared.lock().unwrap();
        shared.remap_active = active;
        shared.remap_device = self.remap.as_ref().map(|session| session.device);
    }

    /// Active, conserve ou arrête le remap universel selon l'interrupteur
    /// « Activer les remappings ». Il s'applique au premier périphérique doté
    /// de l'espion de boutons 0x8110 (la G502 X PLUS réelle ou le simulateur).
    fn sync_remap(&mut self) {
        let candidate = if self.config.routing_enabled {
            self.devices
                .iter_mut()
                .enumerate()
                .find_map(|(index, dev)| match dev.ops.spy_index() {
                    Ok(Some(spy_index)) => Some((index, spy_index)),
                    _ => None,
                })
        } else {
            None
        };
        match (&self.remap, candidate) {
            (None, None) => {}
            (None, Some((device, spy_index))) => self.activate_remap(device, spy_index),
            (Some(session), Some((device, spy_index)))
                if session.device == device && session.spy_index == spy_index => {}
            (Some(_), _) => {
                self.deactivate_remap("conditions du remap modifiées");
                if let Some((device, spy_index)) = candidate {
                    self.activate_remap(device, spy_index);
                }
            }
        }
        self.publish_remap();
    }

    fn activate_remap(&mut self, device: usize, spy_index: u8) {
        let Some(dev) = self.devices.get_mut(device) else {
            return;
        };
        // Mémorise le mode d'origine (embarqué + profil actif, ou hôte) pour le
        // restaurer à l'arrêt.
        let restore = match dev.ops.onboard_full() {
            Ok(Some(info)) if info.onboard_mode => RestoreMode::Onboard(info.active_profile),
            _ => RestoreMode::Host,
        };
        // 1. Mappage personnalisé d'abord (il ne devient effectif qu'en mode hôte).
        let setup = (|| -> Result<(), String> {
            dev.ops
                .spy_set_mapping(&slots::REMAP_MAPPING)
                .map_err(|err| format!("écriture du mappage 0x8110 : {err}"))?;
            dev.ops
                .set_host_mode()
                .map_err(|err| format!("passage en mode hôte : {err}"))?;
            // Purge les notifications antérieures au démarrage de l'espion.
            let _ = dev.ops.spy_poll(spy_index, 0);
            match dev.ops.spy_start() {
                Ok(true) => {}
                Ok(false) => return Err("espion 0x8110 absent".to_string()),
                Err(err) => return Err(format!("démarrage de l'espion : {err}")),
            }
            // Relecture de contrôle : mappage personnalisé et mode hôte actifs.
            let readback = dev
                .ops
                .spy_mapping()
                .map_err(|err| format!("relecture du mappage 0x8110 : {err}"))?;
            if readback.len() >= 11 && readback[..11] != slots::REMAP_MAPPING[..] {
                return Err(format!(
                    "mappage relu inattendu : {:02X?}",
                    &readback[..11]
                ));
            }
            let mode = dev
                .ops
                .onboard_mode_code()
                .map_err(|err| format!("lecture du mode 0x8100 : {err}"))?;
            if mode != Some(0x02) {
                return Err(format!(
                    "la souris n'a pas basculé en mode hôte (mode 0x{:02X})",
                    mode.unwrap_or(0)
                ));
            }
            Ok(())
        })();
        if let Err(message) = setup {
            // Échec : on remet le mappage usine et le mode d'origine.
            let mut errors = restore_device(dev, &restore);
            errors.insert(0, message.clone());
            self.log(
                LogLevel::Error,
                format!("Remap universel impossible : {message}. Les boutons restent au firmware."),
            );
            for err in errors.into_iter().skip(1) {
                self.log(LogLevel::Warn, format!("Restauration après échec : {err}"));
            }
            let mut shared = self.shared.lock().unwrap();
            shared.remap_active = false;
            shared.remap_device = None;
            shared.remap_error = Some(message);
            return;
        }
        self.shared.lock().unwrap().remap_error = None;
        self.remap = Some(RemapSession {
            device,
            spy_index,
            restore,
            prev_mask: 0,
            held: BTreeMap::new(),
            shift_saved_dpi: None,
        });
        self.log(
            LogLevel::Ok,
            "Remap universel actif : les 11 boutons sont pilotés par DFWGHub (mode hôte + espion 0x8110).".to_string(),
        );
    }

    fn deactivate_remap(&mut self, reason: &str) {
        if self.remap.is_none() {
            return;
        }
        // 1. Relâche proprement tout ce qui est encore maintenu (la session est
        //    encore en place pour retrouver les actions maintenues).
        self.release_all_held();
        let Some(session) = self.remap.take() else {
            return;
        };
        // 2. Rend la souris au firmware : espion arrêté, mappage usine, mode d'origine.
        if let Some(dev) = self.devices.get_mut(session.device) {
            let errors = restore_device(dev, &session.restore);
            for err in errors {
                self.log(LogLevel::Warn, format!("Restauration du remap : {err}"));
            }
        }
        self.log(
            LogLevel::Info,
            format!("Remap universel arrêté ({reason}) : boutons rendus au firmware."),
        );
        self.publish_remap();
    }

    /// Sonde l'espion pendant au plus `timeout_ms` et traite les appuis.
    fn poll_spy(&mut self, timeout_ms: i32) {
        let Some(session) = self.remap.as_ref() else {
            return;
        };
        let (device, spy_index) = (session.device, session.spy_index);
        if self.devices.get(device).is_none() {
            self.deactivate_remap("périphérique disparu");
            return;
        }
        let Some(dev) = self.devices.get_mut(device) else {
            return;
        };
        let polled = dev.ops.spy_poll(spy_index, timeout_ms);
        match polled {
            Ok(Some(mask)) => self.on_spy_mask(mask),
            Ok(None) => {}
            Err(err) => {
                self.log(
                    LogLevel::Warn,
                    format!("Espion de boutons interrompu : {err}"),
                );
                self.deactivate_remap("erreur de l'espion");
            }
        }
    }

    /// Applique une notification de l'espion (masque d'emplacements appuyés).
    fn on_spy_mask(&mut self, mask: u16) {
        let Some(session) = self.remap.as_mut() else {
            return;
        };
        let previous = session.prev_mask;
        if mask == previous {
            return;
        }
        session.prev_mask = mask;
        let before = logi_hid::spy_slots_of_mask(previous);
        let now = logi_hid::spy_slots_of_mask(mask);
        // Relâchements d'abord (y compris tous les emplacements si mask == 0).
        for slot in before.iter().filter(|slot| !now.contains(slot)) {
            self.release_slot(*slot);
        }
        for slot in now.iter().filter(|slot| !before.contains(slot)) {
            self.press_slot(*slot);
        }
    }

    /// Événement d'emplacement venant du hook souris (G9, G8, G7).
    fn on_button_event(&mut self, slot: u8, down: bool) {
        if !(1..=11).contains(&slot) {
            return;
        }
        if down {
            self.press_slot(slot);
        } else {
            self.release_slot(slot);
        }
    }

    fn slot_binding(&self, slot: u8) -> Binding {
        let cid = slots::slot_cid(slot);
        self.config
            .profile(&self.active_profile)
            .and_then(|profile| profile.buttons.get(&cid))
            .cloned()
            .unwrap_or(Binding::Passthrough)
    }

    fn slot_name(slot: u8) -> &'static str {
        slots::BUTTON_SLOTS
            .iter()
            .find(|entry| entry.slot == slot)
            .map(|entry| entry.name)
            .unwrap_or("Bouton")
    }

    /// Appui sur un emplacement : applique la liaison du profil actif.
    fn press_slot(&mut self, slot: u8) {
        let already_held = self
            .remap
            .as_ref()
            .is_some_and(|session| session.held.contains_key(&slot));
        if already_held {
            return;
        }
        let binding = self.slot_binding(slot);
        match binding {
            Binding::Passthrough => self.passthrough_slot(slot, true),
            Binding::Disabled => {}
            Binding::Key {
                key,
                ctrl,
                alt,
                shift,
                win,
            } => {
                let Some(vk) = model::key_to_vk(&key) else {
                    self.log(
                        LogLevel::Warn,
                        format!(
                            "{} : touche inconnue « {key} » (liaison ignorée).",
                            Self::slot_name(slot)
                        ),
                    );
                    return;
                };
                if let Some(session) = self.remap.as_mut() {
                    session
                        .held
                        .insert(slot, HeldAction::Key { vk, ctrl, alt, shift, win });
                }
                platform::send_chord(vk, ctrl, alt, shift, win, true);
            }
            Binding::Macro { macro_id } => {
                let steps = self
                    .config
                    .macros
                    .iter()
                    .find(|m| m.id == macro_id)
                    .map(|m| m.steps.clone())
                    .unwrap_or_default();
                if steps.is_empty() {
                    self.log(
                        LogLevel::Warn,
                        format!("{} : macro « {macro_id} » vide ou introuvable.", Self::slot_name(slot)),
                    );
                    return;
                }
                thread::spawn(move || {
                    let _ = platform::run_macro(&steps);
                });
            }
            Binding::DpiCycle => self.dpi_step(1),
            Binding::SmartShiftToggle => self.toggle_smart_shift(),
            Binding::ProfileNext => {
                let next = self.config.next_profile_name(&self.active_profile);
                self.switch_profile(&next, true);
            }
        }
    }

    /// Relâchement d'un emplacement : annule l'action maintenue à l'appui.
    fn release_slot(&mut self, slot: u8) {
        let Some(action) = self
            .remap
            .as_mut()
            .and_then(|session| session.held.remove(&slot))
        else {
            return;
        };
        self.undo_held(action);
    }

    /// Annule une action maintenue (relâche touche / bouton, restaure le DPI).
    fn undo_held(&mut self, action: HeldAction) {
        match action {
            HeldAction::Key {
                vk,
                ctrl,
                alt,
                shift,
                win,
            } => platform::send_chord(vk, ctrl, alt, shift, win, false),
            HeldAction::Mouse(button) => platform::send_mouse_button(button, false),
            HeldAction::DpiShift => self.release_dpi_shift(),
        }
    }

    /// Relâche toutes les actions maintenues (arrêt du remap, changement de profil).
    fn release_all_held(&mut self) {
        let Some(session) = self.remap.as_mut() else {
            return;
        };
        let held = std::mem::take(&mut session.held);
        for (_, action) in held {
            self.undo_held(action);
        }
    }

    /// Réaction « défaut natif » d'un emplacement : DFWGHub réémet lui-même
    /// le clic / l'action d'origine, puisque le mappage 0x8110 l'a détourné.
    fn passthrough_slot(&mut self, slot: u8, down: bool) {
        let mouse = |button: MouseButton| HeldAction::Mouse(button);
        let action = match slot {
            1 => Some(mouse(MouseButton::Left)),
            2 => Some(mouse(MouseButton::Right)),
            3 => Some(mouse(MouseButton::Middle)),
            4 => Some(mouse(MouseButton::X1)),
            5 => Some(HeldAction::DpiShift),
            6 => Some(mouse(MouseButton::X2)),
            // Inclinaisons : un cran de molette horizontale par appui.
            7 => {
                if down {
                    platform::send_horizontal_wheel(-120);
                }
                None
            }
            8 => {
                if down {
                    platform::send_horizontal_wheel(120);
                }
                None
            }
            // G9 : profil suivant ; G8 : palier DPI suivant ; G7 : précédent.
            9 => {
                if down {
                    let next = self.config.next_profile_name(&self.active_profile);
                    self.switch_profile(&next, true);
                }
                None
            }
            10 => {
                if down {
                    self.dpi_step(1);
                }
                None
            }
            11 => {
                if down {
                    self.dpi_step(-1);
                }
                None
            }
            _ => None,
        };
        match action {
            Some(HeldAction::Mouse(button)) => {
                if down {
                    if let Some(session) = self.remap.as_mut() {
                        session.held.insert(slot, HeldAction::Mouse(button));
                    }
                }
                platform::send_mouse_button(button, down);
            }
            Some(HeldAction::DpiShift) => {
                if down {
                    if let Some(session) = self.remap.as_mut() {
                        session.held.insert(slot, HeldAction::DpiShift);
                    }
                    self.apply_dpi_shift();
                }
            }
            _ => {}
        }
    }

    /// DPI Shift (maintien) : passe la souris au palier le plus bas configuré
    /// (400 DPI à défaut, comme la valeur usuelle de G HUB) tant que le bouton
    /// est enfoncé.
    fn apply_dpi_shift(&mut self) {
        let Some(key) = self.devices.first().map(|d| d.descriptor.key()) else {
            return;
        };
        let current = self.shared.lock().unwrap().snapshots.first().and_then(|snapshot| {
            snapshot
                .dpi
                .as_ref()
                .map(|dpi| (dpi.x, dpi.min(), dpi.max()))
        });
        let Some((current_dpi, min, max)) = current else {
            self.log(LogLevel::Warn, "DPI Shift : aucun périphérique compatible.");
            return;
        };
        let stages = self
            .config
            .devices
            .get(&key)
            .map(|settings| settings.dpi_stages.clone())
            .unwrap_or_default();
        let target = stages.iter().copied().min().unwrap_or(400).clamp(min, max);
        if target >= current_dpi {
            return;
        }
        if let Some(session) = self.remap.as_mut() {
            session.shift_saved_dpi = Some(current_dpi);
        }
        self.manual_dpi_stage.remove(&0);
        self.op_set_dpi(0, target);
        self.log(
            LogLevel::Info,
            format!("DPI Shift maintenu : {current_dpi} → {target} DPI."),
        );
    }

    fn release_dpi_shift(&mut self) {
        let saved = self
            .remap
            .as_mut()
            .and_then(|session| session.shift_saved_dpi.take());
        if let Some(dpi) = saved {
            self.manual_dpi_stage.remove(&0);
            self.op_set_dpi(0, dpi);
        }
    }

    fn update_snapshot(&self, device: usize, update: impl FnOnce(&mut DeviceSnapshot)) {
        let mut shared = self.shared.lock().unwrap();
        if let Some(snapshot) = shared.snapshots.get_mut(device) {
            update(snapshot);
        }
    }

    fn op_set_dpi(&mut self, device: usize, dpi: u16) {
        let Some(dev) = self.devices.get_mut(device) else {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        };
        let result = dev.ops.set_dpi(dpi);
        match result {
            Ok(Some(info)) => {
                let value = info.x;
                self.update_snapshot(device, |snapshot| snapshot.dpi = Some(info));
                self.log(LogLevel::Ok, format!("DPI réglé sur {value}."));
            }
            Ok(None) => self.log(LogLevel::Warn, "Ce périphérique n'expose pas la fonction DPI."),
            Err(err) => self.log(LogLevel::Error, format!("Réglage DPI impossible : {err}")),
        }
    }

    fn op_set_report_rate(&mut self, device: usize, hz: u32) {
        let Some(dev) = self.devices.get_mut(device) else {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        };
        let result = dev.ops.set_report_rate(hz);
        match result {
            Ok(Some(info)) => {
                let current = info.current_hz;
                self.update_snapshot(device, |snapshot| snapshot.report_rate = Some(info));
                self.log(LogLevel::Ok, format!("Taux de rapport réglé sur {current} Hz."));
            }
            Ok(None) => self.log(
                LogLevel::Warn,
                "Ce périphérique n'expose pas la fonction de taux de rapport.",
            ),
            Err(err) => self.log(LogLevel::Error, format!("Taux de rapport : {err}")),
        }
    }

    fn op_set_smart_shift(&mut self, device: usize, mode: u8, threshold: u8) {
        let Some(dev) = self.devices.get_mut(device) else {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        };
        let result = dev.ops.set_smart_shift(mode, threshold);
        match result {
            Ok(Some(info)) => {
                let label = info.mode_label().to_string();
                self.update_snapshot(device, |snapshot| snapshot.smart_shift = Some(info));
                self.log(
                    LogLevel::Ok,
                    format!("SmartShift : {label}, seuil {threshold}."),
                );
            }
            Ok(None) => self.log(
                LogLevel::Warn,
                "Ce périphérique n'expose pas la fonction SmartShift.",
            ),
            Err(err) => self.log(LogLevel::Error, format!("SmartShift : {err}")),
        }
    }

    fn op_set_onboard(&mut self, device: usize, profile: Option<u8>) {
        if self.devices.get(device).is_none() {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        }
        // Le remap universel verrouille le mode hôte : on le suspend le temps
        // d'appliquer le mode demandé (il reprendra ensuite s'il est actif).
        if self.remap.is_some() {
            self.deactivate_remap("changement de mode demandé");
        }
        let Some(dev) = self.devices.get_mut(device) else {
            return;
        };
        let result = dev.ops.set_onboard_mode(profile);
        match result {
            Ok(Some(info)) => {
                let message = match (info.onboard_mode, info.active_profile) {
                    (true, Some(active)) => format!("Mode embarqué : profil {active} actif."),
                    (true, None) => "Mode embarqué actif.".to_string(),
                    (false, _) => "Mode logiciel (hôte) actif.".to_string(),
                };
                self.update_snapshot(device, |snapshot| snapshot.onboard = Some(info));
                self.log(LogLevel::Ok, message);
            }
            Ok(None) => self.log(
                LogLevel::Warn,
                "Ce périphérique n'expose pas la fonction de profils embarqués.",
            ),
            Err(err) => self.log(LogLevel::Error, format!("Profils embarqués : {err}")),
        }
        // Si les remappings sont actifs, le remap universel reprend la main
        // (retour en mode hôte), comme G HUB en mode logiciel.
        self.sync_remap();
    }

    fn op_set_rgb(&mut self, device: usize, zone: u8, color: [u8; 3]) {
        let Some(dev) = self.devices.get_mut(device) else {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        };
        let result = dev.ops.rgb_set_color(zone, color);
        match result {
            Ok(true) => {
                self.update_snapshot(device, |snapshot| {
                    if let Some(rgb) = snapshot.rgb.as_mut() {
                        rgb.mode = 1;
                        rgb.last_color = Some(color);
                    }
                });
                self.log(
                    LogLevel::Ok,
                    format!(
                        "Éclairage (expérimental) : zone {zone} → {}.",
                        model::format_rgb(color)
                    ),
                );
            }
            Ok(false) => self.log(
                LogLevel::Warn,
                "Ce périphérique n'expose pas la fonction RGB_EFFECTS (0x8071).",
            ),
            Err(err) => self.log(LogLevel::Error, format!("Éclairage : {err}")),
        }
    }

    fn op_release_rgb(&mut self, device: usize) {
        let Some(dev) = self.devices.get_mut(device) else {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        };
        let result = dev.ops.rgb_release();
        match result {
            Ok(true) => {
                self.update_snapshot(device, |snapshot| {
                    if let Some(rgb) = snapshot.rgb.as_mut() {
                        rgb.mode = 0;
                        rgb.last_color = None;
                    }
                });
                self.log(LogLevel::Ok, "Éclairage rendu au firmware.");
            }
            Ok(false) => self.log(
                LogLevel::Warn,
                "Ce périphérique n'expose pas la fonction RGB_EFFECTS (0x8071).",
            ),
            Err(err) => self.log(LogLevel::Error, format!("Éclairage : {err}")),
        }
    }
}

/// Rend un périphérique au firmware : espion arrêté, mappage usine des
/// emplacements (1, 2, … 11), puis mode d'origine (hôte ou embarqué).
/// Renvoie la liste des erreurs rencontrées (chaque étape est tentée).
fn restore_device(dev: &mut ManagedDevice, restore: &RestoreMode) -> Vec<String> {
    let mut errors = Vec::new();
    if let Err(err) = dev.ops.spy_stop() {
        errors.push(format!("arrêt de l'espion : {err}"));
    }
    match dev.ops.spy_set_mapping(&slots::DEFAULT_MAPPING) {
        Ok(_) => {}
        Err(err) => errors.push(format!("rétablissement du mappage usine : {err}")),
    }
    let result = match restore {
        RestoreMode::Host => dev.ops.set_onboard_mode(None),
        RestoreMode::Onboard(profile) => dev.ops.set_onboard_mode(Some(profile.unwrap_or(1))),
    };
    if let Err(err) = result {
        errors.push(format!("retour au mode d'origine : {err}"));
    }
    errors
}

/// Attend qu'un prédicat sur l'état partagé devienne vrai (utilisé par les tests et la CLI).
#[allow(dead_code)]
pub fn wait_until(handle: &EngineHandle, timeout: Duration, predicate: impl Fn(&SharedState) -> bool) -> bool {
    let start = std::time::Instant::now();
    loop {
        // Le verrou est relâché avant le prédicat : celui-ci peut consulter
        // d'autres parties de l'état partagé sans risque d'interblocage.
        let state = handle.shared.lock().unwrap().clone();
        if predicate(&state) {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Profile;

    fn ready_engine(demo: bool, config: Config) -> EngineHandle {
        let handle = spawn(demo, config);
        assert!(
            wait_until(&handle, Duration::from_secs(10), |s| s.phase == EnginePhase::Ready),
            "le moteur n'est jamais devenu prêt"
        );
        handle
    }

    fn dpi_of(shared: &SharedState, device: usize) -> Option<u16> {
        shared.snapshots.get(device).and_then(|s| s.dpi.as_ref()).map(|d| d.x)
    }

    #[test]
    fn demo_engine_discovers_and_applies_settings() {
        let handle = ready_engine(true, Config::default());
        let shared = handle.snapshot_shared();
        assert_eq!(shared.snapshots.len(), 1);
        assert!(shared.snapshots[0].simulated);
        assert_eq!(shared.snapshots[0].rgb.as_ref().map(|r| r.zone_count), Some(1));
        assert_eq!(dpi_of(&shared, 0), Some(1600));

        handle.send(Command::SetDpi { device: 0, dpi: 3200 });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(3200)));

        handle.send(Command::SetReportRate { device: 0, hz: 500 });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].report_rate.as_ref().map(|r| r.current_hz) == Some(500)
        }));

        handle.send(Command::SetSmartShift { device: 0, mode: 2, threshold: 40 });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].smart_shift.as_ref().map(|ss| (ss.mode, ss.threshold)) == Some((2, 40))
        }));

        handle.send(Command::SetRgb { device: 0, zone: 0, color: [1, 2, 3] });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0]
                .rgb
                .as_ref()
                .and_then(|r| r.last_color)
                == Some([1, 2, 3])
        }));
        handle.send(Command::ReleaseRgb { device: 0 });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].rgb.as_ref().and_then(|r| r.last_color).is_none()
        }));
    }

    #[test]
    fn auto_switch_applies_matching_profile_and_bindings() {
        let mut config = Config::default();
        config.auto_switch = true;
        let mut game = Profile::default_profile();
        game.name = "Jeu".into();
        game.app = Some("game.exe".into());
        game.dpi = Some(800);
        game.report_rate_hz = Some(1000);
        game.smart_shift = Some(model::SmartShiftSetting { mode: 2, threshold: 10 });
        game.buttons.insert(0x0053, Binding::Key { key: "F13".into(), ctrl: false, alt: false, shift: false, win: false });
        config.add_profile(game);
        config.macros.push(MacroDef::new("m1", "Macro 1"));
        config.routing_enabled = true;

        let handle = ready_engine(true, config);
        handle.send(Command::ForegroundExe("game.exe".into()));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.active_profile == "Jeu"));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));
        let shared = handle.snapshot_shared();
        assert_eq!(shared.foreground_exe.as_deref(), Some("game.exe"));
        assert_eq!(shared.snapshots[0].report_rate.as_ref().map(|r| r.current_hz), Some(1000));
        assert_eq!(shared.snapshots[0].smart_shift.as_ref().map(|s| s.mode), Some(2));
        {
            let routing = handle.routing.read().unwrap();
            assert!(routing.enabled);
            assert!(matches!(routing.bindings.get(&0x0053), Some(Binding::Key { key, .. }) if key == "F13"));
            assert_eq!(routing.macros.len(), 1);
        }

        handle.send(Command::ForegroundExe("explorer.exe".into()));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.active_profile == DEFAULT_PROFILE));
        {
            let routing = handle.routing.read().unwrap();
            assert!(routing.bindings.is_empty());
        }
    }

    #[test]
    fn host_actions_cycle_dpi_and_profiles() {
        let mut config = Config::default();
        config.devices.insert(
            logi_hid::mock::simulated_descriptor().key(),
            model::DeviceSettings { dpi_stages: vec![800, 1600, 3200], rgb: None },
        );
        let mut other = Profile::default_profile();
        other.name = "Autre".into();
        other.dpi = Some(1200);
        config.add_profile(other);
        let handle = ready_engine(true, config);

        handle.send(Command::HostAction(HostAction::DpiCycle));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));
        handle.send(Command::HostAction(HostAction::DpiCycle));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1600)));

        handle.send(Command::HostAction(HostAction::SmartShiftToggle));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].smart_shift.as_ref().map(|ss| ss.mode) == Some(1)
        }));

        handle.send(Command::HostAction(HostAction::ProfileNext));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.active_profile == "Autre"));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1200)));

        handle.send(Command::ApplyProfile { device: 0, name: "Inconnu".into() });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.logs.back().is_some_and(|l| l.level == LogLevel::Error && l.message.contains("Inconnu"))
        }));
    }

    fn probe(handle: &EngineHandle) -> TestProbe {
        // Le relevé précédent est effacé pour attendre le nouveau, pas l'ancien.
        handle.shared.lock().unwrap().test_probe = None;
        handle.send(Command::TestProbe);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.test_probe.is_some()));
        handle.snapshot_shared().test_probe.unwrap()
    }

    fn assert_factory_state(handle: &EngineHandle) {
        let probe = probe(handle);
        assert_eq!(&probe.mapping[..11], &slots::DEFAULT_MAPPING[..], "mappage usine rétabli");
        assert_eq!(probe.mode, Some(0x02), "mode hôte (mappage usine)");
    }

    /// Configuration de test du remap : G1 et G4 neutralisés (aucun clic réel
    /// émis pendant les tests), G5 en Passthrough (DPI Shift), G9 → palier DPI
    /// suivant, G8 → touche F13, G7 → profil suivant « Autre » (1200 DPI).
    fn remap_config(routing_enabled: bool) -> Config {
        let mut config = Config::default();
        config.devices.insert(
            logi_hid::mock::simulated_descriptor().key(),
            model::DeviceSettings { dpi_stages: vec![800, 1600, 3200], rgb: None },
        );
        let mut main = Profile::default_profile();
        main.buttons.clear();
        main.buttons.insert(0x0050, Binding::Disabled);
        main.buttons.insert(0x0053, Binding::Disabled);
        main.buttons.insert(0x00C4, Binding::DpiCycle);
        main.buttons.insert(
            0x00C5,
            Binding::Key { key: "F13".into(), ctrl: false, alt: false, shift: false, win: false },
        );
        main.buttons.insert(0x00C6, Binding::ProfileNext);
        config.profiles.clear();
        config.add_profile(main);
        let mut other = Profile::default_profile();
        other.name = "Autre".into();
        other.dpi = Some(1200);
        other.buttons.clear();
        config.add_profile(other);
        config.active_profile = DEFAULT_PROFILE.to_string();
        config.routing_enabled = routing_enabled;
        config
    }

    #[test]
    fn universal_remap_tracks_buttons_and_restores_the_mouse() {
        let handle = ready_engine(true, remap_config(true));
        assert!(
            wait_until(&handle, Duration::from_secs(5), |s| s.remap_active && s.remap_device == Some(0)),
            "le remap universel doit s'activer sur le périphérique simulé"
        );
        let shared = handle.snapshot_shared();
        assert_eq!(shared.remap_error, None);
        assert!(handle.routing.read().unwrap().host_remap);
        let probe_now = probe(&handle);
        assert_eq!(&probe_now.mapping[..11], &slots::REMAP_MAPPING[..]);
        assert_eq!(probe_now.mode, Some(0x02));
        assert_eq!(dpi_of(&shared, 0), Some(1600));

        // G5 (emplacement 5, bit 12) en Passthrough : DPI Shift maintenu tant
        // qu'appuyé (palier le plus bas configuré, ici 800 DPI).
        handle.send(Command::TestSpyMask(0x1000));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));
        // G1 neutralisé en plus (appui simultané) : le DPI reste au palier bas.
        handle.send(Command::TestSpyMask(0x1100));
        handle.send(Command::TestSpyMask(0x1000));
        assert_eq!(dpi_of(&handle.snapshot_shared(), 0), Some(800));

        // Mise en pause des remappings pendant que le bouton est tenu :
        // l'action est relâchée (DPI restauré) et la souris rendue au firmware.
        handle.send(Command::UpdateConfig(Box::new(remap_config(false))));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| !s.remap_active && s.remap_device.is_none()));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1600)));
        assert!(!handle.routing.read().unwrap().host_remap);
        assert_factory_state(&handle);
        // La notification « relâché » qui suit la pause est sans effet.
        handle.send(Command::TestSpyMask(0));
        assert_eq!(dpi_of(&handle.snapshot_shared(), 0), Some(1600));

        // Réactivation : mappage personnalisé + mode hôte de nouveau en place.
        handle.send(Command::UpdateConfig(Box::new(remap_config(true))));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));
        let probe_again = probe(&handle);
        assert_eq!(&probe_again.mapping[..11], &slots::REMAP_MAPPING[..]);
        assert_eq!(probe_again.mode, Some(0x02));

        // G9 (emplacement 9, arrivé par le hook souris) : palier DPI suivant.
        handle.send(Command::ButtonEvent { slot: 9, down: true });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));
        handle.send(Command::ButtonEvent { slot: 9, down: false });

        // G8 maintenu puis relâché : touche F13 émise puis relâchée, sans erreur.
        handle.send(Command::ButtonEvent { slot: 10, down: true });
        handle.send(Command::ButtonEvent { slot: 10, down: false });

        // G7 : profil suivant appliqué au matériel, le remap reste actif.
        handle.send(Command::ButtonEvent { slot: 11, down: true });
        handle.send(Command::ButtonEvent { slot: 11, down: false });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.active_profile == "Autre"));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1200)));
        assert!(handle.snapshot_shared().remap_active);

        // Un événement pour un emplacement invalide est ignoré.
        handle.send(Command::ButtonEvent { slot: 0, down: true });
        handle.send(Command::ButtonEvent { slot: 12, down: true });
        assert!(handle.snapshot_shared().remap_active);
    }

    #[test]
    fn shutdown_restores_the_mouse_before_the_engine_stops() {
        let handle = ready_engine(true, remap_config(true));
        assert!(
            wait_until(&handle, Duration::from_secs(5), |s| s.remap_active && s.remap_device == Some(0)),
            "le remap universel doit s'activer avant l'arrêt"
        );
        let during = probe(&handle);
        assert_eq!(&during.mapping[..11], &slots::REMAP_MAPPING[..]);
        assert_eq!(during.mode, Some(0x02));

        // Comme l'interface ou la CLI à la sortie : on attend la fin du moteur
        // puis on relit l'état laissé sur le matériel.
        handle.shutdown();
        let shared = handle.snapshot_shared();
        let after = shared.test_probe.expect("relevé final après arrêt");
        assert_eq!(&after.mapping[..11], &slots::DEFAULT_MAPPING[..], "mappage usine rétabli");
        assert_eq!(after.mode, Some(0x02), "mode d'origine restauré");
        assert!(!shared.remap_active);
        assert_eq!(shared.remap_device, None);
        assert!(!handle.routing.read().unwrap().host_remap);
    }
}
