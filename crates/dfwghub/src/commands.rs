use std::thread;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use logi_hid::{
    BatteryInfo, DeviceSnapshot, DpiInfo, OnboardInfo, ReportRateInfo, RgbInfo, SmartShiftInfo,
};
use serde::Serialize;

use crate::devops::{discover_devices, open_selected};
use crate::engine;
use crate::model::{self, MacroDef, Profile, SmartShiftSetting, DEFAULT_PROFILE};
use crate::platform;
use crate::slots;

#[derive(Parser, Debug)]
#[command(
    name = "DFWGHub",
    version,
    about = "Substitut léger à Logitech G HUB : HID++ 2.0, interface GPUI et CLI",
    long_about = "DFWGHub pilote les souris/claviers Logitech compatibles HID++ 2.0 sans G HUB.\nSans sous-commande, lance l'interface graphique. --demo utilise un périphérique simulé."
)]
pub struct Cli {
    /// Utilise le périphérique simulé (démo, aucun matériel requis)
    #[arg(long, global = true)]
    pub demo: bool,
    /// Index du périphérique (voir « DFWGHub devices »)
    #[arg(long, global = true, default_value_t = 0)]
    pub device: usize,
    /// Démarre directement dans la zone de notification (sans ouvrir de fenêtre)
    #[arg(long, global = true)]
    pub minimized: bool,
    /// Interne : attend la fin de ce processus avant de démarrer (relance UAC)
    #[arg(long, hide = true)]
    pub wait_pid: Option<u32>,
    /// Interne : active le démarrage administrateur sans UAC (tâche planifiée)
    #[arg(long, hide = true)]
    pub enable_admin_startup: bool,
    /// Interne : lancement automatique depuis la tâche planifiée élevée
    #[arg(long, hide = true)]
    pub autostart: bool,
    /// Interne : entrée visible dans Paramètres Windows → Applications de démarrage
    #[arg(long, hide = true)]
    pub startup_entry: bool,
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ShiftModeArg {
    Smart,
    Free,
    Ratchet,
}

impl ShiftModeArg {
    fn code(self) -> u8 {
        match self {
            ShiftModeArg::Smart => 0,
            ShiftModeArg::Free => 1,
            ShiftModeArg::Ratchet => 2,
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Lance l'interface graphique (comportement par défaut)
    Gui,
    /// Liste les périphériques HID++ 2.0 détectés
    Devices {
        #[arg(long)]
        json: bool,
    },
    /// Affiche l'état complet d'un périphérique (lecture seule)
    Info {
        #[arg(long)]
        json: bool,
    },
    /// Lit ou règle la sensibilité DPI
    Dpi {
        /// Nouvelle valeur DPI (omettre pour lire)
        value: Option<u16>,
        #[arg(long)]
        json: bool,
    },
    /// Lit ou règle le taux de rapport (125 à 8000 Hz selon le matériel)
    Rate {
        /// Nouveau taux en Hz (omettre pour lire)
        hz: Option<u32>,
        #[arg(long)]
        json: bool,
    },
    /// Lit ou règle SmartShift (embrayage de la molette)
    Smartshift {
        /// Mode : smart, free ou ratchet
        #[arg(long, value_enum)]
        mode: Option<ShiftModeArg>,
        /// Seuil de déclenchement (1 à 100)
        #[arg(long)]
        threshold: Option<u8>,
        #[arg(long)]
        json: bool,
    },
    /// Profils embarqués : lecture, mode hôte ou activation d'un profil
    Onboard {
        /// Active le profil embarqué n° N
        #[arg(long, conflicts_with = "host")]
        profile: Option<u8>,
        /// Repasse en mode logiciel (hôte)
        #[arg(long)]
        host: bool,
        #[arg(long)]
        json: bool,
    },
    /// Affiche l'état de la batterie
    Battery {
        #[arg(long)]
        json: bool,
    },
    /// Éclairage RGB (expérimental, fonction 0x8071)
    Rgb {
        /// Couleur hexadécimale, ex. 0066FF ou #FF0080
        #[arg(long)]
        color: Option<String>,
        /// Zone d'éclairage (0 par défaut)
        #[arg(long, default_value_t = 0)]
        zone: u8,
        /// Allume uniquement cette LED individuelle (0x8081, ex. 1..8) avec --color
        #[arg(long, conflicts_with = "release")]
        led: Option<u8>,
        /// Sonde brute en lecture seule (0x8071 fn 5/7/8, 0x8100 fn 2)
        #[arg(long, conflicts_with_all = ["color", "release", "led"])]
        probe: bool,
        /// Rend la main au firmware (relâche le contrôle logiciel)
        #[arg(long, conflicts_with = "color")]
        release: bool,
        #[arg(long)]
        json: bool,
    },
    /// Liste les boutons reprogrammables et leur CID HID++
    Buttons {
        #[arg(long)]
        json: bool,
    },
    /// Affiche ou localise la configuration (profils, macros, règles)
    Config {
        /// Affiche uniquement le chemin du fichier de configuration
        #[arg(long)]
        path: bool,
        #[arg(long)]
        json: bool,
    },
    /// Gère les profils logiques et la bascule par application
    Profile {
        #[command(subcommand)]
        cmd: ProfileCmd,
    },
    /// Gère et exécute les macros clavier
    Macro {
        #[command(subcommand)]
        cmd: MacroCmd,
    },
    /// Envoie un signal RGB à l'instance DFWGHub active (attention, done, working, build_ok, build_fail, warning, notify, custom, clear, status)
    Signal {
        /// Préréglage, ou « custom », « clear », « status »
        action: String,
        /// Couleur (nom FR/EN ou #RRGGBB) pour « custom »
        #[arg(long)]
        color: Option<String>,
        /// Couleur secondaire (nom FR/EN ou #RRGGBB)
        #[arg(long)]
        secondary: Option<String>,
        /// Effet : solid, blink, flash, pulse, wave ou progress
        #[arg(long)]
        effect: Option<String>,
        /// Vitesse de cycle en ms (120..10000)
        #[arg(long)]
        speed_ms: Option<u32>,
        /// Luminosité en % (0..100)
        #[arg(long)]
        brightness: Option<u8>,
        /// Durée avant extinction automatique en ms (0 = permanent)
        #[arg(long)]
        duration_ms: Option<u64>,
        /// Progression (0.0 à 1.0) pour l'effet « progress »
        #[arg(long)]
        progress: Option<f32>,
        /// Priorité (plus élevé = affiché en premier)
        #[arg(long)]
        priority: Option<i32>,
        /// Identifiant du signal (permet d'effacer ou remplacer un signal précis)
        #[arg(long)]
        id: Option<String>,
        /// Libellé affiché dans l'interface
        #[arg(long)]
        label: Option<String>,
        /// Source du signal (ex. codex, claude, cargo)
        #[arg(long)]
        source: Option<String>,
        /// Port TCP local de l'API RGB (par défaut : config ou 27150)
        #[arg(long)]
        port: Option<u16>,
        /// Jeton API facultatif
        #[arg(long)]
        token: Option<String>,
    },
    /// Démarre la surveillance (remap des boutons + bascule par application) sans GUI
    Run,
}

#[derive(Subcommand, Debug)]
pub enum ProfileCmd {
    /// Liste les profils configurés
    List {
        #[arg(long)]
        json: bool,
    },
    /// Crée ou met à jour un profil
    Set {
        /// Nom du profil (créé s'il n'existe pas)
        name: String,
        /// Application associée (ex. notepad.exe ; chaîne vide pour retirer)
        #[arg(long)]
        app: Option<String>,
        #[arg(long)]
        dpi: Option<u16>,
        #[arg(long)]
        rate: Option<u32>,
        #[arg(long, value_enum)]
        smartshift: Option<ShiftModeArg>,
        #[arg(long)]
        threshold: Option<u8>,
    },
    /// Supprime un profil (sauf le profil par défaut)
    Remove { name: String },
    /// Applique un profil au périphérique et le rend actif
    Apply { name: String },
    /// Résout le profil correspondant à une application et l'applique
    Auto {
        /// Nom de l'exécutable, ex. notepad.exe
        #[arg(long)]
        exe: String,
        /// Simule seulement la résolution sans écrire sur le périphérique
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum MacroCmd {
    /// Liste les macros enregistrées
    List {
        #[arg(long)]
        json: bool,
    },
    /// Ajoute ou remplace une macro. Étapes séparées par « ; » :
    /// tap:A:30 ; down:CTRL ; up:CTRL ; wait:100 ; text:bonjour
    Add {
        id: String,
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long)]
        steps: String,
    },
    /// Supprime une macro
    Remove { id: String },
    /// Exécute une macro sur le poste (envoi de touches synthétiques, Windows)
    Run {
        id: String,
        /// Délai avant l'exécution, pour laisser le temps de changer de fenêtre
        #[arg(long, default_value_t = 3)]
        delay_secs: u64,
    },
}

pub fn main_entry() -> i32 {
    // `--version` et `--help` sont traités par clap : ils ont besoin de la console.
    let has_parent_console = attach_parent_console();
    let cli = Cli::parse();
    match cli.command {
        None | Some(Commands::Gui) => {
            let start_minimized = cli.minimized || cli.autostart || cli.startup_entry;
            if cli.startup_entry
                && !cli.demo
                && (crate::tray::is_instance_running() || platform::is_admin_startup_installed())
            {
                // L'instance ou la tâche planifiée élevée `\DFWGHub` prend en charge le lancement.
                return 0;
            }
            if cli.autostart && !cli.demo && !platform::is_startup_approved_enabled() {
                // Respecte une désactivation dans Paramètres Windows → Démarrage.
                return 0;
            }
            // Relance en administrateur : l'ancienne instance doit d'abord
            // rendre la souris (fin de son moteur) avant de démarrer, pour ne
            // jamais avoir deux pilotes en même temps sur le périphérique.
            if let Some(pid) = cli.wait_pid {
                if pid != 0 && pid != std::process::id() {
                    let _ = platform::wait_for_process_exit(pid, Duration::from_secs(20));
                }
            } else if !cli.demo {
                if start_minimized {
                    if crate::tray::is_instance_running() {
                        return 0;
                    }
                } else if crate::tray::focus_existing_instance() {
                    return 0;
                }
            }
            if cli.enable_admin_startup && !cli.demo && platform::is_elevated() {
                if let Err(err) = platform::install_admin_startup() {
                    eprintln!("DFWGHub : démarrage administrateur : {err}");
                }
            }
            match crate::gui::run(cli.demo, start_minimized) {
                Ok(()) => 0,
                Err(err) => {
                    eprintln!("DFWGHub : {err}");
                    // Lancé depuis l'Explorateur (sans console), l'erreur serait invisible.
                    if !has_parent_console {
                        show_error_box(&format!("DFWGHub n'a pas pu démarrer :\n\n{err}"));
                    }
                    1
                }
            }
        }
        Some(command) => {
            if let Err(err) = dispatch(cli.demo, cli.device, command) {
                eprintln!("erreur : {err}");
                1
            } else {
                0
            }
        }
    }
}

/// DFWGHub est compilé en sous-système graphique (pas de console propre).
/// Lancé depuis un terminal (cmd, PowerShell, Windows Terminal), on se rattache
/// à sa console pour que `println!` / `eprintln!` y écrivent normalement.
/// Lancé depuis l'Explorateur, il n'y a rien à rattacher.
#[cfg(windows)]
fn attach_parent_console() -> bool {
    use windows_sys::Win32::System::Console::{AttachConsole, GetConsoleWindow, ATTACH_PARENT_PROCESS};
    if std::env::args_os().len() <= 1 {
        return false;
    }
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            true
        } else {
            !GetConsoleWindow().is_null()
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console() -> bool {
    true
}

/// Boîte d'erreur Windows (l'interface n'a pas pu démarrer et aucune console
/// n'est disponible pour afficher le message).
#[cfg(windows)]
fn show_error_box(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "DFWGHub".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error_box(message: &str) {
    eprintln!("DFWGHub : {message}");
}

fn dispatch(demo: bool, index: usize, command: Commands) -> Result<(), String> {
    match command {
        Commands::Gui => crate::gui::run(demo, false),
        Commands::Devices { json } => cmd_devices(demo, json),
        Commands::Info { json } => cmd_info(demo, index, json),
        Commands::Dpi { value, json } => cmd_dpi(demo, index, value, json),
        Commands::Rate { hz, json } => cmd_rate(demo, index, hz, json),
        Commands::Smartshift { mode, threshold, json } => {
            cmd_smartshift(demo, index, mode, threshold, json)
        }
        Commands::Onboard { profile, host, json } => cmd_onboard(demo, index, profile, host, json),
        Commands::Battery { json } => cmd_battery(demo, index, json),
        Commands::Rgb {
            color,
            zone,
            led,
            probe,
            release,
            json,
        } => cmd_rgb(demo, index, color, zone, led, probe, release, json),
        Commands::Buttons { json } => cmd_buttons(demo, index, json),
        Commands::Config { path, json } => cmd_config(path, json),
        Commands::Profile { cmd } => cmd_profile(demo, index, cmd),
        Commands::Macro { cmd } => cmd_macro(cmd),
        Commands::Signal {
            action,
            color,
            secondary,
            effect,
            speed_ms,
            brightness,
            duration_ms,
            progress,
            priority,
            id,
            label,
            source,
            port,
            token,
        } => cmd_signal(
            action,
            color,
            secondary,
            effect,
            speed_ms,
            brightness,
            duration_ms,
            progress,
            priority,
            id,
            label,
            source,
            port,
            token,
        ),
        Commands::Run => cmd_run(demo),
    }
}

fn print_json<T: Serialize>(value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    println!("{text}");
    Ok(())
}

fn hid_err(err: logi_hid::Error) -> String {
    err.to_string()
}

#[derive(Serialize)]
struct DeviceRow {
    index: usize,
    key: String,
    name: String,
    product_name: String,
    product_id: String,
    device_index: u8,
    connection: String,
    simulated: bool,
    path: String,
}

fn cmd_devices(demo: bool, json: bool) -> Result<(), String> {
    let devices = discover_devices(demo);
    let mut rows = Vec::new();
    for (index, device) in devices.iter().enumerate() {
        let descriptor = &device.descriptor;
        rows.push(DeviceRow {
            index,
            key: descriptor.key(),
            name: descriptor.display_name(),
            product_name: descriptor.product_name.clone(),
            product_id: format!("{:04X}:{:04X}", descriptor.vendor_id, descriptor.product_id),
            device_index: descriptor.device_index,
            connection: descriptor.connection.label().to_string(),
            simulated: descriptor.simulated,
            path: descriptor.path.clone(),
        });
    }
    if json {
        return print_json(&rows);
    }
    if rows.is_empty() {
        println!(
            "Aucun périphérique HID++ 2.0 détecté.{}",
            if demo { "" } else { " Vérifiez que la souris est allumée/connectée, ou essayez --demo." }
        );
        return Ok(());
    }
    for row in &rows {
        println!(
            "[{}] {} — {} — {} (PID {}, slot {}){}",
            row.index,
            row.name,
            row.product_name,
            row.connection,
            row.product_id,
            if row.device_index == 0xFF { "direct".to_string() } else { row.device_index.to_string() },
            if row.simulated { " [SIMULÉ]" } else { "" }
        );
    }
    Ok(())
}

fn cmd_info(demo: bool, index: usize, json: bool) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let snapshot = device.ops.snapshot();
    if json {
        return print_json(&snapshot);
    }
    print_snapshot(&snapshot);
    Ok(())
}

fn print_snapshot(snapshot: &DeviceSnapshot) {
    let title = if snapshot.name.trim().is_empty() {
        snapshot.product_name.clone()
    } else {
        snapshot.name.clone()
    };
    println!("{title}{}", if snapshot.simulated { "  [SIMULÉ — mode démo]" } else { "" });
    println!("  Produit      : {}", snapshot.product_name);
    println!("  Liaison      : {}", snapshot.connection);
    println!("  Clé          : {}", snapshot.key);
    if let Some(battery) = &snapshot.battery {
        println!(
            "  Batterie     : {} — {} ({})",
            battery.level_label,
            battery.status_label,
            if battery.charging { "en charge" } else { "sur batterie" }
        );
    }
    print_dpi(snapshot.dpi.as_ref(), "  ");
    print_rate(snapshot.report_rate.as_ref(), "  ");
    print_smart_shift(snapshot.smart_shift.as_ref(), "  ");
    if let Some(onboard) = &snapshot.onboard {
        let active = onboard
            .active_profile
            .map(|p| format!(", profil actif {p}"))
            .unwrap_or_default();
        println!(
            "  Embarqué     : {} profil(s) sur {} secteur(s) de {} octets — mode {}{}",
            onboard.profile_count,
            onboard.sectors,
            onboard.sector_size,
            if onboard.onboard_mode { "embarqué" } else { "logiciel (hôte)" },
            active
        );
        if !onboard.headers.is_empty() {
            let headers: Vec<String> = onboard
                .headers
                .iter()
                .map(|h| format!("secteur {} ({})", h.sector, if h.enabled { "actif" } else { "inactif" }))
                .collect();
            println!("    Profils    : {}", headers.join(", "));
        }
    }
    if let Some(rgb) = &snapshot.rgb {
        let color = rgb
            .last_color
            .map(format_rgb_text)
            .unwrap_or_else(|| "—".to_string());
        println!(
            "  Éclairage    : {} zone(s), lecture {}, contrôle hôte {}, dernière couleur {} (expérimental)",
            rgb.zone_count,
            if rgb.readable { "oui" } else { "non" },
            if rgb.mode != 0 { "actif" } else { "inactif" },
            color
        );
    }
    if !snapshot.buttons.is_empty() {
        let list: Vec<String> = snapshot
            .buttons
            .iter()
            .map(|b| format!("{} ({:04X})", b.name, b.cid))
            .collect();
        println!("  Boutons      : {}", list.join(", "));
    }
    if !snapshot.firmware.is_empty() {
        let list: Vec<String> = snapshot
            .firmware
            .iter()
            .map(|f| format!("{} {}", f.name, f.version).trim().to_string())
            .collect();
        println!("  Firmware     : {}", list.join(" | "));
    }
    if !snapshot.features.is_empty() {
        let list: Vec<String> = snapshot
            .features
            .iter()
            .map(|f| format!("{:04X} {}", f.id, f.name))
            .collect();
        println!("  Fonctions    : {}", list.join(", "));
    }
    if !snapshot.errors.is_empty() {
        println!("  Avertissements : {}", snapshot.errors.join(" | "));
    }
}

fn format_rgb_text(rgb: [u8; 3]) -> String {
    model::format_rgb(rgb)
}

fn print_dpi(info: Option<&DpiInfo>, indent: &str) {
    match info {
        Some(dpi) => {
            let range = if dpi.supported.is_empty() {
                format!("{}–{}", dpi.min(), dpi.max())
            } else {
                format!("{}–{} ({} valeurs)", dpi.min(), dpi.max(), dpi.supported.len())
            };
            let default = dpi
                .default_x
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".to_string());
            println!("{indent}DPI          : {} (défaut {default}), plage {range}", dpi.x);
            if let Some(lod) = dpi.lod {
                println!("{indent}LOD          : {lod}");
            }
        }
        None => println!("{indent}DPI          : non pris en charge"),
    }
}

fn print_rate(info: Option<&ReportRateInfo>, indent: &str) {
    match info {
        Some(rate) => {
            let supported: Vec<String> = rate.supported_hz.iter().map(|hz| hz.to_string()).collect();
            println!(
                "{indent}Rapport      : {} Hz (pris en charge : {} Hz)",
                rate.current_hz,
                supported.join(", ")
            );
        }
        None => println!("{indent}Rapport      : non pris en charge"),
    }
}

fn print_smart_shift(info: Option<&SmartShiftInfo>, indent: &str) {
    match info {
        Some(shift) => {
            let torque = shift
                .torque
                .map(|t| format!(", couple {t}"))
                .unwrap_or_default();
            println!(
                "{indent}SmartShift   : {} (mode {}), seuil {}{torque}",
                shift.mode_label(),
                shift.mode,
                shift.threshold
            );
        }
        None => println!("{indent}SmartShift   : non pris en charge"),
    }
}

fn cmd_dpi(demo: bool, index: usize, value: Option<u16>, json: bool) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let info = match value {
        Some(dpi) => device.ops.set_dpi(dpi).map_err(hid_err)?,
        None => device.ops.snapshot().dpi,
    };
    if json {
        return print_json(&info);
    }
    print_dpi(info.as_ref(), "");
    Ok(())
}

fn cmd_rate(demo: bool, index: usize, hz: Option<u32>, json: bool) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let info = match hz {
        Some(hz) => {
            let applied = device.ops.set_report_rate(hz).map_err(hid_err)?;
            if !demo {
                if let Some(rate) = applied.as_ref() {
                    let mut config = model::load_config();
                    config
                        .devices
                        .entry(device.descriptor.key())
                        .or_default()
                        .report_rate_hz = Some(rate.current_hz);
                    config.normalize();
                    let _ = model::save_config(&config);
                }
            }
            applied
        }
        None => device.ops.snapshot().report_rate,
    };
    if json {
        return print_json(&info);
    }
    print_rate(info.as_ref(), "");
    Ok(())
}

fn cmd_smartshift(
    demo: bool,
    index: usize,
    mode: Option<ShiftModeArg>,
    threshold: Option<u8>,
    json: bool,
) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let info = if mode.is_some() || threshold.is_some() {
        let current = device.ops.snapshot().smart_shift;
        let mode_code = mode.map(ShiftModeArg::code).unwrap_or_else(|| current.as_ref().map(|s| s.mode).unwrap_or(0));
        let threshold_value = threshold
            .or_else(|| current.as_ref().map(|s| s.threshold))
            .unwrap_or(25);
        // Le seuil 0 est normal sur les souris dont le crantage est piloté par
        // HIRES_WHEEL (pas de SmartShift automatique) : on n'exige 1..=100 que
        // si l'utilisateur demande explicitement un seuil.
        if threshold.is_some() && !(1..=100).contains(&threshold_value) {
            return Err("le seuil SmartShift doit être compris entre 1 et 100".to_string());
        }
        device
            .ops
            .set_smart_shift(mode_code, threshold_value)
            .map_err(hid_err)?
    } else {
        device.ops.snapshot().smart_shift
    };
    if json {
        return print_json(&info);
    }
    print_smart_shift(info.as_ref(), "");
    Ok(())
}

fn print_onboard(info: Option<&OnboardInfo>) {
    match info {
        Some(onboard) => {
            let active = onboard
                .active_profile
                .map(|p| format!(", profil actif {p}"))
                .unwrap_or_default();
            println!(
                "Profils embarqués : {} profil(s), {} secteur(s) de {} octets, mode {}{active}",
                onboard.profile_count,
                onboard.sectors,
                onboard.sector_size,
                if onboard.onboard_mode { "embarqué" } else { "logiciel (hôte)" }
            );
            for header in &onboard.headers {
                println!(
                    "  secteur {} : {}",
                    header.sector,
                    if header.enabled { "actif" } else { "inactif" }
                );
            }
        }
        None => println!("Profils embarqués : non pris en charge"),
    }
}

fn cmd_onboard(demo: bool, index: usize, profile: Option<u8>, host: bool, json: bool) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let info = if host {
        device.ops.set_onboard_mode(None).map_err(hid_err)?
    } else if let Some(slot) = profile {
        device.ops.set_onboard_mode(Some(slot)).map_err(hid_err)?
    } else {
        device.ops.snapshot().onboard
    };
    if json {
        return print_json(&info);
    }
    print_onboard(info.as_ref());
    Ok(())
}

fn print_battery(info: Option<&BatteryInfo>) {
    match info {
        Some(battery) => {
            let voltage = battery
                .voltage_mv
                .map(|v| format!(", {v} mV"))
                .unwrap_or_default();
            println!(
                "Batterie : {} — {}{voltage} ({})",
                battery.level_label, battery.status_label, battery.source
            );
        }
        None => println!("Batterie : information indisponible"),
    }
}

fn cmd_battery(demo: bool, index: usize, json: bool) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let info = device.ops.snapshot().battery;
    if json {
        return print_json(&info);
    }
    print_battery(info.as_ref());
    Ok(())
}

fn print_rgb(info: Option<&RgbInfo>) {
    match info {
        Some(rgb) => {
            let color = rgb
                .last_color
                .map(format_rgb_text)
                .unwrap_or_else(|| "—".to_string());
            println!(
                "Éclairage (expérimental) : {} zone(s), lecture {}, contrôle hôte {}, dernière couleur {}",
                rgb.zone_count,
                if rgb.readable { "oui" } else { "non" },
                if rgb.mode != 0 { "actif" } else { "inactif" },
                color
            );
        }
        None => println!("Éclairage : RGB_EFFECTS (0x8071) non pris en charge par ce périphérique"),
    }
}

fn cmd_rgb(
    demo: bool,
    index: usize,
    color: Option<String>,
    zone: u8,
    led: Option<u8>,
    probe: bool,
    release: bool,
    json: bool,
) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    if probe {
        let diag = device.ops.rgb_diag().map_err(hid_err)?;
        if json {
            return print_json(&diag);
        }
        println!("Diagnostic RGB :");
        println!("  0x8100 mode      : {:?}", diag.onboard_mode);
        println!("  0x8071 fn 5 raw  : {:?}", diag.sw_control_raw);
        println!("  0x8071 fn 7 raw  : {:?}", diag.timers_raw);
        println!("  0x8071 fn 8 raw  : {:?}", diag.power_mode_raw);
        print_rgb(diag.rgb_info.as_ref());
        return Ok(());
    }
    if release {
        let ok = device.ops.rgb_release().map_err(hid_err)?;
        if json {
            return print_json(&serde_json::json!({ "released": ok }));
        }
        println!(
            "{}",
            if ok {
                "Éclairage rendu au firmware."
            } else {
                "RGB_EFFECTS (0x8071) non pris en charge par ce périphérique."
            }
        );
        return Ok(());
    }
    if let Some(target_led) = led {
        let text = color.unwrap_or_else(|| "FF0000".to_string());
        let rgb = model::parse_rgb(&text)
            .ok_or_else(|| format!("couleur invalide « {text} » (attendu RRGGBB, ex. 0066FF)"))?;
        let ids = device
            .ops
            .rgb_diag()
            .ok()
            .and_then(|d| d.rgb_info)
            .map(|r| r.led_ids)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| (1..=8).collect());
        let prepared = device.ops.rgb_prepare_per_led().map_err(hid_err)?;
        if !prepared {
            return Err("préparation LED par LED (0x8081) non prise en charge".to_string());
        }
        let pairs: Vec<(u8, [u8; 3])> = ids
            .iter()
            .map(|&id| (id, if id == target_led { rgb } else { [0, 0, 0] }))
            .collect();
        let ok = device.ops.rgb_set_per_led_frame(&pairs, true).map_err(hid_err)?;
        if json {
            return print_json(&serde_json::json!({
                "applied": ok,
                "led": target_led,
                "led_ids": ids,
                "color": model::format_rgb(rgb),
            }));
        }
        println!(
            "LED {target_led} → {} ({} LEDs adressées).",
            model::format_rgb(rgb),
            pairs.len()
        );
        return Ok(());
    }
    if let Some(text) = color {
        let rgb = model::parse_rgb(&text)
            .ok_or_else(|| format!("couleur invalide « {text} » (attendu RRGGBB, ex. 0066FF)"))?;
        let ok = device.ops.rgb_set_color(zone, rgb).map_err(hid_err)?;
        if json {
            return print_json(&serde_json::json!({
                "applied": ok,
                "zone": zone,
                "color": model::format_rgb(rgb),
                "experimental": true
            }));
        }
        if ok {
            println!(
                "Éclairage (expérimental) : zone {zone} → {}.",
                model::format_rgb(rgb)
            );
        } else {
            println!("RGB_EFFECTS (0x8071) non pris en charge par ce périphérique.");
        }
        return Ok(());
    }
    let info = device.ops.snapshot().rgb;
    if json {
        return print_json(&info);
    }
    print_rgb(info.as_ref());
    Ok(())
}

fn cmd_buttons(demo: bool, index: usize, json: bool) -> Result<(), String> {
    let mut device = open_selected(demo, index)?;
    let buttons = device.ops.snapshot().buttons;
    if json {
        return print_json(&buttons);
    }
    if buttons.is_empty() {
        println!("Aucun bouton reprogrammable exposé (REPROG_CONTROLS_V4 absente).");
        return Ok(());
    }
    let remap_active = model::load_config().routing_enabled;
    for button in &buttons {
        let capability = if platform::is_hook_control(button.cid) {
            "remappable (hook souris)"
        } else if slots::slot_for_cid(button.cid).is_some() {
            if remap_active {
                "remappable (remap universel actif)"
            } else {
                "remappable via remap universel (à activer)"
            }
        } else {
            "hors table de remap"
        };
        println!(
            "{:>2}  CID {:04X}  tâche {:04X}  {}  [{}]",
            button.index, button.cid, button.task_id, button.name, capability
        );
    }
    Ok(())
}

fn cmd_config(path_only: bool, json: bool) -> Result<(), String> {
    let path = model::config_path();
    if path_only {
        println!("{}", path.display());
        return Ok(());
    }
    let config = model::load_config();
    if json {
        return print_json(&config);
    }
    println!("Configuration : {}", path.display());
    println!("Profil actif : « {} »", config.active_profile);
    println!(
        "Bascule par application : {}, remappings de boutons : {}",
        if config.auto_switch { "activée" } else { "désactivée" },
        if config.routing_enabled { "activés" } else { "désactivés" }
    );
    println!("Profils ({}):", config.profiles.len());
    for profile in &config.profiles {
        let mut parts = Vec::new();
        if let Some(app) = profile.app_pattern() {
            parts.push(format!("application {app}"));
        }
        if let Some(dpi) = profile.dpi {
            parts.push(format!("DPI {dpi}"));
        }
        if let Some(hz) = profile.report_rate_hz {
            parts.push(format!("rapport {hz} Hz"));
        }
        if let Some(shift) = profile.smart_shift {
            parts.push(format!("SmartShift {} (seuil {})", shift.mode_label(), shift.threshold));
        }
        if !profile.buttons.is_empty() {
            let bindings: Vec<String> = profile
                .buttons
                .iter()
                .map(|(cid, binding)| format!("{cid:04X}={}", model::binding_label(binding)))
                .collect();
            parts.push(format!("boutons [{}]", bindings.join(", ")));
        }
        println!(
            "  - {} : {}",
            profile.name,
            if parts.is_empty() { "réglages par défaut".to_string() } else { parts.join(", ") }
        );
    }
    println!("Macros ({}):", config.macros.len());
    for macro_def in &config.macros {
        println!(
            "  - {} ({}) : {}",
            macro_def.id,
            macro_def.display_name(),
            model::describe_steps(&macro_def.steps)
        );
    }
    Ok(())
}

fn cmd_profile(demo: bool, index: usize, cmd: ProfileCmd) -> Result<(), String> {
    match cmd {
        ProfileCmd::List { json } => {
            let config = model::load_config();
            if json {
                return print_json(&config.profiles);
            }
            for profile in &config.profiles {
                let marker = if profile.name == config.active_profile { "*" } else { " " };
                let app = profile.app_pattern().unwrap_or("—");
                println!(
                    "{marker} {}  (application : {app}, DPI : {}, rapport : {}, SmartShift : {}, boutons : {})",
                    profile.name,
                    profile.dpi.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                    profile.report_rate_hz.map(|v| format!("{v} Hz")).unwrap_or_else(|| "—".into()),
                    profile.smart_shift.map(|s| format!("{} / {}", s.mode_label(), s.threshold)).unwrap_or_else(|| "—".into()),
                    profile.buttons.len()
                );
            }
            Ok(())
        }
        ProfileCmd::Set { name, app, dpi, rate, smartshift, threshold } => {
            let mut config = model::load_config();
            let resolved = match config
                .profiles
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
                .map(|p| p.name.clone())
            {
                Some(existing) => existing,
                None => config.add_profile(Profile { name: name.clone(), ..Profile::default_profile() }),
            };
            let Some(profile) = config.profile_mut(&resolved) else {
                return Err(format!("impossible de créer le profil « {name} »"));
            };
            if let Some(app) = app {
                profile.app = if app.trim().is_empty() { None } else { Some(app) };
            }
            if let Some(dpi) = dpi {
                if !(100..=30_000).contains(&dpi) {
                    return Err("valeur DPI hors plage (100 à 30000)".to_string());
                }
                profile.dpi = Some(dpi);
            }
            if let Some(rate) = rate {
                profile.report_rate_hz = Some(rate);
            }
            if smartshift.is_some() || threshold.is_some() {
                let current = profile.smart_shift.unwrap_or(SmartShiftSetting { mode: 0, threshold: 25 });
                let mode_code = smartshift.map(ShiftModeArg::code).unwrap_or(current.mode);
                let threshold_value = threshold.unwrap_or(current.threshold);
                if !(1..=100).contains(&threshold_value) {
                    return Err("le seuil SmartShift doit être compris entre 1 et 100".to_string());
                }
                profile.smart_shift = Some(SmartShiftSetting { mode: mode_code, threshold: threshold_value });
            }
            let summary = config.profile(&resolved).cloned();
            model::save_config(&config)?;
            if let Some(profile) = summary {
                print_json(&profile)?;
            }
            Ok(())
        }
        ProfileCmd::Remove { name } => {
            let mut config = model::load_config();
            if name == DEFAULT_PROFILE {
                return Err("le profil par défaut ne peut pas être supprimé".to_string());
            }
            if !config.remove_profile(&name) {
                return Err(format!("profil « {name} » introuvable"));
            }
            model::save_config(&config)?;
            println!("Profil « {name} » supprimé.");
            Ok(())
        }
        ProfileCmd::Apply { name } => apply_profile_oneshot(demo, index, &name),
        ProfileCmd::Auto { exe, dry_run } => {
            let config = model::load_config();
            let profile = config.profile_for_exe(&exe).clone();
            let matched = profile.app_pattern().is_some_and(|pattern| model::exe_matches(pattern, &exe));
            println!(
                "Application « {exe} » → profil « {} » ({})",
                profile.name,
                if matched { "règle d'application" } else { "profil par défaut" }
            );
            if dry_run {
                return Ok(());
            }
            apply_profile_oneshot(demo, index, &profile.name)
        }
    }
}

fn apply_profile_oneshot(demo: bool, index: usize, name: &str) -> Result<(), String> {
    let mut config = model::load_config();
    let Some(profile) = config.profile(name).cloned() else {
        return Err(format!(
            "profil « {name} » introuvable (voir « DFWGHub profile list »)"
        ));
    };
    let mut device = open_selected(demo, index)?;
    let mut applied = 0;
    if let Some(dpi) = profile.dpi {
        match device.ops.set_dpi(dpi).map_err(hid_err)? {
            Some(info) => println!("DPI réglé sur {}.", info.x),
            None => println!("DPI non pris en charge par ce périphérique."),
        }
        applied += 1;
    }
    if let Some(hz) = profile.report_rate_hz {
        match device.ops.set_report_rate(hz).map_err(hid_err)? {
            Some(info) => println!("Taux de rapport réglé sur {} Hz.", info.current_hz),
            None => println!("Taux de rapport non pris en charge par ce périphérique."),
        }
        applied += 1;
    }
    if let Some(shift) = profile.smart_shift {
        match device.ops.set_smart_shift(shift.mode, shift.threshold).map_err(hid_err)? {
            Some(info) => println!("SmartShift : {}, seuil {}.", info.mode_label(), shift.threshold),
            None => println!("SmartShift non pris en charge par ce périphérique."),
        }
        applied += 1;
    }
    if applied == 0 {
        println!("Profil « {name} » : aucun réglage matériel défini (liaisons de boutons seules).");
    }
    let bindings: Vec<String> = profile
        .buttons
        .iter()
        .map(|(cid, binding)| format!("{cid:04X} → {}", model::binding_label(binding)))
        .collect();
    if !bindings.is_empty() {
        println!("Liaisons de boutons du profil : {}", bindings.join(", "));
    }
    config.active_profile = profile.name.clone();
    model::save_config(&config)?;
    println!("Profil actif : « {} ».", profile.name);
    Ok(())
}

fn cmd_macro(cmd: MacroCmd) -> Result<(), String> {
    match cmd {
        MacroCmd::List { json } => {
            let config = model::load_config();
            if json {
                return print_json(&config.macros);
            }
            if config.macros.is_empty() {
                println!("Aucune macro. Exemple : DFWGHub macro add copier --name \"Copier\" --steps \"down:CTRL; tap:C; up:CTRL\"");
                return Ok(());
            }
            for macro_def in &config.macros {
                println!(
                    "{}  « {} » : {}",
                    macro_def.id,
                    macro_def.display_name(),
                    model::describe_steps(&macro_def.steps)
                );
            }
            Ok(())
        }
        MacroCmd::Add { id, name, steps } => {
            let id = id.trim().to_string();
            if id.is_empty() || id.contains(char::is_whitespace) {
                return Err("l'identifiant de macro ne doit pas être vide ni contenir d'espace".to_string());
            }
            let parsed = model::parse_steps(&steps)?;
            let mut config = model::load_config();
            let display_name = if name.trim().is_empty() { id.clone() } else { name };
            if let Some(existing) = config.macros.iter_mut().find(|m| m.id == id) {
                existing.name = display_name;
                existing.steps = parsed;
            } else {
                let mut macro_def = MacroDef::new(id.clone(), display_name);
                macro_def.steps = parsed;
                config.macros.push(macro_def);
            }
            model::save_config(&config)?;
            let saved = config.macros.iter().find(|m| m.id == id).cloned();
            if let Some(macro_def) = saved {
                println!(
                    "Macro « {} » enregistrée : {}",
                    macro_def.id,
                    model::describe_steps(&macro_def.steps)
                );
            }
            Ok(())
        }
        MacroCmd::Remove { id } => {
            let mut config = model::load_config();
            let before = config.macros.len();
            config.macros.retain(|m| m.id != id);
            if config.macros.len() == before {
                return Err(format!("macro « {id} » introuvable"));
            }
            model::save_config(&config)?;
            println!("Macro « {id} » supprimée.");
            Ok(())
        }
        MacroCmd::Run { id, delay_secs } => {
            let config = model::load_config();
            let Some(macro_def) = config.macros.iter().find(|m| m.id == id) else {
                return Err(format!("macro « {id} » introuvable (voir « DFWGHub macro list »)"));
            };
            if macro_def.steps.is_empty() {
                return Err(format!("la macro « {id} » n'a aucune étape"));
            }
            if delay_secs > 0 {
                println!("Exécution de « {id} » dans {delay_secs} s…");
                thread::sleep(Duration::from_secs(delay_secs.min(60)));
            }
            platform::run_macro(&macro_def.steps)?;
            println!("Macro « {id} » exécutée.");
            Ok(())
        }
    }
}

#[cfg(windows)]
static STOP_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ctrl+C / Ctrl+Arrêt : demande un arrêt propre au lieu de tuer le processus
/// (sinon la souris pourrait rester en mode hôte avec le mappage du remap).
#[cfg(windows)]
unsafe extern "system" fn console_ctrl_handler(ctrl_type: u32) -> i32 {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
    match ctrl_type {
        CTRL_BREAK_EVENT | CTRL_C_EVENT => {
            STOP_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
            1
        }
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_signal(
    action: String,
    color: Option<String>,
    secondary: Option<String>,
    effect: Option<String>,
    speed_ms: Option<u32>,
    brightness: Option<u8>,
    duration_ms: Option<u64>,
    progress: Option<f32>,
    priority: Option<i32>,
    id: Option<String>,
    label: Option<String>,
    source: Option<String>,
    port: Option<u16>,
    token: Option<String>,
) -> Result<(), String> {
    let config = model::load_config();
    let api_port = port.unwrap_or(config.rgb_api_port);
    let api_token = token.or(config.rgb_api_token);
    let action_lc = action.trim().to_ascii_lowercase();
    let (code, body) = match action_lc.as_str() {
        "status" => crate::rgb_api::send_local_request(
            api_port,
            "GET",
            "/api/v1/status",
            api_token.as_deref(),
            None,
        )?,
        "presets" | "list" => crate::rgb_api::send_local_request(
            api_port,
            "GET",
            "/api/v1/rgb/presets",
            api_token.as_deref(),
            None,
        )?,
        "capabilities" | "caps" => crate::rgb_api::send_local_request(
            api_port,
            "GET",
            "/api/v1/rgb/capabilities",
            api_token.as_deref(),
            None,
        )?,
        "clear" | "off" | "reset" => {
            let path = match id.as_deref().filter(|s| !s.trim().is_empty()) {
                Some(sig_id) => format!("/api/v1/rgb/signal/{}", sig_id.trim()),
                None => "/api/v1/rgb/signal".to_string(),
            };
            crate::rgb_api::send_local_request(
                api_port,
                "DELETE",
                &path,
                api_token.as_deref(),
                None,
            )?
        }
        "custom" => {
            let mut obj = serde_json::Map::new();
            if let Some(v) = id {
                obj.insert("id".into(), serde_json::Value::String(v));
            }
            if let Some(v) = source {
                obj.insert("source".into(), serde_json::Value::String(v));
            }
            if let Some(v) = label {
                obj.insert("label".into(), serde_json::Value::String(v));
            }
            if let Some(v) = color {
                obj.insert("color".into(), serde_json::Value::String(v));
            }
            if let Some(v) = secondary {
                obj.insert("secondary_color".into(), serde_json::Value::String(v));
            }
            if let Some(v) = effect {
                obj.insert("effect".into(), serde_json::Value::String(v));
            }
            if let Some(v) = speed_ms {
                obj.insert("speed_ms".into(), serde_json::json!(v));
            }
            if let Some(v) = brightness {
                obj.insert("brightness".into(), serde_json::json!(v));
            }
            if let Some(v) = duration_ms {
                obj.insert("duration_ms".into(), serde_json::json!(v));
            }
            if let Some(v) = progress {
                obj.insert("progress".into(), serde_json::json!(v));
            }
            if let Some(v) = priority {
                obj.insert("priority".into(), serde_json::json!(v));
            }
            let payload = serde_json::Value::Object(obj).to_string();
            crate::rgb_api::send_local_request(
                api_port,
                "POST",
                "/api/v1/rgb/signal",
                api_token.as_deref(),
                Some(&payload),
            )?
        }
        preset => {
            let mut obj = serde_json::Map::new();
            if let Some(v) = id {
                obj.insert("id".into(), serde_json::Value::String(v));
            }
            if let Some(v) = source {
                obj.insert("source".into(), serde_json::Value::String(v));
            }
            if let Some(v) = label {
                obj.insert("label".into(), serde_json::Value::String(v));
            }
            if let Some(v) = color {
                obj.insert("color".into(), serde_json::Value::String(v));
            }
            if let Some(v) = secondary {
                obj.insert("secondary_color".into(), serde_json::Value::String(v));
            }
            if let Some(v) = effect {
                obj.insert("effect".into(), serde_json::Value::String(v));
            }
            if let Some(v) = speed_ms {
                obj.insert("speed_ms".into(), serde_json::json!(v));
            }
            if let Some(v) = brightness {
                obj.insert("brightness".into(), serde_json::json!(v));
            }
            if let Some(v) = duration_ms {
                obj.insert("duration_ms".into(), serde_json::json!(v));
            }
            if let Some(v) = progress {
                obj.insert("progress".into(), serde_json::json!(v));
            }
            if let Some(v) = priority {
                obj.insert("priority".into(), serde_json::json!(v));
            }
            let payload = if obj.is_empty() {
                None
            } else {
                Some(serde_json::Value::Object(obj).to_string())
            };
            let path = format!("/api/v1/rgb/preset/{preset}");
            crate::rgb_api::send_local_request(
                api_port,
                "POST",
                &path,
                api_token.as_deref(),
                payload.as_deref(),
            )?
        }
    };
    if !(200..300).contains(&code) {
        return Err(format!("HTTP {code} : {body}"));
    }
    println!("{body}");
    Ok(())
}

fn cmd_run(demo: bool) -> Result<(), String> {
    let config = model::load_config();
    let api_enabled = config.rgb_api_enabled;
    let api_port = config.rgb_api_port;
    let api_token = config.rgb_api_token.clone();
    let handle = engine::spawn(demo, config);
    let _platform = platform::start(handle.tx.clone(), handle.routing.clone(), handle.shared.clone());
    let rgb_api = if api_enabled {
        match crate::rgb_api::RgbApiHandle::start(handle.clone(), api_port, api_token) {
            Ok(api) => {
                println!("API RGB locale active sur http://127.0.0.1:{}", api.port);
                Some(api)
            }
            Err(err) => {
                eprintln!("API RGB indisponible : {err}");
                None
            }
        }
    } else {
        None
    };
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(console_ctrl_handler), 1);
    }
    println!(
        "DFWGHub run — {} — Ctrl+C pour quitter",
        if demo { "périphérique simulé (démo)" } else { "matériel HID++ 2.0" }
    );
    let mut last_seq: Option<u64> = None;
    let mut hooks_reported = false;
    loop {
        #[cfg(windows)]
        if STOP_REQUESTED.load(std::sync::atomic::Ordering::SeqCst) {
            println!("Arrêt demandé : fin du remap et restauration de la souris…");
            break;
        }
        thread::sleep(Duration::from_millis(200));
        let shared = handle.shared.lock().unwrap().clone();
        let mut newest = last_seq;
        for entry in &shared.logs {
            if last_seq.is_none_or(|seq| entry.seq > seq) {
                println!("[{}] {:<6} {}", entry.time, entry.level.label(), entry.message);
                newest = Some(newest.map_or(entry.seq, |current| current.max(entry.seq)));
            }
        }
        last_seq = newest.or(last_seq);
        if !hooks_reported && (shared.hooks_active || shared.hooks_error.is_some()) {
            hooks_reported = true;
            if shared.hooks_active {
                println!("Hook souris actif : remappings de boutons et veille des applications disponibles.");
            } else if let Some(err) = &shared.hooks_error {
                println!("Hook souris indisponible : {err}");
            }
        }
    }
    if let Some(api) = rgb_api {
        api.shutdown();
    }
    handle.shutdown();
    println!("DFWGHub arrêté : la souris a été rendue (remap universel désactivé).");
    Ok(())
}
