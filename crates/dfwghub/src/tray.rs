//! Icône de notification Windows (zone de notification) et menu contextuel.
//!
//! Un thread dédié héberge une fenêtre cachée qui reçoit les clics sur l'icône
//! et affiche le menu Ouvrir / Pause des remappings / Quitter. Les événements
//! sont transmis à l'interface GPUI via une file consultée par son minuteur.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    ToggleRemap,
    Quit,
}

static EVENTS: Mutex<VecDeque<TrayEvent>> = Mutex::new(VecDeque::new());
static REMAP_ENABLED: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);

fn push_event(event: TrayEvent) {
    if let Ok(mut queue) = EVENTS.lock() {
        queue.push_back(event);
    }
}

/// Dépile le prochain événement demandé depuis l'icône de notification.
pub fn next_event() -> Option<TrayEvent> {
    EVENTS.lock().ok().and_then(|mut queue| queue.pop_front())
}

pub fn is_quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

/// Vrai si l'icône de notification est installée et que l'application n'est pas en train de quitter.
pub fn is_active() -> bool {
    TRAY_HWND.load(Ordering::SeqCst) != 0 && !QUITTING.load(Ordering::SeqCst)
}

/// Mémorise la fenêtre principale pour que l'icône puisse l'afficher ou la masquer.
pub fn set_main_window(hwnd: isize) {
    MAIN_HWND.store(hwnd, Ordering::SeqCst);
}

/// Fermeture demandée par l'utilisateur : masquer dans la zone de notification,
/// sauf si l'application quitte realmente ou si l'icône n'est pas disponible.
pub fn handle_close_request() -> bool {
    if is_quitting() || !is_active() {
        return true;
    }
    hide_main_window();
    false
}

/// Quitte réellement : retire l'icône et ferme la fenêtre de notification.
pub fn begin_quit() {
    QUITTING.store(true, Ordering::SeqCst);
    imp::close_tray_window();
}

#[cfg(target_os = "windows")]
mod imp {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, IsIconic,
        LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
        RegisterWindowMessageW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow,
        SetMenuDefaultItem, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
        TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW, WS_OVERLAPPED, IDI_APPLICATION,
        LR_DEFAULTCOLOR,
    };

    use super::{MAIN_HWND, REMAP_ENABLED, TRAY_HWND, TrayEvent, push_event};

    const TRAY_ICON_ID: u32 = 1;
    const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
    const WM_TRAY_UPDATE: u32 = WM_APP + 2;
    const MENU_OPEN: u32 = 1;
    const MENU_TOGGLE: u32 = 2;
    const MENU_QUIT: u32 = 3;
    const ERROR_CLASS_ALREADY_EXISTS: i32 = 1410;

    /// Icône 32x32 au format DIB (BITMAPINFOHEADER + pixels BGRA + masque AND),
    /// embarquée pour rester indépendante de tout fichier externe.
    const TRAY_ICON_DIB: &[u8] = include_bytes!("../assets/tray_icon.bin");

    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    static TRAY_ICON: AtomicIsize = AtomicIsize::new(0);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn tray_tip() -> &'static str {
        if REMAP_ENABLED.load(Ordering::SeqCst) {
            "DFWGHub — remappings actifs"
        } else {
            "DFWGHub — remappings en pause"
        }
    }

    /// Icône de l'application (créée une seule fois, partagée par le thread).
    fn tray_icon() -> HICON {
        let cached = TRAY_ICON.load(Ordering::SeqCst);
        if cached != 0 {
            return cached as HICON;
        }
        let icon = unsafe {
            let custom = CreateIconFromResourceEx(
                TRAY_ICON_DIB.as_ptr(),
                TRAY_ICON_DIB.len() as u32,
                1,
                0x0003_0000,
                32,
                32,
                LR_DEFAULTCOLOR,
            );
            if custom.is_null() {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                custom
            }
        };
        TRAY_ICON.store(icon as isize, Ordering::SeqCst);
        icon
    }

    unsafe fn notify_data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ICON_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY_CALLBACK;
        data.hIcon = icon;
        let tip = tray_tip().encode_utf16();
        for (slot, unit) in data.szTip.iter_mut().take(127).zip(tip) {
            *slot = unit;
        }
        data
    }

    fn add_icon(hwnd: HWND) -> bool {
        unsafe {
            let data = notify_data(hwnd, tray_icon());
            Shell_NotifyIconW(NIM_ADD, &data) != 0
        }
    }

    fn update_icon(hwnd: HWND) {
        unsafe {
            let data = notify_data(hwnd, tray_icon());
            if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                // L'icône a pu disparaître (redémarrage de l'explorateur) : on la recrée.
                Shell_NotifyIconW(NIM_ADD, &data);
            }
        }
    }

    fn remove_icon(hwnd: HWND) {
        unsafe {
            let data = notify_data(hwnd, tray_icon());
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }

    /// Affiche le menu contextuel près du curseur. Le thread de notification est
    /// encore dans le contexte du clic : c'est le bon moment pour rendre la main
    /// à la fenêtre principale.
    unsafe fn show_menu(hwnd: HWND) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let open = wide("Ouvrir DFWGHub");
        let toggle = wide(if REMAP_ENABLED.load(Ordering::SeqCst) {
            "Mettre les remappings en pause"
        } else {
            "Reprendre les remappings"
        });
        let quit = wide("Quitter");
        AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, open.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_TOGGLE as usize, toggle.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, quit.as_ptr());
        SetMenuDefaultItem(menu, MENU_OPEN, 0);

        let mut point: POINT = zeroed();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        // Correctif documenté : évite que le menu reste bloqué au second clic.
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        match command as u32 {
            MENU_OPEN => open_from_tray(),
            MENU_TOGGLE => push_event(TrayEvent::ToggleRemap),
            MENU_QUIT => push_event(TrayEvent::Quit),
            _ => {}
        }
    }

    fn open_from_tray() {
        show_main_window();
        push_event(TrayEvent::Open);
    }

    unsafe extern "system" fn tray_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAY_CALLBACK => {
                let event = (lparam as u32) & 0xFFFF;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => open_from_tray(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_TRAY_UPDATE => {
                update_icon(hwnd);
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                remove_icon(hwnd);
                PostQuitMessage(0);
                0
            }
            _ => {
                let taskbar = TASKBAR_CREATED.load(Ordering::SeqCst);
                if taskbar != 0 && msg == taskbar {
                    // L'explorateur a redémarré : on réinstalle l'icône.
                    add_icon(hwnd);
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }

    fn tray_thread(reply: mpsc::Sender<Result<(), String>>) {
        unsafe {
            let hinstance = GetModuleHandleW(null());
            let class_name = wide("dfwghub-tray-window");
            let window_class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(tray_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            let atom = RegisterClassExW(&window_class);
            if atom == 0
                && std::io::Error::last_os_error().raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS)
            {
                let err = std::io::Error::last_os_error();
                let _ = reply.send(Err(format!("enregistrement de la classe de notification : {err}")));
                return;
            }

            let title = wide("DFWGHub — notification");
            let hwnd: HWND = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            );
            if hwnd.is_null() {
                let err = std::io::Error::last_os_error();
                let _ = reply.send(Err(format!("création de la fenêtre de notification : {err}")));
                return;
            }

            if !add_icon(hwnd) {
                let _ = reply.send(Err(
                    "ajout de l'icône dans la zone de notification impossible".to_string(),
                ));
                DestroyWindow(hwnd);
                return;
            }

            let taskbar = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            TASKBAR_CREATED.store(taskbar, Ordering::SeqCst);
            TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);
            let _ = reply.send(Ok(()));

            let mut message: MSG = zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            TRAY_HWND.store(0, Ordering::SeqCst);
        }
    }

    /// Installe l'icône de notification et démarre son thread. Bloque jusqu'à ce
    /// que l'icône soit effectivement présente dans la zone de notification.
    pub fn start(remapping_enabled: bool) -> Result<(), String> {
        REMAP_ENABLED.store(remapping_enabled, Ordering::SeqCst);
        if TRAY_HWND.load(Ordering::SeqCst) != 0 {
            return Ok(());
        }
        let (reply, answer) = mpsc::channel::<Result<(), String>>();
        thread::Builder::new()
            .name("dfwghub-tray".to_string())
            .spawn(move || tray_thread(reply))
            .map_err(|err| format!("démarrage du thread de notification : {err}"))?;
        match answer.recv_timeout(Duration::from_secs(5)) {
            Ok(result) => result,
            Err(_) => Err("l'icône de notification n'a pas répondu à temps".to_string()),
        }
    }

    /// Met à jour l'info-bulle (remappings actifs ou en pause).
    pub fn set_state(remapping_enabled: bool) {
        if REMAP_ENABLED.swap(remapping_enabled, Ordering::SeqCst) == remapping_enabled {
            return;
        }
        let hwnd = TRAY_HWND.load(Ordering::SeqCst) as HWND;
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_TRAY_UPDATE, 0, 0);
            }
        }
    }

    /// Extrait le HWND natif de la fenêtre GPUI.
    pub fn hwnd_of(window: &Window) -> isize {
        // Attention : Window possède aussi une méthode inhérente window_handle()
        // (identifiant GPUI) ; il faut passer explicitement par le trait.
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => 0,
        }
    }

    pub fn hide_main_window() {
        let hwnd = MAIN_HWND.load(Ordering::SeqCst) as HWND;
        if !hwnd.is_null() {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn show_main_window() {
        let hwnd = MAIN_HWND.load(Ordering::SeqCst) as HWND;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }

    /// Demande au thread de notification de retirer l'icône et de s'arrêter.
    pub fn close_tray_window() {
        let hwnd = TRAY_HWND.load(Ordering::SeqCst) as HWND;
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::sync::atomic::Ordering;

    use gpui::Window;

    use super::QUITTING;

    pub fn start(_remapping_enabled: bool) -> Result<(), String> {
        Err("la zone de notification n'est prise en charge que sous Windows".to_string())
    }

    pub fn set_state(_remapping_enabled: bool) {}

    pub fn hwnd_of(_window: &Window) -> isize {
        0
    }

    pub fn hide_main_window() {}

    pub fn show_main_window() {}

    pub fn close_tray_window() {
        QUITTING.store(true, Ordering::SeqCst);
    }
}

pub use imp::{hide_main_window, hwnd_of, set_state, show_main_window, start};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_request_quits_when_no_tray_is_installed() {
        // Sans icône active (cas des tests), la fermeture doit quitter normalement.
        assert!(!is_active());
        assert!(handle_close_request());
    }
}
