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
    HotkeyClearSignal,
    HotkeyNextProfile,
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

/// Encode l'état batterie : -1 inconnu, sinon pourcentage (0-100) avec le bit
/// 0x100 levé quand l'appareil est en charge.
fn encode_battery(percent: Option<u8>, charging: bool) -> i32 {
    match percent {
        Some(percent) => i32::from(percent.min(100)) | if charging { 0x100 } else { 0 },
        None => -1,
    }
}

fn decode_battery(encoded: i32) -> Option<(u8, bool)> {
    if encoded < 0 {
        None
    } else {
        Some(((encoded & 0xFF) as u8, encoded & 0x100 != 0))
    }
}

/// Couleur de la pastille : vert en charge, rouge jusqu'à 15 %, ambre jusqu'à
/// 30 %, bleu au-delà.
fn badge_color(percent: u8, charging: bool) -> [u8; 3] {
    if charging {
        [22, 163, 74]
    } else if percent <= 15 {
        [220, 38, 38]
    } else if percent <= 30 {
        [217, 119, 6]
    } else {
        [37, 99, 235]
    }
}

/// Texte de l'info-bulle de l'icône de notification.
fn battery_tooltip(encoded: i32, remap_enabled: bool) -> String {
    let mut tip = String::from("DFWGHub");
    if let Some((percent, charging)) = decode_battery(encoded) {
        tip.push_str(&format!(" — batterie {percent} %"));
        if charging {
            tip.push_str(" (en charge)");
        }
    }
    tip.push_str(if remap_enabled {
        " — remappings actifs"
    } else {
        " — remappings en pause"
    });
    tip
}

/// Choisit la batterie à afficher sur l'icône : périphérique sélectionné
/// d'abord, sinon premier périphérique qui expose un pourcentage.
pub fn pick_battery(
    snapshots: &[logi_hid::DeviceSnapshot],
    preferred: usize,
) -> Option<(u8, bool)> {
    let battery_of = |snapshot: &logi_hid::DeviceSnapshot| {
        snapshot.battery.as_ref().and_then(|battery| {
            battery
                .percentage
                .map(|percent| (percent, battery.charging))
        })
    };
    snapshots
        .get(preferred)
        .and_then(battery_of)
        .or_else(|| snapshots.iter().find_map(battery_of))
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

/// Vrai si fermer la fenêtre doit laisser DFWGHub dans la zone de
/// notification (icône installée et application en cours d'utilisation).
pub fn should_stay_in_tray() -> bool {
    !is_quitting() && is_active()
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
    use std::sync::atomic::{AtomicI32, AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
        CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET,
        DIB_RGB_COLORS, DT_CENTER, DT_NOCLIP, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject,
        DrawTextW, FW_BOLD, HGDIOBJ, OUT_TT_PRECIS, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, AppendMenuW, ChangeWindowMessageFilterEx,
        CreateIconFromResourceEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
        DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW,
        GetCursorPos, GetMessageW, GetSystemMetrics, HICON, ICONINFO, IDI_APPLICATION, IsIconic,
        KillTimer, LR_DEFAULTCOLOR, LoadIconW, MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW,
        PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON,
        SW_RESTORE, SW_SHOW, SetForegroundWindow, SetMenuDefaultItem, SetTimer, ShowWindow,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE,
        WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
        WM_TIMER, WNDCLASSEXW, WS_OVERLAPPED,
    };

    use super::{
        MAIN_HWND, REMAP_ENABLED, TRAY_HWND, TrayEvent, badge_color, battery_tooltip,
        decode_battery, encode_battery, push_event,
    };

    const TRAY_ICON_ID: u32 = 1;
    const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
    const WM_TRAY_UPDATE: u32 = WM_APP + 2;
    /// Message envoyé par l'installateur / désinstallateur NSIS pour demander
    /// un arrêt propre (la souris est rendue à son firmware avant la sortie).
    /// Valeur contractuelle partagée avec `installer/DFWGHub.nsi` : `0x8003`.
    pub(super) const WM_TRAY_QUIT: u32 = WM_APP + 3;
    /// Message envoyé par une seconde instance lancée (ex. raccourci Bureau)
    /// pour réveiller la fenêtre de l'instance déjà active (`0x8004`).
    pub(super) const WM_TRAY_OPEN: u32 = WM_APP + 4;
    const WM_TRAY_HOTKEYS: u32 = WM_APP + 5;
    const WM_HOTKEY: u32 = 0x0312;
    const HOTKEY_CLEAR_SIGNAL_ID: i32 = 1;
    const HOTKEY_NEXT_PROFILE_ID: i32 = 2;

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: HWND, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
    }

    static HK_CLEAR_SIGNAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static HK_NEXT_PROFILE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn pack_hotkey(hk: Option<(u32, u32)>) -> u64 {
        match hk {
            Some((mods, vk)) => ((mods as u64) << 32) | (vk as u64),
            None => 0,
        }
    }

    fn unpack_hotkey(packed: u64) -> Option<(u32, u32)> {
        if packed == 0 {
            None
        } else {
            Some(((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as u32))
        }
    }

    unsafe fn sync_hotkeys_on_tray_thread(hwnd: HWND) {
        let _ = UnregisterHotKey(hwnd, HOTKEY_CLEAR_SIGNAL_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_NEXT_PROFILE_ID);
        if let Some((mods, vk)) = unpack_hotkey(HK_CLEAR_SIGNAL.load(Ordering::SeqCst)) {
            let _ = RegisterHotKey(hwnd, HOTKEY_CLEAR_SIGNAL_ID, mods, vk);
        }
        if let Some((mods, vk)) = unpack_hotkey(HK_NEXT_PROFILE.load(Ordering::SeqCst)) {
            let _ = RegisterHotKey(hwnd, HOTKEY_NEXT_PROFILE_ID, mods, vk);
        }
    }
    const MENU_OPEN: u32 = 1;
    const MENU_TOGGLE: u32 = 2;
    const MENU_QUIT: u32 = 3;
    const TIMER_RETRY_ICON: usize = 1;
    const ERROR_CLASS_ALREADY_EXISTS: i32 = 1410;

    static ICON_INSTALLED: super::AtomicBool = super::AtomicBool::new(false);

    /// Icône 32x32 au format DIB (BITMAPINFOHEADER + pixels BGRA + masque AND),
    /// embarquée pour rester indépendante de tout fichier externe.
    const TRAY_ICON_DIB: &[u8] = include_bytes!("../assets/tray_icon.bin");

    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    static TRAY_ICON: AtomicIsize = AtomicIsize::new(0);
    /// Batterie encodée (voir `encode_battery`) ; -1 si inconnue.
    static BATTERY: AtomicI32 = AtomicI32::new(-1);
    /// Batterie effectivement dessinée sur l'icône dynamique courante.
    static RENDERED: AtomicI32 = AtomicI32::new(-1);
    /// Icône dynamique (pastille + pourcentage), possédée par le thread de notification.
    static DYNAMIC_ICON: AtomicIsize = AtomicIsize::new(0);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Couverture (0..1) d'un pixel par un carré arrondi (anticrénelage par
    /// distance signée) : pastille lisse à toutes les tailles.
    fn rounded_coverage(px: f32, py: f32, size: f32, radius: f32) -> f32 {
        let half = size / 2.0;
        let qx = (px - half).abs() - (half - radius);
        let qy = (py - half).abs() - (half - radius);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        let inside = qx.max(qy).min(0.0);
        let distance = outside + inside - radius;
        (0.5 - distance).clamp(0.0, 1.0)
    }

    /// Bitmap 32 bits (BGRA, lignes de haut en bas) et pointeur vers ses pixels.
    unsafe fn create_dib(size: i32) -> Option<(*mut core::ffi::c_void, *mut u8)> {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            if !bitmap.is_null() {
                DeleteObject(bitmap as HGDIOBJ);
            }
            None
        } else {
            Some((bitmap, bits as *mut u8))
        }
    }

    /// Pixels BGRA (lignes de haut en bas) d'une pastille arrondie colorée
    /// portant `text` en chiffres blancs, pour un carré de `size` pixels.
    ///
    /// Le texte est d'abord rasterisé par GDI dans un bitmap plus grand, puis
    /// sa boîte d'encre réelle (les pixels effectivement peints, pas la boîte
    /// de ligne de la police qui réserve de la place sous la ligne de base)
    /// est recentrée sur le carré. Le recentrage est sous-pixel (échantillon
    /// bilinéaire) pour que les chiffres restent pile au milieu même quand la
    /// largeur d'encre et la taille de l'icône n'ont pas la même parité.
    pub(super) fn badge_pixels(text: &str, color: [u8; 3], size: i32) -> Option<Vec<u8>> {
        unsafe {
            let pad = (size / 3).max(6);
            let src_size = size + 2 * pad;
            let Some((text_bmp, text_bits)) = create_dib(src_size) else {
                return None;
            };
            let mut pixels = vec![0u8; (size * size * 4) as usize];
            // 1. Pastille : canal alpha calculé par pixel.
            let radius = size as f32 * 0.24;
            for y in 0..size {
                for x in 0..size {
                    let coverage =
                        rounded_coverage(x as f32 + 0.5, y as f32 + 0.5, size as f32, radius);
                    let offset = ((y * size + x) * 4) as usize;
                    pixels[offset] = color[2];
                    pixels[offset + 1] = color[1];
                    pixels[offset + 2] = color[0];
                    pixels[offset + 3] = (coverage * 255.0).round() as u8;
                }
            }

            // 2. Texte : GDI dessine en blanc sur fond noir dans un bitmap à part
            // (le canal alpha du bitmap de texte n'est pas fiable sous GDI).
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                DeleteObject(text_bmp as HGDIOBJ);
                return None;
            }
            let previous_bmp = SelectObject(dc, text_bmp as HGDIOBJ);
            let ratio = if text.len() >= 3 { 0.50 } else { 0.80 };
            let height = -((size as f32 * ratio).round() as i32).max(6);
            let face = wide("Segoe UI");
            let font = CreateFontW(
                height,
                0,
                0,
                0,
                FW_BOLD as i32,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                u32::from(OUT_TT_PRECIS),
                u32::from(CLIP_DEFAULT_PRECIS),
                u32::from(ANTIALIASED_QUALITY),
                0,
                face.as_ptr(),
            );
            let previous_font = if font.is_null() {
                null_mut()
            } else {
                SelectObject(dc, font as HGDIOBJ)
            };
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF); // RGB(255, 255, 255)
            let mut rect = RECT { left: 0, top: 0, right: src_size, bottom: src_size };
            let units: Vec<u16> = text.encode_utf16().collect();
            DrawTextW(
                dc,
                units.as_ptr(),
                units.len() as i32,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
            );
            SelectObject(dc, previous_font);
            SelectObject(dc, previous_bmp);
            DeleteDC(dc);
            if !font.is_null() {
                DeleteObject(font as HGDIOBJ);
            }

            // 3. Couverture du texte (0..1) et boîte d'encre réelle.
            let src_area = (src_size * src_size) as usize;
            let mut coverage = vec![0f32; src_area];
            // Seuil d'encre : ignore le voile d'anticrénelage quasi transparent.
            const INK: f32 = 0.06;
            let (mut left, mut top, mut right, mut bottom) = (src_size, src_size, -1, -1);
            for y in 0..src_size {
                for x in 0..src_size {
                    let index = (y * src_size + x) as usize;
                    let offset = index * 4;
                    let r = *text_bits.add(offset);
                    let g = *text_bits.add(offset + 1);
                    let b = *text_bits.add(offset + 2);
                    let value = r.max(g).max(b) as f32 / 255.0;
                    coverage[index] = value;
                    if value > INK {
                        left = left.min(x);
                        right = right.max(x);
                        top = top.min(y);
                        bottom = bottom.max(y);
                    }
                }
            }
            DeleteObject(text_bmp as HGDIOBJ);
            if right < left || bottom < top {
                // Aucun pixel de texte (police indisponible ?) : pastille seule.
                return Some(pixels);
            }

            // Origine source pour que le centre de la boîte d'encre coïncide
            // avec le centre de la pastille.
            let center_x = (left + right + 1) as f32 / 2.0;
            let center_y = (top + bottom + 1) as f32 / 2.0;
            let origin_x = center_x - size as f32 / 2.0;
            let origin_y = center_y - size as f32 / 2.0;

            // 4. Composition « texte blanc par-dessus la pastille » (source-over),
            // avec rééchantillonnage bilinéaire pour le recentrage sous-pixel.
            let sample = |x: f32, y: f32| -> f32 {
                // Coordonnées en unités de pixels source (pixel i = [i, i+1]).
                let fx = x - 0.5;
                let fy = y - 0.5;
                let x0 = fx.floor() as i32;
                let y0 = fy.floor() as i32;
                let tx = fx - x0 as f32;
                let ty = fy - y0 as f32;
                let at = |ix: i32, iy: i32| -> f32 {
                    if ix < 0 || iy < 0 || ix >= src_size || iy >= src_size {
                        0.0
                    } else {
                        coverage[(iy * src_size + ix) as usize]
                    }
                };
                let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
                let bottom = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
                top * (1.0 - ty) + bottom * ty
            };
            for y in 0..size {
                for x in 0..size {
                    let t = sample(origin_x + x as f32 + 0.5, origin_y + y as f32 + 0.5);
                    if t <= 0.0 {
                        continue;
                    }
                    let offset = ((y * size + x) * 4) as usize;
                    let a = pixels[offset + 3] as f32 / 255.0;
                    let out_a = t + a * (1.0 - t);
                    if out_a <= 0.0 {
                        continue;
                    }
                    for channel in 0..3 {
                        let base = pixels[offset + channel] as f32;
                        let mixed =
                            ((255.0 * t + base * a * (1.0 - t)) / out_a).clamp(0.0, 255.0);
                        pixels[offset + channel] = mixed.round() as u8;
                    }
                    pixels[offset + 3] =
                        (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
            Some(pixels)
        }
    }

    /// Dessine une pastille arrondie colorée portant le pourcentage en chiffres
    /// blancs, à la taille d'icône de la zone de notification (16 à 64 px).
    pub(super) fn render_badge_icon(text: &str, color: [u8; 3]) -> Option<HICON> {
        unsafe {
            let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 64);
            let pixels = badge_pixels(text, color, size)?;
            let (badge_bmp, badge_bits) = create_dib(size)?;
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), badge_bits, pixels.len());

            // Icône : bitmap couleur + masque AND vide (le canal alpha suffit).
            let mask = CreateBitmap(size, size, 1, 1, null());
            if mask.is_null() {
                DeleteObject(badge_bmp as HGDIOBJ);
                return None;
            }
            let icon_info = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: badge_bmp,
            };
            let icon = CreateIconIndirect(&icon_info);
            DeleteObject(mask as HGDIOBJ);
            DeleteObject(badge_bmp as HGDIOBJ);
            if icon.is_null() {
                None
            } else {
                Some(icon)
            }
        }
    }
    /// Icône à afficher maintenant : pastille de batterie si un pourcentage est
    /// connu, sinon l'icône de base. Le thread de notification est le seul à
    /// créer et détruire l'icône dynamique.
    fn current_icon() -> HICON {
        let battery = BATTERY.load(Ordering::SeqCst);
        if battery == RENDERED.load(Ordering::SeqCst) {
            let dynamic = DYNAMIC_ICON.load(Ordering::SeqCst);
            return if dynamic != 0 { dynamic as HICON } else { tray_icon() };
        }
        let previous = DYNAMIC_ICON.swap(0, Ordering::SeqCst) as HICON;
        let mut icon: HICON = null_mut();
        if let Some((percent, charging)) = decode_battery(battery) {
            icon = render_badge_icon(&percent.to_string(), badge_color(percent, charging))
                .unwrap_or(null_mut());
        }
        if !previous.is_null() {
            unsafe {
                DestroyIcon(previous);
            }
        }
        if icon.is_null() {
            RENDERED.store(-1, Ordering::SeqCst);
            return tray_icon();
        }
        DYNAMIC_ICON.store(icon as isize, Ordering::SeqCst);
        RENDERED.store(battery, Ordering::SeqCst);
        icon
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
        let text = battery_tooltip(
            BATTERY.load(Ordering::SeqCst),
            REMAP_ENABLED.load(Ordering::SeqCst),
        );
        for (slot, unit) in data.szTip.iter_mut().take(127).zip(text.encode_utf16()) {
            *slot = unit;
        }
        data
    }

    fn add_icon(hwnd: HWND) -> bool {
        unsafe {
            let data = notify_data(hwnd, current_icon());
            Shell_NotifyIconW(NIM_ADD, &data) != 0
        }
    }

    fn update_icon(hwnd: HWND) {
        unsafe {
            let data = notify_data(hwnd, current_icon());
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
                if ICON_INSTALLED.load(Ordering::SeqCst) {
                    update_icon(hwnd);
                } else if add_icon(hwnd) {
                    ICON_INSTALLED.store(true, Ordering::SeqCst);
                    KillTimer(hwnd, TIMER_RETRY_ICON);
                }
                0
            }
            WM_TIMER => {
                if wparam == TIMER_RETRY_ICON && add_icon(hwnd) {
                    ICON_INSTALLED.store(true, Ordering::SeqCst);
                    KillTimer(hwnd, TIMER_RETRY_ICON);
                }
                0
            }
            WM_TRAY_QUIT => {
                push_event(TrayEvent::Quit);
                0
            }
            WM_TRAY_OPEN => {
                open_from_tray();
                0
            }
            WM_TRAY_HOTKEYS => {
                sync_hotkeys_on_tray_thread(hwnd);
                0
            }
            WM_HOTKEY => {
                match wparam as i32 {
                    HOTKEY_CLEAR_SIGNAL_ID => push_event(TrayEvent::HotkeyClearSignal),
                    HOTKEY_NEXT_PROFILE_ID => push_event(TrayEvent::HotkeyNextProfile),
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                let _ = UnregisterHotKey(hwnd, HOTKEY_CLEAR_SIGNAL_ID);
                let _ = UnregisterHotKey(hwnd, HOTKEY_NEXT_PROFILE_ID);
                KillTimer(hwnd, TIMER_RETRY_ICON);
                ICON_INSTALLED.store(false, Ordering::SeqCst);
                remove_icon(hwnd);
                PostQuitMessage(0);
                0
            }
            _ => {
                let taskbar = TASKBAR_CREATED.load(Ordering::SeqCst);
                if taskbar != 0 && msg == taskbar {
                    // L'explorateur a redémarré : on réinstalle l'icône.
                    if add_icon(hwnd) {
                        ICON_INSTALLED.store(true, Ordering::SeqCst);
                        KillTimer(hwnd, TIMER_RETRY_ICON);
                    }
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

            // Autorise une demande d'arrêt propre ou de réveil depuis un processus
            // non élevé même quand DFWGHub tourne en administrateur (UIPI).
            ChangeWindowMessageFilterEx(hwnd, WM_TRAY_QUIT, MSGFLT_ALLOW, null_mut());
            ChangeWindowMessageFilterEx(hwnd, WM_TRAY_OPEN, MSGFLT_ALLOW, null_mut());

            if add_icon(hwnd) {
                ICON_INSTALLED.store(true, Ordering::SeqCst);
            } else {
                // Au démarrage très tôt de la session Windows, `explorer.exe`
                // n'est pas toujours prêt : on réessaie sans bloquer le lancement.
                ICON_INSTALLED.store(false, Ordering::SeqCst);
                SetTimer(hwnd, TIMER_RETRY_ICON, 1000, None);
            }

            let taskbar = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            TASKBAR_CREATED.store(taskbar, Ordering::SeqCst);
            TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);
            sync_hotkeys_on_tray_thread(hwnd);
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

    /// Met à jour la batterie affichée sur l'icône (pastille + pourcentage) et
    /// dans l'info-bulle. Sans effet si l'état n'a pas changé.
    pub fn set_battery(percent: Option<u8>, charging: bool) {
        let encoded = encode_battery(percent, charging);
        if BATTERY.swap(encoded, Ordering::SeqCst) == encoded {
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

    /// Vrai si une instance de DFWGHub tourne déjà (sans la réveiller).
    pub fn is_instance_running() -> bool {
        let class_name = wide("dfwghub-tray-window");
        unsafe { !FindWindowW(class_name.as_ptr(), null()).is_null() }
    }

    /// Réveille une instance déjà en cours d'exécution via `WM_TRAY_OPEN`.
    pub fn focus_existing_instance() -> bool {
        let class_name = wide("dfwghub-tray-window");
        unsafe {
            let hwnd = FindWindowW(class_name.as_ptr(), null());
            if hwnd.is_null() {
                return false;
            }
            let _ = AllowSetForegroundWindow(u32::MAX);
            PostMessageW(hwnd, WM_TRAY_OPEN, 0, 0) != 0
        }
    }

    /// Enregistre ou retire les raccourcis clavier globaux sur le thread de notification.
    pub fn set_hotkeys(clear_sig: Option<(u32, u32)>, next_prof: Option<(u32, u32)>) {
        let p_clear = pack_hotkey(clear_sig);
        let p_next = pack_hotkey(next_prof);
        let changed = HK_CLEAR_SIGNAL.swap(p_clear, Ordering::SeqCst) != p_clear
            || HK_NEXT_PROFILE.swap(p_next, Ordering::SeqCst) != p_next;
        if !changed {
            return;
        }
        let hwnd = TRAY_HWND.load(Ordering::SeqCst) as HWND;
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_TRAY_HOTKEYS, 0, 0);
            }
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

    pub fn set_battery(_percent: Option<u8>, _charging: bool) {}

    pub fn hwnd_of(_window: &Window) -> isize {
        0
    }

    pub fn show_main_window() {}

    pub fn is_instance_running() -> bool {
        false
    }

    pub fn focus_existing_instance() -> bool {
        false
    }

    pub fn set_hotkeys(_clear_sig: Option<(u32, u32)>, _next_prof: Option<(u32, u32)>) {}

    pub fn close_tray_window() {
        QUITTING.store(true, Ordering::SeqCst);
    }
}

pub use imp::{
    focus_existing_instance, hwnd_of, is_instance_running, set_battery, set_hotkeys, set_state,
    show_main_window, start,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_is_not_used_when_no_icon_is_installed() {
        // Sans icône active (cas des tests), fermer la fenêtre quitte le processus.
        assert!(!is_active());
        assert!(!should_stay_in_tray());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn tray_quit_message_matches_installer_contract() {
        assert_eq!(imp::WM_TRAY_QUIT, 0x8003);
        assert_eq!(imp::WM_TRAY_OPEN, 0x8004);
    }

    #[test]
    fn battery_encoding_round_trips() {
        assert_eq!(decode_battery(encode_battery(None, false)), None);
        assert_eq!(decode_battery(encode_battery(None, true)), None);
        assert_eq!(decode_battery(encode_battery(Some(44), false)), Some((44, false)));
        assert_eq!(decode_battery(encode_battery(Some(44), true)), Some((44, true)));
        assert_eq!(decode_battery(encode_battery(Some(100), true)), Some((100, true)));
        assert_eq!(decode_battery(encode_battery(Some(250), false)), Some((100, false)));
        // Le bit « en charge » ne déborde jamais sur le pourcentage.
        assert_ne!(encode_battery(Some(44), false), encode_battery(Some(44), true));
    }

    #[test]
    fn badge_colors_follow_battery_level() {
        assert_eq!(badge_color(80, false), [37, 99, 235]);
        assert_eq!(badge_color(44, true), [22, 163, 74], "en charge : vert");
        assert_eq!(badge_color(30, false), [217, 119, 6]);
        assert_eq!(badge_color(16, false), [217, 119, 6]);
        assert_eq!(badge_color(15, false), [220, 38, 38]);
        assert_eq!(badge_color(5, true), [22, 163, 74]);
    }

    #[test]
    fn tooltip_shows_battery_and_remap_state() {
        assert_eq!(
            battery_tooltip(-1, true),
            "DFWGHub — remappings actifs"
        );
        assert_eq!(
            battery_tooltip(encode_battery(Some(44), false), false),
            "DFWGHub — batterie 44 % — remappings en pause"
        );
        assert_eq!(
            battery_tooltip(encode_battery(Some(7), true), true),
            "DFWGHub — batterie 7 % (en charge) — remappings actifs"
        );
    }

    #[test]
    fn pick_battery_prefers_selected_device_then_first_available() {
        let mut with_battery = logi_hid::mock::simulated_device().snapshot();
        assert_eq!(pick_battery(&[], 0), None);
        assert_eq!(pick_battery(std::slice::from_ref(&with_battery), 0), Some((76, false)));
        assert_eq!(pick_battery(std::slice::from_ref(&with_battery), 3), Some((76, false)));
        let mut without = with_battery.clone();
        without.battery = None;
        with_battery.battery.as_mut().unwrap().percentage = Some(55);
        with_battery.battery.as_mut().unwrap().charging = true;
        // Le périphérique préféré sans batterie cède la place au suivant.
        assert_eq!(
            pick_battery(&[without.clone(), with_battery.clone()], 0),
            Some((55, true))
        );
        // Le périphérique préféré avec batterie est prioritaire.
        assert_eq!(
            pick_battery(&[with_battery, without], 0),
            Some((55, true))
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn badge_pixels_have_rounded_corners_and_white_digits() {
        let color = badge_color(44, false);
        for text in ["7", "44", "100"] {
            let size = 32;
            let pixels = imp::badge_pixels(text, color, size).expect("pixels dessinés");
            assert_eq!(pixels.len(), (size * size * 4) as usize);
            // Coins transparents : la pastille est bien arrondie.
            assert_eq!(pixels[3], 0, "coin haut gauche transparent");
            let corner = ((size - 1) * size + (size - 1)) as usize * 4;
            assert_eq!(pixels[corner + 3], 0, "coin bas droit transparent");
            // Centre opaque.
            let center = ((size / 2) * size + size / 2) as usize * 4;
            assert!(pixels[center + 3] > 200, "centre opaque");
            // Les chiffres blancs éclaircissent fortement des pixels (rouge et
            // vert élevés, alors que la pastille bleue est sombre en rouge).
            let bright_white = (0..(size * size) as usize)
                .filter(|index| {
                    let offset = index * 4;
                    pixels[offset + 2] > 170 && pixels[offset + 1] > 170 && pixels[offset + 3] > 200
                })
                .count();
            assert!(bright_white > 8, "texte blanc visible pour « {text} » ({bright_white} px)");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn digits_are_centered_in_the_badge() {
        // La boîte d'encre des chiffres (pixels éclaircis par le texte blanc)
        // doit laisser des marges gauches/droites et hautes/basses égales à un
        // pixel près, pour 1, 2 et 3 chiffres et toutes les tailles d'icône.
        let color = badge_color(44, false);
        for size in [16i32, 20, 24, 32, 48] {
            for text in ["7", "44", "100"] {
                let pixels = imp::badge_pixels(text, color, size).expect("pixels dessinés");
                let coverage = |x: i32, y: i32| -> f32 {
                    let offset = ((y * size + x) * 4) as usize;
                    let r = pixels[offset + 2] as f32;
                    let base = color[0] as f32;
                    ((r - base) / (255.0 - base)).clamp(0.0, 1.0)
                };
                let (mut left, mut top, mut right, mut bottom) = (size, size, -1, -1);
                for y in 0..size {
                    for x in 0..size {
                        if coverage(x, y) > 0.15 {
                            left = left.min(x);
                            right = right.max(x);
                            top = top.min(y);
                            bottom = bottom.max(y);
                        }
                    }
                }
                assert!(right >= left, "texte visible pour « {text} » à {size} px");
                let left_margin = left;
                let right_margin = size - 1 - right;
                let top_margin = top;
                let bottom_margin = size - 1 - bottom;
                assert!(
                    (left_margin - right_margin).abs() <= 1
                        && (top_margin - bottom_margin).abs() <= 1,
                    "« {text} » à {size} px non centré : marges G/D {left_margin}/{right_margin}, H/B {top_margin}/{bottom_margin}"
                );
            }
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "outil de contrôle visuel : écrit des aperçus bruts dans %TEMP%\\opencode\\tray-preview"]
    fn dump_badge_previews() {
        let dir = std::env::temp_dir().join("opencode").join("tray-preview");
        std::fs::create_dir_all(&dir).unwrap();
        for (label, percent, charging) in [("44", 44u8, false), ("7", 7, false), ("25", 25, false), ("100", 100, true)] {
            for size in [16i32, 24, 32] {
                let pixels = imp::badge_pixels(label, badge_color(percent, charging), size).unwrap();
                std::fs::write(dir.join(format!("badge-{label}-{size}.bgra")), &pixels).unwrap();
            }
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn badge_icon_is_rendered_for_every_digit_count() {
        // Garde-fou de rendu réel (GDI) : une icône non nulle pour 1, 2 et 3 chiffres.
        for text in ["7", "44", "100"] {
            let icon = imp::render_badge_icon(text, badge_color(44, false))
                .expect("icône de batterie dessinée");
            assert!(!icon.is_null());
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
            }
        }
    }
}
