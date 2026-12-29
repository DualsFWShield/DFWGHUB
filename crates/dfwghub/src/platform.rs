use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};

use crate::engine::{Command, RoutingState, SharedState};
use crate::model::MacroStep;

/// Démarre la surveillance Windows : hook souris (remappings) et veille de
/// l'application au premier plan (bascule automatique de profil).
pub fn start(
    tx: Sender<Command>,
    routing: Arc<RwLock<RoutingState>>,
    shared: Arc<Mutex<SharedState>>,
) -> PlatformHandle {
    imp::start(tx, routing, shared)
}

/// Exécute une macro (envoi de touches synthétiques) sur le poste.
pub fn run_macro(steps: &[MacroStep]) -> Result<(), String> {
    let stop = AtomicBool::new(false);
    imp::run_steps(steps, &stop)
}

/// Exécute une macro en permettant son interruption immédiate via `stop`.
pub fn run_macro_cancellable(steps: &[MacroStep], stop: &AtomicBool) -> Result<(), String> {
    imp::run_steps(steps, stop)
}

/// Attend l'appui d'une seule touche (hook clavier temporaire, délai max 8 s).
pub fn capture_single_key_async() -> std::sync::mpsc::Receiver<Result<String, String>> {
    imp::capture_single_key_async()
}

/// Poignée d'un enregistrement de macro en direct (hooks temporaires).
pub struct MacroRecorderHandle(imp::MacroRecorderInner);

impl MacroRecorderHandle {
    /// Arrête l'enregistrement, désinstalle les hooks et renvoie les étapes capturées.
    pub fn stop(self) -> Vec<MacroStep> {
        self.0.stop()
    }
}

/// Démarre un enregistrement de macro en direct (clavier + clics hors DFWGHub).
pub fn start_macro_recording(include_delays: bool) -> Result<MacroRecorderHandle, String> {
    imp::start_macro_recording(include_delays).map(MacroRecorderHandle)
}

/// Ouvre la boîte de dialogue native « Ouvrir » sur un thread STA dédié.
pub fn pick_file_async(
    title: &str,
    filter_label: &str,
    pattern: &str,
) -> std::sync::mpsc::Receiver<Option<String>> {
    imp::pick_file_async(title.to_string(), filter_label.to_string(), pattern.to_string())
}

/// Ouvre la boîte de dialogue native « Enregistrer sous » sur un thread STA dédié.
pub fn save_file_async(
    title: &str,
    default_name: &str,
    filter_label: &str,
    pattern: &str,
) -> std::sync::mpsc::Receiver<Option<String>> {
    imp::save_file_async(
        title.to_string(),
        default_name.to_string(),
        filter_label.to_string(),
        pattern.to_string(),
    )
}

/// CIDs historiques que le hook souris sait intercepter sans le remap universel
/// (appareils sans espion 0x8110).
pub const HOOK_CONTROLS: &[(u16, &str)] = &[
    (0x0052, "Clic molette"),
    (0x0053, "Bouton retour (X1 / bouton 4)"),
    (0x0056, "Bouton avancer (X2 / bouton 5)"),
];

pub fn is_hook_control(cid: u16) -> bool {
    HOOK_CONTROLS.iter().any(|(id, _)| *id == cid)
}

/// Bouton souris réinjecté par DFWGHub (réaction « défaut natif » du remap
/// universel : le clic d'origine est détourné par le mappage 0x8110, le moteur
/// réémet donc lui-même le clic natif).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

/// Réémet un appui ou un relâchement de bouton souris via SendInput.
/// Renvoie faux si Windows refuse la réinjection (application au premier plan
/// plus élevée que DFWGHub, par exemple).
pub fn send_mouse_button(button: MouseButton, down: bool) -> bool {
    imp::send_mouse_button(button, down)
}

/// Réémet un cran de molette horizontale (delta en unités WHEEL_DELTA, ±120).
/// Renvoie faux si Windows refuse la réinjection.
pub fn send_horizontal_wheel(delta: i32) -> bool {
    imp::send_horizontal_wheel(delta)
}

/// Lance une application Windows (détachée, sans fenêtre console parasite).
pub fn launch_app(path: &str, args: &str) -> Result<(), String> {
    imp::launch_app(path, args)
}

/// Appuie (`down`) ou relâche une touche avec ses modificateurs (Ctrl, Alt,
/// Maj, Win) via SendInput. Utilisé par le moteur pour les liaisons « touche »
/// des boutons pilotés par l'espion.
pub fn send_chord(vk: u16, ctrl: bool, alt: bool, shift: bool, win: bool, down: bool) {
    imp::send_chord(vk, ctrl, alt, shift, win, down)
}

/// Vrai si DFWGHub s'exécute déjà avec des droits administrateur (intégrité
/// élevée) : Windows accepte alors les réinjections vers toutes les applications.
pub fn is_elevated() -> bool {
    imp::is_elevated()
}

/// Relance DFWGHub en administrateur (invite UAC) sur un thread dédié afin
/// de ne jamais bloquer ni faire crasher le thread UI GPUI (`0xc0000409`).
/// Le résultat est envoyé une fois UAC validé (et le nouveau processus repris)
/// ou refusé/annulé.
pub fn relaunch_as_admin_async(
    extra_args: Vec<String>,
) -> std::sync::mpsc::Receiver<Result<(), String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("dfwghub-relaunch-admin".to_string())
        .spawn(move || {
            let refs: Vec<&str> = extra_args.iter().map(String::as_str).collect();
            let _ = tx.send(imp::relaunch_as_admin(&refs));
        });
    rx
}

/// Applique les couleurs de l'interface à la barre de titre et à la bordure
/// Windows (DWM). Sans effet hors Windows ou si `hwnd == 0`.
pub fn apply_window_chrome(
    hwnd: isize,
    caption_rgb: (u8, u8, u8),
    text_rgb: (u8, u8, u8),
    border_rgb: (u8, u8, u8),
) {
    imp::apply_window_chrome(hwnd, caption_rgb, text_rgb, border_rgb);
}

/// Vrai si la tâche planifiée officielle `DFWGHub` (démarrage admin sans UAC)
/// est actuellement enregistrée.
pub fn is_admin_startup_installed() -> bool {
    imp::is_admin_startup_installed()
}

/// Vrai si l'entrée `HKCU\...\Run\DFWGHub` visible dans Paramètres Windows →
/// Applications de démarrage existe.
pub fn is_run_startup_entry_installed() -> bool {
    imp::is_run_startup_entry_installed()
}

/// Vrai si Windows autorise le démarrage automatique de `DFWGHub` (non
/// désactivé dans Paramètres Windows / Gestionnaire des tâches).
pub fn is_startup_approved_enabled() -> bool {
    imp::is_startup_approved_enabled()
}

/// Vrai si la tâche planifiée admin est présente ET non désactivée dans
/// Paramètres Windows → Applications de démarrage.
pub fn is_admin_startup_active() -> bool {
    is_admin_startup_installed() && is_startup_approved_enabled()
}

/// Convertit `(r, g, b)` en `COLORREF` Win32 (`0x00BBGGRR`).
fn colorref((r, g, b): (u8, u8, u8)) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Décode le premier octet de `StartupApproved\Run\<App>` : pair = activé,
/// impair = désactivé dans Paramètres Windows / Gestionnaire des tâches.
fn parse_startup_approved_bytes(bytes: Option<&[u8]>) -> bool {
    match bytes.and_then(|b| b.first().copied()) {
        Some(flag) => flag % 2 == 0,
        None => true,
    }
}

/// Enregistre la tâche planifiée officielle `DFWGHub` (`HighestAvailable` à
/// l'ouverture de session) et l'entrée visible dans Applications de démarrage.
/// Nécessite que DFWGHub s'exécute déjà en admin.
pub fn install_admin_startup() -> Result<(), String> {
    imp::install_admin_startup()
}

/// Supprime la tâche planifiée officielle `DFWGHub` (sans erreur si absente).
pub fn remove_admin_startup() -> Result<(), String> {
    imp::remove_admin_startup()
}

/// Échappe une chaîne pour insertion sûre dans un document XML.
fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// Génère le XML Task Scheduler 1.2 pour lancer DFWGHub en administrateur
/// (`HighestAvailable`) à l'ouverture de session sans invite UAC répétée.
fn build_admin_task_xml(
    exe_path: &str,
    work_dir: &str,
    user_id: Option<&str>,
    arguments: Option<&str>,
) -> String {
    let user_xml = match user_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(user) => format!("<UserId>{}</UserId>", xml_escape(user)),
        None => String::new(),
    };
    let args_xml = match arguments.map(str::trim).filter(|s| !s.is_empty()) {
        Some(args) => format!("\n      <Arguments>{}</Arguments>", xml_escape(args)),
        None => String::new(),
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Lance DFWGHub avec les droits administrateur sans invite UAC répétée.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      {user_xml}
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      {user_xml}
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>{args_xml}
      <WorkingDirectory>{dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#,
        user_xml = user_xml,
        exe = xml_escape(exe_path),
        args_xml = args_xml,
        dir = xml_escape(work_dir),
    )
}

/// Attend la fin du processus `pid`, au plus `timeout`. Renvoie vrai s'il
/// s'est terminé (ou s'il n'existe plus).
pub fn wait_for_process_exit(pid: u32, timeout: std::time::Duration) -> bool {
    imp::wait_for_process_exit(pid, timeout)
}

/// Demande à Windows de retirer de la mémoire physique les pages du processus
/// qui ne sont plus actives (working set) : utilisé une fois la fenêtre GPUI
/// détruite pour que le processus discret dans la zone de notification
/// n'occupe presque plus de RAM résidente.
pub fn trim_working_set() {
    imp::trim_working_set()
}

#[cfg(windows)]
mod imp {
    use std::collections::HashSet;
    use std::mem::size_of;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex, OnceLock, RwLock};
    use std::thread;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
        WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
        KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEINPUT,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
        MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL,
        MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
        SetWindowsHookExW, MSG, MSLLHOOKSTRUCT, SW_SHOWNORMAL, WH_MOUSE_LL, WM_MBUTTONDOWN,
        WM_MBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    use crate::engine::{Command, HostAction, RoutingState, SharedState};
    use crate::model::{key_to_vk, Binding, MacroMouseButton, MacroStep};
    use super::MouseButton;

    pub struct PlatformHandle {
        _hook_thread: Option<thread::JoinHandle<()>>,
        _fg_thread: Option<thread::JoinHandle<()>>,
    }

    struct HookCtx {
        routing: Arc<RwLock<RoutingState>>,
        tx: Mutex<Sender<Command>>,
        held: Mutex<HashSet<u16>>,
    }

    // Le contexte est installé une seule fois par processus avant le thread du hook.
    static HOOK_CTX: OnceLock<HookCtx> = OnceLock::new();

    /// Valeurs XBUTTON1 / XBUTTON2 du champ mouseData (Windows : 1 et 2).
    const XBUTTON1: u16 = 0x0001;
    const XBUTTON2: u16 = 0x0002;
    const VK_SHIFT: u16 = 0x10;
    const VK_CONTROL: u16 = 0x11;
    const VK_MENU: u16 = 0x12;
    const VK_LWIN: u16 = 0x5B;

    fn is_extended(vk: u16) -> bool {
        matches!(
            vk,
            0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x5D | 0x90 | 0xA3 | 0xA5
        )
    }

    /// Envoie un appui ou un relâchement de touche via SendInput.
    pub(super) fn send_vk(vk: u16, up: bool) {
        let scan = unsafe { MapVirtualKeyW(vk as u32, 0) } as u16;
        let mut flags: KEYBD_EVENT_FLAGS = 0;
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        if is_extended(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
    }

    fn send_modifiers(ctrl: bool, alt: bool, shift: bool, win: bool, down: bool) {
        let mods = [
            (ctrl, VK_CONTROL),
            (alt, VK_MENU),
            (shift, VK_SHIFT),
            (win, VK_LWIN),
        ];
        if down {
            for (enabled, vk) in mods {
                if enabled {
                    send_vk(vk, false);
                }
            }
        } else {
            for (enabled, vk) in mods.into_iter().rev() {
                if enabled {
                    send_vk(vk, true);
                }
            }
        }
    }

    fn send_unicode_unit(unit: u16, up: bool) {
        let mut flags: KEYBD_EVENT_FLAGS = KEYEVENTF_UNICODE;
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
    }

    pub(super) fn send_vertical_wheel(delta: i32) -> bool {
        send_mouse(MOUSEEVENTF_WHEEL, delta as u32)
    }

    pub(super) fn launch_app(path: &str, args: &str) -> Result<(), String> {
        let path = path.trim();
        if path.is_empty() {
            return Err("chemin d'application vide".to_string());
        }
        let mut cmd = std::process::Command::new(path);
        let trimmed_args = args.trim();
        if !trimmed_args.is_empty() {
            use std::os::windows::process::CommandExt;
            cmd.raw_arg(trimmed_args);
        }
        cmd.spawn()
            .map(|_| ())
            .map_err(|err| format!("lancement de « {path} » impossible : {err}"))
    }

    pub(super) fn open_url(url: &str) -> Result<(), String> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        };
        let url = url.trim();
        if url.is_empty() {
            return Err("URL vide".to_string());
        }
        let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(std::iter::once(0)).collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let result = unsafe {
            let com_ok =
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
            let code = ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if com_ok {
                CoUninitialize();
            }
            code
        };
        if result as isize > 32 {
            Ok(())
        } else {
            Err(format!("ouverture de « {url} » impossible (code {})", result as isize))
        }
    }

    pub(super) fn run_shell_command(command: &str, hidden: bool) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;
        let command = command.trim();
        if command.is_empty() {
            return Err("commande vide".to_string());
        }
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", command]);
        if hidden {
            cmd.creation_flags(CREATE_NO_WINDOW_FLAG);
        }
        cmd.spawn()
            .map(|_| ())
            .map_err(|err| format!("exécution de la commande impossible : {err}"))
    }

    /// Exécute les étapes d'une macro de façon séquentielle (interrompable via `stop`).
    pub(super) fn run_steps(
        steps: &[MacroStep],
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        let sleep_cancellable = |total_ms: u64| -> bool {
            let mut remaining = total_ms;
            while remaining > 0 {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return true;
                }
                let slice = remaining.min(25);
                thread::sleep(Duration::from_millis(slice));
                remaining -= slice;
            }
            stop.load(std::sync::atomic::Ordering::Relaxed)
        };
        for step in steps {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(());
            }
            match step {
                MacroStep::Tap { key, hold_ms } => {
                    let vk = key_to_vk(key).ok_or_else(|| format!("touche inconnue : « {key} »"))?;
                    send_vk(vk, false);
                    let _ = sleep_cancellable((*hold_ms).clamp(1, 5_000) as u64);
                    send_vk(vk, true);
                }
                MacroStep::KeyDown { key } => {
                    let vk = key_to_vk(key).ok_or_else(|| format!("touche inconnue : « {key} »"))?;
                    send_vk(vk, false);
                }
                MacroStep::KeyUp { key } => {
                    let vk = key_to_vk(key).ok_or_else(|| format!("touche inconnue : « {key} »"))?;
                    send_vk(vk, true);
                }
                MacroStep::Delay { ms } => {
                    if sleep_cancellable((*ms).min(600_000) as u64) {
                        return Ok(());
                    }
                }
                MacroStep::Text { text, hold_ms } => {
                    let hold = (*hold_ms).clamp(1, 5_000) as u64;
                    for ch in text.chars() {
                        match ch {
                            '\n' => {
                                send_vk(0x0D, false);
                                thread::sleep(Duration::from_millis(hold));
                                send_vk(0x0D, true);
                            }
                            '\t' => {
                                send_vk(0x09, false);
                                thread::sleep(Duration::from_millis(hold));
                                send_vk(0x09, true);
                            }
                            '\r' => {}
                            other => {
                                let mut buf = [0u16; 2];
                                for unit in other.encode_utf16(&mut buf).iter() {
                                    send_unicode_unit(*unit, false);
                                }
                                thread::sleep(Duration::from_millis(hold));
                                for unit in other.encode_utf16(&mut buf).iter().rev() {
                                    send_unicode_unit(*unit, true);
                                }
                            }
                        }
                        thread::sleep(Duration::from_millis(4));
                    }
                }
                MacroStep::Shortcut {
                    key,
                    ctrl,
                    alt,
                    shift,
                    win,
                    hold_ms,
                } => {
                    let vk = key_to_vk(key).ok_or_else(|| format!("touche inconnue : « {key} »"))?;
                    send_chord(vk, *ctrl, *alt, *shift, *win, true);
                    thread::sleep(Duration::from_millis((*hold_ms).clamp(1, 5_000) as u64));
                    send_chord(vk, *ctrl, *alt, *shift, *win, false);
                }
                MacroStep::LaunchApp { path, args } => launch_app(path, args)?,
                MacroStep::OpenUrl { url } => open_url(url)?,
                MacroStep::RunCommand { command, hidden } => run_shell_command(command, *hidden)?,
                MacroStep::MouseClick { button, hold_ms } => {
                    let btn = match button {
                        MacroMouseButton::Left => MouseButton::Left,
                        MacroMouseButton::Right => MouseButton::Right,
                        MacroMouseButton::Middle => MouseButton::Middle,
                        MacroMouseButton::X1 => MouseButton::X1,
                        MacroMouseButton::X2 => MouseButton::X2,
                    };
                    send_mouse_button(btn, true);
                    thread::sleep(Duration::from_millis((*hold_ms).clamp(1, 5_000) as u64));
                    send_mouse_button(btn, false);
                }
                MacroStep::MouseScroll { delta } => {
                    send_vertical_wheel(*delta);
                }
            }
        }
        Ok(())
    }

    /// Envoie un événement souris brut (bouton ou molette horizontale).
    /// Renvoie faux si Windows refuse la réinjection.
    fn send_mouse(flags: u32, data: u32) -> bool {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) != 0 }
    }

    pub(super) fn send_mouse_button(button: MouseButton, down: bool) -> bool {
        let (flags, data) = match (button, down) {
            (MouseButton::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (MouseButton::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
            (MouseButton::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (MouseButton::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (MouseButton::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (MouseButton::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (MouseButton::X1, true) => (MOUSEEVENTF_XDOWN, XBUTTON1 as u32),
            (MouseButton::X1, false) => (MOUSEEVENTF_XUP, XBUTTON1 as u32),
            (MouseButton::X2, true) => (MOUSEEVENTF_XDOWN, XBUTTON2 as u32),
            (MouseButton::X2, false) => (MOUSEEVENTF_XUP, XBUTTON2 as u32),
        };
        send_mouse(flags, data)
    }

    pub(super) fn send_horizontal_wheel(delta: i32) -> bool {
        send_mouse(MOUSEEVENTF_HWHEEL, delta as u32)
    }

    pub(super) fn send_chord(vk: u16, ctrl: bool, alt: bool, shift: bool, win: bool, down: bool) {
        if down {
            send_modifiers(ctrl, alt, shift, win, true);
            send_vk(vk, false);
        } else {
            send_vk(vk, true);
            send_modifiers(ctrl, alt, shift, win, false);
        }
    }

    fn xbutton_cid(button: u32) -> Option<u16> {
        match button & 0xFFFF {
            1 => Some(0x0053),
            2 => Some(0x0056),
            _ => None,
        }
    }

    unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let pass = |code: i32, wparam: WPARAM, lparam: LPARAM| -> LRESULT {
            CallNextHookEx(null_mut(), code, wparam, lparam)
        };
        if code < 0 {
            return pass(code, wparam, lparam);
        }
        let Some(ctx) = HOOK_CTX.get() else {
            return pass(code, wparam, lparam);
        };
        let message = wparam as u32;
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        // Les clics réinjectés par DFWGHub (SendInput) ne doivent jamais
        // être réinterceptés : ils passent directement à la file système.
        const LLMHF_INJECTED_FLAGS: u32 = 0x03;
        if info.flags & LLMHF_INJECTED_FLAGS != 0 {
            return pass(code, wparam, lparam);
        }
        // Remap universel actif : le hook ne détourne plus aucun clic. Les
        // boutons laissés en « défaut natif » gardent leur canal HID direct
        // (Windows et les jeux reçoivent l'entrée matérielle telle quelle) ;
        // les boutons remappés sont muets côté firmware et lus par l'espion
        // 0x8110 dans le moteur.
        let host_remap = HOOK_CTX.get().is_some_and(|ctx| {
            ctx.routing
                .read()
                .map(|routing| routing.enabled && routing.host_remap)
                .unwrap_or(false)
        });
        if host_remap {
            return pass(code, wparam, lparam);
        }
        let (cid, down) = match message {
            WM_XBUTTONDOWN => match xbutton_cid(info.mouseData >> 16) {
                Some(cid) => (cid, true),
                None => return pass(code, wparam, lparam),
            },
            WM_XBUTTONUP => match xbutton_cid(info.mouseData >> 16) {
                Some(cid) => (cid, false),
                None => return pass(code, wparam, lparam),
            },
            WM_MBUTTONDOWN => (0x0052, true),
            WM_MBUTTONUP => (0x0052, false),
            _ => return pass(code, wparam, lparam),
        };
        let binding = {
            let Ok(routing) = ctx.routing.read() else {
                return pass(code, wparam, lparam);
            };
            if !routing.enabled {
                return pass(code, wparam, lparam);
            }
            match routing.bindings.get(&cid) {
                Some(binding) => binding.clone(),
                None => return pass(code, wparam, lparam),
            }
        };
        match binding {
            Binding::Passthrough => pass(code, wparam, lparam),
            Binding::Disabled => 1,
            Binding::Key { key, ctrl, alt, shift, win } => {
                let Some(vk) = key_to_vk(&key) else {
                    return 1;
                };
                let mut held = ctx.held.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if down {
                    if held.insert(cid) {
                        drop(held);
                        send_modifiers(ctrl, alt, shift, win, true);
                        send_vk(vk, false);
                    }
                } else if held.remove(&cid) {
                    drop(held);
                    send_vk(vk, true);
                    send_modifiers(ctrl, alt, shift, win, false);
                }
                1
            }
            Binding::Macro { macro_id } if down => {
                if !macro_id.is_empty() {
                    let steps = ctx
                        .routing
                        .read()
                        .ok()
                        .and_then(|routing| {
                            routing
                                .macros
                                .iter()
                                .find(|m| m.id == macro_id)
                                .map(|m| m.steps.clone())
                        });
                    if let Some(steps) = steps {
                        thread::spawn(move || {
                            let stop = std::sync::atomic::AtomicBool::new(false);
                            let _ = run_steps(&steps, &stop);
                        });
                    }
                }
                1
            }
            Binding::LaunchApp { path, args } if down => {
                let path = path.clone();
                let args = args.clone();
                thread::spawn(move || {
                    let _ = launch_app(&path, &args);
                });
                1
            }
            Binding::DpiCycle if down => {
                let action = Command::HostAction(HostAction::DpiCycle);
                if let Ok(tx) = ctx.tx.lock() {
                    let _ = tx.send(action);
                }
                1
            }
            Binding::SmartShiftToggle if down => {
                let action = Command::HostAction(HostAction::SmartShiftToggle);
                if let Ok(tx) = ctx.tx.lock() {
                    let _ = tx.send(action);
                }
                1
            }
            Binding::ProfileNext if down => {
                let action = Command::HostAction(HostAction::ProfileNext);
                if let Ok(tx) = ctx.tx.lock() {
                    let _ = tx.send(action);
                }
                1
            }
            Binding::MicMuteToggle if down => {
                let action = Command::HostAction(HostAction::MicMuteToggle);
                if let Ok(tx) = ctx.tx.lock() {
                    let _ = tx.send(action);
                }
                1
            }
            // Relâchements des macros/actions et cas non gérés : avalés.
            _ => 1,
        }
    }

    fn foreground_window_info() -> Option<(String, String)> {
        unsafe {
            let hwnd: HWND = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len);
            CloseHandle(process);
            if ok == 0 || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buffer[..len as usize]);
            let exe = full.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
            let mut title_buf = [0u16; 256];
            let title_len = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW(
                hwnd,
                title_buf.as_mut_ptr(),
                title_buf.len() as i32,
            );
            let title = if title_len > 0 {
                String::from_utf16_lossy(&title_buf[..title_len as usize])
            } else {
                String::new()
            };
            Some((exe, title))
        }
    }

    // ------------------------------------------------------------------
    // Capture d'une touche en direct (hook clavier temporaire)
    // ------------------------------------------------------------------
    struct CaptureState {
        tx: Mutex<Option<std::sync::mpsc::Sender<Result<String, String>>>>,
        thread_id: std::sync::atomic::AtomicU32,
    }
    static CAPTURE_STATE: Mutex<Option<Arc<CaptureState>>> = Mutex::new(None);

    unsafe extern "system" fn capture_kb_hook(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            KBDLLHOOKSTRUCT, PostThreadMessageW, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
        };
        if code >= 0 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            if let Some(name) = crate::model::vk_to_key_name(info.vkCode as u16) {
                if let Ok(guard) = CAPTURE_STATE.lock() {
                    if let Some(state) = guard.as_ref() {
                        if let Some(tx) = state.tx.lock().ok().and_then(|mut s| s.take()) {
                            let _ = tx.send(Ok(name));
                            let tid = state.thread_id.load(std::sync::atomic::Ordering::SeqCst);
                            if tid != 0 {
                                PostThreadMessageW(tid, WM_QUIT, 0, 0);
                            }
                            return 1;
                        }
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }

    pub(super) fn capture_single_key_async(
    ) -> std::sync::mpsc::Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let state = Arc::new(CaptureState {
            tx: Mutex::new(Some(tx)),
            thread_id: std::sync::atomic::AtomicU32::new(0),
        });
        if let Ok(mut guard) = CAPTURE_STATE.lock() {
            *guard = Some(Arc::clone(&state));
        }
        let state_bg = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("dfwghub-key-capture".to_string())
            .spawn(move || unsafe {
                use windows_sys::Win32::System::Threading::GetCurrentThreadId;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    KillTimer, PostThreadMessageW, SetTimer, UnhookWindowsHookEx, WH_KEYBOARD_LL,
                    WM_QUIT, WM_TIMER,
                };
                let tid = GetCurrentThreadId();
                state_bg
                    .thread_id
                    .store(tid, std::sync::atomic::Ordering::SeqCst);
                let hmod = GetModuleHandleW(null());
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(capture_kb_hook), hmod, 0);
                if hook.is_null() {
                    if let Some(sender) = state_bg.tx.lock().ok().and_then(|mut s| s.take()) {
                        let _ = sender.send(Err("hook clavier impossible".to_string()));
                    }
                    return;
                }
                let timer = SetTimer(null_mut(), 0, 8_000, None);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    if msg.message == WM_TIMER {
                        if let Some(sender) = state_bg.tx.lock().ok().and_then(|mut s| s.take()) {
                            let _ = sender.send(Err("capture expirée (8 s)".to_string()));
                        }
                        PostThreadMessageW(tid, WM_QUIT, 0, 0);
                    }
                }
                if timer != 0 {
                    KillTimer(null_mut(), timer);
                }
                UnhookWindowsHookEx(hook);
                if let Ok(mut guard) = CAPTURE_STATE.lock() {
                    if guard.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &state_bg)) {
                        *guard = None;
                    }
                }
            });
        rx
    }

    // ------------------------------------------------------------------
    // Enregistrement de macro en direct (hooks temporaires)
    // ------------------------------------------------------------------
    struct RecordState {
        steps: Mutex<Vec<MacroStep>>,
        last_event: Mutex<Option<std::time::Instant>>,
        include_delays: bool,
        own_pid: u32,
    }
    static RECORD_STATE: Mutex<Option<Arc<RecordState>>> = Mutex::new(None);

    fn record_push_delay(state: &RecordState) {
        if !state.include_delays {
            return;
        }
        let now = std::time::Instant::now();
        if let Ok(mut last) = state.last_event.lock() {
            if let Some(prev) = *last {
                let ms = now.duration_since(prev).as_millis() as u32;
                if ms >= 20 {
                    if let Ok(mut steps) = state.steps.lock() {
                        steps.push(MacroStep::Delay { ms: ms.min(5_000) });
                    }
                }
            }
            *last = Some(now);
        }
    }

    unsafe extern "system" fn record_kb_hook(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            KBDLLHOOKSTRUCT, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
        };
        if code >= 0 {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            const LLKHF_INJECTED: u32 = 0x10;
            if info.flags & LLKHF_INJECTED == 0 {
                let is_down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let is_up = matches!(wparam as u32, WM_KEYUP | WM_SYSKEYUP);
                if is_down || is_up {
                    if let Some(name) = crate::model::vk_to_key_name(info.vkCode as u16) {
                        if let Ok(guard) = RECORD_STATE.lock() {
                            if let Some(state) = guard.as_ref() {
                                record_push_delay(state);
                                if let Ok(mut steps) = state.steps.lock() {
                                    if is_down {
                                        steps.push(MacroStep::KeyDown { key: name });
                                    } else {
                                        steps.push(MacroStep::KeyUp { key: name });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }

    unsafe extern "system" fn record_mouse_hook(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            WindowFromPoint, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN,
        };
        if code >= 0 {
            let info = &*(lparam as *const MSLLHOOKSTRUCT);
            const LLMHF_INJECTED_FLAGS: u32 = 0x03;
            if info.flags & LLMHF_INJECTED_FLAGS == 0 {
                let button = match wparam as u32 {
                    WM_LBUTTONDOWN => Some(MacroMouseButton::Left),
                    WM_RBUTTONDOWN => Some(MacroMouseButton::Right),
                    WM_MBUTTONDOWN => Some(MacroMouseButton::Middle),
                    WM_XBUTTONDOWN => match (info.mouseData >> 16) & 0xFFFF {
                        1 => Some(MacroMouseButton::X1),
                        2 => Some(MacroMouseButton::X2),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(button) = button {
                    let target = WindowFromPoint(info.pt);
                    let mut pid = 0u32;
                    if !target.is_null() {
                        GetWindowThreadProcessId(target, &mut pid);
                    }
                    if let Ok(guard) = RECORD_STATE.lock() {
                        if let Some(state) = guard.as_ref() {
                            // Ignore les clics sur DFWGHub lui-même (ex. bouton « Arrêter »).
                            if pid != state.own_pid {
                                record_push_delay(state);
                                if let Ok(mut steps) = state.steps.lock() {
                                    steps.push(MacroStep::MouseClick {
                                        button,
                                        hold_ms: 25,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }

    pub(super) struct MacroRecorderInner {
        state: Arc<RecordState>,
        thread_id: u32,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl MacroRecorderInner {
        pub(super) fn stop(mut self) -> Vec<MacroStep> {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            unsafe {
                if self.thread_id != 0 {
                    PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
                }
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
            if let Ok(mut guard) = RECORD_STATE.lock() {
                if guard
                    .as_ref()
                    .is_some_and(|cur| Arc::ptr_eq(cur, &self.state))
                {
                    *guard = None;
                }
            }
            self.state
                .steps
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default()
        }
    }

    pub(super) fn start_macro_recording(
        include_delays: bool,
    ) -> Result<MacroRecorderInner, String> {
        let state = Arc::new(RecordState {
            steps: Mutex::new(Vec::new()),
            last_event: Mutex::new(None),
            include_delays,
            own_pid: std::process::id(),
        });
        if let Ok(mut guard) = RECORD_STATE.lock() {
            *guard = Some(Arc::clone(&state));
        }
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
        let thread = thread::Builder::new()
            .name("dfwghub-macro-rec".to_string())
            .spawn(move || unsafe {
                use windows_sys::Win32::System::Threading::GetCurrentThreadId;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    UnhookWindowsHookEx, WH_KEYBOARD_LL,
                };
                let tid = GetCurrentThreadId();
                let hmod = GetModuleHandleW(null());
                let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(record_kb_hook), hmod, 0);
                let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(record_mouse_hook), hmod, 0);
                if kb.is_null() || ms.is_null() {
                    if !kb.is_null() {
                        UnhookWindowsHookEx(kb);
                    }
                    if !ms.is_null() {
                        UnhookWindowsHookEx(ms);
                    }
                    let _ = ready_tx.send(Err("installation des hooks d'enregistrement impossible".into()));
                    return;
                }
                let _ = ready_tx.send(Ok(tid));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
                UnhookWindowsHookEx(kb);
                UnhookWindowsHookEx(ms);
            })
            .map_err(|err| format!("thread d'enregistrement : {err}"))?;
        let tid = ready_rx
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| "délai d'initialisation de l'enregistreur dépassé".to_string())??;
        Ok(MacroRecorderInner {
            state,
            thread_id: tid,
            thread: Some(thread),
        })
    }

    // ------------------------------------------------------------------
    // Boîtes de dialogue fichiers natives (comdlg32, zéro dépendance Cargo)
    // ------------------------------------------------------------------
    #[repr(C)]
    #[allow(non_snake_case)]
    struct OPENFILENAMEW {
        lStructSize: u32,
        hwndOwner: HWND,
        hInstance: *mut core::ffi::c_void,
        lpstrFilter: *const u16,
        lpstrCustomFilter: *mut u16,
        nMaxCustFilter: u32,
        nFilterIndex: u32,
        lpstrFile: *mut u16,
        nMaxFile: u32,
        lpstrFileTitle: *mut u16,
        nMaxFileTitle: u32,
        lpstrInitialDir: *const u16,
        lpstrTitle: *const u16,
        Flags: u32,
        nFileOffset: u16,
        nFileExtension: u16,
        lpstrDefExt: *const u16,
        lCustData: isize,
        lpfnHook: *const core::ffi::c_void,
        lpTemplateName: *const u16,
        pvReserved: *mut core::ffi::c_void,
        dwReserved: u32,
        FlagsEx: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
        fn GetSaveFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    }

    fn build_filter_w(label: &str, pattern: &str) -> Vec<u16> {
        let mut w = Vec::new();
        w.extend(label.encode_utf16());
        w.push(0);
        w.extend(pattern.encode_utf16());
        w.push(0);
        w.extend("Tous les fichiers (*.*)".encode_utf16());
        w.push(0);
        w.extend("*.*".encode_utf16());
        w.push(0);
        w.push(0);
        w
    }

    pub(super) fn pick_file_async(
        title: String,
        filter_label: String,
        pattern: String,
    ) -> std::sync::mpsc::Receiver<Option<String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = thread::Builder::new()
            .name("dfwghub-file-open".to_string())
            .spawn(move || unsafe {
                const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
                const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
                const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
                let mut file_buf = vec![0u16; 1024];
                let filter = build_filter_w(&filter_label, &pattern);
                let title_w = wide_str(&title);
                let mut ofn: OPENFILENAMEW = std::mem::zeroed();
                ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                ofn.lpstrFilter = filter.as_ptr();
                ofn.lpstrFile = file_buf.as_mut_ptr();
                ofn.nMaxFile = file_buf.len() as u32;
                ofn.lpstrTitle = title_w.as_ptr();
                ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
                let ok = GetOpenFileNameW(&mut ofn);
                let result = if ok != 0 {
                    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
                    (len > 0).then(|| String::from_utf16_lossy(&file_buf[..len]))
                } else {
                    None
                };
                let _ = tx.send(result);
            });
        rx
    }

    pub(super) fn save_file_async(
        title: String,
        default_name: String,
        filter_label: String,
        pattern: String,
    ) -> std::sync::mpsc::Receiver<Option<String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = thread::Builder::new()
            .name("dfwghub-file-save".to_string())
            .spawn(move || unsafe {
                const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
                const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
                let mut file_buf = vec![0u16; 1024];
                for (slot, unit) in file_buf.iter_mut().take(1023).zip(default_name.encode_utf16()) {
                    *slot = unit;
                }
                let filter = build_filter_w(&filter_label, &pattern);
                let title_w = wide_str(&title);
                let mut ofn: OPENFILENAMEW = std::mem::zeroed();
                ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                ofn.lpstrFilter = filter.as_ptr();
                ofn.lpstrFile = file_buf.as_mut_ptr();
                ofn.nMaxFile = file_buf.len() as u32;
                ofn.lpstrTitle = title_w.as_ptr();
                ofn.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;
                let ok = GetSaveFileNameW(&mut ofn);
                let result = if ok != 0 {
                    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
                    (len > 0).then(|| String::from_utf16_lossy(&file_buf[..len]))
                } else {
                    None
                };
                let _ = tx.send(result);
            });
        rx
    }

    /// Niveau d'intégrité (dernier sous-autorité du SID obligatoire) du jeton
    /// d'un processus ; `None` si le processus ne peut pas être interrogé.
    /// `pid == 0` désigne le processus courant.
    pub(super) fn integrity_level(pid: u32) -> Option<u32> {
        unsafe {
            let own = pid == 0;
            let process = if own {
                GetCurrentProcess()
            } else {
                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
            };
            if process.is_null() {
                return None;
            }
            let mut token: HANDLE = null_mut();
            let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
            if !own {
                CloseHandle(process);
            }
            if opened == 0 || token.is_null() {
                return None;
            }
            let mut needed: u32 = 0;
            GetTokenInformation(token, TokenIntegrityLevel, null_mut(), 0, &mut needed);
            // Tampon aligné sur 8 octets pour recevoir TOKEN_MANDATORY_LABEL.
            let mut buffer = vec![0u64; (needed as usize).div_ceil(8).max(1)];
            let length = (buffer.len() * 8).min(u32::MAX as usize) as u32;
            let ok = GetTokenInformation(
                token,
                TokenIntegrityLevel,
                buffer.as_mut_ptr().cast(),
                length,
                &mut needed,
            );
            CloseHandle(token);
            if ok == 0 {
                return None;
            }
            let label = &*(buffer.as_ptr() as *const TOKEN_MANDATORY_LABEL);
            let sid = label.Label.Sid;
            if sid.is_null() {
                return None;
            }
            let count = *GetSidSubAuthorityCount(sid);
            if count == 0 {
                return None;
            }
            Some(*GetSidSubAuthority(sid, u32::from(count - 1)))
        }
    }

    /// Vrai si l'application au premier plan est plus élevée que DFWGHub
    /// (lancee en administrateur, par exemple) : Windows y refuse les clics
    /// réinjectés par SendInput, le remap universel doit donc être suspendu.
    pub(super) fn foreground_blocks_injection() -> bool {
        const INTEGRITY_HIGH: u32 = 0x3000;
        // Un DFWGHub lancé en administrateur (High) peut réinjecter partout.
        static OWN_LEVEL: OnceLock<Option<u32>> = OnceLock::new();
        let Some(own_level) = *OWN_LEVEL.get_or_init(|| integrity_level(0)) else {
            return false;
        };
        if own_level >= INTEGRITY_HIGH {
            return false;
        }
        unsafe {
            let hwnd: HWND = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 || pid == std::process::id() {
                return false;
            }
            match integrity_level(pid) {
                Some(level) => level > own_level,
                // Processus système ou protégé, hors de portée de SendInput :
                // mieux vaut rendre les boutons au firmware que les avaler.
                None => true,
            }
        }
    }
    /// Vrai si le processus courant a une intégrité élevée (administrateur).
    pub(super) fn is_elevated() -> bool {
        const INTEGRITY_HIGH: u32 = 0x3000;
        integrity_level(0).is_some_and(|level| level >= INTEGRITY_HIGH)
    }

    /// Relance l'exécutable courant avec le verbe `runas` (invite UAC).
    /// Doit être appelé hors thread UI GPUI (COM STA + ShellExecuteW).
    pub(super) fn relaunch_as_admin(extra_args: &[&str]) -> Result<(), String> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        };

        let exe = std::env::current_exe()
            .map_err(|err| format!("chemin de l'exécutable : {err}"))?;
        let exe_w: Vec<u16> = exe
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dir_w: Option<Vec<u16>> = exe.parent().map(|dir| {
            dir.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        });
        let mut params = format!("--wait-pid {}", std::process::id());
        if std::env::args().any(|arg| arg == "--demo") {
            params.push_str(" --demo");
        }
        for arg in extra_args {
            if !arg.is_empty() {
                params.push(' ');
                params.push_str(arg);
            }
        }
        let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
        let verb: Vec<u16> = OsStr::new("runas")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let result = unsafe {
            let com_ok = CoInitializeEx(
                None,
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
            .is_ok();
            let dir_ptr = dir_w.as_ref().map_or(null(), |d| d.as_ptr());
            let code = ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                exe_w.as_ptr(),
                params_w.as_ptr(),
                dir_ptr,
                SW_SHOWNORMAL,
            );
            if com_ok {
                CoUninitialize();
            }
            code
        };
        if result as isize > 32 {
            Ok(())
        } else {
            Err(format!(
                "élévation refusée ou impossible (code {})",
                result as isize
            ))
        }
    }

    const ADMIN_TASK_NAME: &str = "DFWGHub";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const STARTUP_APPROVED_RUN_SUBKEY: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
    const RUN_VALUE_NAME: &str = "DFWGHub";

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            dwattribute: u32,
            pvattribute: *const core::ffi::c_void,
            cbattribute: u32,
        ) -> i32;
    }

    pub(super) fn apply_window_chrome(
        hwnd: isize,
        caption_rgb: (u8, u8, u8),
        text_rgb: (u8, u8, u8),
        border_rgb: (u8, u8, u8),
    ) {
        const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
        const DWMWA_BORDER_COLOR: u32 = 34;
        const DWMWA_CAPTION_COLOR: u32 = 35;
        const DWMWA_TEXT_COLOR: u32 = 36;
        if hwnd == 0 {
            return;
        }
        let hwnd = hwnd as HWND;
        let dark: u32 = 1;
        let caption = super::colorref(caption_rgb);
        let text = super::colorref(text_rgb);
        let border = super::colorref(border_rgb);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&border as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                (&caption as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR,
                (&text as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
    }

    fn wide_str(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn is_run_startup_entry_installed() -> bool {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };
        unsafe {
            let subkey = wide_str(RUN_SUBKEY);
            let name = wide_str(RUN_VALUE_NAME);
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return false;
            }
            let mut kind: u32 = 0;
            let mut size: u32 = 0;
            let exists = RegQueryValueExW(
                key,
                name.as_ptr(),
                null(),
                &mut kind,
                null_mut(),
                &mut size,
            ) == ERROR_SUCCESS;
            RegCloseKey(key);
            exists
        }
    }

    pub(super) fn is_startup_approved_enabled() -> bool {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, RegCloseKey, RegOpenKeyExW,
            RegQueryValueExW,
        };
        unsafe {
            let subkey = wide_str(STARTUP_APPROVED_RUN_SUBKEY);
            let name = wide_str(RUN_VALUE_NAME);
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return true;
            }
            let mut kind: u32 = 0;
            let mut buf = [0u8; 16];
            let mut size = buf.len() as u32;
            let status = RegQueryValueExW(
                key,
                name.as_ptr(),
                null(),
                &mut kind,
                buf.as_mut_ptr(),
                &mut size,
            );
            RegCloseKey(key);
            if status == ERROR_SUCCESS && kind == REG_BINARY && size > 0 {
                super::parse_startup_approved_bytes(Some(&buf[..size as usize]))
            } else {
                true
            }
        }
    }

    fn write_run_startup_entry(exe_str: &str) -> Result<(), String> {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE, REG_SZ,
            RegCloseKey, RegCreateKeyExW, RegSetValueExW,
        };
        unsafe {
            // 1. Entrée HKCU\...\Run visible dans Paramètres → Applications → Démarrage
            let run_subkey = wide_str(RUN_SUBKEY);
            let value_name = wide_str(RUN_VALUE_NAME);
            let cmd = wide_str(&format!("\"{exe_str}\" --startup-entry --minimized"));
            let mut key: HKEY = null_mut();
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                run_subkey.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null(),
                &mut key,
                null_mut(),
            );
            if status != ERROR_SUCCESS {
                return Err(format!("ouverture de HKCU\\...\\Run impossible (code {status})"));
            }
            let write_status = RegSetValueExW(
                key,
                value_name.as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * size_of::<u16>()) as u32,
            );
            RegCloseKey(key);
            if write_status != ERROR_SUCCESS {
                return Err(format!("écriture de HKCU\\...\\Run impossible (code {write_status})"));
            }

            // 2. Réactive StartupApproved\Run si l'app avait été désactivée auparavant
            let approved_subkey = wide_str(STARTUP_APPROVED_RUN_SUBKEY);
            let mut approved_key: HKEY = null_mut();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                approved_subkey.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null(),
                &mut approved_key,
                null_mut(),
            ) == ERROR_SUCCESS
            {
                let enabled_blob: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                let _ = RegSetValueExW(
                    approved_key,
                    value_name.as_ptr(),
                    0,
                    REG_BINARY,
                    enabled_blob.as_ptr(),
                    enabled_blob.len() as u32,
                );
                RegCloseKey(approved_key);
            }
            Ok(())
        }
    }

    fn delete_run_startup_entries() {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
        };
        let value_name = wide_str(RUN_VALUE_NAME);
        for subkey_str in [RUN_SUBKEY, STARTUP_APPROVED_RUN_SUBKEY] {
            unsafe {
                let subkey = wide_str(subkey_str);
                let mut key: HKEY = null_mut();
                if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut key)
                    == ERROR_SUCCESS
                {
                    let _ = RegDeleteValueW(key, value_name.as_ptr());
                    RegCloseKey(key);
                }
            }
        }
    }

    fn schtasks_cmd() -> std::process::Command {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("schtasks.exe");
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }

    pub(super) fn is_admin_startup_installed() -> bool {
        schtasks_cmd()
            .args(["/Query", "/TN", ADMIN_TASK_NAME])
            .output()
            .is_ok_and(|out| out.status.success())
    }

    pub(super) fn install_admin_startup() -> Result<(), String> {
        if !is_elevated() {
            return Err("les droits administrateur sont requis pour créer la tâche".to_string());
        }
        let exe = std::env::current_exe()
            .map_err(|err| format!("chemin de l'exécutable : {err}"))?;
        let exe_str = exe.to_string_lossy();
        let work_dir = exe
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let user_id = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
            (Ok(domain), Ok(user)) if !domain.is_empty() && !user.is_empty() => {
                Some(format!("{domain}\\{user}"))
            }
            (_, Ok(user)) if !user.is_empty() => Some(user),
            _ => None,
        };
        let xml = super::build_admin_task_xml(
            &exe_str,
            &work_dir,
            user_id.as_deref(),
            Some("--autostart --minimized"),
        );
        let mut utf16_bytes = Vec::with_capacity(2 + xml.len() * 2);
        utf16_bytes.extend_from_slice(&[0xFF, 0xFE]); // BOM UTF-16LE requis par schtasks /XML
        for unit in xml.encode_utf16() {
            utf16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let tmp_path = std::env::temp_dir().join(format!(
            "dfwghub-admin-task-{}.xml",
            std::process::id()
        ));
        std::fs::write(&tmp_path, &utf16_bytes)
            .map_err(|err| format!("écriture du XML de tâche : {err}"))?;
        let output = schtasks_cmd()
            .args([
                "/Create",
                "/TN",
                ADMIN_TASK_NAME,
                "/XML",
                &tmp_path.to_string_lossy(),
                "/F",
            ])
            .output();
        let _ = std::fs::remove_file(&tmp_path);
        let output = output.map_err(|err| format!("lancement de schtasks.exe : {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let detail = if !stderr.is_empty() { stderr } else { stdout };
            return Err(format!("schtasks /Create a échoué : {detail}"));
        }
        // Enregistre aussi l'entrée visible dans Applications de démarrage Windows.
        write_run_startup_entry(&exe_str)?;
        // Évite un double lancement depuis l'ancien raccourci Démarrage non élevé.
        if let Ok(appdata) = std::env::var("APPDATA") {
            let shortcut = std::path::PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup")
                .join("DFWGHub.lnk");
            if shortcut.exists() {
                let _ = std::fs::remove_file(shortcut);
            }
        }
        Ok(())
    }

    pub(super) fn remove_admin_startup() -> Result<(), String> {
        let output = schtasks_cmd()
            .args(["/Delete", "/TN", ADMIN_TASK_NAME, "/F"])
            .output()
            .map_err(|err| format!("lancement de schtasks.exe : {err}"))?;
        delete_run_startup_entries();
        if output.status.success() || !is_admin_startup_installed() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(format!("schtasks /Delete a échoué : {stderr}"))
        }
    }

    /// Attend la fin du processus `pid` (au plus `timeout`).
    pub(super) fn trim_working_set() {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        unsafe {
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    pub(super) fn wait_for_process_exit(pid: u32, timeout: Duration) -> bool {
        const WAIT_OBJECT_0: u32 = 0;
        // Droit d'attente sur un processus (windows-sys 0.61 ne l'expose pas).
        const SYNCHRONIZE: u32 = 0x0010_0000;
        unsafe {
            let process = OpenProcess(SYNCHRONIZE, 0, pid);
            if process.is_null() {
                // Processus déjà terminé ou inaccessible : rien à attendre.
                return true;
            }
            let millis = timeout.as_millis().min(u128::from(u32::MAX)) as u32;
            let result = WaitForSingleObject(process, millis);
            CloseHandle(process);
            result == WAIT_OBJECT_0
        }
    }

    pub(super) fn start(
        tx: Sender<Command>,
        routing: Arc<RwLock<RoutingState>>,
        shared: Arc<Mutex<SharedState>>,
    ) -> PlatformHandle {
        let ctx = HookCtx {
            routing,
            tx: Mutex::new(tx.clone()),
            held: Mutex::new(HashSet::new()),
        };
        let installed_ctx = HOOK_CTX.set(ctx).is_ok();

        let hook_shared = Arc::clone(&shared);
        let hook_thread = thread::Builder::new()
            .name("ghub-mouse-hook".to_string())
            .spawn(move || {
                if !installed_ctx {
                    if let Ok(mut state) = hook_shared.lock() {
                        state.hooks_active = false;
                        state.hooks_error = Some("hook déjà installé dans ce processus".to_string());
                    }
                    return;
                }
                unsafe {
                    let hmod = GetModuleHandleW(null());
                    let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), hmod, 0);
                    if hook.is_null() {
                        let err = std::io::Error::last_os_error();
                        if let Ok(mut state) = hook_shared.lock() {
                            state.hooks_active = false;
                            state.hooks_error = Some(format!("SetWindowsHookExW a échoué : {err}"));
                        }
                        return;
                    }
                    if let Ok(mut state) = hook_shared.lock() {
                        state.hooks_active = true;
                        state.hooks_error = None;
                    }
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
                }
            })
            .ok();

        let own_name = std::env::current_exe()
            .ok()
            .and_then(|path| path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()));
        let fg_thread = thread::Builder::new()
            .name("ghub-foreground".to_string())
            .spawn(move || {
                let mut last: Option<(String, String)> = None;
                let mut last_blocked: Option<bool> = None;
                loop {
                    if let Some((exe, title)) = foreground_window_info() {
                        // Quand notre propre fenêtre a le focus, on conserve le profil courant.
                        let changed = last
                            .as_ref()
                            .is_none_or(|(le, lt)| le != &exe || lt != &title);
                        if Some(&exe) != own_name.as_ref() && changed {
                            if tx
                                .send(Command::ForegroundWindow {
                                    exe: exe.clone(),
                                    title: title.clone(),
                                })
                                .is_err()
                            {
                                return;
                            }
                            last = Some((exe, title));
                        }
                    }
                    // Application plus élevée que DFWGHub au premier plan : ses
                    // clics réinjectés seraient bloqués (UIPI), on suspend le remap.
                    let blocked = foreground_blocks_injection();
                    if last_blocked != Some(blocked) {
                        last_blocked = Some(blocked);
                        if tx.send(Command::InjectionBlocked(blocked)).is_err() {
                            return;
                        }
                    }
                    thread::sleep(Duration::from_millis(350));
                }
            })
            .ok();

        PlatformHandle {
            _hook_thread: hook_thread,
            _fg_thread: fg_thread,
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex, RwLock};

    use super::*;

    pub struct PlatformHandle;

    pub(super) fn start(
        _tx: Sender<Command>,
        _routing: Arc<RwLock<RoutingState>>,
        shared: Arc<Mutex<SharedState>>,
    ) -> PlatformHandle {
        if let Ok(mut state) = shared.lock() {
            state.hooks_active = false;
            state.hooks_error = Some("hooks souris disponibles uniquement sous Windows".to_string());
        }
        PlatformHandle
    }

    pub(super) fn run_steps(
        _steps: &[MacroStep],
        _stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        Err("exécution de macros disponible uniquement sous Windows".to_string())
    }

    pub(super) fn capture_single_key_async(
    ) -> std::sync::mpsc::Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Err("capture clavier disponible uniquement sous Windows".to_string()));
        rx
    }

    pub(super) struct MacroRecorderInner;
    impl MacroRecorderInner {
        pub(super) fn stop(self) -> Vec<MacroStep> {
            Vec::new()
        }
    }

    pub(super) fn start_macro_recording(
        _include_delays: bool,
    ) -> Result<MacroRecorderInner, String> {
        Err("enregistrement de macro disponible uniquement sous Windows".to_string())
    }

    pub(super) fn pick_file_async(
        _title: String,
        _filter_label: String,
        _pattern: String,
    ) -> std::sync::mpsc::Receiver<Option<String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(None);
        rx
    }

    pub(super) fn save_file_async(
        _title: String,
        _default_name: String,
        _filter_label: String,
        _pattern: String,
    ) -> std::sync::mpsc::Receiver<Option<String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(None);
        rx
    }

    pub(super) fn send_mouse_button(_button: super::MouseButton, _down: bool) -> bool {
        true
    }

    pub(super) fn send_horizontal_wheel(_delta: i32) -> bool {
        true
    }

    pub(super) fn send_vertical_wheel(_delta: i32) -> bool {
        true
    }

    pub(super) fn launch_app(_path: &str, _args: &str) -> Result<(), String> {
        Err("lancement d'application disponible uniquement sous Windows".to_string())
    }

    pub(super) fn open_url(_url: &str) -> Result<(), String> {
        Err("ouverture d'URL disponible uniquement sous Windows".to_string())
    }

    pub(super) fn run_shell_command(_command: &str, _hidden: bool) -> Result<(), String> {
        Err("exécution shell disponible uniquement sous Windows".to_string())
    }

    pub(super) fn foreground_blocks_injection() -> bool {
        false
    }

    pub(super) fn send_chord(_vk: u16, _ctrl: bool, _alt: bool, _shift: bool, _win: bool, _down: bool) {}

    pub(super) fn is_elevated() -> bool {
        false
    }

    pub(super) fn relaunch_as_admin(_extra_args: &[&str]) -> Result<(), String> {
        Err("élévation disponible uniquement sous Windows".to_string())
    }

    pub(super) fn apply_window_chrome(
        _hwnd: isize,
        _caption_rgb: (u8, u8, u8),
        _text_rgb: (u8, u8, u8),
        _border_rgb: (u8, u8, u8),
    ) {
    }

    pub(super) fn is_admin_startup_installed() -> bool {
        false
    }

    pub(super) fn is_run_startup_entry_installed() -> bool {
        false
    }

    pub(super) fn is_startup_approved_enabled() -> bool {
        true
    }

    pub(super) fn install_admin_startup() -> Result<(), String> {
        Err("tâche planifiée disponible uniquement sous Windows".to_string())
    }

    pub(super) fn remove_admin_startup() -> Result<(), String> {
        Ok(())
    }

    pub(super) fn wait_for_process_exit(_pid: u32, _timeout: std::time::Duration) -> bool {
        true
    }

    pub(super) fn trim_working_set() {}
}

pub use imp::PlatformHandle;
#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn own_process_integrity_level_is_readable() {
        let level =
            super::imp::integrity_level(0).expect("niveau d'intégrité du processus courant");
        assert!(level >= 0x1000, "niveau inattendu : {level:#x}");
    }

    #[test]
    fn colorref_uses_win32_bgr_order() {
        assert_eq!(super::colorref((0x0b, 0x10, 0x18)), 0x0018_100b);
        assert_eq!(super::colorref((0x4f, 0xd1, 0xe8)), 0x00e8_d14f);
    }

    #[test]
    fn startup_approved_first_byte_parsing() {
        assert!(super::parse_startup_approved_bytes(None));
        assert!(super::parse_startup_approved_bytes(Some(&[])));
        assert!(super::parse_startup_approved_bytes(Some(&[0x02, 0, 0, 0])));
        assert!(super::parse_startup_approved_bytes(Some(&[0x06, 0, 0, 0])));
        assert!(!super::parse_startup_approved_bytes(Some(&[0x01, 0, 0, 0])));
        assert!(!super::parse_startup_approved_bytes(Some(&[0x03, 0, 0, 0])));
    }

    #[test]
    fn admin_task_xml_escapes_and_sets_highest_run_level() {
        let xml = super::build_admin_task_xml(
            r#"C:\Program Files\A & B\DFWGHub.exe"#,
            r#"C:\Program Files\A & B"#,
            Some(r#"PC\noah<test>"#),
            Some("--autostart --minimized"),
        );
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<Command>C:\\Program Files\\A &amp; B\\DFWGHub.exe</Command>"));
        assert!(xml.contains("<Arguments>--autostart --minimized</Arguments>"));
        assert!(xml.contains("<Priority>4</Priority>"));
        assert!(xml.contains("<WorkingDirectory>C:\\Program Files\\A &amp; B</WorkingDirectory>"));
        assert!(xml.contains("<UserId>PC\\noah&lt;test&gt;</UserId>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));

        let no_user = super::build_admin_task_xml(r#"C:\DFWGHub.exe"#, r#"C:\"#, None, None);
        assert!(!no_user.contains("<UserId>"));
        assert!(!no_user.contains("<Arguments>"));
    }
}

