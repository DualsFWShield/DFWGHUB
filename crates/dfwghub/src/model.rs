use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const DEFAULT_PROFILE: &str = "default";

fn default_profiles() -> Vec<Profile> {
    vec![Profile::default_profile()]
}

fn default_profile_name() -> String {
    DEFAULT_PROFILE.to_string()
}

fn is_default_profile(name: &str) -> bool {
    name == DEFAULT_PROFILE
}

fn default_hold() -> u32 {
    30
}

fn default_multi_hold_ms() -> u32 {
    350
}

fn default_hotkey_clear_signal() -> String {
    "Ctrl+Alt+Backspace".to_string()
}

fn default_bundle_version() -> u32 {
    1
}

/// Couleurs par défaut des paliers DPI (cycle G7/G8).
pub const DEFAULT_DPI_STAGE_COLORS: [[u8; 3]; 6] = [
    [0, 110, 255],   // Bleu
    [0, 229, 255],   // Cyan
    [170, 50, 255],  // Violet
    [255, 130, 0],   // Orange
    [255, 32, 32],   // Rouge
    [0, 230, 80],    // Vert
];

/// Action déclenchée par un bouton de la souris (remap universel par espion,
/// ou hook souris de secours sur les périphériques sans espion 0x8110).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Binding {
    /// Laisse le bouton tel quel (comportement HID natif).
    Passthrough,
    /// Avalé (muet côté firmware) : le bouton ne fait plus rien.
    Disabled,
    /// Maintient une touche (et des modificateurs) tant que le bouton est pressé.
    Key {
        key: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        win: bool,
    },
    /// Joue une macro à l'appui.
    Macro { macro_id: String },
    /// Lance une application (ou ouvre un fichier/URI avec son programme associé).
    LaunchApp {
        path: String,
        #[serde(default)]
        args: String,
    },
    /// Maintenu, bascule temporairement tous les autres boutons sur la couche G-Shift.
    GShift,
    /// Déclenche une action différente selon appui court, appui long ou double-clic.
    MultiAction {
        tap: Box<Binding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold: Option<Box<Binding>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        double_tap: Option<Box<Binding>>,
        #[serde(default = "default_multi_hold_ms")]
        hold_ms: u32,
    },
    /// Passe au palier DPI suivant de la liste de cyclage.
    DpiCycle,
    /// Bascule SmartShift entre roue libre et crantée.
    SmartShiftToggle,
    /// Passe au profil logique suivant.
    ProfileNext,
    /// Coupe ou réactive le micro Windows par défaut (WASAPI : Discord, jeux, navigateur).
    MicMuteToggle,
}

impl Default for Binding {
    fn default() -> Self {
        Binding::Passthrough
    }
}

impl Binding {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Binding::Passthrough => "Défaut (natif)",
            Binding::Disabled => "Désactivé",
            Binding::Key { .. } => "Touche / raccourci",
            Binding::Macro { .. } => "Macro",
            Binding::LaunchApp { .. } => "Lancer une app",
            Binding::GShift => "G-Shift (couche 2)",
            Binding::MultiAction { .. } => "Multi-action",
            Binding::DpiCycle => "Palier DPI suivant",
            Binding::SmartShiftToggle => "Basculer SmartShift",
            Binding::ProfileNext => "Profil suivant",
            Binding::MicMuteToggle => "Basculer micro (Windows)",
        }
    }
}

pub fn binding_label(binding: &Binding) -> String {
    match binding {
        Binding::Passthrough | Binding::Disabled => binding.kind_label().to_string(),
        Binding::Key { key, ctrl, alt, shift, win } => {
            let mut parts = Vec::new();
            if *ctrl {
                parts.push("Ctrl".to_string());
            }
            if *alt {
                parts.push("Alt".to_string());
            }
            if *shift {
                parts.push("Maj".to_string());
            }
            if *win {
                parts.push("Win".to_string());
            }
            parts.push(key.clone());
            format!("Touche : {}", parts.join("+"))
        }
        Binding::Macro { macro_id } if macro_id.is_empty() => "Macro (aucune)".to_string(),
        Binding::Macro { macro_id } => format!("Macro : {macro_id}"),
        Binding::LaunchApp { path, .. } if path.trim().is_empty() => "App (aucune)".to_string(),
        Binding::LaunchApp { path, .. } => {
            let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
            format!("App : {name}")
        }
        Binding::GShift => "G-Shift (couche 2)".to_string(),
        Binding::MultiAction { tap, hold, double_tap, .. } => {
            let mut parts = vec![format!("Court : {}", binding_label(tap))];
            if let Some(h) = hold {
                parts.push(format!("Long : {}", binding_label(h)));
            }
            if let Some(d) = double_tap {
                parts.push(format!("Double : {}", binding_label(d)));
            }
            parts.join(" · ")
        }
        other => other.kind_label().to_string(),
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MacroMouseButton {
    #[default]
    Left,
    Right,
    Middle,
    X1,
    X2,
}

impl MacroMouseButton {
    pub const ALL: [MacroMouseButton; 5] = [
        MacroMouseButton::Left,
        MacroMouseButton::Right,
        MacroMouseButton::Middle,
        MacroMouseButton::X1,
        MacroMouseButton::X2,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MacroMouseButton::Left => "Gauche",
            MacroMouseButton::Right => "Droit",
            MacroMouseButton::Middle => "Molette",
            MacroMouseButton::X1 => "X1 (retour)",
            MacroMouseButton::X2 => "X2 (avancer)",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" | "gauche" | "l" => Some(Self::Left),
            "right" | "droit" | "droite" | "r" => Some(Self::Right),
            "middle" | "molette" | "m" | "center" => Some(Self::Middle),
            "x1" | "back" | "retour" | "4" => Some(Self::X1),
            "x2" | "forward" | "avancer" | "5" => Some(Self::X2),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MacroStep {
    /// Appui puis relâchement d'une touche.
    Tap {
        key: String,
        #[serde(default = "default_hold")]
        hold_ms: u32,
    },
    KeyDown { key: String },
    KeyUp { key: String },
    Delay { ms: u32 },
    /// Tape une chaîne Unicode caractère par caractère (supporte AZERTY et accents).
    Text {
        text: String,
        #[serde(default = "default_hold")]
        hold_ms: u32,
    },
    /// Appuie puis relâche un raccourci (touche + modificateurs).
    Shortcut {
        key: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        win: bool,
        #[serde(default = "default_hold")]
        hold_ms: u32,
    },
    /// Lance une application Windows (avec arguments facultatifs).
    LaunchApp {
        path: String,
        #[serde(default)]
        args: String,
    },
    /// Ouvre une URL dans le navigateur par défaut.
    OpenUrl { url: String },
    /// Exécute une commande shell (PowerShell / cmd).
    RunCommand {
        command: String,
        #[serde(default = "default_true")]
        hidden: bool,
    },
    /// Clique un bouton de la souris.
    MouseClick {
        button: MacroMouseButton,
        #[serde(default = "default_hold")]
        hold_ms: u32,
    },
    /// Fait défiler la molette verticale (positif = haut, négatif = bas).
    MouseScroll { delta: i32 },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MacroPlayMode {
    #[default]
    Once,
    WhileHeld,
    Toggle,
}

impl MacroPlayMode {
    pub const ALL: [MacroPlayMode; 3] = [
        MacroPlayMode::Once,
        MacroPlayMode::WhileHeld,
        MacroPlayMode::Toggle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MacroPlayMode::Once => "Une fois",
            MacroPlayMode::WhileHeld => "Maintenu",
            MacroPlayMode::Toggle => "Bascule",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MacroDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub play_mode: MacroPlayMode,
    #[serde(default)]
    pub steps: Vec<MacroStep>,
}

impl MacroDef {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        let id = id.into();
        let name = name.into();
        let name = if name.trim().is_empty() { id.clone() } else { name };
        Self {
            id,
            name,
            play_mode: MacroPlayMode::Once,
            steps: Vec::new(),
        }
    }

    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct SmartShiftSetting {
    /// 0 = SmartShift automatique, 1 = roue libre, 2 = roue crantée.
    pub mode: u8,
    pub threshold: u8,
}

impl SmartShiftSetting {
    pub fn mode_label(self) -> &'static str {
        match self.mode {
            0 => "SmartShift (auto)",
            1 => "Roue libre",
            2 => "Roue crantée",
            _ => "Inconnu",
        }
    }
}

/// Profil logique : réglages appliqués au périphérique actif et liaisons de boutons.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// Nom d'application (ex. notepad.exe) auquel ce profil est associé.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Sous-chaîne du titre de fenêtre (insensible à la casse) pour affiner la règle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_rate_hz: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_shift: Option<SmartShiftSetting>,
    /// Réglage LIGHTSYNC appliqué automatiquement avec ce profil (optionnel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<RgbSetting>,
    /// Paliers DPI (G8/G7) propres à ce profil (`None` = hérite du périphérique).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi_stages: Option<Vec<u16>>,
    /// Couleurs des paliers DPI propres à ce profil.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi_stage_colors: Option<Vec<[u8; 3]>>,
    /// Flash LED au changement de palier DPI propre à ce profil.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi_flash_enabled: Option<bool>,
    /// Cyclage en boucle G8/G7 propre à ce profil (`false` = butée min/max).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi_cycle: Option<bool>,
    /// Liaisons de boutons, indexées par CID HID++ (ex. 0x0053 = bouton retour).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub buttons: BTreeMap<u16, Binding>,
    /// Liaisons de la couche secondaire G-Shift (actives tant qu'un bouton G-Shift est maintenu).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gshift_buttons: BTreeMap<u16, Binding>,
}

impl Profile {
    pub fn default_profile() -> Self {
        Self {
            name: DEFAULT_PROFILE.to_string(),
            app: None,
            window_title: None,
            dpi: None,
            report_rate_hz: None,
            smart_shift: None,
            rgb: None,
            dpi_stages: None,
            dpi_stage_colors: None,
            dpi_flash_enabled: None,
            dpi_cycle: None,
            buttons: BTreeMap::new(),
            gshift_buttons: BTreeMap::new(),
        }
    }

    pub fn is_default(&self) -> bool {
        is_default_profile(&self.name)
    }

    pub fn app_pattern(&self) -> Option<&str> {
        self.app.as_deref().map(str::trim).filter(|value| !value.is_empty())
    }

    pub fn title_pattern(&self) -> Option<&str> {
        self.window_title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub fn is_gshift_trigger(&self, cid: u16) -> bool {
        matches!(self.buttons.get(&cid), Some(Binding::GShift))
    }

    pub fn gshift_trigger_cids(&self) -> Vec<u16> {
        self.buttons
            .iter()
            .filter_map(|(&cid, b)| matches!(b, Binding::GShift).then_some(cid))
            .collect()
    }
}

/// Pack portable de profils et macros pour l'import / export JSON.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileBundle {
    #[serde(default = "default_bundle_version")]
    pub version: u32,
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub macros: Vec<MacroDef>,
}

fn default_rgb_color() -> [u8; 3] {
    [0, 102, 255]
}

fn default_rgb_secondary_color() -> [u8; 3] {
    [160, 60, 255]
}

fn default_rgb_brightness() -> u8 {
    100
}

fn default_rgb_period_ms() -> u16 {
    5000
}

fn default_rgb_direction() -> u8 {
    1
}

fn default_freestyle_leds() -> [[u8; 3]; 8] {
    [[0, 229, 255]; 8]
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RgbMode {
    #[default]
    Presets,
    Freestyle,
    Animations,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RgbPresetEffect {
    Off,
    #[default]
    Fixed,
    Cycle,
    Breathing,
    Wave,
    Pulsar,
    ScreenSampler,
    AudioVisualizer,
}

impl RgbPresetEffect {
    pub const ALL: [RgbPresetEffect; 8] = [
        RgbPresetEffect::Off,
        RgbPresetEffect::Fixed,
        RgbPresetEffect::Cycle,
        RgbPresetEffect::Breathing,
        RgbPresetEffect::Wave,
        RgbPresetEffect::Pulsar,
        RgbPresetEffect::ScreenSampler,
        RgbPresetEffect::AudioVisualizer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RgbPresetEffect::Off => "Désactivé",
            RgbPresetEffect::Fixed => "Fixe",
            RgbPresetEffect::Cycle => "Cycle",
            RgbPresetEffect::Breathing => "Pulsation",
            RgbPresetEffect::Wave => "Vague de couleur",
            RgbPresetEffect::Pulsar => "Pointe Pulsar",
            RgbPresetEffect::ScreenSampler => "Échantillonneur d'écran",
            RgbPresetEffect::AudioVisualizer => "Visualiseur audio",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RgbAnimationKind {
    #[default]
    RainbowWave,
    PulsarComet,
    DualBreathing,
    OceanFlow,
    FireGlow,
    CyberSweep,
}

impl RgbAnimationKind {
    pub const ALL: [RgbAnimationKind; 6] = [
        RgbAnimationKind::RainbowWave,
        RgbAnimationKind::PulsarComet,
        RgbAnimationKind::DualBreathing,
        RgbAnimationKind::OceanFlow,
        RgbAnimationKind::FireGlow,
        RgbAnimationKind::CyberSweep,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RgbAnimationKind::RainbowWave => "Vague arc-en-ciel",
            RgbAnimationKind::PulsarComet => "Comète Pulsar",
            RgbAnimationKind::DualBreathing => "Respiration duo",
            RgbAnimationKind::OceanFlow => "Flux Océan",
            RgbAnimationKind::FireGlow => "Braise",
            RgbAnimationKind::CyberSweep => "Balayage Cyber",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct RgbSetting {
    #[serde(default)]
    pub mode: RgbMode,
    #[serde(default)]
    pub preset: RgbPresetEffect,
    #[serde(default)]
    pub animation: RgbAnimationKind,
    #[serde(default = "default_rgb_color")]
    pub color: [u8; 3],
    #[serde(default = "default_rgb_secondary_color")]
    pub secondary_color: [u8; 3],
    #[serde(default)]
    pub zone: u8,
    #[serde(default = "default_rgb_brightness")]
    pub brightness: u8,
    #[serde(default = "default_rgb_period_ms")]
    pub period_ms: u16,
    #[serde(default = "default_rgb_direction")]
    pub direction: u8,
    #[serde(default = "default_freestyle_leds")]
    pub freestyle_leds: [[u8; 3]; 8],
    #[serde(default)]
    pub enabled: bool,
}

impl Default for RgbSetting {
    fn default() -> Self {
        Self {
            mode: RgbMode::Presets,
            preset: RgbPresetEffect::Fixed,
            animation: RgbAnimationKind::RainbowWave,
            color: default_rgb_color(),
            secondary_color: default_rgb_secondary_color(),
            zone: 0,
            brightness: default_rgb_brightness(),
            period_ms: default_rgb_period_ms(),
            direction: default_rgb_direction(),
            freestyle_leds: default_freestyle_leds(),
            enabled: false,
        }
    }
}

impl RgbSetting {
    pub fn normalized(mut self) -> Self {
        self.brightness = self.brightness.min(100);
        self.period_ms = self.period_ms.clamp(1000, 15_000);
        self
    }

    #[allow(dead_code)]
    pub fn needs_live_loop(&self) -> bool {
        matches!(self.mode, RgbMode::Animations)
            || (matches!(self.mode, RgbMode::Presets)
                && matches!(
                    self.preset,
                    RgbPresetEffect::ScreenSampler | RgbPresetEffect::AudioVisualizer
                ))
    }
}

pub const DEFAULT_RGB_API_PORT: u16 = 27150;

fn default_rgb_api_port() -> u16 {
    DEFAULT_RGB_API_PORT
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SignalEffect {
    #[default]
    Solid,
    Blink,
    Flash,
    Pulse,
    Wave,
    Progress,
}

impl SignalEffect {
    #[allow(dead_code)]
    pub const ALL: [SignalEffect; 6] = [
        SignalEffect::Solid,
        SignalEffect::Blink,
        SignalEffect::Flash,
        SignalEffect::Pulse,
        SignalEffect::Wave,
        SignalEffect::Progress,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SignalEffect::Solid => "Fixe",
            SignalEffect::Blink => "Clignotement",
            SignalEffect::Flash => "Flash",
            SignalEffect::Pulse => "Pulsation",
            SignalEffect::Wave => "Vague",
            SignalEffect::Progress => "Progression",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "solid" | "fixed" | "fixe" => Some(Self::Solid),
            "blink" | "clignotement" | "clignote" => Some(Self::Blink),
            "flash" | "strobe" => Some(Self::Flash),
            "pulse" | "breathing" | "pulsation" => Some(Self::Pulse),
            "wave" | "vague" => Some(Self::Wave),
            "progress" | "progression" | "bar" => Some(Self::Progress),
            _ => None,
        }
    }
}

fn default_signal_id() -> String {
    "default".to_string()
}

fn default_signal_source() -> String {
    "external".to_string()
}

fn default_signal_color() -> [u8; 3] {
    [255, 40, 40]
}

fn default_signal_speed_ms() -> u32 {
    500
}

fn default_signal_brightness() -> u8 {
    100
}

/// Signal RGB temporaire envoyé par une application externe (agent IA, build, CLI, script).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RgbSignal {
    #[serde(default = "default_signal_id")]
    pub id: String,
    #[serde(default = "default_signal_source")]
    pub source: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default = "default_signal_color")]
    pub color: [u8; 3],
    #[serde(default)]
    pub secondary_color: Option<[u8; 3]>,
    #[serde(default)]
    pub effect: SignalEffect,
    #[serde(default = "default_signal_speed_ms")]
    pub speed_ms: u32,
    #[serde(default = "default_signal_brightness")]
    pub brightness: u8,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub progress: Option<f32>,
    #[serde(default)]
    pub leds: Option<[[u8; 3]; 8]>,
}

impl Default for RgbSignal {
    fn default() -> Self {
        Self {
            id: default_signal_id(),
            source: default_signal_source(),
            label: None,
            color: default_signal_color(),
            secondary_color: None,
            effect: SignalEffect::Solid,
            speed_ms: default_signal_speed_ms(),
            brightness: default_signal_brightness(),
            duration_ms: None,
            priority: 0,
            progress: None,
            leds: None,
        }
    }
}

impl RgbSignal {
    pub fn normalized(mut self) -> Self {
        if self.id.trim().is_empty() {
            self.id = default_signal_id();
        }
        if self.source.trim().is_empty() {
            self.source = default_signal_source();
        }
        self.speed_ms = self.speed_ms.clamp(120, 10_000);
        self.brightness = self.brightness.min(100);
        if let Some(p) = self.progress.as_mut() {
            *p = p.clamp(0.0, 1.0);
        }
        self
    }

    pub fn display_label(&self) -> String {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} · {}", self.source, self.effect.label()))
    }
}

pub const SIGNAL_PRESET_NAMES: &[&str] = &[
    "attention",
    "done",
    "working",
    "build_ok",
    "build_fail",
    "warning",
    "notify",
];

/// Convertit un nom de couleur (FR/EN) ou un code hexadécimal (`#RRGGBB` / `RRGGBB`) en RGB.
pub fn parse_color_name_or_hex(raw: &str) -> Option<[u8; 3]> {
    if let Some(rgb) = parse_rgb(raw) {
        return Some(rgb);
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "red" | "rouge" => Some([255, 32, 32]),
        "green" | "vert" => Some([0, 230, 80]),
        "blue" | "bleu" => Some([0, 110, 255]),
        "cyan" | "aqua" => Some([0, 229, 255]),
        "yellow" | "jaune" => Some([255, 210, 0]),
        "orange" | "amber" | "ambre" => Some([255, 130, 0]),
        "purple" | "violet" | "magenta" => Some([170, 50, 255]),
        "pink" | "rose" => Some([255, 60, 160]),
        "white" | "blanc" => Some([255, 255, 255]),
        "off" | "black" | "noir" | "éteint" | "eteint" => Some([0, 0, 0]),
        _ => None,
    }
}

/// Construit un signal RGB prêt à l'emploi à partir d'un nom de préréglage.
pub fn signal_preset(name: &str) -> Option<RgbSignal> {
    let key = name.trim().to_ascii_lowercase().replace('-', "_");
    let signal = match key.as_str() {
        "attention" | "help" | "need_user" | "agent_attention" => RgbSignal {
            id: "attention".into(),
            source: "preset".into(),
            label: Some("Attention requise".into()),
            color: [255, 28, 28],
            secondary_color: Some([40, 0, 0]),
            effect: SignalEffect::Blink,
            speed_ms: 420,
            brightness: 100,
            duration_ms: None,
            priority: 100,
            progress: None,
            leds: None,
        },
        "done" | "success" | "finished" | "agent_done" => RgbSignal {
            id: "done".into(),
            source: "preset".into(),
            label: Some("Terminé".into()),
            color: [0, 235, 85],
            secondary_color: Some([0, 80, 30]),
            effect: SignalEffect::Pulse,
            speed_ms: 1100,
            brightness: 100,
            duration_ms: Some(12_000),
            priority: 60,
            progress: None,
            leds: None,
        },
        "working" | "thinking" | "building" | "running" => RgbSignal {
            id: "working".into(),
            source: "preset".into(),
            label: Some("En cours…".into()),
            color: [0, 210, 255],
            secondary_color: Some([0, 40, 120]),
            effect: SignalEffect::Wave,
            speed_ms: 900,
            brightness: 90,
            duration_ms: None,
            priority: 40,
            progress: None,
            leds: None,
        },
        "build_ok" | "ci_ok" | "pass" => RgbSignal {
            id: "build_ok".into(),
            source: "build".into(),
            label: Some("Build réussi".into()),
            color: [0, 230, 80],
            secondary_color: None,
            effect: SignalEffect::Solid,
            speed_ms: 500,
            brightness: 100,
            duration_ms: Some(10_000),
            priority: 70,
            progress: None,
            leds: None,
        },
        "build_fail" | "error" | "fail" | "ci_fail" => RgbSignal {
            id: "build_fail".into(),
            source: "build".into(),
            label: Some("Build échoué".into()),
            color: [255, 24, 24],
            secondary_color: None,
            effect: SignalEffect::Flash,
            speed_ms: 700,
            brightness: 100,
            duration_ms: Some(20_000),
            priority: 95,
            progress: None,
            leds: None,
        },
        "warning" | "warn" => RgbSignal {
            id: "warning".into(),
            source: "preset".into(),
            label: Some("Avertissement".into()),
            color: [255, 165, 0],
            secondary_color: Some([80, 40, 0]),
            effect: SignalEffect::Pulse,
            speed_ms: 900,
            brightness: 100,
            duration_ms: Some(15_000),
            priority: 75,
            progress: None,
            leds: None,
        },
        "notify" | "ping" | "info" => RgbSignal {
            id: "notify".into(),
            source: "preset".into(),
            label: Some("Notification".into()),
            color: [160, 70, 255],
            secondary_color: None,
            effect: SignalEffect::Flash,
            speed_ms: 600,
            brightness: 100,
            duration_ms: Some(4_000),
            priority: 50,
            progress: None,
            leds: None,
        },
        _ => return None,
    };
    Some(signal)
}

pub const RESERVED_SIGNAL_ACTIONS: &[&str] = &[
    "status",
    "clear",
    "off",
    "reset",
    "custom",
    "presets",
    "capabilities",
    "list",
];

pub fn normalize_preset_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().to_ascii_lowercase().chars() {
        let mapped = match ch {
            '-' | ' ' => '_',
            c if c.is_ascii_alphanumeric() || c == '_' => c,
            _ => continue,
        };
        if mapped == '_' && out.ends_with('_') {
            continue;
        }
        out.push(mapped);
    }
    out.trim_matches('_').to_string()
}

pub fn signal_preset_description(name: &str) -> &'static str {
    match name {
        "attention" => "Agent bloqué : attend une validation, décision ou réponse utilisateur",
        "done" => "Tâche longue ou génération terminée avec succès",
        "working" => "Travail long, analyse ou génération en cours",
        "build_ok" => "Compilation, lint ou tests réussis",
        "build_fail" => "Compilation, lint ou tests échoués",
        "warning" => "Avertissement non bloquant à vérifier",
        "notify" => "Notification ponctuelle / information rapide",
        _ => "",
    }
}

/// Préréglage RGB personnalisé créé par l'utilisateur ou un agent IA.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomRgbPreset {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_signal_color")]
    pub color: [u8; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_color: Option<[u8; 3]>,
    #[serde(default)]
    pub effect: SignalEffect,
    #[serde(default = "default_signal_speed_ms")]
    pub speed_ms: u32,
    #[serde(default = "default_signal_brightness")]
    pub brightness: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leds: Option<[[u8; 3]; 8]>,
}

impl CustomRgbPreset {
    pub fn normalized(mut self) -> Self {
        self.name = normalize_preset_name(&self.name);
        self.label = self.label.trim().to_string();
        self.description = self.description.trim().to_string();
        self.speed_ms = self.speed_ms.clamp(120, 10_000);
        self.brightness = self.brightness.min(100);
        if self.duration_ms == Some(0) {
            self.duration_ms = None;
        }
        self
    }

    pub fn display_label(&self) -> String {
        if self.label.is_empty() {
            self.name.clone()
        } else {
            self.label.clone()
        }
    }

    pub fn to_signal(&self) -> RgbSignal {
        RgbSignal {
            id: self.name.clone(),
            source: "custom_preset".into(),
            label: Some(self.display_label()),
            color: self.color,
            secondary_color: self.secondary_color,
            effect: self.effect,
            speed_ms: self.speed_ms,
            brightness: self.brightness,
            duration_ms: self.duration_ms,
            priority: self.priority,
            progress: None,
            leds: self.leds,
        }
        .normalized()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceSettings {
    /// Paliers parcourus par l'action « Palier DPI suivant ».
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dpi_stages: Vec<u16>,
    /// Couleurs associées aux paliers DPI (indexées sur `dpi_stages`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dpi_stage_colors: Vec<[u8; 3]>,
    /// Si vrai, flashe brièvement la couleur du palier DPI sur les LEDs lors d'un clic G7/G8.
    #[serde(default)]
    pub dpi_flash_enabled: bool,
    /// Si vrai (défaut), G8/G7 bouclent entre le palier max et min ;
    /// si faux, G8 s'arrête au palier max et G7 au palier min.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub dpi_cycle: bool,
    /// Taux de rapport (Hz) mémorisé pour ce périphérique (réappliqué au démarrage et au réveil).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_rate_hz: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<RgbSetting>,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            dpi_stages: Vec::new(),
            dpi_stage_colors: Vec::new(),
            dpi_flash_enabled: false,
            dpi_cycle: true,
            report_rate_hz: None,
            rgb: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    /// Dernier profil actif (utilisé au démarrage et par la CLI).
    #[serde(default = "default_profile_name")]
    pub active_profile: String,
    /// Bascule automatique de profil selon l'application au premier plan.
    #[serde(default)]
    pub auto_switch: bool,
    /// Active les remappings de boutons (remap universel par espion 0x8110).
    #[serde(default)]
    pub routing_enabled: bool,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub macros: Vec<MacroDef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, DeviceSettings>,
    /// Dépôt GitHub (« propriétaire/dépôt ») utilisé par la mise à jour intégrée.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_repo: Option<String>,
    /// Active l'API locale HTTP JSON permettant à d'autres applis / agents IA de piloter le RGB.
    #[serde(default = "default_true")]
    pub rgb_api_enabled: bool,
    /// Port TCP local (127.0.0.1 uniquement) de l'API RGB.
    #[serde(default = "default_rgb_api_port")]
    pub rgb_api_port: u16,
    /// Jeton facultatif requis par l'API RGB (`Authorization: Bearer` ou `X-DFWGHub-Token`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb_api_token: Option<String>,
    /// Préréglages RGB personnalisés créés par l'utilisateur ou les agents IA.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rgb_custom_presets: Vec<CustomRgbPreset>,
    /// Affiche la souris en rouge lorsque le micro Windows (WASAPI) est coupé.
    #[serde(default)]
    pub rgb_mic_mute_enabled: bool,
    /// Flashe les LEDs en rouge sous 15 % et en vert fixe à 100 % en charge.
    #[serde(default)]
    pub rgb_battery_alerts: bool,
    /// Active les raccourcis clavier globaux (effacer signal, profil suivant).
    #[serde(default = "default_true")]
    pub global_hotkeys_enabled: bool,
    /// Raccourci global pour acquitter/effacer les signaux RGB actifs.
    #[serde(default = "default_hotkey_clear_signal")]
    pub hotkey_clear_signal: String,
    /// Raccourci global optionnel pour passer au profil suivant.
    #[serde(default)]
    pub hotkey_next_profile: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active_profile: DEFAULT_PROFILE.to_string(),
            auto_switch: false,
            routing_enabled: false,
            profiles: default_profiles(),
            macros: Vec::new(),
            devices: BTreeMap::new(),
            update_repo: None,
            rgb_api_enabled: true,
            rgb_api_port: DEFAULT_RGB_API_PORT,
            rgb_api_token: None,
            rgb_custom_presets: Vec::new(),
            rgb_mic_mute_enabled: false,
            rgb_battery_alerts: false,
            global_hotkeys_enabled: true,
            hotkey_clear_signal: default_hotkey_clear_signal(),
            hotkey_next_profile: String::new(),
        }
    }
}

impl Config {
    /// Garantit la présence du profil par défaut et l'unicité des noms.
    pub fn normalize(&mut self) {
        if !self.profiles.iter().any(|p| p.is_default()) {
            self.profiles.insert(0, Profile::default_profile());
        }
        let mut seen: Vec<String> = Vec::new();
        for profile in &mut self.profiles {
            let mut name = profile.name.trim().to_string();
            if name.is_empty() {
                name = DEFAULT_PROFILE.to_string();
            }
            let mut candidate = name.clone();
            let mut suffix = 2;
            while seen.iter().any(|existing| existing.eq_ignore_ascii_case(&candidate)) {
                candidate = format!("{name}-{suffix}");
                suffix += 1;
            }
            profile.name = candidate.clone();
            seen.push(candidate);
            // Interdit G-Shift imbriqué ou remap secondaire sur un déclencheur G-Shift.
            let triggers = profile.gshift_trigger_cids();
            profile
                .gshift_buttons
                .retain(|cid, binding| !matches!(binding, Binding::GShift) && !triggers.contains(cid));
        }
        if !self.profiles.iter().any(|p| p.name == self.active_profile) {
            self.active_profile = DEFAULT_PROFILE.to_string();
        }
        // Les macros sans identifiant sont inutilisables : on les retire.
        self.macros.retain(|m| !m.id.trim().is_empty());
        // Dépôt de mise à jour : « propriétaire/dépôt » uniquement.
        self.update_repo = self
            .update_repo
            .as_deref()
            .and_then(crate::update::normalize_repo);
        if self.rgb_api_port < 1024 {
            self.rgb_api_port = DEFAULT_RGB_API_PORT;
        }
        self.rgb_api_token = self
            .rgb_api_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut deduped: Vec<CustomRgbPreset> = Vec::with_capacity(self.rgb_custom_presets.len());
        for raw in self.rgb_custom_presets.drain(..) {
            let preset = raw.normalized();
            if preset.name.is_empty()
                || RESERVED_SIGNAL_ACTIONS.contains(&preset.name.as_str())
            {
                continue;
            }
            if let Some(existing) = deduped.iter_mut().find(|p| p.name == preset.name) {
                *existing = preset;
            } else {
                deduped.push(preset);
            }
        }
        self.rgb_custom_presets = deduped;
    }

    pub fn resolve_signal_preset(&self, name: &str) -> Option<RgbSignal> {
        let slug = normalize_preset_name(name);
        if !slug.is_empty() {
            if let Some(custom) = self.rgb_custom_presets.iter().find(|p| p.name == slug) {
                return Some(custom.to_signal());
            }
        }
        signal_preset(name)
    }

    pub fn upsert_custom_preset(
        &mut self,
        preset: CustomRgbPreset,
    ) -> Result<CustomRgbPreset, String> {
        let normalized = preset.normalized();
        if normalized.name.is_empty() {
            return Err("nom de préréglage invalide (caractères alphanumériques, - ou _ attendus)".to_string());
        }
        if RESERVED_SIGNAL_ACTIONS.contains(&normalized.name.as_str()) {
            return Err(format!("nom réservé : « {} »", normalized.name));
        }
        if let Some(existing) = self
            .rgb_custom_presets
            .iter_mut()
            .find(|p| p.name == normalized.name)
        {
            *existing = normalized.clone();
        } else {
            self.rgb_custom_presets.push(normalized.clone());
        }
        Ok(normalized)
    }

    pub fn remove_custom_preset(&mut self, name: &str) -> bool {
        let slug = normalize_preset_name(name);
        let before = self.rgb_custom_presets.len();
        self.rgb_custom_presets.retain(|p| p.name != slug);
        self.rgb_custom_presets.len() != before
    }

    pub fn effective_dpi_stages(&self, profile_name: &str, device_key: &str) -> Vec<u16> {
        if let Some(stages) = self.profile(profile_name).and_then(|p| p.dpi_stages.as_ref()) {
            return stages.clone();
        }
        self.devices
            .get(device_key)
            .map(|d| d.dpi_stages.clone())
            .unwrap_or_default()
    }

    pub fn effective_dpi_stage_colors(
        &self,
        profile_name: &str,
        device_key: &str,
        count: usize,
    ) -> Vec<[u8; 3]> {
        let profile_colors = self
            .profile(profile_name)
            .and_then(|p| p.dpi_stage_colors.as_ref());
        let device_colors = self.devices.get(device_key).map(|d| &d.dpi_stage_colors);
        (0..count)
            .map(|i| {
                profile_colors
                    .and_then(|v| v.get(i).copied())
                    .or_else(|| device_colors.and_then(|v| v.get(i).copied()))
                    .unwrap_or(DEFAULT_DPI_STAGE_COLORS[i % DEFAULT_DPI_STAGE_COLORS.len()])
            })
            .collect()
    }

    pub fn effective_dpi_cycle(&self, profile_name: &str, device_key: &str) -> bool {
        self.profile(profile_name)
            .and_then(|p| p.dpi_cycle)
            .or_else(|| self.devices.get(device_key).map(|d| d.dpi_cycle))
            .unwrap_or(true)
    }

    pub fn effective_dpi_flash(&self, profile_name: &str, device_key: &str) -> bool {
        self.profile(profile_name)
            .and_then(|p| p.dpi_flash_enabled)
            .or_else(|| self.devices.get(device_key).map(|d| d.dpi_flash_enabled))
            .unwrap_or(false)
    }

    pub fn effective_rgb(&self, profile_name: &str, device_key: &str) -> Option<RgbSetting> {
        self.profile(profile_name)
            .and_then(|p| p.rgb)
            .or_else(|| self.devices.get(device_key).and_then(|d| d.rgb))
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    pub fn profile_mut(&mut self, name: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.name == name)
    }

    /// Profil correspondant à une fenêtre (`exe` + `title`), par priorité :
    /// (1) `app` + `window_title`, (2) `window_title` seul, (3) `app` seul, (4) `default`.
    pub fn profile_for_window(&self, exe: &str, title: &str) -> &Profile {
        let title_lc = title.trim().to_lowercase();
        let title_matches = |pattern: &str| {
            let p = pattern.trim().to_lowercase();
            !p.is_empty() && !title_lc.is_empty() && title_lc.contains(&p)
        };
        // 1. app ET titre
        if let Some(p) = self.profiles.iter().find(|p| {
            p.app_pattern().is_some_and(|a| exe_matches(a, exe))
                && p.title_pattern().is_some_and(title_matches)
        }) {
            return p;
        }
        // 2. titre seul (aucune contrainte app)
        if let Some(p) = self
            .profiles
            .iter()
            .find(|p| p.app_pattern().is_none() && p.title_pattern().is_some_and(title_matches))
        {
            return p;
        }
        // 3. app seule (aucune contrainte titre)
        if let Some(p) = self
            .profiles
            .iter()
            .find(|p| p.title_pattern().is_none() && p.app_pattern().is_some_and(|a| exe_matches(a, exe)))
        {
            return p;
        }
        // 4. repli profil par défaut
        self.profiles
            .iter()
            .find(|p| p.is_default())
            .unwrap_or(&self.profiles[0])
    }

    /// Profil correspondant à une application (comparaison insensible à la casse
    /// et au suffixe .exe), ou le profil par défaut.
    #[allow(dead_code)]
    pub fn profile_for_exe(&self, exe: &str) -> &Profile {
        self.profile_for_window(exe, "")
    }

    /// Exporte les profils et macros courants sous forme de pack JSON portable.
    pub fn export_bundle(&self) -> ProfileBundle {
        ProfileBundle {
            version: 1,
            profiles: self.profiles.clone(),
            macros: self.macros.clone(),
        }
    }

    /// Importe un pack JSON en évitant les collisions de noms/identifiants et en
    /// protégeant le profil `default`. Renvoie `(profils_ajoutés, macros_ajoutées)`.
    pub fn import_bundle(&mut self, bundle: ProfileBundle) -> (usize, usize) {
        let mut macro_remap: BTreeMap<String, String> = BTreeMap::new();
        let mut macros_added = 0usize;
        for mut macro_def in bundle.macros {
            let orig_id = macro_def.id.trim().to_string();
            if orig_id.is_empty() {
                continue;
            }
            let mut new_id = orig_id.clone();
            let mut suffix = 2u32;
            while self.macros.iter().any(|m| m.id == new_id) {
                new_id = format!("{orig_id}-{suffix}");
                suffix += 1;
            }
            if new_id != orig_id {
                macro_remap.insert(orig_id, new_id.clone());
                macro_def.id = new_id;
            }
            self.macros.push(macro_def);
            macros_added += 1;
        }

        fn remap_binding_macros(binding: &mut Binding, remap: &BTreeMap<String, String>) {
            match binding {
                Binding::Macro { macro_id } => {
                    if let Some(new_id) = remap.get(macro_id) {
                        *macro_id = new_id.clone();
                    }
                }
                Binding::MultiAction { tap, hold, double_tap, .. } => {
                    remap_binding_macros(tap, remap);
                    if let Some(h) = hold {
                        remap_binding_macros(h, remap);
                    }
                    if let Some(d) = double_tap {
                        remap_binding_macros(d, remap);
                    }
                }
                _ => {}
            }
        }

        let mut profiles_added = 0usize;
        for mut profile in bundle.profiles {
            if !macro_remap.is_empty() {
                for b in profile.buttons.values_mut() {
                    remap_binding_macros(b, &macro_remap);
                }
                for b in profile.gshift_buttons.values_mut() {
                    remap_binding_macros(b, &macro_remap);
                }
            }
            if profile.is_default() {
                profile.name = "default-import".to_string();
            }
            self.add_profile(profile);
            profiles_added += 1;
        }
        (profiles_added, macros_added)
    }

    pub fn next_profile_name(&self, current: &str) -> String {
        if self.profiles.is_empty() {
            return DEFAULT_PROFILE.to_string();
        }
        let index = self.profiles.iter().position(|p| p.name == current).unwrap_or(0);
        self.profiles[(index + 1) % self.profiles.len()].name.clone()
    }

    /// Ajoute un profil en évitant les collisions de nom ; renvoie son nom final.
    pub fn add_profile(&mut self, mut profile: Profile) -> String {
        let base = if profile.name.trim().is_empty() {
            "profil".to_string()
        } else {
            profile.name.trim().to_string()
        };
        let mut name = base.clone();
        let mut suffix = 2;
        while self.profiles.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
            name = format!("{base}-{suffix}");
            suffix += 1;
        }
        profile.name = name.clone();
        self.profiles.push(profile);
        name
    }

    /// Renomme un profil (le profil par défaut n'est pas renommable).
    pub fn rename_profile(&mut self, old: &str, new: &str) -> String {
        let trimmed = new.trim();
        if old == DEFAULT_PROFILE || trimmed.is_empty() || trimmed.eq_ignore_ascii_case(old) {
            return old.to_string();
        }
        if self.profiles.iter().any(|p| p.name.eq_ignore_ascii_case(trimmed)) {
            return old.to_string();
        }
        if let Some(profile) = self.profiles.iter_mut().find(|p| p.name == old) {
            profile.name = trimmed.to_string();
        }
        if self.active_profile == old {
            self.active_profile = trimmed.to_string();
        }
        trimmed.to_string()
    }

    pub fn remove_profile(&mut self, name: &str) -> bool {
        if name == DEFAULT_PROFILE {
            return false;
        }
        let before = self.profiles.len();
        self.profiles.retain(|p| p.name != name);
        if self.active_profile == name {
            self.active_profile = DEFAULT_PROFILE.to_string();
        }
        self.profiles.len() != before
    }
}

pub fn exe_matches(pattern: &str, exe: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    let exe = exe.trim().to_ascii_lowercase();
    if pattern.is_empty() || exe.is_empty() {
        return false;
    }
    if pattern == exe {
        return true;
    }
    let pattern_stem = pattern.strip_suffix(".exe").unwrap_or(&pattern);
    let exe_stem = exe.strip_suffix(".exe").unwrap_or(&exe);
    pattern_stem == exe_stem
}

fn config_base() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    config_base().join("DFWGHub").join("config.json")
}

/// Ancien emplacement (ghub-lite) : lu uniquement si la configuration DFWGHub
/// n'existe pas encore, pour ne pas perdre profils, macros et liaisons.
fn legacy_config_path() -> PathBuf {
    config_base().join("ghub-lite").join("config.json")
}

pub fn load_config() -> Config {
    let text = std::fs::read_to_string(config_path())
        .or_else(|_| std::fs::read_to_string(legacy_config_path()))
        .ok();
    let mut config = text
        .and_then(|text| serde_json::from_str::<Config>(&text).ok())
        .unwrap_or_default();
    config.normalize();
    config
}

pub fn save_config(config: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("création de {} : {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("écriture de {} : {e}", path.display()))
}

pub fn format_rgb(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

pub fn parse_rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

// ---------------------------------------------------------------------------
// Touches virtuelles Windows (VK) : table partagée par le hook, les macros et la CLI.
// ---------------------------------------------------------------------------

/// Noms de touches courants pour les listes déroulantes et la validation.
#[allow(dead_code)]
pub const KEY_NAMES: &[&str] = &[
    "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24", "F1",
    "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "MEDIAPLAY", "MEDIANEXT",
    "MEDIAPREV", "MEDIASTOP", "VOLUMEUP", "VOLUMEDOWN", "VOLUMEMUTE", "SPACE", "ENTER", "TAB",
    "ESC", "BACKSPACE", "DELETE", "INSERT", "HOME", "END", "PAGEUP", "PAGEDOWN", "UP", "DOWN",
    "LEFT", "RIGHT", "CTRL", "SHIFT", "ALT", "LWIN", "RWIN", "APPS", "PRINTSCREEN", "PAUSE",
    "CAPSLOCK", "NUMLOCK", "SCROLLLOCK", "PLUS", "MINUS", "COMMA", "PERIOD", "SEMICOLON", "SLASH",
    "BACKTICK", "LBRACKET", "RBRACKET", "BACKSLASH", "QUOTE", "NUMPAD0", "NUMPAD1", "NUMPAD2",
    "NUMPAD3", "NUMPAD4", "NUMPAD5", "NUMPAD6", "NUMPAD7", "NUMPAD8", "NUMPAD9",
];

/// Touche cliquable dans le sélecteur rapide de l'interface.
#[derive(Debug, Clone, Copy)]
pub struct KeyOption {
    pub label: &'static str,
    pub vk_name: &'static str,
}

/// Catégorie de touches pour le sélecteur rapide.
#[derive(Debug, Clone, Copy)]
pub struct KeyCategory {
    pub name: &'static str,
    pub keys: &'static [KeyOption],
}

pub const KEY_CATEGORIES: &[KeyCategory] = &[
    KeyCategory {
        name: "Média",
        keys: &[
            KeyOption { label: "Play/Pause", vk_name: "MEDIAPLAY" },
            KeyOption { label: "Suivant", vk_name: "MEDIANEXT" },
            KeyOption { label: "Précédent", vk_name: "MEDIAPREV" },
            KeyOption { label: "Stop", vk_name: "MEDIASTOP" },
            KeyOption { label: "Vol +", vk_name: "VOLUMEUP" },
            KeyOption { label: "Vol −", vk_name: "VOLUMEDOWN" },
            KeyOption { label: "Muet", vk_name: "VOLUMEMUTE" },
        ],
    },
    KeyCategory {
        name: "F13–F24",
        keys: &[
            KeyOption { label: "F13", vk_name: "F13" },
            KeyOption { label: "F14", vk_name: "F14" },
            KeyOption { label: "F15", vk_name: "F15" },
            KeyOption { label: "F16", vk_name: "F16" },
            KeyOption { label: "F17", vk_name: "F17" },
            KeyOption { label: "F18", vk_name: "F18" },
            KeyOption { label: "F19", vk_name: "F19" },
            KeyOption { label: "F20", vk_name: "F20" },
            KeyOption { label: "F21", vk_name: "F21" },
            KeyOption { label: "F22", vk_name: "F22" },
            KeyOption { label: "F23", vk_name: "F23" },
            KeyOption { label: "F24", vk_name: "F24" },
        ],
    },
    KeyCategory {
        name: "F1–F12",
        keys: &[
            KeyOption { label: "F1", vk_name: "F1" },
            KeyOption { label: "F2", vk_name: "F2" },
            KeyOption { label: "F3", vk_name: "F3" },
            KeyOption { label: "F4", vk_name: "F4" },
            KeyOption { label: "F5", vk_name: "F5" },
            KeyOption { label: "F6", vk_name: "F6" },
            KeyOption { label: "F7", vk_name: "F7" },
            KeyOption { label: "F8", vk_name: "F8" },
            KeyOption { label: "F9", vk_name: "F9" },
            KeyOption { label: "F10", vk_name: "F10" },
            KeyOption { label: "F11", vk_name: "F11" },
            KeyOption { label: "F12", vk_name: "F12" },
        ],
    },
    KeyCategory {
        name: "Nav.",
        keys: &[
            KeyOption { label: "Espace", vk_name: "SPACE" },
            KeyOption { label: "Entrée", vk_name: "ENTER" },
            KeyOption { label: "Tab", vk_name: "TAB" },
            KeyOption { label: "Échap", vk_name: "ESC" },
            KeyOption { label: "Retour arr.", vk_name: "BACKSPACE" },
            KeyOption { label: "Suppr", vk_name: "DELETE" },
            KeyOption { label: "Inser", vk_name: "INSERT" },
            KeyOption { label: "Début", vk_name: "HOME" },
            KeyOption { label: "Fin", vk_name: "END" },
            KeyOption { label: "Pg préc.", vk_name: "PAGEUP" },
            KeyOption { label: "Pg suiv.", vk_name: "PAGEDOWN" },
            KeyOption { label: "↑", vk_name: "UP" },
            KeyOption { label: "↓", vk_name: "DOWN" },
            KeyOption { label: "←", vk_name: "LEFT" },
            KeyOption { label: "→", vk_name: "RIGHT" },
        ],
    },
    KeyCategory {
        name: "A–Z",
        keys: &[
            KeyOption { label: "A", vk_name: "A" },
            KeyOption { label: "B", vk_name: "B" },
            KeyOption { label: "C", vk_name: "C" },
            KeyOption { label: "D", vk_name: "D" },
            KeyOption { label: "E", vk_name: "E" },
            KeyOption { label: "F", vk_name: "F" },
            KeyOption { label: "G", vk_name: "G" },
            KeyOption { label: "H", vk_name: "H" },
            KeyOption { label: "I", vk_name: "I" },
            KeyOption { label: "J", vk_name: "J" },
            KeyOption { label: "K", vk_name: "K" },
            KeyOption { label: "L", vk_name: "L" },
            KeyOption { label: "M", vk_name: "M" },
            KeyOption { label: "N", vk_name: "N" },
            KeyOption { label: "O", vk_name: "O" },
            KeyOption { label: "P", vk_name: "P" },
            KeyOption { label: "Q", vk_name: "Q" },
            KeyOption { label: "R", vk_name: "R" },
            KeyOption { label: "S", vk_name: "S" },
            KeyOption { label: "T", vk_name: "T" },
            KeyOption { label: "U", vk_name: "U" },
            KeyOption { label: "V", vk_name: "V" },
            KeyOption { label: "W", vk_name: "W" },
            KeyOption { label: "X", vk_name: "X" },
            KeyOption { label: "Y", vk_name: "Y" },
            KeyOption { label: "Z", vk_name: "Z" },
        ],
    },
    KeyCategory {
        name: "0–9",
        keys: &[
            KeyOption { label: "0", vk_name: "0" },
            KeyOption { label: "1", vk_name: "1" },
            KeyOption { label: "2", vk_name: "2" },
            KeyOption { label: "3", vk_name: "3" },
            KeyOption { label: "4", vk_name: "4" },
            KeyOption { label: "5", vk_name: "5" },
            KeyOption { label: "6", vk_name: "6" },
            KeyOption { label: "7", vk_name: "7" },
            KeyOption { label: "8", vk_name: "8" },
            KeyOption { label: "9", vk_name: "9" },
        ],
    },
    KeyCategory {
        name: "Pavé num.",
        keys: &[
            KeyOption { label: "Num 0", vk_name: "NUMPAD0" },
            KeyOption { label: "Num 1", vk_name: "NUMPAD1" },
            KeyOption { label: "Num 2", vk_name: "NUMPAD2" },
            KeyOption { label: "Num 3", vk_name: "NUMPAD3" },
            KeyOption { label: "Num 4", vk_name: "NUMPAD4" },
            KeyOption { label: "Num 5", vk_name: "NUMPAD5" },
            KeyOption { label: "Num 6", vk_name: "NUMPAD6" },
            KeyOption { label: "Num 7", vk_name: "NUMPAD7" },
            KeyOption { label: "Num 8", vk_name: "NUMPAD8" },
            KeyOption { label: "Num 9", vk_name: "NUMPAD9" },
            KeyOption { label: "Num +", vk_name: "NUMPADADD" },
            KeyOption { label: "Num −", vk_name: "NUMPADSUB" },
            KeyOption { label: "Num ×", vk_name: "NUMPADMUL" },
            KeyOption { label: "Num ÷", vk_name: "NUMPADDIV" },
            KeyOption { label: "Num .", vk_name: "NUMPADDEC" },
        ],
    },
    KeyCategory {
        name: "Système",
        keys: &[
            KeyOption { label: "Ctrl", vk_name: "CTRL" },
            KeyOption { label: "Maj", vk_name: "SHIFT" },
            KeyOption { label: "Alt", vk_name: "ALT" },
            KeyOption { label: "Win G", vk_name: "LWIN" },
            KeyOption { label: "Win D", vk_name: "RWIN" },
            KeyOption { label: "Menu", vk_name: "APPS" },
            KeyOption { label: "Impr.", vk_name: "PRINTSCREEN" },
            KeyOption { label: "Pause", vk_name: "PAUSE" },
            KeyOption { label: "Préc. nav.", vk_name: "BROWSERBACK" },
            KeyOption { label: "Suiv. nav.", vk_name: "BROWSERFORWARD" },
            KeyOption { label: "Actualiser", vk_name: "BROWSERREFRESH" },
            KeyOption { label: "Accueil", vk_name: "BROWSERHOME" },
            KeyOption { label: "Calc.", vk_name: "CALCULATOR" },
            KeyOption { label: "Verr. maj", vk_name: "CAPSLOCK" },
            KeyOption { label: "Verr. num", vk_name: "NUMLOCK" },
        ],
    },
];

/// Convertit un nom de touche (insensible à la casse, alias FR/EN) en code virtuel Windows.
pub fn key_to_vk(key: &str) -> Option<u16> {
    let upper = key.trim().to_uppercase();
    if upper.is_empty() {
        return None;
    }
    let bytes = upper.as_bytes();
    if bytes.len() == 1 {
        let ch = bytes[0];
        if ch.is_ascii_uppercase() {
            return Some(0x41 + (ch - b'A') as u16);
        }
        if ch.is_ascii_digit() {
            return Some(0x30 + (ch - b'0') as u16);
        }
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(number) = rest.parse::<u16>() {
            if (1..=24).contains(&number) {
                return Some(0x70 + number - 1);
            }
        }
    }
    if let Some(rest) = upper.strip_prefix("NUMPAD") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return Some(0x60 + (rest.as_bytes()[0] - b'0') as u16);
        }
    }
    let vk = match upper.as_str() {
        "BACKSPACE" | "BACK" | "RETOUR" => 0x08,
        "TAB" => 0x09,
        "ENTER" | "RETURN" | "ENTREE" | "ENTRÉE" => 0x0D,
        "SHIFT" | "MAJ" => 0x10,
        "CTRL" | "CONTROL" => 0x11,
        "ALT" | "MENU" => 0x12,
        "PAUSE" => 0x13,
        "CAPSLOCK" => 0x14,
        "ESC" | "ESCAPE" | "ECHAP" | "ÉCHAP" => 0x1B,
        "SPACE" | "ESPACE" => 0x20,
        "PAGEUP" | "PRIOR" | "PGPREC" => 0x21,
        "PAGEDOWN" | "NEXT" | "PGSUIV" => 0x22,
        "END" | "FIN" => 0x23,
        "HOME" | "DEBUT" | "DÉBUT" => 0x24,
        "LEFT" | "GAUCHE" => 0x25,
        "UP" | "HAUT" => 0x26,
        "RIGHT" | "DROITE" => 0x27,
        "DOWN" | "BAS" => 0x28,
        "PRINTSCREEN" | "PRTSC" | "IMPR" => 0x2C,
        "INSERT" | "INS" | "INSER" => 0x2D,
        "DELETE" | "DEL" | "SUPPR" => 0x2E,
        "LWIN" | "LWINDOWS" | "WIN" => 0x5B,
        "RWIN" | "RWINDOWS" => 0x5C,
        "APPS" | "MENUKEY" => 0x5D,
        "NUMPADMUL" => 0x6A,
        "NUMPADADD" => 0x6B,
        "NUMPADSUB" => 0x6D,
        "NUMPADDEC" => 0x6E,
        "NUMPADDIV" => 0x6F,
        "NUMLOCK" => 0x90,
        "SCROLLLOCK" => 0x91,
        "BROWSERBACK" => 0xA6,
        "BROWSERFORWARD" => 0xA7,
        "BROWSERREFRESH" => 0xA8,
        "BROWSERHOME" => 0xAC,
        "VOLUMEMUTE" => 0xAD,
        "VOLUMEDOWN" => 0xAE,
        "VOLUMEUP" => 0xAF,
        "MEDIANEXT" => 0xB0,
        "MEDIAPREV" => 0xB1,
        "MEDIASTOP" => 0xB2,
        "MEDIAPLAY" => 0xB3,
        "MAIL" => 0xB4,
        "MEDIASELECT" => 0xB5,
        "CALCULATOR" | "APP2" => 0xB7,
        "SEMICOLON" => 0xBA,
        "PLUS" | "EQUAL" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" => 0xBE,
        "SLASH" => 0xBF,
        "BACKTICK" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" => 0xDE,
        _ => return None,
    };
    Some(vk)
}

/// Convertit un code virtuel Windows (VK) en nom canonique compatible avec `key_to_vk`.
pub fn vk_to_key_name(vk: u16) -> Option<String> {
    if (0x41..=0x5A).contains(&vk) {
        return Some((b'A' + (vk - 0x41) as u8) as char).map(|c| c.to_string());
    }
    if (0x30..=0x39).contains(&vk) {
        return Some((b'0' + (vk - 0x30) as u8) as char).map(|c| c.to_string());
    }
    if (0x70..=0x87).contains(&vk) {
        return Some(format!("F{}", vk - 0x70 + 1));
    }
    if (0x60..=0x69).contains(&vk) {
        return Some(format!("NUMPAD{}", vk - 0x60));
    }
    let name = match vk {
        0x08 => "BACKSPACE",
        0x09 => "TAB",
        0x0D => "ENTER",
        0x10 | 0xA0 | 0xA1 => "SHIFT",
        0x11 | 0xA2 | 0xA3 => "CTRL",
        0x12 | 0xA4 | 0xA5 => "ALT",
        0x13 => "PAUSE",
        0x14 => "CAPSLOCK",
        0x1B => "ESC",
        0x20 => "SPACE",
        0x21 => "PAGEUP",
        0x22 => "PAGEDOWN",
        0x23 => "END",
        0x24 => "HOME",
        0x25 => "LEFT",
        0x26 => "UP",
        0x27 => "RIGHT",
        0x28 => "DOWN",
        0x2C => "PRINTSCREEN",
        0x2D => "INSERT",
        0x2E => "DELETE",
        0x5B => "LWIN",
        0x5C => "RWIN",
        0x5D => "APPS",
        0x6A => "NUMPADMUL",
        0x6B => "NUMPADADD",
        0x6D => "NUMPADSUB",
        0x6E => "NUMPADDEC",
        0x6F => "NUMPADDIV",
        0x90 => "NUMLOCK",
        0x91 => "SCROLLLOCK",
        0xA6 => "BROWSERBACK",
        0xA7 => "BROWSERFORWARD",
        0xA8 => "BROWSERREFRESH",
        0xAC => "BROWSERHOME",
        0xAD => "VOLUMEMUTE",
        0xAE => "VOLUMEDOWN",
        0xAF => "VOLUMEUP",
        0xB0 => "MEDIANEXT",
        0xB1 => "MEDIAPREV",
        0xB2 => "MEDIASTOP",
        0xB3 => "MEDIAPLAY",
        0xB4 => "MAIL",
        0xB5 => "MEDIASELECT",
        0xB7 => "CALCULATOR",
        0xBA => "SEMICOLON",
        0xBB => "PLUS",
        0xBC => "COMMA",
        0xBD => "MINUS",
        0xBE => "PERIOD",
        0xBF => "SLASH",
        0xC0 => "BACKTICK",
        0xDB => "LBRACKET",
        0xDC => "BACKSLASH",
        0xDD => "RBRACKET",
        0xDE => "QUOTE",
        _ => return None,
    };
    Some(name.to_string())
}

/// Analyse un raccourci global (ex. `"Ctrl+Alt+Backspace"`) en `(fs_modifiers | MOD_NOREPEAT, vk)`.
pub fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    const MOD_NOREPEAT: u32 = 0x4000;
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut mods = 0u32;
    let mut key_name: Option<&str> = None;
    for part in trimmed.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match part.to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" => mods |= MOD_CONTROL,
            "ALT" => mods |= MOD_ALT,
            "SHIFT" | "MAJ" => mods |= MOD_SHIFT,
            "WIN" | "LWIN" | "META" => mods |= MOD_WIN,
            _ => key_name = Some(part),
        }
    }
    let vk = key_to_vk(key_name?)? as u32;
    Some((mods | MOD_NOREPEAT, vk))
}

/// Code virtuel d'un caractère imprimable (disposition US) et présence de Maj.
#[allow(dead_code)]
pub fn char_to_vk(ch: char) -> Option<(u16, bool)> {
    match ch {
        'a'..='z' => Some((0x41 + (ch as u8 - b'a') as u16, false)),
        'A'..='Z' => Some((0x41 + (ch as u8 - b'A') as u16, true)),
        '0'..='9' => Some((0x30 + (ch as u8 - b'0') as u16, false)),
        ' ' => Some((0x20, false)),
        '\n' => Some((0x0D, false)),
        '\t' => Some((0x09, false)),
        '!' => Some((0x31, true)),
        '@' => Some((0x32, true)),
        '#' => Some((0x33, true)),
        '$' => Some((0x34, true)),
        '%' => Some((0x35, true)),
        '^' => Some((0x36, true)),
        '&' => Some((0x37, true)),
        '*' => Some((0x38, true)),
        '(' => Some((0x39, true)),
        ')' => Some((0x30, true)),
        '-' => Some((0xBD, false)),
        '_' => Some((0xBD, true)),
        '=' => Some((0xBB, false)),
        '+' => Some((0xBB, true)),
        ',' => Some((0xBC, false)),
        '<' => Some((0xBC, true)),
        '.' => Some((0xBE, false)),
        '>' => Some((0xBE, true)),
        ';' => Some((0xBA, false)),
        ':' => Some((0xBA, true)),
        '/' => Some((0xBF, false)),
        '?' => Some((0xBF, true)),
        '~' => Some((0xC0, true)),
        '[' => Some((0xDB, false)),
        '{' => Some((0xDB, true)),
        '|' => Some((0xDC, true)),
        ']' => Some((0xDD, false)),
        '}' => Some((0xDD, true)),
        '\'' => Some((0xDE, false)),
        '"' => Some((0xDE, true)),
        _ => None,
    }
}

/// Analyse une liste d'étapes séparées par des points-virgules :
/// tap:A:30, down:CTRL, up:CTRL, wait:100, text:bonjour.
pub fn parse_steps(spec: &str) -> Result<Vec<MacroStep>, String> {
    let mut steps = Vec::new();
    for raw in spec.split(';') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        let (kind, rest) = item
            .split_once(':')
            .ok_or_else(|| format!("étape « {item} » invalide (attendu type:valeur)"))?;
        let kind = kind.trim().to_ascii_lowercase();
        let rest = rest.trim();
        match kind.as_str() {
            "tap" => {
                let mut parts = rest.splitn(2, ':');
                let key = parts.next().unwrap_or("").trim();
                if key_to_vk(key).is_none() {
                    return Err(format!("touche inconnue : « {key} »"));
                }
                let hold_ms = match parts.next() {
                    Some(ms) => ms.trim().parse::<u32>().map_err(|_| format!("durée invalide : « {ms} »"))?,
                    None => 30,
                };
                steps.push(MacroStep::Tap { key: key.to_ascii_uppercase(), hold_ms: hold_ms.max(1) });
            }
            "down" => {
                if key_to_vk(rest).is_none() {
                    return Err(format!("touche inconnue : « {rest} »"));
                }
                steps.push(MacroStep::KeyDown { key: rest.to_ascii_uppercase() });
            }
            "up" => {
                if key_to_vk(rest).is_none() {
                    return Err(format!("touche inconnue : « {rest} »"));
                }
                steps.push(MacroStep::KeyUp { key: rest.to_ascii_uppercase() });
            }
            "wait" | "delay" => {
                let ms = rest.parse::<u32>().map_err(|_| format!("délai invalide : « {rest} »"))?;
                steps.push(MacroStep::Delay { ms: ms.max(1) });
            }
            "text" => {
                if rest.is_empty() {
                    return Err("étape text vide".to_string());
                }
                steps.push(MacroStep::Text { text: rest.to_string(), hold_ms: 15 });
            }
            "shortcut" => {
                let mut ctrl = false;
                let mut alt = false;
                let mut shift = false;
                let mut win = false;
                let mut key = "";
                for part in rest.split('+').map(str::trim).filter(|s| !s.is_empty()) {
                    match part.to_ascii_uppercase().as_str() {
                        "CTRL" | "CONTROL" => ctrl = true,
                        "ALT" => alt = true,
                        "SHIFT" | "MAJ" => shift = true,
                        "WIN" | "LWIN" | "META" => win = true,
                        _ => key = part,
                    }
                }
                if key_to_vk(key).is_none() {
                    return Err(format!("touche de raccourci inconnue : « {rest} »"));
                }
                steps.push(MacroStep::Shortcut {
                    key: key.to_ascii_uppercase(),
                    ctrl,
                    alt,
                    shift,
                    win,
                    hold_ms: 30,
                });
            }
            "app" | "launch" => {
                if rest.is_empty() {
                    return Err("chemin d'application vide".to_string());
                }
                steps.push(MacroStep::LaunchApp {
                    path: rest.to_string(),
                    args: String::new(),
                });
            }
            "url" => {
                if rest.is_empty() {
                    return Err("URL vide".to_string());
                }
                steps.push(MacroStep::OpenUrl { url: rest.to_string() });
            }
            "cmd" | "shell" => {
                if rest.is_empty() {
                    return Err("commande vide".to_string());
                }
                steps.push(MacroStep::RunCommand {
                    command: rest.to_string(),
                    hidden: true,
                });
            }
            "click" => {
                let button = MacroMouseButton::parse(rest)
                    .ok_or_else(|| format!("bouton souris inconnu : « {rest} »"))?;
                steps.push(MacroStep::MouseClick { button, hold_ms: 30 });
            }
            "scroll" => {
                let delta = rest
                    .parse::<i32>()
                    .map_err(|_| format!("delta de molette invalide : « {rest} »"))?;
                steps.push(MacroStep::MouseScroll { delta });
            }
            other => return Err(format!("type d'étape inconnu : « {other} »")),
        }
    }
    Ok(steps)
}

/// Résumé compact d'une macro pour l'affichage.
pub fn describe_steps(steps: &[MacroStep]) -> String {
    if steps.is_empty() {
        return "(vide)".to_string();
    }
    let mut parts = Vec::new();
    for step in steps {
        let part = match step {
            MacroStep::Tap { key, hold_ms } => format!("appui {key} ({hold_ms} ms)"),
            MacroStep::KeyDown { key } => format!("↓ {key}"),
            MacroStep::KeyUp { key } => format!("↑ {key}"),
            MacroStep::Delay { ms } => format!("pause {ms} ms"),
            MacroStep::Text { text, .. } => format!("texte « {text} »"),
            MacroStep::Shortcut { key, ctrl, alt, shift, win, .. } => {
                let mut combo = Vec::new();
                if *ctrl {
                    combo.push("Ctrl");
                }
                if *alt {
                    combo.push("Alt");
                }
                if *shift {
                    combo.push("Maj");
                }
                if *win {
                    combo.push("Win");
                }
                combo.push(key.as_str());
                format!("raccourci {}", combo.join("+"))
            }
            MacroStep::LaunchApp { path, .. } => {
                let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
                format!("app {name}")
            }
            MacroStep::OpenUrl { url } => format!("url {url}"),
            MacroStep::RunCommand { command, .. } => format!("cmd « {command} »"),
            MacroStep::MouseClick { button, .. } => format!("clic {}", button.label()),
            MacroStep::MouseScroll { delta } => format!("molette {delta:+}"),
        };
        parts.push(part);
        if parts.len() >= 6 {
            parts.push("…".to_string());
            break;
        }
    }
    parts.join(" → ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_default_profile_and_roundtrips() {
        let mut config = Config::default();
        config.normalize();
        assert_eq!(config.profiles.len(), 1);
        assert!(config.profiles[0].is_default());
        let json = serde_json::to_string(&config).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn exe_matching_ignores_case_and_extension() {
        assert!(exe_matches("Notepad.exe", "notepad.exe"));
        assert!(exe_matches("notepad", "notepad.exe"));
        assert!(exe_matches("chrome.exe", "CHROME"));
        assert!(!exe_matches("", "notepad.exe"));
        assert!(!exe_matches("notepad", "notepad++.exe"));
    }

    #[test]
    fn profile_for_exe_falls_back_to_default() {
        let mut config = Config::default();
        let mut editor = Profile::default_profile();
        editor.name = "Édition".into();
        editor.app = Some("notepad.exe".into());
        editor.dpi = Some(1200);
        config.add_profile(editor);
        assert_eq!(config.profile_for_exe("notepad.exe").name, "Édition");
        assert_eq!(config.profile_for_exe("explorer.exe").name, DEFAULT_PROFILE);
    }

    #[test]
    fn add_profile_avoids_duplicate_names_and_default_is_protected() {
        let mut config = Config::default();
        let mut first = Profile::default_profile();
        first.name = "Jeu".into();
        let name1 = config.add_profile(first);
        let mut second = Profile::default_profile();
        second.name = "jeu".into();
        let name2 = config.add_profile(second);
        assert_eq!(name1, "Jeu");
        assert_eq!(name2, "jeu-2");
        assert!(!config.remove_profile(DEFAULT_PROFILE));
        assert_eq!(config.next_profile_name(DEFAULT_PROFILE), "Jeu");
    }

    #[test]
    fn key_names_are_all_valid_and_distinct() {
        let mut seen = std::collections::HashSet::new();
        for name in KEY_NAMES {
            let vk = key_to_vk(name).unwrap_or_else(|| panic!("touche invalide : {name}"));
            assert!(seen.insert(vk), "code virtuel dupliqué pour {name}");
        }
        assert_eq!(key_to_vk("a"), Some(0x41));
        assert_eq!(key_to_vk("f13"), Some(0x7C));
        assert_eq!(key_to_vk("inconnue"), None);
    }

    #[test]
    fn parses_macro_steps_and_reports_errors() {
        let steps = parse_steps("tap:F13:25; down:CTRL; tap:C; up:CTRL; wait:120; text:Bonjour, toi").unwrap();
        assert_eq!(steps.len(), 6);
        assert_eq!(steps[0], MacroStep::Tap { key: "F13".into(), hold_ms: 25 });
        assert_eq!(steps[4], MacroStep::Delay { ms: 120 });
        assert_eq!(steps[5], MacroStep::Text { text: "Bonjour, toi".into(), hold_ms: 15 });
        assert!(parse_steps("tap:ToucheBidon").is_err());
        assert!(parse_steps("wait:abc").is_err());
        assert!(parse_steps("bidule:1").is_err());
        let empty = parse_steps("   ").unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn binding_and_rgb_helpers() {
        let binding = Binding::Key { key: "F13".into(), ctrl: true, alt: false, shift: false, win: false };
        assert_eq!(binding_label(&binding), "Touche : Ctrl+F13");
        assert_eq!(parse_rgb("#00AAff"), Some([0, 0xAA, 0xFF]));
        assert_eq!(format_rgb([0, 0xAA, 0xFF]), "#00AAFF");
        assert_eq!(parse_rgb("bleu"), None);

        let legacy: RgbSetting = serde_json::from_str(r#"{"color":[0,102,255],"zone":0}"#).unwrap();
        assert_eq!(legacy.color, [0, 102, 255]);
        assert_eq!(legacy.zone, 0);
        assert_eq!(legacy.mode, RgbMode::Presets);
        assert_eq!(legacy.preset, RgbPresetEffect::Fixed);
        assert_eq!(legacy.brightness, 100);
        assert_eq!(legacy.period_ms, 5000);
        assert_eq!(legacy.freestyle_leds, [[0, 229, 255]; 8]);
        assert!(!legacy.enabled);
    }

    #[test]
    fn rename_profile_updates_active_profile() {
        let mut config = Config::default();
        let mut game = Profile::default_profile();
        game.name = "Jeu".into();
        config.add_profile(game);
        config.active_profile = "Jeu".into();
        assert_eq!(config.rename_profile("Jeu", "Jeu"), "Jeu");
        assert_eq!(config.rename_profile("Jeu", "Gaming"), "Gaming");
        assert_eq!(config.active_profile, "Gaming");
        assert!(config.profile("Gaming").is_some());
        assert_eq!(config.rename_profile(DEFAULT_PROFILE, "Autre"), DEFAULT_PROFILE);
    }

    #[test]
    fn device_settings_dpi_cycle_defaults_true_and_roundtrips_false() {
        let legacy: DeviceSettings =
            serde_json::from_str(r#"{"dpi_stages":[800,1600]}"#).unwrap();
        assert!(legacy.dpi_cycle);
        assert_eq!(legacy.dpi_stages, vec![800, 1600]);

        let serialized_default = serde_json::to_string(&legacy).unwrap();
        assert!(
            !serialized_default.contains("dpi_cycle"),
            "dpi_cycle=true ne doit pas être sérialisé : {serialized_default}"
        );

        let clamped = DeviceSettings {
            dpi_stages: vec![800, 1600, 3200],
            dpi_stage_colors: Vec::new(),
            dpi_flash_enabled: false,
            dpi_cycle: false,
            report_rate_hz: None,
            rgb: None,
        };
        let json = serde_json::to_string(&clamped).unwrap();
        assert!(json.contains("\"dpi_cycle\":false"), "json={json}");
        let roundtrip: DeviceSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, clamped);
        assert!(!roundtrip.dpi_cycle);
    }

    #[test]
    fn device_settings_report_rate_roundtrip() {
        let legacy: DeviceSettings = serde_json::from_str(r#"{"dpi_stages":[800]}"#).unwrap();
        assert_eq!(legacy.report_rate_hz, None);
        let legacy_json = serde_json::to_string(&legacy).unwrap();
        assert!(
            !legacy_json.contains("report_rate_hz"),
            "report_rate_hz=None ne doit pas être sérialisé : {legacy_json}"
        );

        let with_rate = DeviceSettings {
            report_rate_hz: Some(2000),
            ..DeviceSettings::default()
        };
        let json = serde_json::to_string(&with_rate).unwrap();
        assert!(json.contains("\"report_rate_hz\":2000"), "json={json}");
        let back: DeviceSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.report_rate_hz, Some(2000));
    }

    #[test]
    fn key_categories_and_french_aliases_resolve() {
        for cat in KEY_CATEGORIES {
            assert!(!cat.keys.is_empty(), "catégorie vide : {}", cat.name);
            for opt in cat.keys {
                assert!(
                    key_to_vk(opt.vk_name).is_some(),
                    "touche invalide dans {} : {} ({})",
                    cat.name,
                    opt.label,
                    opt.vk_name
                );
            }
        }
        assert_eq!(key_to_vk("espace"), Some(0x20));
        assert_eq!(key_to_vk("entrée"), Some(0x0D));
        assert_eq!(key_to_vk("entree"), Some(0x0D));
        assert_eq!(key_to_vk("échap"), Some(0x1B));
        assert_eq!(key_to_vk("suppr"), Some(0x2E));
        assert_eq!(key_to_vk("maj"), Some(0x10));
        assert_eq!(key_to_vk("gauche"), Some(0x25));
        assert_eq!(key_to_vk("haut"), Some(0x26));
        assert_eq!(key_to_vk("droite"), Some(0x27));
        assert_eq!(key_to_vk("bas"), Some(0x28));
        assert_eq!(key_to_vk("impr"), Some(0x2C));
        assert_eq!(key_to_vk("browserback"), Some(0xA6));
        assert_eq!(key_to_vk("calculator"), Some(0xB7));
        assert_eq!(key_to_vk("numpadmul"), Some(0x6A));
        assert_eq!(key_to_vk("numpaddiv"), Some(0x6F));
    }

    #[test]
    fn extended_binding_and_macro_steps_roundtrip() {
        let binding = Binding::LaunchApp {
            path: "wt.exe".into(),
            args: "--title Dev".into(),
        };
        let json = serde_json::to_string(&binding).unwrap();
        let back: Binding = serde_json::from_str(&json).unwrap();
        assert_eq!(back, binding);
        assert_eq!(binding_label(&binding), "App : wt.exe");

        let steps = parse_steps(
            "shortcut:Ctrl+Shift+C; app:calc.exe; url:https://example.com; cmd:echo hi; click:right; scroll:-120",
        )
        .unwrap();
        assert_eq!(steps.len(), 6);
        let serialized = serde_json::to_string(&steps).unwrap();
        let decoded: Vec<MacroStep> = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, steps);
        assert!(describe_steps(&steps).contains("raccourci"));
    }

    #[test]
    fn signal_colors_presets_and_config_defaults() {
        assert_eq!(parse_color_name_or_hex("red"), Some([255, 32, 32]));
        assert_eq!(parse_color_name_or_hex("vert"), Some([0, 230, 80]));
        assert_eq!(parse_color_name_or_hex("#112233"), Some([0x11, 0x22, 0x33]));
        assert_eq!(parse_color_name_or_hex("inconnue"), None);

        for name in SIGNAL_PRESET_NAMES {
            let sig = signal_preset(name).unwrap_or_else(|| panic!("preset manquant : {name}"));
            assert!(!sig.display_label().is_empty());
        }
        assert!(signal_preset("inexistant").is_none());

        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert!(legacy.rgb_api_enabled);
        assert_eq!(legacy.rgb_api_port, DEFAULT_RGB_API_PORT);
        assert_eq!(legacy.rgb_api_token, None);
        assert!(!legacy.rgb_mic_mute_enabled);
        assert!(!legacy.rgb_battery_alerts);
        assert!(legacy.global_hotkeys_enabled);
        assert_eq!(legacy.hotkey_clear_signal, "Ctrl+Alt+Backspace");
    }

    #[test]
    fn vk_reverse_lookup_and_hotkeys() {
        for name in KEY_NAMES {
            let vk = key_to_vk(name).unwrap();
            let back = vk_to_key_name(vk).unwrap_or_else(|| panic!("VK sans nom : {vk:#x}"));
            assert_eq!(key_to_vk(&back), Some(vk), "roundtrip cassé pour {name} -> {back}");
        }
        assert_eq!(vk_to_key_name(0x41).as_deref(), Some("A"));
        assert_eq!(vk_to_key_name(0x35).as_deref(), Some("5"));
        assert_eq!(vk_to_key_name(0xA0).as_deref(), Some("SHIFT"));
        assert_eq!(vk_to_key_name(0xFFFF), None);

        let hk = parse_hotkey("Ctrl+Alt+Backspace").unwrap();
        assert_eq!(hk, (0x4003, 0x08));
        assert_eq!(parse_hotkey("Maj+Win+F13"), Some((0x400C, 0x7C)));
        assert_eq!(parse_hotkey(""), None);
        assert_eq!(parse_hotkey("Ctrl+"), None);
    }

    #[test]
    fn gshift_multi_action_and_window_title_profiles() {
        let gshift = Binding::GShift;
        let json = serde_json::to_string(&gshift).unwrap();
        assert_eq!(serde_json::from_str::<Binding>(&json).unwrap(), gshift);

        let multi = Binding::MultiAction {
            tap: Box::new(Binding::Key {
                key: "MEDIAPLAY".into(),
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            }),
            hold: Some(Box::new(Binding::LaunchApp {
                path: "spotify.exe".into(),
                args: String::new(),
            })),
            double_tap: Some(Box::new(Binding::ProfileNext)),
            hold_ms: 400,
        };
        let mj = serde_json::to_string(&multi).unwrap();
        assert_eq!(serde_json::from_str::<Binding>(&mj).unwrap(), multi);
        assert!(binding_label(&multi).contains("Court :"));
        assert!(binding_label(&multi).contains("Long :"));
        assert!(binding_label(&multi).contains("Double :"));

        let mut cfg = Config::default();
        let mut browser = Profile::default_profile();
        browser.name = "Navigateur".into();
        browser.app = Some("chrome.exe".into());
        cfg.add_profile(browser);

        let mut docs_title = Profile::default_profile();
        docs_title.name = "Docs".into();
        docs_title.window_title = Some("github".into());
        cfg.add_profile(docs_title);

        let mut exact = Profile::default_profile();
        exact.name = "ChromeGitHub".into();
        exact.app = Some("chrome.exe".into());
        exact.window_title = Some("GitHub".into());
        cfg.add_profile(exact);

        assert_eq!(
            cfg.profile_for_window("chrome.exe", "Repo - GitHub").name,
            "ChromeGitHub"
        );
        assert_eq!(
            cfg.profile_for_window("firefox.exe", "PR GitHub").name,
            "Docs"
        );
        assert_eq!(
            cfg.profile_for_window("chrome.exe", "Accueil").name,
            "Navigateur"
        );
        assert_eq!(
            cfg.profile_for_window("notepad.exe", "Sans titre").name,
            DEFAULT_PROFILE
        );
    }

    #[test]
    fn bundle_export_import_avoids_collisions_and_remaps_macros() {
        let mut src = Config::default();
        let mut m = MacroDef::new("ping", "Ping");
        m.play_mode = MacroPlayMode::Toggle;
        m.steps.push(MacroStep::Delay { ms: 50 });
        src.macros.push(m);
        let mut p = Profile::default_profile();
        p.name = "Jeu".into();
        p.buttons.insert(0x0052, Binding::Macro { macro_id: "ping".into() });
        src.add_profile(p);

        let bundle = src.export_bundle();
        let mut dst = src.clone();
        let (profs, macs) = dst.import_bundle(bundle);
        assert_eq!(profs, 2);
        assert_eq!(macs, 1);
        assert_eq!(dst.macros.len(), 2);
        assert!(dst.macros.iter().any(|m| m.id == "ping-2"));
        let imported = dst.profile("Jeu-2").expect("profil renommé");
        assert_eq!(
            imported.buttons.get(&0x0052),
            Some(&Binding::Macro { macro_id: "ping-2".into() })
        );
        assert!(dst.profile("default-import").is_some());
    }

    #[test]
    fn custom_rgb_presets_and_mic_toggle_roundtrip() {
        let mut cfg = Config::default();
        assert!(cfg
            .upsert_custom_preset(CustomRgbPreset {
                name: "clear".into(),
                label: "Invalide".into(),
                description: String::new(),
                color: [255, 0, 0],
                secondary_color: None,
                effect: SignalEffect::Solid,
                speed_ms: 500,
                brightness: 100,
                duration_ms: None,
                priority: 10,
                leds: None,
            })
            .is_err());
        assert!(cfg
            .upsert_custom_preset(CustomRgbPreset {
                name: "capabilities".into(),
                label: "Invalide".into(),
                description: String::new(),
                color: [255, 0, 0],
                secondary_color: None,
                effect: SignalEffect::Solid,
                speed_ms: 500,
                brightness: 100,
                duration_ms: None,
                priority: 10,
                leds: None,
            })
            .is_err());

        let saved = cfg
            .upsert_custom_preset(CustomRgbPreset {
                name: "Deploy-Prod!".into(),
                label: "Déploiement".into(),
                description: "Déploiement production en cours".into(),
                color: [255, 102, 0],
                secondary_color: None,
                effect: SignalEffect::Pulse,
                speed_ms: 700,
                brightness: 90,
                duration_ms: Some(15_000),
                priority: 80,
                leds: None,
            })
            .expect("custom preset valid");
        assert_eq!(saved.name, "deploy_prod");
        assert_eq!(
            cfg.resolve_signal_preset("deploy-prod").map(|s| s.id),
            Some("deploy_prod".into())
        );

        // Un préréglage personnalisé peut surcharger un built-in.
        cfg.upsert_custom_preset(CustomRgbPreset {
            name: "done".into(),
            label: "Fini custom".into(),
            description: "Override".into(),
            color: [0, 200, 255],
            secondary_color: None,
            effect: SignalEffect::Solid,
            speed_ms: 500,
            brightness: 100,
            duration_ms: Some(5_000),
            priority: 75,
            leds: None,
        })
        .unwrap();
        assert_eq!(
            cfg.resolve_signal_preset("done").map(|s| s.color),
            Some([0, 200, 255])
        );
        assert!(cfg.remove_custom_preset("done"));
        assert_eq!(
            cfg.resolve_signal_preset("done").map(|s| s.color),
            Some([0, 235, 85])
        );

        cfg.profiles[0].buttons.insert(0x0052, Binding::MicMuteToggle);
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back.profiles[0].buttons.get(&0x0052),
            Some(&Binding::MicMuteToggle)
        );
        assert_eq!(back.rgb_custom_presets.len(), 1);
        assert_eq!(back.rgb_custom_presets[0].name, "deploy_prod");
    }

    #[test]
    fn gshift_trigger_cannot_have_secondary_binding() {
        let mut cfg = Config::default();
        let profile = &mut cfg.profiles[0];
        profile.buttons.insert(0x00C3, Binding::GShift);
        profile.gshift_buttons.insert(0x00C3, Binding::ProfileNext);
        profile.gshift_buttons.insert(0x0052, Binding::GShift);
        profile.gshift_buttons.insert(0x0056, Binding::DpiCycle);
        cfg.normalize();

        let p = &cfg.profiles[0];
        assert!(p.is_gshift_trigger(0x00C3));
        assert_eq!(p.gshift_trigger_cids(), vec![0x00C3]);
        assert!(!p.gshift_buttons.contains_key(&0x00C3));
        assert!(!p.gshift_buttons.contains_key(&0x0052));
        assert_eq!(p.gshift_buttons.get(&0x0056), Some(&Binding::DpiCycle));
    }

    #[test]
    fn per_profile_sensor_and_rgb_resolution_roundtrips() {
        let mut cfg = Config::default();
        let dev_key = "sim:046d:c099";
        let dev_rgb = RgbSetting {
            color: [0, 100, 255],
            enabled: true,
            ..RgbSetting::default()
        };
        cfg.devices.insert(
            dev_key.to_string(),
            DeviceSettings {
                dpi_stages: vec![800, 1600],
                dpi_stage_colors: vec![[1, 2, 3], [4, 5, 6]],
                dpi_flash_enabled: false,
                dpi_cycle: true,
                report_rate_hz: Some(1000),
                rgb: Some(dev_rgb),
            },
        );
        // Profil par défaut sans surcharge → hérite du périphérique.
        assert_eq!(cfg.effective_dpi_stages(DEFAULT_PROFILE, dev_key), vec![800, 1600]);
        assert!(cfg.effective_dpi_cycle(DEFAULT_PROFILE, dev_key));
        assert!(!cfg.effective_dpi_flash(DEFAULT_PROFILE, dev_key));
        assert_eq!(cfg.effective_rgb(DEFAULT_PROFILE, dev_key), Some(dev_rgb));

        let mut valo = Profile::default_profile();
        valo.name = "VALO".into();
        valo.dpi_stages = Some(vec![400, 800, 1600]);
        valo.dpi_stage_colors = Some(vec![[255, 0, 0]]);
        valo.dpi_flash_enabled = Some(true);
        valo.dpi_cycle = Some(false);
        let valo_rgb = RgbSetting {
            color: [255, 70, 85],
            enabled: true,
            ..RgbSetting::default()
        };
        valo.rgb = Some(valo_rgb);
        cfg.add_profile(valo);

        assert_eq!(cfg.effective_dpi_stages("VALO", dev_key), vec![400, 800, 1600]);
        assert_eq!(
            cfg.effective_dpi_stage_colors("VALO", dev_key, 2)[0],
            [255, 0, 0]
        );
        assert!(!cfg.effective_dpi_cycle("VALO", dev_key));
        assert!(cfg.effective_dpi_flash("VALO", dev_key));
        assert_eq!(cfg.effective_rgb("VALO", dev_key), Some(valo_rgb));

        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.effective_dpi_stages("VALO", dev_key), vec![400, 800, 1600]);
        assert!(!back.effective_dpi_cycle("VALO", dev_key));
        assert!(back.effective_dpi_flash("VALO", dev_key));
    }
}
