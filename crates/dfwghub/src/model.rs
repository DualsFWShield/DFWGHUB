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
    /// Passe au palier DPI suivant de la liste de cyclage.
    DpiCycle,
    /// Bascule SmartShift entre roue libre et crantée.
    SmartShiftToggle,
    /// Passe au profil logique suivant.
    ProfileNext,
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
            Binding::DpiCycle => "Palier DPI suivant",
            Binding::SmartShiftToggle => "Basculer SmartShift",
            Binding::ProfileNext => "Profil suivant",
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
        other => other.kind_label().to_string(),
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
    /// Tape une chaîne caractère par caractère (disposition US).
    Text {
        text: String,
        #[serde(default = "default_hold")]
        hold_ms: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MacroDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub steps: Vec<MacroStep>,
}

impl MacroDef {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        let id = id.into();
        let name = name.into();
        let name = if name.trim().is_empty() { id.clone() } else { name };
        Self { id, name, steps: Vec::new() }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_rate_hz: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_shift: Option<SmartShiftSetting>,
    /// Liaisons de boutons, indexées par CID HID++ (ex. 0x0053 = bouton retour).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub buttons: BTreeMap<u16, Binding>,
}

impl Profile {
    pub fn default_profile() -> Self {
        Self {
            name: DEFAULT_PROFILE.to_string(),
            app: None,
            dpi: None,
            report_rate_hz: None,
            smart_shift: None,
            buttons: BTreeMap::new(),
        }
    }

    pub fn is_default(&self) -> bool {
        is_default_profile(&self.name)
    }

    pub fn app_pattern(&self) -> Option<&str> {
        self.app.as_deref().map(str::trim).filter(|value| !value.is_empty())
    }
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

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceSettings {
    /// Paliers parcourus par l'action « Palier DPI suivant ».
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dpi_stages: Vec<u16>,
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
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    pub fn profile_mut(&mut self, name: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.name == name)
    }

    /// Profil correspondant à une application (comparaison insensible à la casse
    /// et au suffixe .exe), ou le profil par défaut.
    pub fn profile_for_exe(&self, exe: &str) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.app_pattern().is_some_and(|pattern| exe_matches(pattern, exe)))
            .or_else(|| self.profiles.iter().find(|p| p.is_default()))
            .unwrap_or(&self.profiles[0])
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

/// Convertit un nom de touche (insensible à la casse) en code virtuel Windows.
pub fn key_to_vk(key: &str) -> Option<u16> {
    let upper = key.trim().to_ascii_uppercase();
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
        "BACKSPACE" | "BACK" => 0x08,
        "TAB" => 0x09,
        "ENTER" | "RETURN" => 0x0D,
        "SHIFT" => 0x10,
        "CTRL" | "CONTROL" => 0x11,
        "ALT" | "MENU" => 0x12,
        "PAUSE" => 0x13,
        "CAPSLOCK" => 0x14,
        "ESC" | "ESCAPE" => 0x1B,
        "SPACE" => 0x20,
        "PAGEUP" | "PRIOR" => 0x21,
        "PAGEDOWN" | "NEXT" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "PRINTSCREEN" | "PRTSC" => 0x2C,
        "INSERT" | "INS" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "LWIN" | "LWINDOWS" => 0x5B,
        "RWIN" | "RWINDOWS" => 0x5C,
        "APPS" | "MENUKEY" => 0x5D,
        "NUMLOCK" => 0x90,
        "SCROLLLOCK" => 0x91,
        "VOLUMEMUTE" => 0xAD,
        "VOLUMEDOWN" => 0xAE,
        "VOLUMEUP" => 0xAF,
        "MEDIANEXT" => 0xB0,
        "MEDIAPREV" => 0xB1,
        "MEDIASTOP" => 0xB2,
        "MEDIAPLAY" => 0xB3,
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

/// Code virtuel d'un caractère imprimable (disposition US) et présence de Maj.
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
            MacroStep::Text { text, .. } => format!("texte « {} »", text),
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
}
