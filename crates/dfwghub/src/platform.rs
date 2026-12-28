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
    imp::run_steps(steps)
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
pub fn send_mouse_button(button: MouseButton, down: bool) {
    imp::send_mouse_button(button, down)
}

/// Réémet un cran de molette horizontale (delta en unités WHEEL_DELTA, ±120).
pub fn send_horizontal_wheel(delta: i32) {
    imp::send_horizontal_wheel(delta)
}

/// Appuie (`down`) ou relâche une touche avec ses modificateurs (Ctrl, Alt,
/// Maj, Win) via SendInput. Utilisé par le moteur pour les liaisons « touche »
/// des boutons pilotés par l'espion.
pub fn send_chord(vk: u16, ctrl: bool, alt: bool, shift: bool, win: bool, down: bool) {
    imp::send_chord(vk, ctrl, alt, shift, win, down)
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

    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
        KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOUSEINPUT, MOUSEEVENTF_HWHEEL,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
        SetWindowsHookExW, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_MBUTTONDOWN, WM_MBUTTONUP,
        WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    use crate::engine::{Command, HostAction, RoutingState, SharedState};
    use crate::model::{char_to_vk, key_to_vk, Binding, MacroStep};
    use crate::slots::hid_button_slot;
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

    /// Exécute les étapes d'une macro de façon séquentielle.
    pub(super) fn run_steps(steps: &[MacroStep]) -> Result<(), String> {
        for step in steps {
            match step {
                MacroStep::Tap { key, hold_ms } => {
                    let vk = key_to_vk(key).ok_or_else(|| format!("touche inconnue : « {key} »"))?;
                    send_vk(vk, false);
                    thread::sleep(Duration::from_millis((*hold_ms).clamp(1, 5_000) as u64));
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
                    thread::sleep(Duration::from_millis((*ms).min(600_000) as u64));
                }
                MacroStep::Text { text, hold_ms } => {
                    let hold = (*hold_ms).clamp(1, 5_000) as u64;
                    for ch in text.chars() {
                        let Some((vk, needs_shift)) = char_to_vk(ch) else {
                            continue;
                        };
                        if needs_shift {
                            send_vk(VK_SHIFT, false);
                        }
                        send_vk(vk, false);
                        thread::sleep(Duration::from_millis(hold));
                        send_vk(vk, true);
                        if needs_shift {
                            send_vk(VK_SHIFT, true);
                        }
                        thread::sleep(Duration::from_millis(4));
                    }
                }
            }
        }
        Ok(())
    }

    /// Envoie un événement souris brut (bouton ou molette horizontale).
    fn send_mouse(flags: u32, data: u32) {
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
        unsafe {
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
    }

    pub(super) fn send_mouse_button(button: MouseButton, down: bool) {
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
        send_mouse(flags, data);
    }

    pub(super) fn send_horizontal_wheel(delta: i32) {
        send_mouse(MOUSEEVENTF_HWHEEL, delta as u32);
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
        // Remap universel : en mode hôte avec mappage personnalisé, les canaux
        // clic molette / X1 / X2 transportent respectivement G9 / G8 / G7.
        let host_remap = HOOK_CTX.get().is_some_and(|ctx| {
            ctx.routing
                .read()
                .map(|routing| routing.enabled && routing.host_remap)
                .unwrap_or(false)
        });
        if host_remap {
            let event = match message {
                WM_XBUTTONDOWN | WM_XBUTTONUP => {
                    let button = (info.mouseData >> 16) & 0xFFFF;
                    // X1 = bouton HID 4, X2 = bouton HID 5.
                    let channel = if button == 1 { 4 } else if button == 2 { 5 } else { return pass(code, wparam, lparam) };
                    hid_button_slot(channel).map(|slot| (slot, message == WM_XBUTTONDOWN))
                }
                WM_MBUTTONDOWN | WM_MBUTTONUP => {
                    hid_button_slot(3).map(|slot| (slot, message == WM_MBUTTONDOWN))
                }
                _ => None,
            };
            if let Some((slot, down)) = event {
                if let Some(ctx) = HOOK_CTX.get() {
                    if let Ok(tx) = ctx.tx.lock() {
                        let _ = tx.send(Command::ButtonEvent { slot, down });
                    }
                }
                // Le moteur décide : action configurée, ou clic natif réémis.
                return 1;
            }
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
                            let _ = run_steps(&steps);
                        });
                    }
                }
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
            // Relâchements des macros/actions et cas non gérés : avalés.
            _ => 1,
        }
    }

    fn foreground_exe() -> Option<String> {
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
            full.rsplit(['\\', '/'])
                .next()
                .map(|name| name.to_ascii_lowercase())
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
                let mut last: Option<String> = None;
                loop {
                    if let Some(exe) = foreground_exe() {
                        // Quand notre propre fenêtre a le focus, on conserve le profil courant.
                        if Some(&exe) != own_name.as_ref() && last.as_deref() != Some(exe.as_str()) {
                            if tx.send(Command::ForegroundExe(exe.clone())).is_err() {
                                return;
                            }
                            last = Some(exe);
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

    pub(super) fn run_steps(_steps: &[MacroStep]) -> Result<(), String> {
        Err("exécution de macros disponible uniquement sous Windows".to_string())
    }

    pub(super) fn send_mouse_button(_button: super::MouseButton, _down: bool) {}

    pub(super) fn send_horizontal_wheel(_delta: i32) {}

    pub(super) fn send_chord(_vk: u16, _ctrl: bool, _alt: bool, _shift: bool, _win: bool, _down: bool) {}
}

pub use imp::PlatformHandle;
