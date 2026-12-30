use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use logi_hid::{BatteryInfo, DeviceSnapshot, RgbZoneEffect};
use serde::{Deserialize, Serialize};

use crate::devops::{discover_devices, ManagedDevice};
use crate::model::{
    self, Binding, Config, CustomRgbPreset, MacroDef, MacroPlayMode, RgbAnimationKind, RgbMode,
    RgbPresetEffect, RgbSetting, RgbSignal, SignalEffect, DEFAULT_PROFILE,
};
use crate::platform::{self, MouseButton};
use crate::rgb_live;
use crate::slots;

const MAX_LOGS: usize = 400;
/// Intervalle de relecture de la batterie (l'icône de notification est mise à jour en direct).
const BATTERY_POLL_INTERVAL: Duration = Duration::from_secs(20);
/// Cadence des animations RGB logicielles (~20 FPS).
const RGB_LIVE_INTERVAL: Duration = Duration::from_millis(50);
/// Cadence de surveillance RGB (détecte veille firmware 60s, retour embarqué ou chute SW).
const RGB_WATCHDOG_INTERVAL: Duration = Duration::from_secs(2);
/// Cadence de surveillance du remap universel (détecte perte du mode hôte, mappage 0x8110 ou veille).
#[cfg(not(test))]
const REMAP_WATCHDOG_INTERVAL: Duration = Duration::from_secs(2);
#[cfg(test)]
const REMAP_WATCHDOG_INTERVAL: Duration = Duration::from_millis(120);
/// Délai entre tentatives tant que la souris ne répond pas (veille profonde).
#[cfg(not(test))]
const REMAP_SLEEP_BACKOFF: Duration = Duration::from_secs(4);
#[cfg(test)]
const REMAP_SLEEP_BACKOFF: Duration = Duration::from_millis(200);
/// Temporisation minimale entre deux re-découvertes USB automatiques après erreur HID.
const REMAP_RESCAN_COOLDOWN: Duration = Duration::from_secs(12);
/// Ordre physique des LEDs 0x8081 sur la barre lumineuse en Y de la G502 X PLUS
/// (de gauche à droite, puis branche supérieure droite et pointe inférieure droite).
/// Vérifié par caméra sur matériel réel (centroïdes RGB).
const G502_PLUS_LED_ORDER: [u8; 8] = [3, 4, 8, 7, 6, 5, 2, 1];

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveSignalInfo {
    pub id: String,
    pub source: String,
    pub label: String,
    pub effect: SignalEffect,
    pub color: [u8; 3],
    pub priority: i32,
    pub remaining_ms: Option<u64>,
    pub active_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbApiStatus {
    pub enabled: bool,
    pub listening: bool,
    pub port: u16,
    pub error: Option<String>,
}

impl Default for RgbApiStatus {
    fn default() -> Self {
        Self {
            enabled: false,
            listening: false,
            port: crate::model::DEFAULT_RGB_API_PORT,
            error: None,
        }
    }
}

/// Échantillon de batterie pour l'historique et l'estimation d'autonomie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatterySample {
    pub ts_secs: u64,
    pub pct: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroPhase {
    Work,
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PomodoroStatus {
    pub phase: PomodoroPhase,
    pub remaining_secs: u32,
    pub total_secs: u32,
}

const MAX_BATTERY_HISTORY: usize = 120;
const MIC_POLL_INTERVAL: Duration = Duration::from_millis(750);
const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(220);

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
    pub foreground_title: Option<String>,
    pub hooks_active: bool,
    pub hooks_error: Option<String>,
    /// Remap universel actif (mode hôte + espion 0x8110 : les 11 boutons sont pilotés).
    pub remap_active: bool,
    /// Périphérique piloté par le remap universel.
    pub remap_device: Option<usize>,
    /// Dernière erreur d'activation du remap universel (effacée au succès).
    pub remap_error: Option<String>,
    /// Application au premier plan trop élevée pour recevoir les clics
    /// réinjectés (exécutée en administrateur) : le remap universel est
    /// suspendu tant qu'elle garde le focus.
    pub remap_suspended: Option<String>,
    /// Vrai tant qu'un bouton G-Shift est maintenu (couche 2 active).
    pub gshift_active: bool,
    /// État muet du micro Windows (uniquement renseigné quand la veille micro est active).
    pub mic_muted: Option<bool>,
    /// Historique récent de batterie (périphérique 0).
    pub battery_history: VecDeque<BatterySample>,
    /// Estimation d'autonomie restante en heures (d'après la pente de décharge).
    pub battery_estimate_hours: Option<f32>,
    /// Minuteur Pomodoro intégré (optionnel).
    pub pomodoro: Option<PomodoroStatus>,
    /// Signal RGB externe actuellement prioritaire (API HTTP / CLI / agent IA).
    pub active_signal: Option<ActiveSignalInfo>,
    /// Préréglages RGB personnalisés (synchronisés avec l'API et la config).
    pub custom_presets: Vec<CustomRgbPreset>,
    /// Compteur incrémenté lorsque l'API modifie les préréglages personnalisés.
    pub custom_presets_rev: u64,
    /// État du serveur HTTP local de l'API RGB.
    pub rgb_api_status: RgbApiStatus,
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
    /// Emplacements dont une action est actuellement maintenue par le moteur.
    pub held_slots: Vec<u8>,
    /// Masque des emplacements suivis par le moteur (plan courant).
    pub filter_mask: u16,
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
            foreground_title: None,
            hooks_active: false,
            hooks_error: None,
            remap_active: false,
            remap_device: None,
            remap_error: None,
            remap_suspended: None,
            gshift_active: false,
            mic_muted: None,
            battery_history: VecDeque::new(),
            battery_estimate_hours: None,
            pomodoro: None,
            active_signal: None,
            custom_presets: Vec::new(),
            custom_presets_rev: 0,
            rgb_api_status: RgbApiStatus::default(),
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
    /// Vrai quand le remap universel est actif : le hook souris laisse alors
    /// passer tous les clics (les boutons non remappés gardent leur canal HID
    /// direct, les autres sont muets et lus par l'espion 0x8110).
    pub host_remap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostAction {
    DpiCycle,
    SmartShiftToggle,
    ProfileNext,
    MicMuteToggle,
}

/// Commandes envoyées au thread moteur.
pub enum Command {
    Refresh,
    /// Arrête le moteur après avoir rendu le matériel (remap universel désactivé).
    Shutdown,
    UpdateConfig(Box<Config>),
    #[allow(dead_code)]
    ForegroundExe(String),
    ForegroundWindow { exe: String, title: String },
    /// Démarre un minuteur Pomodoro avec alerte RGB en fin de phase.
    StartPomodoro { work_mins: u16, break_mins: u16 },
    /// Arrête le minuteur Pomodoro actif.
    StopPomodoro,
    /// Vrai quand l'application au premier plan refuse les clics réinjectés
    /// (processus plus élevé que DFWGHub) : le remap universel est suspendu.
    InjectionBlocked(bool),
    HostAction(HostAction),
    SetDpi { device: usize, dpi: u16 },
    SetReportRate { device: usize, hz: u32 },
    SetSmartShift { device: usize, mode: u8, threshold: u8 },
    SetOnboard { device: usize, profile: Option<u8> },
    #[allow(dead_code)]
    SetRgb { device: usize, zone: u8, color: [u8; 3] },
    ApplyRgb { device: usize, setting: RgbSetting },
    ReleaseRgb { device: usize },
    /// Active ou remplace un signal RGB externe temporaire (priorité sur l'éclairage normal).
    SetRgbSignal(RgbSignal),
    /// Efface un signal externe (`Some(id)`) ou tous les signaux (`None`).
    ClearRgbSignal(Option<String>),
    /// Crée ou met à jour un préréglage RGB personnalisé persistant.
    UpsertCustomPreset(CustomRgbPreset),
    /// Supprime un préréglage RGB personnalisé.
    RemoveCustomPreset(String),
    /// Met à jour l'état publié du serveur HTTP local RGB.
    SetRgbApiStatus(RgbApiStatus),
    ApplyProfile { device: usize, name: String },
    /// Message libre à ajouter au journal (retour d'action de l'interface).
    HostNotice { level: LogLevel, message: String },
    /// Test : simule une notification de l'espion (masque d'emplacements).
    #[cfg(test)]
    TestSpyMask(u16),
    /// Test : relit le mappage et le mode du périphérique piloté.
    #[cfg(test)]
    TestProbe,
    /// Test : simule une veille / réinitialisation firmware du périphérique.
    #[cfg(test)]
    TestSimulateSleepReset { reset_onboard_mode: bool },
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
    let mut shared_init = SharedState::new(active.clone());
    shared_init.custom_presets = config.rgb_custom_presets.clone();
    let shared = Arc::new(Mutex::new(shared_init));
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
                remap_retry_failures: 0,
                remap_last_error: None,
                last_auto_rescan: None,
                remap_transport_error: false,
                rgb_live: None,
                rgb_claimed: HashSet::new(),
                rgb_active: HashMap::new(),
                rgb_signals: HashMap::new(),
                rgb_signal_seq: 0,
                rgb_signal_last_frame: None,
                rgb_signal_last_sent: Instant::now(),
                rgb_signal_last_recover: Instant::now(),
                rgb_restore_onboard: HashMap::new(),
                user_forced_onboard: HashSet::new(),
                fg_blocks_injection: false,
                mic_monitor: rgb_live::MicMuteMonitor::default(),
                last_mic_muted: None,
                last_low_bat_alert: None,
                full_bat_alerted: false,
                pomodoro: None,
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
    /// Nombre d'échecs consécutifs de réarmement du remap (veille / erreur HID).
    remap_retry_failures: u8,
    /// Dernière erreur de réarmement journalisée (évite le spam pendant la veille).
    remap_last_error: Option<String>,
    /// Horodatage de la dernière re-découverte USB automatique.
    last_auto_rescan: Option<Instant>,
    /// Vrai si la dernière erreur du remap vient du transport HID (handle mort).
    remap_transport_error: bool,
    /// Boucle d'animation RGB logicielle active (animations / écran / audio).
    rgb_live: Option<ActiveRgbLive>,
    /// Périphériques dont le contrôle logiciel RGB est actuellement réclamé.
    rgb_claimed: HashSet<usize>,
    /// Dernier réglage RGB actif par périphérique (restauré par le watchdog / remap).
    rgb_active: HashMap<usize, RgbSetting>,
    /// Signaux RGB externes actifs (indexés par `id`, priorité puis plus récent).
    rgb_signals: HashMap<String, ActiveSignal>,
    /// Compteur monotone pour départager les signaux de même priorité.
    rgb_signal_seq: u64,
    /// Dernière trame envoyée pour le signal actif (évite les écritures HID redondantes).
    rgb_signal_last_frame: Option<[[u8; 3]; 8]>,
    rgb_signal_last_sent: Instant,
    rgb_signal_last_recover: Instant,
    /// Profil embarqué d'origine mémorisé avant la première prise de contrôle RGB.
    rgb_restore_onboard: HashMap<usize, Option<u8>>,
    /// Périphériques volontairement passés en mode embarqué par l'utilisateur.
    user_forced_onboard: HashSet<usize>,
    /// Application au premier plan plus élevée que DFWGHub : le remap
    /// universel reste suspendu (les boutons suivent leur action native).
    fg_blocks_injection: bool,
    /// Moniteur paresseux d'état muet du micro Windows (interrogé uniquement si activé).
    mic_monitor: rgb_live::MicMuteMonitor,
    last_mic_muted: Option<bool>,
    last_low_bat_alert: Option<Instant>,
    full_bat_alerted: bool,
    pomodoro: Option<ActivePomodoro>,
    /// Signalé quand la boucle s'achève et que le matériel a été rendu.
    done: Arc<(Mutex<bool>, Condvar)>,
}

struct ActivePomodoro {
    phase: PomodoroPhase,
    break_secs: u32,
    total_secs: u32,
    deadline: Instant,
}

#[derive(Debug, Clone)]
enum PendingGesture {
    /// Bouton maintenu avant expiration de `hold_ms`.
    Holding {
        pressed_at: Instant,
        hold_ms: u32,
        tap: Binding,
        hold: Option<Binding>,
        double_tap: Option<Binding>,
    },
    /// Relâché une première fois : on attend un éventuel second clic dans `DOUBLE_TAP_WINDOW`.
    AwaitingDouble {
        released_at: Instant,
        tap: Binding,
    },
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
    GShift,
    /// Garde une macro `WhileHeld` active jusqu'au relâchement.
    MacroHeld(Arc<AtomicBool>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiveRgbKind {
    Animation,
    Wave,
    Pulsar,
    ScreenSampler,
    AudioVisualizer,
}

/// Signal externe vivant côté moteur.
#[derive(Debug, Clone)]
struct ActiveSignal {
    signal: RgbSignal,
    started: Instant,
    expires_at: Option<Instant>,
    seq: u64,
}

/// État d'une boucle d'animation RGB temps réel côté hôte.
struct ActiveRgbLive {
    device: usize,
    setting: RgbSetting,
    started: Instant,
    smoothed: [[u8; 3]; 8],
    audio: rgb_live::AudioMeter,
    kind: LiveRgbKind,
    last_sent: Instant,
    consecutive_errors: u8,
    last_recover: Instant,
    last_state_check: Instant,
}

/// Session de remap universel : un périphérique en mode hôte dont le mappage
/// 0x8110 est personnalisé, espion démarré.
struct RemapSession {
    device: usize,
    spy_index: u8,
    restore: RestoreMode,
    /// Mappage 0x8110 écrit pour le plan courant (canal HID direct ou muet).
    mapping: [u8; 11],
    /// Emplacements dont les appuis sont traités par le moteur (masque espion).
    filter_mask: u16,
    /// Dernier masque d'emplacements vu dans les notifications de l'espion
    /// (déjà filtré par `filter_mask`).
    prev_mask: u16,
    /// Actions actuellement maintenues, par emplacement.
    held: BTreeMap<u8, HeldAction>,
    /// Vrai tant qu'un bouton G-Shift est enfoncé (couche 2 active).
    gshift_active: bool,
    /// Gestes multi-actions en attente (appui long / double-clic).
    pending_gestures: HashMap<u8, PendingGesture>,
    /// Drapeaux d'arrêt des macros en mode `Toggle`, indexés par `macro_id`.
    toggled_macros: HashMap<String, Arc<AtomicBool>>,
    /// DPI à restaurer quand le maintenir DPI Shift est relâché.
    shift_saved_dpi: Option<u16>,
    /// Vrai quand le périphérique n'a pas répondu (veille / déconnexion).
    was_unreachable: bool,
    /// Vrai quand le mode hôte, le mappage 0x8110 ou l'espion doivent être réarmés.
    needs_rearm: bool,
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
        let mut next_rgb_tick = Instant::now() + RGB_LIVE_INTERVAL;
        let mut next_remap_watchdog = Instant::now() + REMAP_WATCHDOG_INTERVAL;
        let mut next_rgb_watchdog = Instant::now() + RGB_WATCHDOG_INTERVAL;
        let mut next_mic_poll = Instant::now() + MIC_POLL_INTERVAL;
        let mut next_pomo_tick = Instant::now() + Duration::from_secs(1);
        'commands: loop {
            let now = Instant::now();
            if now >= next_battery_poll {
                next_battery_poll = now + BATTERY_POLL_INTERVAL;
                self.refresh_batteries();
            }
            if self.config.rgb_mic_mute_enabled && now >= next_mic_poll {
                next_mic_poll = now + MIC_POLL_INTERVAL;
                self.tick_mic_mute();
            }
            if self.pomodoro.is_some() && now >= next_pomo_tick {
                next_pomo_tick = now + Duration::from_secs(1);
                self.tick_pomodoro();
            }
            if self
                .remap
                .as_ref()
                .is_some_and(|s| !s.pending_gestures.is_empty())
            {
                self.tick_gestures();
            }
            if self.config.routing_enabled
                && !self.fg_blocks_injection
                && (now >= next_remap_watchdog
                    || self.remap.as_ref().is_some_and(|s| s.needs_rearm))
            {
                self.check_remap_watchdog();
                let backoff = self.remap_retry_failures > 0
                    || self.remap.as_ref().is_some_and(|s| s.was_unreachable);
                next_remap_watchdog = Instant::now()
                    + if backoff {
                        REMAP_SLEEP_BACKOFF
                    } else {
                        REMAP_WATCHDOG_INTERVAL
                    };
            }
            if !self.rgb_signals.is_empty() && now >= next_rgb_tick {
                next_rgb_tick = now + RGB_LIVE_INTERVAL;
                self.tick_rgb_signals();
            } else if self.rgb_live.is_some() && now >= next_rgb_tick {
                next_rgb_tick = now + RGB_LIVE_INTERVAL;
                self.tick_rgb_live();
            }
            if !self.rgb_active.is_empty()
                && self.rgb_signals.is_empty()
                && now >= next_rgb_watchdog
            {
                next_rgb_watchdog = now + RGB_WATCHDOG_INTERVAL;
                self.check_rgb_watchdog();
            }
            if self.remap.is_some() {
                // Remap universel actif : on traite les commandes sans bloquer
                // puis on sonde l'espion de boutons (les appuis des boutons
                // remappés arrivent par les notifications 0x8110).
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
                let wait = if self.rgb_live.is_some() || !self.rgb_signals.is_empty() {
                    Duration::from_millis(45)
                } else {
                    Duration::from_millis(150)
                };
                match rx.recv_timeout(wait) {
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
        // Rendre l'éclairage RGB réclamé avant l'arrêt.
        self.rgb_live = None;
        self.rgb_signals.clear();
        self.rgb_active.clear();
        let remap_dev = self.remap.as_ref().map(|r| r.device);
        let claimed: Vec<usize> = self.rgb_claimed.drain().collect();
        for idx in claimed {
            let restore_onb = self.rgb_restore_onboard.remove(&idx);
            if let Some(dev) = self.devices.get_mut(idx) {
                let _ = dev.ops.rgb_release();
                if remap_dev != Some(idx) {
                    if let Some(profile) = restore_onb {
                        let _ = dev.ops.set_onboard_mode(Some(profile.unwrap_or(1)));
                    }
                }
            }
        }
        self.rgb_restore_onboard.clear();
        // Toujours rendre la souris avant de sortir : sans cela, un arrêt
        // brutal laisserait le mode hôte et le mappage muet en place.
        self.deactivate_remap("arrêt du moteur", false);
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
        let held_slots: Vec<u8> = self
            .remap
            .as_ref()
            .map(|session| session.held.keys().copied().collect())
            .unwrap_or_default();
        let filter_mask = self
            .remap
            .as_ref()
            .map(|session| session.filter_mask)
            .unwrap_or(0);
        let probe = self.devices.iter_mut().find_map(|dev| {
            let mapping = dev.ops.spy_mapping().ok()?;
            if mapping.is_empty() {
                return None;
            }
            let mode = dev.ops.onboard_mode_code().ok().flatten();
            Some(TestProbe {
                mapping,
                mode,
                held_slots: held_slots.clone(),
                filter_mask,
            })
        });
        self.shared.lock().unwrap().test_probe = probe;
    }

    fn rescan(&mut self) {
        // Le remap universel doit rendre le matériel avant que ses handles ne
        // soient remplacés (sinon la souris resterait en mode hôte + mappage muet).
        if self.remap.is_some() {
            self.deactivate_remap("recherche de périphériques", false);
        }
        self.rgb_live = None;
        self.rgb_claimed.clear();
        self.rgb_active.clear();
        self.rgb_restore_onboard.clear();
        self.user_forced_onboard.clear();
        {
            let mut shared = self.shared.lock().unwrap();
            shared.phase = EnginePhase::Discovering;
        }
        let mut devices = discover_devices(self.demo);
        let snapshots: Vec<DeviceSnapshot> = devices.iter_mut().map(|d| d.ops.snapshot()).collect();
        let saved_rgb: Vec<(usize, RgbSetting)> = snapshots
            .iter()
            .enumerate()
            .filter_map(|(idx, snap)| {
                let setting = self.config.effective_rgb(&self.active_profile, &snap.key)?;
                if setting.enabled && snap.rgb.is_some() {
                    Some((idx, setting))
                } else {
                    None
                }
            })
            .collect();
        self.devices = devices;
        self.manual_dpi_stage.clear();
        let count = snapshots.len();
        let initial_bat = snapshots.first().and_then(|s| s.battery.clone());
        {
            let mut shared = self.shared.lock().unwrap();
            shared.snapshots = snapshots;
            shared.phase = EnginePhase::Ready;
        }
        if let Some(info) = initial_bat {
            self.record_battery_sample(&info);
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
        for idx in 0..self.devices.len() {
            self.ensure_report_rate(idx, true);
        }
        if let Some(dpi) = self.config.profile(&self.active_profile).and_then(|p| p.dpi) {
            if !self.devices.is_empty() {
                self.op_set_dpi(0, dpi);
            }
        }
        let win_lighting_active = !self.demo
            && crate::rgb_live::windows_dynamic_lighting_enabled() == Some(true);
        if win_lighting_active {
            if !saved_rgb.is_empty() {
                self.log(
                    LogLevel::Info,
                    "Éclairage dynamique Windows actif : profil LIGHTSYNC non appliqué au démarrage.",
                );
            }
        } else {
            for (idx, setting) in saved_rgb {
                self.op_apply_rgb(idx, setting);
            }
        }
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
        if !fresh.is_empty() {
            let mut dev0_bat = None;
            {
                let mut shared = self.shared.lock().unwrap();
                for (index, info) in fresh {
                    if index == 0 {
                        dev0_bat = Some(info.clone());
                    }
                    if let Some(snapshot) = shared.snapshots.get_mut(index) {
                        if snapshot.battery.as_ref() != Some(&info) {
                            snapshot.battery = Some(info);
                        }
                    }
                }
            }
            if let Some(info) = dev0_bat {
                self.record_battery_sample(&info);
                self.check_battery_alerts(&info);
            }
        }
        for idx in 0..self.devices.len() {
            self.ensure_report_rate(idx, false);
        }
    }

    fn record_battery_sample(&mut self, info: &BatteryInfo) {
        let Some(pct) = info.percentage else {
            return;
        };
        let ts_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut shared = self.shared.lock().unwrap();
        let should_push = shared
            .battery_history
            .back()
            .is_none_or(|last| last.pct != pct || last.charging != info.charging || ts_secs >= last.ts_secs + 60);
        if should_push {
            shared.battery_history.push_back(BatterySample {
                ts_secs,
                pct,
                charging: info.charging,
            });
            while shared.battery_history.len() > MAX_BATTERY_HISTORY {
                shared.battery_history.pop_front();
            }
        }
        shared.battery_estimate_hours = estimate_battery_hours(&shared.battery_history);
    }

    fn check_battery_alerts(&mut self, info: &BatteryInfo) {
        let Some(pct) = info.percentage else {
            return;
        };
        if !info.charging {
            self.full_bat_alerted = false;
        }
        if !self.config.rgb_battery_alerts {
            return;
        }
        let now = Instant::now();
        if !info.charging && pct <= 15 {
            let cooldown_ok = self
                .last_low_bat_alert
                .is_none_or(|prev| now.duration_since(prev) >= Duration::from_secs(300));
            if cooldown_ok {
                self.last_low_bat_alert = Some(now);
                self.op_set_rgb_signal(RgbSignal {
                    id: "sys_battery_low".into(),
                    source: "batterie".into(),
                    label: Some(format!("Batterie faible ({pct} %)")),
                    color: [255, 28, 28],
                    secondary_color: Some([0, 0, 0]),
                    effect: SignalEffect::Flash,
                    speed_ms: 500,
                    brightness: 100,
                    duration_ms: Some(2_500),
                    priority: 90,
                    progress: None,
                    leds: None,
                });
            }
        } else if info.charging && pct == 100 && !self.full_bat_alerted {
            self.full_bat_alerted = true;
            self.op_set_rgb_signal(RgbSignal {
                id: "sys_battery_full".into(),
                source: "batterie".into(),
                label: Some("Batterie chargée (100 %)".into()),
                color: [0, 230, 80],
                secondary_color: None,
                effect: SignalEffect::Solid,
                speed_ms: 500,
                brightness: 90,
                duration_ms: Some(4_000),
                priority: 65,
                progress: None,
                leds: None,
            });
        }
    }

    fn apply_mic_mute_state(&mut self, muted: Option<bool>) {
        if muted == self.last_mic_muted {
            return;
        }
        self.last_mic_muted = muted;
        self.shared.lock().unwrap().mic_muted = muted;
        if !self.config.rgb_mic_mute_enabled {
            return;
        }
        if muted == Some(true) {
            self.op_set_rgb_signal(RgbSignal {
                id: "sys_mic_mute".into(),
                source: "micro".into(),
                label: Some("Micro coupé".into()),
                color: [255, 25, 25],
                secondary_color: None,
                effect: SignalEffect::Solid,
                speed_ms: 500,
                brightness: 95,
                duration_ms: None,
                priority: 35,
                progress: None,
                leds: None,
            });
        } else {
            self.op_clear_rgb_signal(Some("sys_mic_mute".into()));
        }
    }

    fn toggle_mic_mute(&mut self) {
        if self.demo {
            let next = !self.last_mic_muted.unwrap_or(false);
            self.apply_mic_mute_state(Some(next));
            self.log(
                LogLevel::Info,
                if next {
                    "Micro Windows coupé (démo)."
                } else {
                    "Micro Windows réactivé (démo)."
                },
            );
            return;
        }
        match self.mic_monitor.toggle_mute() {
            Ok(next) => {
                self.apply_mic_mute_state(Some(next));
                self.log(
                    LogLevel::Info,
                    if next {
                        "Micro Windows coupé (WASAPI)."
                    } else {
                        "Micro Windows réactivé (WASAPI)."
                    },
                );
            }
            Err(err) => {
                self.log(LogLevel::Warn, format!("Bascule micro : {err}"));
            }
        }
    }

    fn tick_mic_mute(&mut self) {
        let muted = self.mic_monitor.is_muted();
        self.apply_mic_mute_state(muted);
    }

    fn tick_pomodoro(&mut self) {
        let now = Instant::now();
        let Some(pomo) = self.pomodoro.as_mut() else {
            return;
        };
        if now >= pomo.deadline {
            match pomo.phase {
                PomodoroPhase::Work => {
                    let break_secs = pomo.break_secs.max(60);
                    pomo.phase = PomodoroPhase::Break;
                    pomo.total_secs = break_secs;
                    pomo.deadline = now + Duration::from_secs(break_secs as u64);
                    self.shared.lock().unwrap().pomodoro = Some(PomodoroStatus {
                        phase: PomodoroPhase::Break,
                        remaining_secs: break_secs,
                        total_secs: break_secs,
                    });
                    self.op_set_rgb_signal(RgbSignal {
                        id: "sys_pomodoro".into(),
                        source: "pomodoro".into(),
                        label: Some("Pause Pomodoro !".into()),
                        color: [0, 230, 80],
                        secondary_color: Some([0, 60, 20]),
                        effect: SignalEffect::Pulse,
                        speed_ms: 800,
                        brightness: 100,
                        duration_ms: Some(6_000),
                        priority: 85,
                        progress: None,
                        leds: None,
                    });
                }
                PomodoroPhase::Break => {
                    self.pomodoro = None;
                    self.shared.lock().unwrap().pomodoro = None;
                    self.op_set_rgb_signal(RgbSignal {
                        id: "sys_pomodoro".into(),
                        source: "pomodoro".into(),
                        label: Some("Reprise Pomodoro !".into()),
                        color: [0, 229, 255],
                        secondary_color: None,
                        effect: SignalEffect::Flash,
                        speed_ms: 600,
                        brightness: 100,
                        duration_ms: Some(5_000),
                        priority: 85,
                        progress: None,
                        leds: None,
                    });
                }
            }
        } else {
            let rem = pomo.deadline.duration_since(now).as_secs() as u32;
            let status = PomodoroStatus {
                phase: pomo.phase,
                remaining_secs: rem,
                total_secs: pomo.total_secs,
            };
            self.shared.lock().unwrap().pomodoro = Some(status);
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            // Intercepté par la boucle principale de Worker::run.
            Command::Shutdown => {}
            Command::Refresh => self.rescan(),
            Command::UpdateConfig(config) => self.update_config(*config),
            Command::ForegroundExe(exe) => self.handle_foreground(exe, String::new()),
            Command::ForegroundWindow { exe, title } => self.handle_foreground(exe, title),
            Command::StartPomodoro { work_mins, break_mins } => {
                let work_secs = (work_mins.clamp(1, 180) as u32) * 60;
                let break_secs = (break_mins.clamp(1, 60) as u32) * 60;
                self.pomodoro = Some(ActivePomodoro {
                    phase: PomodoroPhase::Work,
                    break_secs,
                    total_secs: work_secs,
                    deadline: Instant::now() + Duration::from_secs(work_secs as u64),
                });
                self.shared.lock().unwrap().pomodoro = Some(PomodoroStatus {
                    phase: PomodoroPhase::Work,
                    remaining_secs: work_secs,
                    total_secs: work_secs,
                });
                self.log(
                    LogLevel::Info,
                    format!("Pomodoro démarré : {work_mins} min travail / {break_mins} min pause."),
                );
            }
            Command::StopPomodoro => {
                self.pomodoro = None;
                self.shared.lock().unwrap().pomodoro = None;
                self.op_clear_rgb_signal(Some("sys_pomodoro".into()));
                self.log(LogLevel::Info, "Pomodoro arrêté.");
            }
            Command::InjectionBlocked(blocked) => self.set_injection_blocked(blocked),
            Command::HostAction(action) => self.host_action(action),
            #[cfg(test)]
            Command::TestSpyMask(mask) => {
                if self.remap.is_some() {
                    self.on_spy_mask(mask);
                }
            }
            #[cfg(test)]
            Command::TestProbe => self.capture_test_probe(),
            #[cfg(test)]
            Command::TestSimulateSleepReset { reset_onboard_mode } => {
                if let Some(dev) = self.devices.first_mut() {
                    dev.ops.simulate_sleep_reset(reset_onboard_mode);
                }
            }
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
            Command::ApplyRgb { device, setting } => self.op_apply_rgb(device, setting),
            Command::ReleaseRgb { device } => self.op_release_rgb(device),
            Command::SetRgbSignal(signal) => self.op_set_rgb_signal(signal),
            Command::ClearRgbSignal(id) => self.op_clear_rgb_signal(id),
            Command::UpsertCustomPreset(preset) => match self.config.upsert_custom_preset(preset) {
                Ok(saved) => {
                    let mut shared = self.shared.lock().unwrap();
                    shared.custom_presets = self.config.rgb_custom_presets.clone();
                    shared.custom_presets_rev += 1;
                    drop(shared);
                    if !self.demo {
                        let _ = model::save_config(&self.config);
                    }
                    self.log(
                        LogLevel::Ok,
                        format!("Préréglage RGB personnalisé enregistré : « {} ».", saved.name),
                    );
                }
                Err(err) => self.log(LogLevel::Warn, format!("Préréglage RGB invalide : {err}")),
            },
            Command::RemoveCustomPreset(name) => {
                if self.config.remove_custom_preset(&name) {
                    let mut shared = self.shared.lock().unwrap();
                    shared.custom_presets = self.config.rgb_custom_presets.clone();
                    shared.custom_presets_rev += 1;
                    drop(shared);
                    if !self.demo {
                        let _ = model::save_config(&self.config);
                    }
                    self.log(
                        LogLevel::Info,
                        format!("Préréglage RGB personnalisé supprimé : « {name} »."),
                    );
                }
            }
            Command::SetRgbApiStatus(status) => {
                self.shared.lock().unwrap().rgb_api_status = status;
            }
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
        self.shared.lock().unwrap().custom_presets = self.config.rgb_custom_presets.clone();
        // Active, met à jour ou arrête le remap universel selon l'interrupteur
        // « Activer les remappings » (les liaisons sont relues à chaque appui).
        self.sync_remap();
        if !self.config.rgb_mic_mute_enabled && self.last_mic_muted.is_some() {
            self.last_mic_muted = None;
            self.shared.lock().unwrap().mic_muted = None;
            self.op_clear_rgb_signal(Some("sys_mic_mute".into()));
        }
        if self.config.auto_switch {
            let (exe, title) = {
                let s = self.shared.lock().unwrap();
                (s.foreground_exe.clone(), s.foreground_title.clone().unwrap_or_default())
            };
            if let Some(exe) = exe {
                self.handle_foreground(exe, title);
            }
        }
    }

    fn handle_foreground(&mut self, exe: String, title: String) {
        {
            let mut shared = self.shared.lock().unwrap();
            shared.foreground_exe = Some(exe.clone());
            shared.foreground_title = (!title.is_empty()).then(|| title.clone());
        }
        if !self.config.auto_switch {
            return;
        }
        let profile_name = self.config.profile_for_window(&exe, &title).name.clone();
        if profile_name != self.active_profile {
            let ctx = if title.is_empty() {
                exe
            } else {
                format!("{exe} ({title})")
            };
            self.log(
                LogLevel::Info,
                format!("Fenêtre active : {ctx} → profil « {profile_name} »"),
            );
            self.switch_profile(&profile_name, true);
        }
    }

    /// Windows (UIPI) refuse les clics réinjectés vers une application plus
    /// élevée que DFWGHub (lancée en administrateur, par exemple). Tant qu'une
    /// telle application a le focus, le remap universel est suspendu pour que
    /// les boutons restent natifs, puis réactivé dès qu'on la quitte.
    fn set_injection_blocked(&mut self, blocked: bool) {
        if self.fg_blocks_injection == blocked {
            return;
        }
        self.fg_blocks_injection = blocked;
        if blocked {
            let name = self
                .shared
                .lock()
                .unwrap()
                .foreground_exe
                .clone()
                .unwrap_or_else(|| "application élevée".to_string());
            self.shared.lock().unwrap().remap_suspended = Some(name.clone());
            self.log(
                LogLevel::Warn,
                format!(
                    "Application élevée au premier plan ({name}) : Windows y refuse les clics réinjectés ; remap universel suspendu, boutons rendus au firmware."
                ),
            );
        } else {
            self.shared.lock().unwrap().remap_suspended = None;
            if self.config.routing_enabled {
                self.log(
                    LogLevel::Info,
                    "Retour à une application standard : réactivation du remap universel.".to_string(),
                );
            }
        }
        self.sync_remap();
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
        // Le plan matériel suit les liaisons du nouveau profil (canaux directs
        // pour les boutons en « défaut natif », muet + espion pour les autres).
        self.sync_plan();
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
        } else {
            self.ensure_report_rate(device, false);
        }
        if let Some(shift) = profile.smart_shift {
            self.op_set_smart_shift(device, shift.mode, shift.threshold);
            applied += 1;
        }
        let win_lighting_active = !self.demo
            && crate::rgb_live::windows_dynamic_lighting_enabled() == Some(true);
        if !win_lighting_active {
            if let Some(setting) = profile.rgb {
                if setting.enabled {
                    self.op_apply_rgb(device, setting);
                    applied += 1;
                } else if self.rgb_claimed.contains(&device) || self.rgb_active.contains_key(&device)
                {
                    self.op_release_rgb(device);
                }
            } else if let Some(key) = self.devices.get(device).map(|d| d.descriptor.key()) {
                if let Some(default_rgb) = self
                    .config
                    .devices
                    .get(&key)
                    .and_then(|d| d.rgb)
                    .filter(|s| s.enabled)
                {
                    if self.rgb_active.get(&device) != Some(&default_rgb) {
                        self.op_apply_rgb(device, default_rgb);
                    }
                }
            }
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
            HostAction::MicMuteToggle => self.toggle_mic_mute(),
        }
    }

    /// Palier DPI suivant (`delta > 0`) ou précédent (`delta < 0`) dans la liste
    /// configurée. Si `dpi_cycle` est vrai (défaut), boucle entre max et min ;
    /// sinon s'arrête en butée au palier max (G8) et au palier min (G7).
    fn dpi_step(&mut self, delta: i8) {
        let Some(key) = self.devices.first().map(|d| d.descriptor.key()) else {
            self.log(LogLevel::Warn, "Palier DPI : aucun périphérique.");
            return;
        };
        let mut stages = self.config.effective_dpi_stages(&self.active_profile, &key);
        let dpi_cycle = self.config.effective_dpi_cycle(&self.active_profile, &key);
        stages.sort_unstable();
        stages.dedup();
        if stages.is_empty() {
            self.log(
                LogLevel::Warn,
                "Aucun palier DPI configuré (onglet Capteurs → Paliers DPI).",
            );
            return;
        }
        let len = stages.len();
        let next = if dpi_cycle {
            // Premier appui vers le haut : premier palier configuré ; ensuite :
            // palier suivant en boucle. Vers le bas : dernier palier d'abord.
            match self.manual_dpi_stage.get(&0).copied() {
                Some(current) if delta >= 0 => (current + (delta as usize).max(1)) % len,
                Some(current) => (current + len - ((-delta) as usize % len)) % len,
                None if delta >= 0 => 0,
                None => len - 1,
            }
        } else {
            let current_dpi = self
                .shared
                .lock()
                .unwrap()
                .snapshots
                .first()
                .and_then(|s| s.dpi.as_ref())
                .map(|d| d.x);
            if delta >= 0 {
                match current_dpi {
                    Some(cur) => match stages.iter().position(|&s| s > cur) {
                        Some(idx) => idx,
                        None => {
                            self.manual_dpi_stage.insert(0, len - 1);
                            return;
                        }
                    },
                    None => {
                        let prev = self.manual_dpi_stage.get(&0).copied();
                        let idx = prev.map(|c| (c + 1).min(len - 1)).unwrap_or(0);
                        if prev == Some(idx) && idx == len - 1 {
                            return;
                        }
                        idx
                    }
                }
            } else {
                match current_dpi {
                    Some(cur) => match stages.iter().rposition(|&s| s < cur) {
                        Some(idx) => idx,
                        None => {
                            self.manual_dpi_stage.insert(0, 0);
                            return;
                        }
                    },
                    None => {
                        let prev = self.manual_dpi_stage.get(&0).copied();
                        let idx = prev.map(|c| c.saturating_sub(1)).unwrap_or(0);
                        if prev == Some(idx) && idx == 0 {
                            return;
                        }
                        idx
                    }
                }
            }
        };
        self.manual_dpi_stage.insert(0, next);
        self.op_set_dpi(0, stages[next]);
        let flash_enabled = self.config.effective_dpi_flash(&self.active_profile, &key);
        let colors = self
            .config
            .effective_dpi_stage_colors(&self.active_profile, &key, stages.len());
        let color = colors
            .get(next)
            .copied()
            .unwrap_or(model::DEFAULT_DPI_STAGE_COLORS[0]);
        let win_lighting_active = !self.demo
            && crate::rgb_live::windows_dynamic_lighting_enabled() == Some(true);
        if flash_enabled && !win_lighting_active {
            self.op_set_rgb_signal(RgbSignal {
                id: "dpi_flash".into(),
                source: "dpi".into(),
                label: Some(format!("{} DPI", stages[next])),
                color,
                secondary_color: None,
                effect: SignalEffect::Solid,
                speed_ms: 500,
                brightness: 100,
                duration_ms: Some(900),
                priority: 85,
                progress: None,
                leds: None,
            });
        }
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
        let candidate = if self.config.routing_enabled && !self.fg_blocks_injection {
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
                if session.device == device && session.spy_index == spy_index =>
            {
                // Même périphérique : on met simplement le plan à jour si les
                // liaisons du profil actif ont changé.
                self.sync_plan();
            }
            (Some(_), _) => {
                self.deactivate_remap("conditions du remap modifiées", true);
                if let Some((device, spy_index)) = candidate {
                    self.activate_remap(device, spy_index);
                }
            }
        }
        self.publish_remap();
    }

    /// Plan matériel courant : mappage 0x8110 et masque des emplacements
    /// suivis par le moteur, d'après les liaisons du profil actif. Un bouton
    /// en « défaut natif » qui a un canal HID standard reste direct ; tout le
    /// reste (remappé ou sans canal standard) est muet et lu par l'espion.
    fn current_plan(&self) -> ([u8; 11], u16) {
        let gshift = self.remap.as_ref().is_some_and(|s| s.gshift_active);
        slots::plan(|slot| {
            let cid = slots::slot_cid(slot);
            let normal_passthrough = self
                .config
                .profile(&self.active_profile)
                .and_then(|p| p.buttons.get(&cid))
                .is_none_or(|b| matches!(b, Binding::Passthrough));
            if !gshift {
                normal_passthrough
            } else {
                let gshift_passthrough = self
                    .config
                    .profile(&self.active_profile)
                    .and_then(|p| p.gshift_buttons.get(&cid))
                    .is_none_or(|b| matches!(b, Binding::Passthrough));
                normal_passthrough && gshift_passthrough
            }
        })
    }

    fn activate_remap(&mut self, device: usize, spy_index: u8) {
        self.activate_remap_inner(device, spy_index, false);
    }

    fn activate_remap_inner(&mut self, device: usize, spy_index: u8, quiet: bool) {
        let (mapping, filter_mask) = self.current_plan();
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
        let mut is_hid_error = false;
        let setup = (|| -> Result<(), String> {
            dev.ops.spy_set_mapping(&mapping).map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("écriture du mappage 0x8110 : {err}")
            })?;
            dev.ops.set_host_mode().map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("passage en mode hôte : {err}")
            })?;
            // Purge les notifications antérieures au démarrage de l'espion.
            dev.ops.clear_spy_notifications();
            for _ in 0..32 {
                match dev.ops.spy_poll(spy_index, 0) {
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => break,
                }
            }
            match dev.ops.spy_start() {
                Ok(true) => {}
                Ok(false) => return Err("espion 0x8110 absent".to_string()),
                Err(err) => {
                    is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                    return Err(format!("démarrage de l'espion : {err}"));
                }
            }
            // Relecture de contrôle : mappage personnalisé et mode hôte actifs.
            let readback = dev.ops.spy_mapping().map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("relecture du mappage 0x8110 : {err}")
            })?;
            if readback.len() >= 11 && readback[..11] != mapping[..] {
                return Err(format!(
                    "mappage relu inattendu : {:02X?}",
                    &readback[..11]
                ));
            }
            let mode = dev.ops.onboard_mode_code().map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("lecture du mode 0x8100 : {err}")
            })?;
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
            self.remap_retry_failures = self.remap_retry_failures.saturating_add(1);
            self.remap_transport_error = is_hid_error;
            if !quiet || self.remap_last_error.as_deref() != Some(message.as_str()) {
                self.log(
                    LogLevel::Error,
                    format!("Remap universel impossible : {message}. Les boutons restent au firmware (nouvelle tentative automatique)."),
                );
                if !quiet {
                    for err in errors.into_iter().skip(1) {
                        self.log(LogLevel::Warn, format!("Restauration après échec : {err}"));
                    }
                }
                self.remap_last_error = Some(message.clone());
            }
            let mut shared = self.shared.lock().unwrap();
            shared.remap_active = false;
            shared.remap_device = None;
            shared.remap_error = Some(message);
            return;
        }
        self.remap_retry_failures = 0;
        self.remap_last_error = None;
        self.remap_transport_error = false;
        self.shared.lock().unwrap().remap_error = None;
        self.remap = Some(RemapSession {
            device,
            spy_index,
            restore,
            mapping,
            filter_mask,
            prev_mask: 0,
            held: BTreeMap::new(),
            gshift_active: false,
            pending_gestures: HashMap::new(),
            toggled_macros: HashMap::new(),
            shift_saved_dpi: None,
            was_unreachable: false,
            needs_rearm: false,
        });
        self.log(
            LogLevel::Ok,
            "Remap universel actif (mode hôte + mappage 0x8110) : boutons remappés suivis par l'espion, autres boutons en entrée HID directe.".to_string(),
        );
        if self.rgb_active.contains_key(&device) {
            self.reapply_active_rgb(device);
        }
        self.user_forced_onboard.remove(&device);
        self.ensure_report_rate(device, true);
    }

    /// Réarme le remap universel en place après une veille, une perte de mode
    /// hôte ou une réinitialisation du mappage 0x8110.
    fn rearm_remap(&mut self, reason: &str) -> bool {
        let Some((device, spy_index)) = self.remap.as_ref().map(|s| (s.device, s.spy_index)) else {
            return false;
        };
        self.release_all_held();
        let (mapping, filter_mask) = self.current_plan();
        let mut is_hid_error = false;
        let result = (|| -> Result<(), String> {
            let Some(dev) = self.devices.get_mut(device) else {
                return Err("périphérique disparu".to_string());
            };
            dev.ops.spy_set_mapping(&mapping).map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("écriture du mappage 0x8110 : {err}")
            })?;
            dev.ops.set_host_mode().map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("passage en mode hôte : {err}")
            })?;
            dev.ops.clear_spy_notifications();
            for _ in 0..32 {
                match dev.ops.spy_poll(spy_index, 0) {
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => break,
                }
            }
            match dev.ops.spy_start() {
                Ok(true) => {}
                Ok(false) => return Err("espion 0x8110 absent".to_string()),
                Err(err) => {
                    is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                    return Err(format!("démarrage de l'espion : {err}"));
                }
            }
            let readback = dev.ops.spy_mapping().map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("relecture du mappage 0x8110 : {err}")
            })?;
            if readback.len() >= 11 && readback[..11] != mapping[..] {
                return Err(format!(
                    "mappage relu inattendu : {:02X?}",
                    &readback[..11]
                ));
            }
            let mode = dev.ops.onboard_mode_code().map_err(|err| {
                is_hid_error = matches!(err, logi_hid::Error::Hid(_));
                format!("lecture du mode 0x8100 : {err}")
            })?;
            if mode != Some(0x02) {
                return Err(format!(
                    "la souris n'a pas basculé en mode hôte (mode 0x{:02X})",
                    mode.unwrap_or(0)
                ));
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                if let Some(session) = self.remap.as_mut() {
                    session.mapping = mapping;
                    session.filter_mask = filter_mask;
                    session.prev_mask = 0;
                    session.was_unreachable = false;
                    session.needs_rearm = false;
                }
                self.remap_retry_failures = 0;
                self.remap_last_error = None;
                self.remap_transport_error = false;
                self.shared.lock().unwrap().remap_error = None;
                self.log(
                    LogLevel::Ok,
                    format!("Remap universel réarmé automatiquement ({reason})."),
                );
                self.ensure_report_rate(device, true);
                if self.rgb_active.contains_key(&device) {
                    self.reapply_active_rgb(device);
                }
                true
            }
            Err(message) => {
                if let Some(session) = self.remap.as_mut() {
                    session.was_unreachable = true;
                    session.needs_rearm = true;
                }
                self.remap_retry_failures = self.remap_retry_failures.saturating_add(1);
                if is_hid_error {
                    self.remap_transport_error = true;
                }
                if self.remap_last_error.as_deref() != Some(message.as_str()) {
                    self.log(
                        LogLevel::Warn,
                        format!("Réarmement du remap différé ({reason}) : {message}"),
                    );
                    self.remap_last_error = Some(message);
                }
                false
            }
        }
    }

    /// Surveillance périodique du remap universel : détecte la veille/reconnexion
    /// sans fil, le retour firmware en mode embarqué ou la réinitialisation du
    /// mappage 0x8110, et réarme automatiquement sans intervention manuelle.
    fn check_remap_watchdog(&mut self) {
        if !self.config.routing_enabled || self.fg_blocks_injection {
            return;
        }
        let now = Instant::now();
        let can_rescan = !self.demo
            && self
                .last_auto_rescan
                .is_none_or(|prev| now.duration_since(prev) >= REMAP_RESCAN_COOLDOWN);
        if self.remap.is_none() {
            if can_rescan
                && (self.devices.is_empty()
                    || (self.remap_transport_error && self.remap_retry_failures >= 2))
            {
                self.last_auto_rescan = Some(now);
                self.log(
                    LogLevel::Info,
                    "Reprise du remap universel : nouvelle recherche des périphériques HID++…",
                );
                self.rescan();
                return;
            }
            let candidate = self.devices.iter_mut().enumerate().find_map(|(idx, dev)| {
                match dev.ops.spy_index() {
                    Ok(Some(spy_index)) => Some((idx, spy_index)),
                    _ => None,
                }
            });
            if let Some((device, spy_index)) = candidate {
                self.activate_remap_inner(device, spy_index, true);
                self.publish_remap();
            }
            return;
        }
        let Some((device, expected_mapping, was_unreachable, needs_rearm)) = self
            .remap
            .as_ref()
            .map(|s| (s.device, s.mapping, s.was_unreachable, s.needs_rearm))
        else {
            return;
        };
        if self.devices.get(device).is_none() {
            self.deactivate_remap("périphérique disparu", false);
            return;
        }
        let mode_res = self.devices[device].ops.onboard_mode_code();
        match mode_res {
            Err(err) => {
                self.release_all_held();
                if let Some(session) = self.remap.as_mut() {
                    session.was_unreachable = true;
                    session.needs_rearm = true;
                }
                self.remap_retry_failures = self.remap_retry_failures.saturating_add(1);
                let is_hid = matches!(err, logi_hid::Error::Hid(_));
                if is_hid {
                    self.remap_transport_error = true;
                }
                let msg = err.to_string();
                if self.remap_last_error.as_deref() != Some(msg.as_str()) {
                    self.log(
                        LogLevel::Warn,
                        format!("Remap universel : périphérique momentanément injoignable ({msg}). Réarmement automatique au réveil."),
                    );
                    self.remap_last_error = Some(msg);
                }
                if is_hid && self.remap_transport_error && self.remap_retry_failures >= 2 && can_rescan {
                    self.last_auto_rescan = Some(now);
                    self.rescan();
                }
            }
            Ok(mode) => {
                if was_unreachable || needs_rearm {
                    let reason = if was_unreachable {
                        "réveil du périphérique"
                    } else {
                        "reprise matérielle"
                    };
                    self.rearm_remap(reason);
                } else if mode != Some(0x02) {
                    self.rearm_remap("perte du mode hôte");
                } else {
                    match self.devices[device].ops.spy_mapping() {
                        Err(err) => {
                            if let Some(session) = self.remap.as_mut() {
                                session.was_unreachable = true;
                                session.needs_rearm = true;
                            }
                            self.remap_retry_failures = self.remap_retry_failures.saturating_add(1);
                            if matches!(err, logi_hid::Error::Hid(_)) {
                                self.remap_transport_error = true;
                            }
                        }
                        Ok(actual) => {
                            if actual.len() >= 11 && actual[..11] != expected_mapping[..] {
                                self.rearm_remap("mappage 0x8110 réinitialisé");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Met à jour le mappage 0x8110 et le masque de l'espion quand les
    /// liaisons du profil actif changent pendant que le remap est actif.
    fn sync_plan(&mut self) {
        let (mapping, filter_mask) = self.current_plan();
        let Some(session) = self.remap.as_ref() else {
            return;
        };
        if session.mapping == mapping && session.filter_mask == filter_mask {
            return;
        }
        let device = session.device;
        // Les actions maintenues appartiennent à l'ancien plan : on les relâche
        // avant de changer le mappage pour ne jamais laisser une touche coincée.
        self.release_all_held();
        let updated = (|| -> Result<(), String> {
            let Some(dev) = self.devices.get_mut(device) else {
                return Err("périphérique disparu".to_string());
            };
            dev.ops
                .spy_set_mapping(&mapping)
                .map_err(|err| format!("écriture du mappage 0x8110 : {err}"))?;
            let readback = dev
                .ops
                .spy_mapping()
                .map_err(|err| format!("relecture du mappage 0x8110 : {err}"))?;
            if readback.len() >= 11 && readback[..11] != mapping[..] {
                return Err(format!(
                    "mappage relu inattendu : {:02X?}",
                    &readback[..11]
                ));
            }
            Ok(())
        })();
        match updated {
            Ok(()) => {
                if let Some(session) = self.remap.as_mut() {
                    session.mapping = mapping;
                    session.filter_mask = filter_mask;
                    // Les emplacements devenus directs sont oubliés : un futur
                    // relâchement de l'espion ne doit pas les traiter.
                    session.prev_mask &= filter_mask;
                }
                self.log(
                    LogLevel::Info,
                    "Liaisons modifiées : mappage des boutons mis à jour (entrée HID directe / espion 0x8110).".to_string(),
                );
            }
            Err(message) => {
                // Tente un réarmement complet avant de marquer la session en reprise.
                if !self.rearm_remap("échec de mise à jour du plan") {
                    self.log(
                        LogLevel::Warn,
                        format!("Mise à jour du plan de boutons impossible : {message}. Réarmement automatique programmé."),
                    );
                    if let Some(session) = self.remap.as_mut() {
                        session.was_unreachable = true;
                        session.needs_rearm = true;
                    }
                }
            }
        }
    }

    fn deactivate_remap(&mut self, reason: &str, restore_rgb: bool) {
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
        if restore_rgb && self.rgb_active.contains_key(&session.device) {
            self.reapply_active_rgb(session.device);
        }
    }

    /// Sonde l'espion pendant au plus `timeout_ms` et traite les appuis.
    fn poll_spy(&mut self, timeout_ms: i32) {
        let Some(session) = self.remap.as_ref() else {
            return;
        };
        let (device, spy_index) = (session.device, session.spy_index);
        if self.devices.get(device).is_none() {
            self.deactivate_remap("périphérique disparu", false);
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
                    format!("Espion de boutons interrompu : {err}. Reprise automatique programmée."),
                );
                self.remap_transport_error = matches!(err, logi_hid::Error::Hid(_));
                self.remap_retry_failures = self.remap_retry_failures.saturating_add(1);
                self.deactivate_remap("erreur de l'espion", false);
            }
        }
    }

    /// Applique une notification de l'espion (masque d'emplacements tenus).
    fn on_spy_mask(&mut self, mask: u16) {
        let Some(session) = self.remap.as_mut() else {
            return;
        };
        // L'espion est une simple écoute : il signale tous les boutons
        // physiques. Seuls les emplacements du plan (remappés ou sans canal
        // HID direct) sont traités ici ; les boutons directs arrivent à
        // Windows par le canal HID du firmware, sans hook ni réinjection.
        let filtered = mask & session.filter_mask;
        let previous = session.prev_mask;
        if filtered == previous {
            return;
        }
        session.prev_mask = filtered;
        let before = logi_hid::spy_slots_of_mask(previous);
        let now = logi_hid::spy_slots_of_mask(filtered);
        // Relâchements d'abord (y compris tous les emplacements si mask == 0).
        for slot in before.iter().filter(|slot| !now.contains(slot)) {
            self.release_slot(*slot);
        }
        for slot in now.iter().filter(|slot| !before.contains(slot)) {
            self.press_slot(*slot);
        }
    }

    fn slot_binding(&self, slot: u8) -> Binding {
        let cid = slots::slot_cid(slot);
        let Some(profile) = self.config.profile(&self.active_profile) else {
            return Binding::Passthrough;
        };
        if profile.is_gshift_trigger(cid) {
            return Binding::GShift;
        }
        if self.remap.as_ref().is_some_and(|s| s.gshift_active) {
            if let Some(binding) = profile.gshift_buttons.get(&cid) {
                return binding.clone();
            }
        }
        profile
            .buttons
            .get(&cid)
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

    fn tick_gestures(&mut self) {
        let now = Instant::now();
        let mut fire_hold: Vec<(u8, Binding)> = Vec::new();
        let mut fire_tap: Vec<(u8, Binding)> = Vec::new();
        if let Some(session) = self.remap.as_mut() {
            let slots_list: Vec<u8> = session.pending_gestures.keys().copied().collect();
            for slot in slots_list {
                let state = session.pending_gestures.get(&slot).cloned();
                match state {
                    Some(PendingGesture::Holding {
                        pressed_at,
                        hold_ms,
                        hold,
                        ..
                    }) => {
                        if now.duration_since(pressed_at).as_millis() as u32 >= hold_ms {
                            session.pending_gestures.remove(&slot);
                            if let Some(action) = hold {
                                fire_hold.push((slot, action));
                            }
                        }
                    }
                    Some(PendingGesture::AwaitingDouble { released_at, tap }) => {
                        if now.duration_since(released_at) >= DOUBLE_TAP_WINDOW {
                            session.pending_gestures.remove(&slot);
                            fire_tap.push((slot, tap));
                        }
                    }
                    None => {}
                }
            }
        }
        for (slot, binding) in fire_hold {
            self.execute_binding(slot, binding, true);
        }
        for (slot, binding) in fire_tap {
            self.execute_binding(slot, binding, false);
        }
    }

    fn execute_binding(&mut self, slot: u8, binding: Binding, is_held: bool) {
        match binding {
            Binding::Passthrough => {
                if is_held {
                    self.passthrough_slot(slot, true);
                } else {
                    self.passthrough_slot(slot, true);
                    self.passthrough_slot(slot, false);
                }
            }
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
                if is_held {
                    if let Some(session) = self.remap.as_mut() {
                        session
                            .held
                            .insert(slot, HeldAction::Key { vk, ctrl, alt, shift, win });
                    }
                    platform::send_chord(vk, ctrl, alt, shift, win, true);
                } else {
                    thread::spawn(move || {
                        platform::send_chord(vk, ctrl, alt, shift, win, true);
                        thread::sleep(Duration::from_millis(25));
                        platform::send_chord(vk, ctrl, alt, shift, win, false);
                    });
                }
            }
            Binding::Macro { macro_id } => {
                let Some(macro_def) = self
                    .config
                    .macros
                    .iter()
                    .find(|m| m.id == macro_id)
                    .cloned()
                else {
                    self.log(
                        LogLevel::Warn,
                        format!(
                            "{} : macro « {macro_id} » introuvable.",
                            Self::slot_name(slot)
                        ),
                    );
                    return;
                };
                if macro_def.steps.is_empty() {
                    self.log(
                        LogLevel::Warn,
                        format!("{} : macro « {macro_id} » vide.", Self::slot_name(slot)),
                    );
                    return;
                }
                let steps = macro_def.steps;
                match macro_def.play_mode {
                    MacroPlayMode::Once => {
                        thread::spawn(move || {
                            let _ = platform::run_macro(&steps);
                        });
                    }
                    MacroPlayMode::WhileHeld => {
                        if !is_held {
                            thread::spawn(move || {
                                let _ = platform::run_macro(&steps);
                            });
                            return;
                        }
                        let stop = Arc::new(AtomicBool::new(false));
                        let stop_bg = Arc::clone(&stop);
                        if let Some(session) = self.remap.as_mut() {
                            session.held.insert(slot, HeldAction::MacroHeld(stop));
                        }
                        thread::spawn(move || {
                            while !stop_bg.load(Ordering::Relaxed) {
                                let _ = platform::run_macro_cancellable(&steps, &stop_bg);
                                thread::sleep(Duration::from_millis(10));
                            }
                        });
                    }
                    MacroPlayMode::Toggle => {
                        let existing = self
                            .remap
                            .as_mut()
                            .and_then(|s| s.toggled_macros.remove(&macro_id));
                        if let Some(flag) = existing {
                            flag.store(true, Ordering::Relaxed);
                            self.log(
                                LogLevel::Info,
                                format!("Macro « {macro_id} » arrêtée (bascule)."),
                            );
                        } else {
                            let stop = Arc::new(AtomicBool::new(false));
                            let stop_bg = Arc::clone(&stop);
                            if let Some(session) = self.remap.as_mut() {
                                session.toggled_macros.insert(macro_id.clone(), stop);
                            }
                            thread::spawn(move || {
                                while !stop_bg.load(Ordering::Relaxed) {
                                    let _ = platform::run_macro_cancellable(&steps, &stop_bg);
                                    thread::sleep(Duration::from_millis(10));
                                }
                            });
                        }
                    }
                }
            }
            Binding::LaunchApp { path, args } => {
                let name = Self::slot_name(slot);
                if path.trim().is_empty() {
                    self.log(LogLevel::Warn, format!("{name} : chemin d'application vide."));
                    return;
                }
                let path = path.clone();
                let args = args.clone();
                thread::spawn(move || {
                    let _ = platform::launch_app(&path, &args);
                });
            }
            Binding::GShift => {
                if is_held {
                    if let Some(session) = self.remap.as_mut() {
                        session.gshift_active = true;
                        session.held.insert(slot, HeldAction::GShift);
                    }
                    self.shared.lock().unwrap().gshift_active = true;
                    self.sync_plan();
                }
            }
            Binding::MultiAction { .. } => {}
            Binding::DpiCycle => self.dpi_step(1),
            Binding::SmartShiftToggle => self.toggle_smart_shift(),
            Binding::ProfileNext => {
                let next = self.config.next_profile_name(&self.active_profile);
                self.switch_profile(&next, true);
            }
            Binding::MicMuteToggle => self.toggle_mic_mute(),
        }
    }

    /// Appui sur un emplacement : applique la liaison du profil actif.
    fn press_slot(&mut self, slot: u8) {
        let Some(planned) = self.remap.as_ref().and_then(|session| {
            let bit = logi_hid::spy_slot_bit(slot)?;
            if session.filter_mask & bit == 0 {
                None
            } else {
                Some(session.held.contains_key(&slot))
            }
        }) else {
            return;
        };
        if planned {
            return;
        }
        let binding = self.slot_binding(slot);
        if let Binding::MultiAction {
            tap,
            hold,
            double_tap,
            hold_ms,
        } = binding
        {
            // Deuxième clic pendant la fenêtre de double-clic → déclenche double_tap.
            let was_awaiting = self
                .remap
                .as_ref()
                .is_some_and(|s| matches!(s.pending_gestures.get(&slot), Some(PendingGesture::AwaitingDouble { .. })));
            if was_awaiting {
                if let Some(session) = self.remap.as_mut() {
                    session.pending_gestures.remove(&slot);
                }
                if let Some(dt) = double_tap {
                    self.execute_binding(slot, *dt, false);
                } else {
                    self.execute_binding(slot, *tap, false);
                }
                return;
            }
            if hold.is_none() && double_tap.is_none() {
                self.execute_binding(slot, *tap, true);
                return;
            }
            if let Some(session) = self.remap.as_mut() {
                session.pending_gestures.insert(
                    slot,
                    PendingGesture::Holding {
                        pressed_at: Instant::now(),
                        hold_ms: hold_ms.clamp(150, 2000),
                        tap: *tap,
                        hold: hold.map(|b| *b),
                        double_tap: double_tap.map(|b| *b),
                    },
                );
            }
            return;
        }
        self.execute_binding(slot, binding, true);
    }

    /// Relâchement d'un emplacement : annule l'action maintenue à l'appui.
    fn release_slot(&mut self, slot: u8) {
        // Si un geste multi-action était en cours d'attente de maintien :
        let pending = self
            .remap
            .as_mut()
            .and_then(|session| session.pending_gestures.remove(&slot));
        if let Some(PendingGesture::Holding {
            tap, double_tap, ..
        }) = pending
        {
            if double_tap.is_some() {
                if let Some(session) = self.remap.as_mut() {
                    session.pending_gestures.insert(
                        slot,
                        PendingGesture::AwaitingDouble {
                            released_at: Instant::now(),
                            tap,
                        },
                    );
                }
            } else {
                self.execute_binding(slot, tap, false);
            }
            return;
        }
        let Some(action) = self
            .remap
            .as_mut()
            .and_then(|session| session.held.remove(&slot))
        else {
            return;
        };
        self.undo_held(action);
    }

    /// Annule une action maintenue (relâche touche / bouton, restaure le DPI / G-Shift).
    fn undo_held(&mut self, action: HeldAction) {
        match action {
            HeldAction::Key {
                vk,
                ctrl,
                alt,
                shift,
                win,
            } => platform::send_chord(vk, ctrl, alt, shift, win, false),
            HeldAction::Mouse(button) => {
                platform::send_mouse_button(button, false);
            }
            HeldAction::DpiShift => self.release_dpi_shift(),
            HeldAction::GShift => {
                if let Some(session) = self.remap.as_mut() {
                    session.gshift_active = false;
                }
                self.shared.lock().unwrap().gshift_active = false;
                self.sync_plan();
            }
            HeldAction::MacroHeld(stop) => stop.store(true, Ordering::Relaxed),
        }
    }

    /// Relâche toutes les actions maintenues (arrêt du remap, changement de profil).
    fn release_all_held(&mut self) {
        let Some(session) = self.remap.as_mut() else {
            return;
        };
        session.pending_gestures.clear();
        session.gshift_active = false;
        let held = std::mem::take(&mut session.held);
        let toggled = std::mem::take(&mut session.toggled_macros);
        self.shared.lock().unwrap().gshift_active = false;
        for (_, flag) in toggled {
            flag.store(true, Ordering::Relaxed);
        }
        for (_, action) in held {
            self.undo_held(action);
        }
    }

    /// Journalise un refus de réinjection par Windows (SendInput).
    fn warn_injection_refused(&mut self) {
        self.log(
            LogLevel::Warn,
            "Clic réinjecté refusé par Windows : l'application au premier plan est probablement exécutée en administrateur.".to_string(),
        );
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
                if down && !platform::send_horizontal_wheel(-120) {
                    self.warn_injection_refused();
                }
                None
            }
            8 => {
                if down && !platform::send_horizontal_wheel(120) {
                    self.warn_injection_refused();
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
                if !platform::send_mouse_button(button, down) && down {
                    self.warn_injection_refused();
                }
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
        self.user_forced_onboard.remove(&device);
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

    fn desired_report_rate(&self, device: usize) -> Option<u32> {
        if device == 0 {
            if let Some(hz) = self
                .config
                .profile(&self.active_profile)
                .and_then(|p| p.report_rate_hz)
            {
                return Some(hz);
            }
        }
        let key = self.devices.get(device)?.descriptor.key();
        self.config
            .devices
            .get(&key)
            .and_then(|settings| settings.report_rate_hz)
    }

    fn ensure_report_rate(&mut self, device: usize, force_from_onboard: bool) {
        let Some(desired) = self.desired_report_rate(device) else {
            return;
        };
        if !force_from_onboard && self.user_forced_onboard.contains(&device) {
            return;
        }
        let current = self
            .devices
            .get_mut(device)
            .and_then(|dev| dev.ops.report_rate().ok().flatten());
        let Some(info) = current else {
            return;
        };
        let needs_apply = info.supported_hz.contains(&desired) && info.current_hz != desired;
        self.update_snapshot(device, |snapshot| {
            if snapshot.report_rate.as_ref() != Some(&info) {
                snapshot.report_rate = Some(info);
            }
        });
        if needs_apply {
            self.op_set_report_rate(device, desired);
        }
    }

    fn op_set_report_rate(&mut self, device: usize, hz: u32) {
        self.user_forced_onboard.remove(&device);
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
            self.deactivate_remap("changement de mode demandé", false);
        }
        let Some(dev) = self.devices.get_mut(device) else {
            return;
        };
        let result = dev.ops.set_onboard_mode(profile);
        match result {
            Ok(Some(info)) => {
                if info.onboard_mode {
                    self.user_forced_onboard.insert(device);
                } else {
                    self.user_forced_onboard.remove(&device);
                }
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

    fn rgb_led_ids_for(&self, device: usize) -> Vec<u8> {
        let shared = self.shared.lock().unwrap();
        let ids = shared
            .snapshots
            .get(device)
            .and_then(|s| s.rgb.as_ref())
            .map(|r| r.led_ids.clone())
            .unwrap_or_default();
        if ids.is_empty() {
            (1..=8).collect()
        } else {
            ids
        }
    }

    fn map_leds_to_ids(ids: &[u8], frame: &[[u8; 3]; 8]) -> Vec<(u8, [u8; 3])> {
        if ids.is_empty() {
            return Vec::new();
        }
        if ids == [1, 2, 3, 4, 5, 6, 7, 8] {
            return G502_PLUS_LED_ORDER
                .iter()
                .enumerate()
                .map(|(i, &id)| (id, frame[i]))
                .collect();
        }
        ids.iter()
            .enumerate()
            .map(|(i, id)| (*id, frame[i % 8]))
            .collect()
    }

    fn op_set_rgb(&mut self, device: usize, zone: u8, color: [u8; 3]) {
        let setting = RgbSetting {
            mode: RgbMode::Presets,
            preset: RgbPresetEffect::Fixed,
            color,
            zone,
            brightness: 100,
            enabled: true,
            ..RgbSetting::default()
        };
        self.op_apply_rgb(device, setting);
    }

    fn op_apply_rgb(&mut self, device: usize, setting: RgbSetting) {
        self.rgb_active.insert(device, setting.normalized());
        if !self.rgb_signals.is_empty() {
            // Un signal externe est prioritaire : on mémorise le réglage normal
            // qui sera restauré dès la fin des signaux.
            return;
        }
        self.apply_rgb_internal(device, setting, false);
    }

    fn reapply_active_rgb(&mut self, device: usize) {
        if !self.rgb_signals.is_empty() {
            self.rgb_signal_last_frame = None;
            self.tick_rgb_signals();
            return;
        }
        let Some(setting) = self.rgb_active.get(&device).copied() else {
            return;
        };
        self.apply_rgb_internal(device, setting, true);
    }

    fn winning_signal(&self) -> Option<&ActiveSignal> {
        self.rgb_signals
            .values()
            .max_by_key(|entry| (entry.signal.priority, entry.seq))
    }

    fn publish_active_signal(&self) {
        let now = Instant::now();
        let count = self.rgb_signals.len();
        let info = self.winning_signal().map(|entry| ActiveSignalInfo {
            id: entry.signal.id.clone(),
            source: entry.signal.source.clone(),
            label: entry.signal.display_label(),
            effect: entry.signal.effect,
            color: entry.signal.color,
            priority: entry.signal.priority,
            remaining_ms: entry
                .expires_at
                .map(|deadline| deadline.saturating_duration_since(now).as_millis() as u64),
            active_count: count,
        });
        self.shared.lock().unwrap().active_signal = info;
    }

    fn op_set_rgb_signal(&mut self, raw: RgbSignal) {
        let signal = raw.normalized();
        let now = Instant::now();
        let expires_at = signal
            .duration_ms
            .filter(|&ms| ms > 0)
            .map(|ms| now + Duration::from_millis(ms));
        self.rgb_signal_seq = self.rgb_signal_seq.saturating_add(1);
        let label = signal.display_label();
        let id = signal.id.clone();
        self.rgb_signals.insert(
            id.clone(),
            ActiveSignal {
                signal,
                started: now,
                expires_at,
                seq: self.rgb_signal_seq,
            },
        );
        self.rgb_signal_last_frame = None;
        self.rgb_signal_last_recover = now - Duration::from_secs(2);
        // Met en pause la boucle live normale pendant la durée du signal.
        self.rgb_live = None;
        self.remember_onboard_before_rgb(0);
        if let Some(dev) = self.devices.get_mut(0) {
            if let Ok(true) = dev.ops.rgb_prepare_per_led() {
                self.rgb_claimed.insert(0);
            }
        }
        self.publish_active_signal();
        self.tick_rgb_signals();
        self.log(LogLevel::Info, format!("Signal RGB actif : {label} (id « {id} »)."));
    }

    fn op_clear_rgb_signal(&mut self, id: Option<String>) {
        let was_active = !self.rgb_signals.is_empty();
        match id {
            Some(target) => {
                self.rgb_signals.remove(&target);
            }
            None => {
                self.rgb_signals.clear();
            }
        }
        self.rgb_signal_last_frame = None;
        self.publish_active_signal();
        if was_active && self.rgb_signals.is_empty() {
            self.restore_after_signals();
            self.log(LogLevel::Info, "Signal RGB effacé : éclairage normal restauré.");
        } else if !self.rgb_signals.is_empty() {
            self.tick_rgb_signals();
        }
    }

    fn restore_after_signals(&mut self) {
        if let Some(setting) = self.rgb_active.get(&0).copied() {
            self.apply_rgb_internal(0, setting, true);
        } else {
            self.op_release_rgb(0);
        }
    }

    fn tick_rgb_signals(&mut self) {
        let now = Instant::now();
        let before = self.rgb_signals.len();
        self.rgb_signals
            .retain(|_, entry| entry.expires_at.is_none_or(|deadline| deadline > now));
        if self.rgb_signals.is_empty() {
            self.rgb_signal_last_frame = None;
            self.publish_active_signal();
            if before > 0 {
                self.restore_after_signals();
                self.log(LogLevel::Info, "Signal RGB terminé : éclairage normal restauré.");
            }
            return;
        }
        let Some((signal, elapsed)) = self
            .winning_signal()
            .map(|entry| (entry.signal.clone(), entry.started.elapsed().as_secs_f32()))
        else {
            return;
        };
        let frame = rgb_live::render_signal_frame(&signal, elapsed);
        let should_send = self.rgb_signal_last_frame != Some(frame)
            || self.rgb_signal_last_sent.elapsed() >= Duration::from_secs(2);
        if should_send {
            let led_ids = self.rgb_led_ids_for(0);
            let pairs = Self::map_leds_to_ids(&led_ids, &frame);
            let mut need_reprepare = false;
            if let Some(dev) = self.devices.get_mut(0) {
                if !self.rgb_claimed.contains(&0) {
                    need_reprepare = true;
                }
                if need_reprepare && self.rgb_signal_last_recover.elapsed() >= Duration::from_secs(1)
                {
                    self.rgb_signal_last_recover = now;
                    if let Ok(true) = dev.ops.rgb_prepare_per_led() {
                        self.rgb_claimed.insert(0);
                    }
                }
                if let Ok(true) = dev.ops.rgb_set_per_led_frame(&pairs, need_reprepare) {
                    self.rgb_signal_last_sent = now;
                }
            }
            if self.rgb_signal_last_frame != Some(frame) {
                self.rgb_signal_last_frame = Some(frame);
                self.update_snapshot(0, |snapshot| {
                    if let Some(rgb) = snapshot.rgb.as_mut() {
                        rgb.mode = 1;
                        rgb.last_color = Some(frame[0]);
                        rgb.live_leds = Some(frame);
                    }
                });
            }
        }
        self.publish_active_signal();
    }

    fn remember_onboard_before_rgb(&mut self, device: usize) {
        if self.rgb_claimed.contains(&device)
            || self.rgb_restore_onboard.contains_key(&device)
            || self.remap.as_ref().map(|r| r.device) == Some(device)
        {
            return;
        }
        if let Some(dev) = self.devices.get_mut(device) {
            if let Ok(Some(info)) = dev.ops.onboard_full() {
                if info.onboard_mode {
                    self.rgb_restore_onboard.insert(device, info.active_profile);
                }
            }
        }
    }

    fn apply_rgb_internal(&mut self, device: usize, setting: RgbSetting, quiet: bool) {
        let setting = setting.normalized();
        if self.rgb_live.as_ref().is_some_and(|live| live.device == device) {
            self.rgb_live = None;
        }
        let led_ids = self.rgb_led_ids_for(device);
        let has_per_led = {
            let shared = self.shared.lock().unwrap();
            shared
                .snapshots
                .get(device)
                .and_then(|s| s.rgb.as_ref())
                .is_some_and(|r| !r.led_ids.is_empty())
        };
        self.remember_onboard_before_rgb(device);
        let Some(dev) = self.devices.get_mut(device) else {
            if !quiet {
                self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            }
            return;
        };

        let now = Instant::now();
        match setting.mode {
            RgbMode::Presets => {
                let hw_effect = match setting.preset {
                    RgbPresetEffect::Off => Some(RgbZoneEffect::Off),
                    RgbPresetEffect::Fixed => Some(RgbZoneEffect::Fixed {
                        color: setting.color,
                        brightness: setting.brightness,
                    }),
                    RgbPresetEffect::Cycle => Some(RgbZoneEffect::Cycle {
                        period_ms: setting.period_ms,
                        brightness: setting.brightness,
                    }),
                    RgbPresetEffect::Breathing => Some(RgbZoneEffect::Breathing {
                        color: setting.color,
                        period_ms: setting.period_ms,
                        brightness: setting.brightness,
                    }),
                    RgbPresetEffect::Wave => Some(RgbZoneEffect::Wave {
                        period_ms: setting.period_ms,
                        brightness: setting.brightness,
                        direction: setting.direction,
                    }),
                    RgbPresetEffect::Pulsar => Some(RgbZoneEffect::Ripple {
                        color: setting.color,
                        period_ms: setting.period_ms,
                    }),
                    RgbPresetEffect::ScreenSampler | RgbPresetEffect::AudioVisualizer => None,
                };
                if let Some(effect) = hw_effect {
                    match dev.ops.rgb_set_effect(setting.zone, effect) {
                        Ok(true) => {
                            self.rgb_claimed.insert(device);
                            self.rgb_active.insert(device, setting);
                            let last_color = match setting.preset {
                                RgbPresetEffect::Off => Some([0, 0, 0]),
                                RgbPresetEffect::Fixed
                                | RgbPresetEffect::Breathing
                                | RgbPresetEffect::Pulsar => {
                                    Some(rgb_live::apply_brightness(setting.color, setting.brightness))
                                }
                                _ => None,
                            };
                            self.update_snapshot(device, |snapshot| {
                                if let Some(rgb) = snapshot.rgb.as_mut() {
                                    rgb.mode = 1;
                                    rgb.last_color = last_color;
                                    rgb.live_leds = None;
                                }
                            });
                            if !quiet {
                                self.log(
                                    LogLevel::Ok,
                                    format!(
                                        "Éclairage : {} ({} %).",
                                        setting.preset.label(),
                                        setting.brightness
                                    ),
                                );
                            }
                        }
                        Ok(false) => {
                            let fallback = if has_per_led {
                                match setting.preset {
                                    RgbPresetEffect::Wave => Some((
                                        LiveRgbKind::Wave,
                                        rgb_live::render_wave_frame(
                                            0.0,
                                            setting.period_ms,
                                            setting.direction,
                                            setting.brightness,
                                        ),
                                        "Éclairage : Vague de couleur (animation logicielle).",
                                    )),
                                    RgbPresetEffect::Pulsar => Some((
                                        LiveRgbKind::Pulsar,
                                        rgb_live::render_animation_frame(
                                            RgbAnimationKind::PulsarComet,
                                            0.0,
                                            setting.period_ms,
                                            setting.color,
                                            setting.secondary_color,
                                            setting.brightness,
                                        ),
                                        "Éclairage : Pointe Pulsar (animation logicielle).",
                                    )),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            if let Some((kind, initial, msg)) = fallback {
                                if let Ok(true) = dev.ops.rgb_prepare_per_led() {
                                    let pairs = Self::map_leds_to_ids(&led_ids, &initial);
                                    let _ = dev.ops.rgb_set_per_led_frame(&pairs, true);
                                    self.rgb_claimed.insert(device);
                                    self.rgb_active.insert(device, setting);
                                    self.update_snapshot(device, |snapshot| {
                                        if let Some(rgb) = snapshot.rgb.as_mut() {
                                            rgb.mode = 1;
                                            rgb.live_leds = Some(initial);
                                        }
                                    });
                                    self.rgb_live = Some(ActiveRgbLive {
                                        device,
                                        setting,
                                        started: now,
                                        smoothed: initial,
                                        audio: rgb_live::AudioMeter::default(),
                                        kind,
                                        last_sent: now,
                                        consecutive_errors: 0,
                                        last_recover: now,
                                        last_state_check: now,
                                    });
                                    if !quiet {
                                        self.log(LogLevel::Ok, msg);
                                    }
                                    return;
                                }
                            }
                            if !quiet {
                                self.log(
                                    LogLevel::Warn,
                                    format!(
                                        "Effet « {} » non exposé par la zone {}.",
                                        setting.preset.label(),
                                        setting.zone
                                    ),
                                );
                            }
                        }
                        Err(err) => {
                            if !quiet {
                                self.log(LogLevel::Error, format!("Éclairage : {err}"));
                            }
                        }
                    }
                    return;
                }
                // Effet logiciel (ScreenSampler / AudioVisualizer)
                let (kind, initial) = if setting.preset == RgbPresetEffect::ScreenSampler {
                    (
                        LiveRgbKind::ScreenSampler,
                        rgb_live::sample_screen_8()
                            .map(|frame| frame.map(|c| rgb_live::apply_brightness(c, setting.brightness)))
                            .unwrap_or([[0, 0, 0]; 8]),
                    )
                } else {
                    (
                        LiveRgbKind::AudioVisualizer,
                        rgb_live::render_audio_frame(
                            0.0,
                            0.0,
                            0.0,
                            setting.color,
                            setting.secondary_color,
                            setting.brightness,
                        ),
                    )
                };
                match dev.ops.rgb_prepare_per_led() {
                    Ok(true) => {
                        let pairs = Self::map_leds_to_ids(&led_ids, &initial);
                        let _ = dev.ops.rgb_set_per_led_frame(&pairs, true);
                        self.rgb_claimed.insert(device);
                        self.rgb_active.insert(device, setting);
                        self.update_snapshot(device, |snapshot| {
                            if let Some(rgb) = snapshot.rgb.as_mut() {
                                rgb.mode = 1;
                                rgb.live_leds = Some(initial);
                            }
                        });
                        self.rgb_live = Some(ActiveRgbLive {
                            device,
                            setting,
                            started: now,
                            smoothed: initial,
                            audio: rgb_live::AudioMeter::default(),
                            kind,
                            last_sent: now,
                            consecutive_errors: 0,
                            last_recover: now,
                            last_state_check: now,
                        });
                        if !quiet {
                            self.log(
                                LogLevel::Ok,
                                format!("Éclairage : {} actif.", setting.preset.label()),
                            );
                        }
                    }
                    Ok(false) => {
                        if !quiet {
                            self.log(
                                LogLevel::Warn,
                                "Ce périphérique n'expose pas la fonction RGB_EFFECTS (0x8071) / 0x8081.",
                            );
                        }
                    }
                    Err(err) => {
                        if !quiet {
                            self.log(LogLevel::Error, format!("Éclairage : {err}"));
                        }
                    }
                }
            }
            RgbMode::Freestyle => {
                let scaled = setting
                    .freestyle_leds
                    .map(|c| rgb_live::apply_brightness(c, setting.brightness));
                let pairs = Self::map_leds_to_ids(&led_ids, &scaled);
                match dev.ops.rgb_prepare_per_led() {
                    Ok(true) => match dev.ops.rgb_set_per_led_frame(&pairs, true) {
                        Ok(true) => {
                            self.rgb_claimed.insert(device);
                            self.rgb_active.insert(device, setting);
                            self.update_snapshot(device, |snapshot| {
                                if let Some(rgb) = snapshot.rgb.as_mut() {
                                    rgb.mode = 1;
                                    rgb.last_color = Some(scaled[0]);
                                    rgb.live_leds = Some(scaled);
                                }
                            });
                            if !quiet {
                                self.log(
                                    LogLevel::Ok,
                                    format!("Éclairage : Freestyle ({} LEDs).", pairs.len()),
                                );
                            }
                        }
                        Ok(false) => {
                            if !quiet {
                                self.log(
                                    LogLevel::Warn,
                                    "Ce périphérique n'accepte pas l'écriture LED par LED (0x8081).",
                                );
                            }
                        }
                        Err(err) => {
                            if !quiet {
                                self.log(LogLevel::Error, format!("Éclairage : {err}"));
                            }
                        }
                    },
                    Ok(false) => {
                        if !quiet {
                            self.log(
                                LogLevel::Warn,
                                "Ce périphérique n'expose pas la fonction RGB_EFFECTS (0x8071) / 0x8081.",
                            );
                        }
                    }
                    Err(err) => {
                        if !quiet {
                            self.log(LogLevel::Error, format!("Éclairage : {err}"));
                        }
                    }
                }
            }
            RgbMode::Animations => {
                let initial = rgb_live::render_animation_frame(
                    setting.animation,
                    0.0,
                    setting.period_ms,
                    setting.color,
                    setting.secondary_color,
                    setting.brightness,
                );
                let pairs = Self::map_leds_to_ids(&led_ids, &initial);
                match dev.ops.rgb_prepare_per_led() {
                    Ok(true) => {
                        let _ = dev.ops.rgb_set_per_led_frame(&pairs, true);
                        self.rgb_claimed.insert(device);
                        self.rgb_active.insert(device, setting);
                        self.update_snapshot(device, |snapshot| {
                            if let Some(rgb) = snapshot.rgb.as_mut() {
                                rgb.mode = 1;
                                rgb.last_color = Some(initial[0]);
                                rgb.live_leds = Some(initial);
                            }
                        });
                        self.rgb_live = Some(ActiveRgbLive {
                            device,
                            setting,
                            started: now,
                            smoothed: initial,
                            audio: rgb_live::AudioMeter::default(),
                            kind: LiveRgbKind::Animation,
                            last_sent: now,
                            consecutive_errors: 0,
                            last_recover: now,
                            last_state_check: now,
                        });
                        if !quiet {
                            self.log(
                                LogLevel::Ok,
                                format!("Éclairage : animation « {} ».", setting.animation.label()),
                            );
                        }
                    }
                    Ok(false) => {
                        if !quiet {
                            self.log(
                                LogLevel::Warn,
                                "Ce périphérique n'expose pas la fonction RGB_EFFECTS (0x8071) / 0x8081.",
                            );
                        }
                    }
                    Err(err) => {
                        if !quiet {
                            self.log(LogLevel::Error, format!("Éclairage : {err}"));
                        }
                    }
                }
            }
        }
    }

    fn check_rgb_watchdog(&mut self) {
        if !self.rgb_signals.is_empty() {
            return;
        }
        let active: Vec<(usize, RgbSetting)> = self
            .rgb_active
            .iter()
            .map(|(&idx, &setting)| (idx, setting))
            .collect();
        for (device, setting) in active {
            if self.rgb_live.as_ref().is_some_and(|live| live.device == device) {
                continue;
            }
            let led_ids = self.rgb_led_ids_for(device);
            let Some(dev) = self.devices.get_mut(device) else {
                continue;
            };
            let onboard_hijacked = dev.ops.onboard_mode_code().ok().flatten() == Some(0x01);
            let sw_dropped = matches!(dev.ops.rgb_sw_control(), Ok(Some((mode, _))) if mode != 3);
            let sleeping = matches!(dev.ops.rgb_power_mode(), Ok(Some(mode)) if mode != 1);
            if onboard_hijacked || sw_dropped || sleeping {
                if (onboard_hijacked || sleeping)
                    && self.remap.as_ref().is_some_and(|s| s.device == device)
                {
                    if let Some(session) = self.remap.as_mut() {
                        session.needs_rearm = true;
                    }
                }
                self.reapply_active_rgb(device);
            } else if setting.mode == RgbMode::Freestyle {
                let scaled = setting
                    .freestyle_leds
                    .map(|c| rgb_live::apply_brightness(c, setting.brightness));
                let pairs = Self::map_leds_to_ids(&led_ids, &scaled);
                if dev.ops.rgb_set_per_led_frame(&pairs, false).is_err() {
                    self.reapply_active_rgb(device);
                }
            }
        }
    }

    fn tick_rgb_live(&mut self) {
        if !self.rgb_signals.is_empty() {
            return;
        }
        let Some(mut live) = self.rgb_live.take() else {
            return;
        };
        let now = Instant::now();
        let elapsed = live.started.elapsed().as_secs_f32();
        let (target, alpha) = match live.kind {
            LiveRgbKind::Pulsar => (
                rgb_live::render_animation_frame(
                    RgbAnimationKind::PulsarComet,
                    elapsed,
                    live.setting.period_ms,
                    live.setting.color,
                    live.setting.secondary_color,
                    live.setting.brightness,
                ),
                1.0,
            ),
            LiveRgbKind::Wave => (
                rgb_live::render_wave_frame(
                    elapsed,
                    live.setting.period_ms,
                    live.setting.direction,
                    live.setting.brightness,
                ),
                1.0,
            ),
            LiveRgbKind::Animation => (
                rgb_live::render_animation_frame(
                    live.setting.animation,
                    elapsed,
                    live.setting.period_ms,
                    live.setting.color,
                    live.setting.secondary_color,
                    live.setting.brightness,
                ),
                1.0,
            ),
            LiveRgbKind::ScreenSampler => {
                let sampled = rgb_live::sample_screen_8()
                    .map(|frame| frame.map(|c| rgb_live::apply_brightness(c, live.setting.brightness)))
                    .unwrap_or(live.smoothed);
                (sampled, 0.35)
            }
            LiveRgbKind::AudioVisualizer => {
                let (peak, left, right) = live.audio.sample();
                (
                    rgb_live::render_audio_frame(
                        peak,
                        left,
                        right,
                        live.setting.color,
                        live.setting.secondary_color,
                        live.setting.brightness,
                    ),
                    0.45,
                )
            }
        };
        let next = if alpha >= 1.0 {
            target
        } else {
            rgb_live::blend_leds(live.smoothed, target, alpha)
        };
        let led_ids = self.rgb_led_ids_for(live.device);
        let mut need_reprepare = false;
        if live.last_state_check.elapsed() >= Duration::from_secs(5) {
            live.last_state_check = now;
            if let Some(dev) = self.devices.get_mut(live.device) {
                let onboard_hijacked = dev.ops.onboard_mode_code().ok().flatten() == Some(0x01);
                let sleeping = matches!(dev.ops.rgb_power_mode(), Ok(Some(mode)) if mode != 1);
                if onboard_hijacked || sleeping {
                    need_reprepare = true;
                    if self.remap.as_ref().is_some_and(|s| s.device == live.device) {
                        if let Some(session) = self.remap.as_mut() {
                            session.needs_rearm = true;
                        }
                    }
                }
            }
        }
        let should_send = need_reprepare
            || next != live.smoothed
            || live.last_sent.elapsed() >= Duration::from_secs(2);
        if should_send {
            let pairs = Self::map_leds_to_ids(&led_ids, &next);
            if let Some(dev) = self.devices.get_mut(live.device) {
                if need_reprepare && live.last_recover.elapsed() >= Duration::from_secs(1) {
                    live.last_recover = now;
                    let _ = dev.ops.rgb_prepare_per_led();
                }
                match dev.ops.rgb_set_per_led_frame(&pairs, need_reprepare) {
                    Ok(true) => {
                        live.consecutive_errors = 0;
                        live.last_sent = now;
                    }
                    Ok(false) => {}
                    Err(_) => {
                        live.consecutive_errors = live.consecutive_errors.saturating_add(1);
                        if live.consecutive_errors >= 3
                            && live.last_recover.elapsed() >= Duration::from_secs(1)
                        {
                            live.last_recover = now;
                            live.consecutive_errors = 0;
                            let _ = dev.ops.rgb_prepare_per_led();
                        }
                    }
                }
            }
            if next != live.smoothed {
                live.smoothed = next;
                self.update_snapshot(live.device, |snapshot| {
                    if let Some(rgb) = snapshot.rgb.as_mut() {
                        rgb.live_leds = Some(next);
                    }
                });
            }
        }
        self.rgb_live = Some(live);
    }

    fn op_release_rgb(&mut self, device: usize) {
        if self.rgb_live.as_ref().is_some_and(|live| live.device == device) {
            self.rgb_live = None;
        }
        self.rgb_active.remove(&device);
        self.rgb_claimed.remove(&device);
        let restore_onb = self.rgb_restore_onboard.remove(&device);
        let remap_holds = self.remap.as_ref().map(|r| r.device) == Some(device);
        let Some(dev) = self.devices.get_mut(device) else {
            self.log(LogLevel::Error, format!("Périphérique {device} introuvable."));
            return;
        };
        let result = dev.ops.rgb_release();
        if !remap_holds {
            if let Some(profile) = restore_onb {
                let _ = dev.ops.set_onboard_mode(Some(profile.unwrap_or(1)));
            }
        }
        match result {
            Ok(true) => {
                self.update_snapshot(device, |snapshot| {
                    if let Some(rgb) = snapshot.rgb.as_mut() {
                        rgb.mode = 0;
                        rgb.last_color = None;
                        rgb.live_leds = None;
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

/// Estime les heures restantes à partir de la pente de décharge hors charge.
fn estimate_battery_hours(history: &VecDeque<BatterySample>) -> Option<f32> {
    let last = history.back()?;
    if last.charging {
        return None;
    }
    let first_discharge = history
        .iter()
        .rev()
        .take_while(|s| !s.charging)
        .last()?;
    let elapsed_secs = last.ts_secs.saturating_sub(first_discharge.ts_secs);
    let drop_pct = first_discharge.pct.saturating_sub(last.pct);
    if elapsed_secs < 300 || drop_pct < 2 {
        return None;
    }
    let pct_per_hour = (drop_pct as f32) / (elapsed_secs as f32 / 3600.0);
    if pct_per_hour <= 0.01 {
        return None;
    }
    Some((last.pct as f32 / pct_per_hour).clamp(0.1, 250.0))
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

        // Wave (hardware)
        let wave = RgbSetting {
            mode: RgbMode::Presets,
            preset: RgbPresetEffect::Wave,
            brightness: 80,
            period_ms: 4000,
            direction: 1,
            enabled: true,
            ..RgbSetting::default()
        };
        handle.send(Command::ApplyRgb { device: 0, setting: wave });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].rgb.as_ref().map(|r| r.mode) == Some(1)
        }));

        // Freestyle (8 LEDs)
        let leds = [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 0],
            [0, 255, 255],
            [255, 0, 255],
            [255, 255, 255],
            [10, 20, 30],
        ];
        let freestyle = RgbSetting {
            mode: RgbMode::Freestyle,
            freestyle_leds: leds,
            brightness: 100,
            enabled: true,
            ..RgbSetting::default()
        };
        handle.send(Command::ApplyRgb { device: 0, setting: freestyle });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds) == Some(leds)
        }));

        // Animations (live loop updates snapshot)
        let anim = RgbSetting {
            mode: RgbMode::Animations,
            animation: RgbAnimationKind::RainbowWave,
            brightness: 100,
            period_ms: 2000,
            enabled: true,
            ..RgbSetting::default()
        };
        handle.send(Command::ApplyRgb { device: 0, setting: anim });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0]
                .rgb
                .as_ref()
                .and_then(|r| r.live_leds)
                .is_some_and(|frame| frame != leds)
        }));
        handle.send(Command::ReleaseRgb { device: 0 });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds).is_none()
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
            model::DeviceSettings {
                dpi_stages: vec![800, 1600, 3200],
                dpi_cycle: true,
                ..model::DeviceSettings::default()
            },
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

    /// Plan matériel attendu pour la configuration de `remap_config` :
    /// G1, G4, G9, G8, G7 remappés → muets ; G2/G3/G5-Pavé-G restent directs
    /// (canaux 2, 3, 5) ; pavé G (5), inclinaisons (7, 8) et G9/G8/G7 (9-11)
    /// sont muets et suivis par l'espion.
    const REMAP_MAIN_MAPPING: [u8; 11] = [0, 2, 3, 0, 0, 5, 0, 0, 0, 0, 0];
    /// Masque espion correspondant : emplacements 1, 4, 5, 7, 8, 9, 10, 11.
    const REMAP_MAIN_FILTER: u16 = 0x07D9;
    /// Plan d'un profil dont tous les boutons sont en « défaut natif » : clics
    /// et palettes (1-4, 6) en canal HID direct ; le reste (pavé G, inclinaisons,
    /// G9/G8/G7) muet et suivi par l'espion.
    const DEFAULT_PLAN_MAPPING: [u8; 11] = [1, 2, 3, 4, 0, 5, 0, 0, 0, 0, 0];
    const DEFAULT_PLAN_FILTER: u16 = 0x07D0;

    /// Configuration de test du remap : G1 et G4 neutralisés (aucun clic réel
    /// émis pendant les tests), G5 en Passthrough (DPI Shift), G9 → palier DPI
    /// suivant, G8 → touche F13, G7 → profil suivant « Autre » (1200 DPI).
    fn remap_config(routing_enabled: bool) -> Config {
        let mut config = Config::default();
        config.devices.insert(
            logi_hid::mock::simulated_descriptor().key(),
            model::DeviceSettings {
                dpi_stages: vec![800, 1600, 3200],
                dpi_cycle: true,
                ..model::DeviceSettings::default()
            },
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
        assert_eq!(&probe_now.mapping[..11], &REMAP_MAIN_MAPPING[..]);
        assert_eq!(probe_now.mode, Some(0x02));
        assert_eq!(dpi_of(&shared, 0), Some(1600));
        assert_eq!(probe_now.filter_mask, REMAP_MAIN_FILTER);

        // Pavé G (emplacement 5, bit 0x0010) en « défaut natif » : DPI Shift
        // maintenu tant qu'appuyé (palier le plus bas configuré, ici 800 DPI).
        handle.send(Command::TestSpyMask(0x0010));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));
        // G1 neutralisé en plus (appui simultané) : le DPI reste au palier bas.
        handle.send(Command::TestSpyMask(0x0011));
        handle.send(Command::TestSpyMask(0x0010));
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
        assert_eq!(&probe_again.mapping[..11], &REMAP_MAIN_MAPPING[..]);
        assert_eq!(probe_again.mode, Some(0x02));

        // G9 (emplacement 9, notification espion 0x0100) : palier DPI suivant.
        handle.send(Command::TestSpyMask(0x0100));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));
        handle.send(Command::TestSpyMask(0));

        // G8 maintenu puis relâché : touche F13 émise puis relâchée, sans erreur.
        handle.send(Command::TestSpyMask(0x0200));
        let held = probe(&handle);
        assert!(held.held_slots.contains(&10), "G8 maintenu pendant l'appui : {:?}", held.held_slots);
        handle.send(Command::TestSpyMask(0));
        let released = probe(&handle);
        assert!(!released.held_slots.contains(&10));

        // G7 : profil suivant appliqué au matériel, le remap reste actif.
        handle.send(Command::TestSpyMask(0x0400));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.active_profile == "Autre"));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1200)));
        assert!(handle.snapshot_shared().remap_active);

        // Le profil « Autre » n'a aucune liaison : le mappage est passé
        // dynamiquement au plan « tout en défaut natif » (clics directs).
        let other = probe(&handle);
        assert_eq!(&other.mapping[..11], &DEFAULT_PLAN_MAPPING[..]);
        assert_eq!(other.mode, Some(0x02));
        assert_eq!(other.filter_mask, DEFAULT_PLAN_FILTER);

        // Un appui sur un emplacement direct (clic droit, emplacement 2) est
        // ignoré par le moteur : il est arrivé à Windows par le canal HID.
        handle.send(Command::TestSpyMask(0x0002));
        let direct = probe(&handle);
        assert!(direct.held_slots.is_empty(), "emplacement direct non traité : {:?}", direct.held_slots);
        handle.send(Command::TestSpyMask(0));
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
        assert_eq!(&during.mapping[..11], &REMAP_MAIN_MAPPING[..]);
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
    #[test]
    fn rgb_maps_g502_x_plus_leds_and_survives_remap_and_watchdog() {
        let frame = [
            [10, 0, 0],
            [20, 0, 0],
            [30, 0, 0],
            [40, 0, 0],
            [50, 0, 0],
            [60, 0, 0],
            [70, 0, 0],
            [80, 0, 0],
        ];
        let pairs = Worker::map_leds_to_ids(&[1, 2, 3, 4, 5, 6, 7, 8], &frame);
        assert_eq!(pairs[0], (3, [10, 0, 0]));
        assert_eq!(pairs[1], (4, [20, 0, 0]));
        assert_eq!(pairs[2], (8, [30, 0, 0]));
        assert_eq!(pairs[3], (7, [40, 0, 0]));
        assert_eq!(pairs[4], (6, [50, 0, 0]));
        assert_eq!(pairs[5], (5, [60, 0, 0]));
        assert_eq!(pairs[6], (2, [70, 0, 0]));
        assert_eq!(pairs[7], (1, [80, 0, 0]));

        let handle = ready_engine(true, remap_config(true));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));

        let setting = RgbSetting {
            mode: RgbMode::Freestyle,
            freestyle_leds: frame,
            brightness: 100,
            enabled: true,
            ..RgbSetting::default()
        };
        handle.send(Command::ApplyRgb { device: 0, setting });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds) == Some(frame)
        }));

        // Suspend / resume remap: RGB remains active and re-applied.
        handle.send(Command::InjectionBlocked(true));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| !s.remap_active));
        handle.send(Command::InjectionBlocked(false));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));
        assert_eq!(
            handle.snapshot_shared().snapshots[0].rgb.as_ref().and_then(|r| r.live_leds),
            Some(frame)
        );
        handle.shutdown();
    }

    #[test]
    fn elevated_foreground_app_suspends_universal_remap() {
        let handle = ready_engine(true, remap_config(true));
        assert!(
            wait_until(&handle, Duration::from_secs(5), |s| s.remap_active && s.remap_device == Some(0)),
            "le remap universel doit s'activer sur le périphérique simulé"
        );

        // DFWOptimizer (lancée en administrateur) prend le focus : Windows y
        // refuse les clics réinjectés, le remap est suspendu et la souris est
        // rendue au firmware (mappage usine, mode d'origine).
        handle.send(Command::ForegroundExe("dfwoptimizer.exe".to_string()));
        handle.send(Command::InjectionBlocked(true));
        assert!(
            wait_until(&handle, Duration::from_secs(5), |s| !s.remap_active && s.remap_device.is_none()),
            "le remap universel doit être suspendu face à une application élevée"
        );
        assert!(!handle.routing.read().unwrap().host_remap, "le hook ne doit plus avaler les clics");
        assert_factory_state(&handle);
        let shared = handle.snapshot_shared();
        assert_eq!(shared.remap_suspended.as_deref(), Some("dfwoptimizer.exe"));
        assert_eq!(shared.remap_error, None);

        // Appuis pendant la suspension : sans effet (le matériel est natif).
        handle.send(Command::TestSpyMask(0x0010));
        handle.send(Command::TestSpyMask(0x0000));

        // Retour à une application standard : le remap reprend.
        handle.send(Command::ForegroundExe("explorer.exe".to_string()));
        handle.send(Command::InjectionBlocked(false));
        assert!(
            wait_until(&handle, Duration::from_secs(5), |s| s.remap_active && s.remap_device == Some(0)),
            "le remap universel doit reprendre après l'application élevée"
        );
        let shared = handle.snapshot_shared();
        assert_eq!(shared.remap_suspended, None);
        let probe_now = probe(&handle);
        assert_eq!(&probe_now.mapping[..11], &REMAP_MAIN_MAPPING[..]);
        assert_eq!(probe_now.filter_mask, REMAP_MAIN_FILTER);
        assert!(handle.routing.read().unwrap().host_remap);

        // Remappings réactivés alors qu'une application élevée a déjà le focus :
        // le remap ne doit pas s'activer tant qu'elle le garde.
        handle.send(Command::InjectionBlocked(true));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| !s.remap_active));
        handle.send(Command::UpdateConfig(Box::new(remap_config(false))));
        handle.send(Command::UpdateConfig(Box::new(remap_config(true))));
        std::thread::sleep(Duration::from_millis(250));
        assert!(!handle.snapshot_shared().remap_active, "remap suspendu malgré l'interrupteur actif");
        assert!(!handle.routing.read().unwrap().host_remap);
        assert_factory_state(&handle);

        // L'application élevée quittée : le remap s'active enfin.
        handle.send(Command::InjectionBlocked(false));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));
    }

    /// Profil par défaut + pavé G (pouce) → Ctrl : le pouce passe par l'espion
    /// (muet côté firmware) pendant que clics et palettes restent en entrée HID
    /// directe (aucun hook, aucune réinjection). Les changements de liaison sont
    /// appliqués à chaud au mappage 0x8110.
    #[test]
    fn default_profile_thumb_to_ctrl_keeps_clicks_direct_and_updates_live() {
        let mut config = remap_config(true);
        let main = config.profiles.iter_mut().find(|p| p.name == DEFAULT_PROFILE).unwrap();
        main.buttons.clear();
        main.buttons.insert(
            0x00C3,
            Binding::Key { key: "CTRL".into(), ctrl: false, alt: false, shift: false, win: false },
        );
        let handle = ready_engine(true, config.clone());
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));
        let plan = probe(&handle);
        assert_eq!(&plan.mapping[..11], &DEFAULT_PLAN_MAPPING[..]);
        assert_eq!(plan.filter_mask, DEFAULT_PLAN_FILTER);
        assert_eq!(plan.mode, Some(0x02));

        // Pouce maintenu (pavé G, slot 5, 0x0010) : Ctrl est maintenu par le moteur.
        handle.send(Command::TestSpyMask(0x0010));
        let held = probe(&handle);
        assert_eq!(held.held_slots, vec![5]);
        // Clic droit (slot 2, direct) signalé par l'espion en parallèle : ignoré.
        handle.send(Command::TestSpyMask(0x0012));
        let both = probe(&handle);
        assert_eq!(both.held_slots, vec![5], "le clic droit direct ne doit pas être traité");
        handle.send(Command::TestSpyMask(0x0002));
        handle.send(Command::TestSpyMask(0));
        let released = probe(&handle);
        assert!(released.held_slots.is_empty());

        // Ajout d'une liaison sur le clic gauche : le mappage passe à chaud en
        // muet + espion pour l'emplacement 1, les autres restent directs.
        let mut changed = config.clone();
        let main = changed.profiles.iter_mut().find(|p| p.name == DEFAULT_PROFILE).unwrap();
        main.buttons.insert(
            0x0050,
            Binding::Key { key: "F13".into(), ctrl: false, alt: false, shift: false, win: false },
        );
        handle.send(Command::UpdateConfig(Box::new(changed)));
        let updated = probe(&handle);
        assert_eq!(&updated.mapping[..11], &[0, 2, 3, 4, 0, 5, 0, 0, 0, 0, 0]);
        assert_eq!(updated.filter_mask, DEFAULT_PLAN_FILTER | 0x0001);
        assert_eq!(updated.mode, Some(0x02));
        handle.send(Command::TestSpyMask(0x0001));
        assert_eq!(probe(&handle).held_slots, vec![1]);
        handle.send(Command::TestSpyMask(0));

        // Retour au profil d'origine : le mappage revient au plan tout direct.
        handle.send(Command::UpdateConfig(Box::new(config)));
        let back = probe(&handle);
        assert_eq!(&back.mapping[..11], &DEFAULT_PLAN_MAPPING[..]);
        assert_eq!(back.filter_mask, DEFAULT_PLAN_FILTER);
        assert_eq!(back.mode, Some(0x02));
    }

    #[test]
    fn dpi_clamp_stops_at_min_and_max_for_g8_and_g7() {
        let mut config = Config::default();
        let key = logi_hid::mock::simulated_descriptor().key();
        config.devices.insert(
            key.clone(),
            model::DeviceSettings {
                dpi_stages: vec![800, 1600, 3200],
                dpi_cycle: false,
                ..model::DeviceSettings::default()
            },
        );
        config.routing_enabled = true;
        let handle = ready_engine(true, config.clone());
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));
        assert_eq!(dpi_of(&handle.snapshot_shared(), 0), Some(1600));

        // G8 (emplacement 10, bit 0x0200) : monte à 3200 puis reste en butée.
        handle.send(Command::TestSpyMask(0x0200));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(3200)));

        handle.send(Command::TestSpyMask(0x0200));
        handle.send(Command::TestSpyMask(0));
        handle.send(Command::TestSpyMask(0x0200));
        handle.send(Command::TestSpyMask(0));
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(dpi_of(&handle.snapshot_shared(), 0), Some(3200));

        // G7 (emplacement 11, bit 0x0400) : descend à 1600 puis 800, et s'arrête.
        handle.send(Command::TestSpyMask(0x0400));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1600)));

        handle.send(Command::TestSpyMask(0x0400));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(800)));

        handle.send(Command::TestSpyMask(0x0400));
        handle.send(Command::TestSpyMask(0));
        handle.send(Command::TestSpyMask(0x0400));
        handle.send(Command::TestSpyMask(0));
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(dpi_of(&handle.snapshot_shared(), 0), Some(800));

        // Réactivation du cyclage : G7 depuis 800 boucle vers 3200.
        config.devices.get_mut(&key).unwrap().dpi_cycle = true;
        handle.send(Command::UpdateConfig(Box::new(config)));
        let _ = probe(&handle);
        handle.send(Command::TestSpyMask(0x0400));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(3200)));

        handle.shutdown();
    }

    #[test]
    fn saved_report_rate_is_reapplied_on_startup_and_profile_return() {
        let mut config = Config::default();
        let key = logi_hid::mock::simulated_descriptor().key();
        config.devices.insert(
            key,
            model::DeviceSettings {
                report_rate_hz: Some(2000),
                ..model::DeviceSettings::default()
            },
        );
        let mut game = Profile::default_profile();
        game.name = "Jeu".into();
        game.report_rate_hz = Some(500);
        config.add_profile(game);

        let handle = ready_engine(true, config);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].report_rate.as_ref().map(|r| r.current_hz) == Some(2000)
        }));

        handle.send(Command::ApplyProfile {
            device: 0,
            name: "Jeu".into(),
        });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].report_rate.as_ref().map(|r| r.current_hz) == Some(500)
        }));

        handle.send(Command::ApplyProfile {
            device: 0,
            name: DEFAULT_PROFILE.into(),
        });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].report_rate.as_ref().map(|r| r.current_hz) == Some(2000)
        }));

        handle.shutdown();
    }

    #[test]
    fn rgb_signal_overrides_and_restores_normal_rgb() {
        let handle = ready_engine(true, Config::default());
        let normal_leds = [[0, 120, 255]; 8];
        let normal = RgbSetting {
            mode: RgbMode::Freestyle,
            freestyle_leds: normal_leds,
            brightness: 100,
            enabled: true,
            ..RgbSetting::default()
        };
        handle.send(Command::ApplyRgb {
            device: 0,
            setting: normal,
        });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds) == Some(normal_leds)
        }));

        // Signal prioritaire rouge fixe.
        let red_sig = RgbSignal {
            id: "alert".into(),
            source: "test".into(),
            label: Some("Alerte test".into()),
            color: [255, 0, 0],
            effect: SignalEffect::Solid,
            brightness: 100,
            priority: 100,
            ..RgbSignal::default()
        };
        handle.send(Command::SetRgbSignal(red_sig));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("alert")
                && s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds) == Some([[255, 0, 0]; 8])
        }));

        // Effacement → restauration automatique de l'éclairage normal.
        handle.send(Command::ClearRgbSignal(Some("alert".into())));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_signal.is_none()
                && s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds) == Some(normal_leds)
        }));

        // Auto-expiration courte.
        let temp = RgbSignal {
            id: "temp".into(),
            source: "test".into(),
            color: [0, 255, 0],
            effect: SignalEffect::Solid,
            duration_ms: Some(180),
            ..RgbSignal::default()
        };
        handle.send(Command::SetRgbSignal(temp));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("temp")
        }));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_signal.is_none()
                && s.snapshots[0].rgb.as_ref().and_then(|r| r.live_leds) == Some(normal_leds)
        }));

        handle.shutdown();
    }

    #[test]
    fn gshift_layer_overrides_buttons_while_held() {
        let mut config = Config::default();
        config.routing_enabled = true;
        let main = config.profile_mut(DEFAULT_PROFILE).unwrap();
        // Pavé G (slot 5, 0x00C3, bit 0x0010) -> G-Shift
        main.buttons.insert(0x00C3, Binding::GShift);
        // G8 (slot 10, 0x00C5, bit 0x0200) -> en G-Shift: ProfileNext
        let mut other = Profile::default_profile();
        other.name = "Couche2".into();
        config.add_profile(other);
        config
            .profile_mut(DEFAULT_PROFILE)
            .unwrap()
            .gshift_buttons
            .insert(0x00C5, Binding::ProfileNext);

        let handle = ready_engine(true, config);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));

        // Maintien G-Shift → couche active.
        handle.send(Command::TestSpyMask(0x0010));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.gshift_active));

        // Appui G8 pendant G-Shift → bascule de profil.
        handle.send(Command::TestSpyMask(0x0210));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_profile == "Couche2"
        }));

        // Relâchement G-Shift → couche inactive.
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| !s.gshift_active));
        handle.shutdown();
    }

    #[test]
    fn multi_action_dispatches_tap_hold_and_double_tap() {
        let mut config = Config::default();
        config.routing_enabled = true;
        let mut alt = Profile::default_profile();
        alt.name = "Alt".into();
        config.add_profile(alt);
        config.devices.insert(
            logi_hid::mock::simulated_descriptor().key(),
            model::DeviceSettings {
                dpi_stages: vec![800, 1600, 3200],
                dpi_flash_enabled: true,
                ..model::DeviceSettings::default()
            },
        );
        // G9 (slot 9, bit 0x0100): tap=DpiCycle, hold=ProfileNext, double=Disabled
        config.profile_mut(DEFAULT_PROFILE).unwrap().buttons.insert(
            0x00C4,
            Binding::MultiAction {
                tap: Box::new(Binding::DpiCycle),
                hold: Some(Box::new(Binding::ProfileNext)),
                double_tap: None,
                hold_ms: 150,
            },
        );

        let handle = ready_engine(true, config);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));

        // Appui court → DpiCycle (800) + flash LED DPI.
        handle.send(Command::TestSpyMask(0x0100));
        std::thread::sleep(Duration::from_millis(30));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            dpi_of(s, 0) == Some(800)
                && s.active_signal.as_ref().map(|a| a.id.as_str()) == Some("dpi_flash")
        }));

        // Appui long (>150 ms) → ProfileNext.
        handle.send(Command::TestSpyMask(0x0100));
        std::thread::sleep(Duration::from_millis(240));
        handle.send(Command::TestSpyMask(0));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_profile == "Alt"
        }));
        handle.shutdown();
    }

    #[test]
    fn window_title_profile_matching_and_pomodoro() {
        let mut config = Config::default();
        config.auto_switch = true;
        let mut p = Profile::default_profile();
        p.name = "YouTube".into();
        p.window_title = Some("youtube".into());
        config.add_profile(p);

        let handle = ready_engine(true, config);
        handle.send(Command::ForegroundWindow {
            exe: "chrome.exe".into(),
            title: "Rust conf - YouTube".into(),
        });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_profile == "YouTube"
                && s.foreground_title.as_deref() == Some("Rust conf - YouTube")
        }));

        handle.send(Command::StartPomodoro {
            work_mins: 25,
            break_mins: 5,
        });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.pomodoro.is_some()));
        handle.send(Command::StopPomodoro);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.pomodoro.is_none()));

        // Vérifie l'estimation d'autonomie sur pente de décharge.
        let mut hist = VecDeque::new();
        hist.push_back(BatterySample { ts_secs: 0, pct: 80, charging: false });
        hist.push_back(BatterySample { ts_secs: 3600, pct: 75, charging: false });
        let est = estimate_battery_hours(&hist).unwrap();
        assert!((est - 15.0).abs() < 0.1, "est={est}");

        handle.shutdown();
    }

    #[test]
    fn per_profile_dpi_stages_and_rgb_switch_cleanly() {
        let mut config = Config::default();
        let mut valo = Profile::default_profile();
        valo.name = "VALO".into();
        valo.dpi = Some(800);
        valo.dpi_stages = Some(vec![400, 800, 1600]);
        valo.dpi_cycle = Some(false);
        valo.rgb = Some(RgbSetting {
            color: [255, 70, 85],
            enabled: true,
            ..RgbSetting::default()
        });
        config.add_profile(valo);

        let mut bureau = Profile::default_profile();
        bureau.name = "Bureau".into();
        bureau.dpi = Some(2400);
        bureau.dpi_stages = Some(vec![1200, 2400]);
        bureau.dpi_cycle = Some(true);
        bureau.rgb = Some(RgbSetting {
            color: [0, 229, 255],
            enabled: true,
            ..RgbSetting::default()
        });
        config.add_profile(bureau);

        let handle = ready_engine(true, config);
        handle.send(Command::ApplyProfile { device: 0, name: "VALO".into() });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_profile == "VALO" && dpi_of(s, 0) == Some(800)
        }));
        handle.send(Command::HostAction(HostAction::DpiCycle));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1600)));
        // Clamp actif : ne boucle pas vers 400.
        handle.send(Command::HostAction(HostAction::DpiCycle));
        assert!(wait_until(&handle, Duration::from_secs(5), |s| dpi_of(s, 0) == Some(1600)));

        handle.send(Command::ApplyProfile { device: 0, name: "Bureau".into() });
        assert!(wait_until(&handle, Duration::from_secs(5), |s| {
            s.active_profile == "Bureau" && dpi_of(s, 0) == Some(2400)
        }));
        assert_eq!(
            handle.snapshot_shared().snapshots[0].rgb.as_ref().and_then(|r| r.last_color),
            Some([0, 229, 255])
        );
        handle.shutdown();
    }

    #[test]
    fn remap_watchdog_rearms_after_sleep_reset() {
        let mut config = Config::default();
        config.routing_enabled = true;
        config.profiles[0].buttons.insert(
            0x0056,
            Binding::Key {
                key: "F13".into(),
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            },
        );
        let handle = ready_engine(true, config);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));

        // Simule une veille profonde : mode embarqué (0x01), mappage usine, espion stoppé.
        handle.send(Command::TestSimulateSleepReset {
            reset_onboard_mode: true,
        });
        assert!(wait_until(&handle, Duration::from_secs(3), |s| {
            s.logs
                .iter()
                .any(|entry| entry.message.contains("réarmé automatiquement"))
        }));

        handle.send(Command::TestProbe);
        assert!(wait_until(&handle, Duration::from_secs(3), |s| {
            s.test_probe
                .as_ref()
                .is_some_and(|p| p.mode == Some(0x02) && p.mapping.get(5) == Some(&0))
        }));
        handle.shutdown();
    }

    #[test]
    fn remap_watchdog_rearms_when_mapping_reset_in_host_mode() {
        let mut config = Config::default();
        config.routing_enabled = true;
        config.profiles[0].buttons.insert(
            0x0056,
            Binding::Key {
                key: "F14".into(),
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            },
        );
        let handle = ready_engine(true, config);
        assert!(wait_until(&handle, Duration::from_secs(5), |s| s.remap_active));

        // Mode hôte conservé (ex. masqué par rgb_claim), mais mappage 0x8110 réinitialisé.
        handle.send(Command::TestSimulateSleepReset {
            reset_onboard_mode: false,
        });
        assert!(wait_until(&handle, Duration::from_secs(3), |s| {
            s.logs
                .iter()
                .any(|entry| entry.message.contains("mappage 0x8110 réinitialisé"))
        }));

        handle.send(Command::TestProbe);
        assert!(wait_until(&handle, Duration::from_secs(3), |s| {
            s.test_probe
                .as_ref()
                .is_some_and(|p| p.mode == Some(0x02) && p.mapping.get(5) == Some(&0))
        }));
        handle.shutdown();
    }
}
