//! Moteur RGB temps réel (animations logicielles 8 LEDs, échantillonneur
//! d'écran, visualiseur audio) et intégration Windows Dynamic Lighting.

use crate::model::{RgbAnimationKind, RgbSignal, SignalEffect};

/// Applique un pourcentage de luminosité (0..=100) à une couleur RGB.
pub fn apply_brightness(color: [u8; 3], brightness: u8) -> [u8; 3] {
    let scale = brightness.min(100) as u32;
    [
        ((color[0] as u32 * scale + 50) / 100) as u8,
        ((color[1] as u32 * scale + 50) / 100) as u8,
        ((color[2] as u32 * scale + 50) / 100) as u8,
    ]
}

/// Convertit une période (1000..=15000 ms, plus court = plus rapide) en vitesse (1..=100 %).
pub fn speed_pct_from_period(period_ms: u16) -> u8 {
    let clamped = period_ms.clamp(1000, 15_000) as f32;
    let t = (15_000.0 - clamped) / 14_000.0;
    (1.0 + t * 99.0).round().clamp(1.0, 100.0) as u8
}

/// Convertit un pourcentage de vitesse (1..=100 %) en période (15000..=1000 ms).
pub fn period_ms_from_speed_pct(pct: u8) -> u16 {
    let clamped = pct.clamp(1, 100) as f32;
    let t = (clamped - 1.0) / 99.0;
    (15_000.0 - t * 14_000.0).round().clamp(1000.0, 15_000.0) as u16
}

/// Mélange linéaire entre deux couleurs RGB (`t` dans 0..=1).
pub fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round().clamp(0.0, 255.0) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round().clamp(0.0, 255.0) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Lisse une trame 8 LEDs vers `target` avec le facteur `alpha` (0..=1).
pub fn blend_leds(prev: [[u8; 3]; 8], target: [[u8; 3]; 8], alpha: f32) -> [[u8; 3]; 8] {
    let mut out = [[0u8; 3]; 8];
    for i in 0..8 {
        out[i] = lerp_rgb(prev[i], target[i], alpha);
    }
    out
}

/// Convertit HSV (`h` en 0..1, `s` et `v` en 0..=1) vers RGB.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let sector = h.floor() as u32 % 6;
    let f = h - h.floor();
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Calcule une trame 8 LEDs pour une animation logicielle.
pub fn render_animation_frame(
    kind: RgbAnimationKind,
    t_secs: f32,
    period_ms: u16,
    color1: [u8; 3],
    color2: [u8; 3],
    brightness: u8,
) -> [[u8; 3]; 8] {
    let period = (period_ms.clamp(1000, 15_000) as f32) / 1000.0;
    let phase = (t_secs / period).rem_euclid(1.0);
    let tau = std::f32::consts::TAU;
    let mut out = [[0u8; 3]; 8];
    for (i, slot) in out.iter_mut().enumerate() {
        let pos = i as f32 / 8.0;
        let raw = match kind {
            RgbAnimationKind::RainbowWave => hsv_to_rgb((pos - phase).rem_euclid(1.0), 1.0, 1.0),
            RgbAnimationKind::PulsarComet => {
                let mut dist = (pos - phase).rem_euclid(1.0);
                if dist > 0.5 {
                    dist = 1.0 - dist;
                }
                let glow = (1.0 - dist * 3.0).clamp(0.0, 1.0).powf(2.0);
                lerp_rgb(color2, color1, glow)
            }
            RgbAnimationKind::DualBreathing => {
                let mix = 0.5 + 0.5 * (phase * tau + pos * 0.6).sin();
                let pulse = 0.25 + 0.75 * (0.5 + 0.5 * (phase * tau).sin());
                let mixed = lerp_rgb(color1, color2, mix);
                [
                    (mixed[0] as f32 * pulse).round() as u8,
                    (mixed[1] as f32 * pulse).round() as u8,
                    (mixed[2] as f32 * pulse).round() as u8,
                ]
            }
            RgbAnimationKind::OceanFlow => {
                let wave = 0.5 + 0.5 * ((phase + pos * 1.15) * tau).sin();
                lerp_rgb([0, 90, 220], [0, 235, 255], wave)
            }
            RgbAnimationKind::FireGlow => {
                let flicker = 0.5 + 0.5 * ((phase * 2.0 + pos * 0.85) * tau).sin();
                let ember = 0.5 + 0.5 * ((phase * 3.0 - pos * 1.3) * tau).cos();
                let mix = (flicker * 0.7 + ember * 0.3).clamp(0.0, 1.0);
                lerp_rgb([220, 25, 0], [255, 165, 10], mix)
            }
            RgbAnimationKind::CyberSweep => {
                let sweep = 0.5 + 0.5 * (phase * tau).sin();
                let center = sweep * 7.0;
                let dist = (i as f32 - center).abs();
                let glow = (1.0 - dist * 0.55).clamp(0.0, 1.0).powf(1.8);
                lerp_rgb(color2, color1, glow)
            }
        };
        *slot = apply_brightness(raw, brightness);
    }
    out
}

/// Calcule une trame 8 LEDs pour un effet « Vague de couleur » logiciel
/// (solution de secours lorsque la zone 0x8071 n'expose pas 0x0016/0x0004).
pub fn render_wave_frame(
    t_secs: f32,
    period_ms: u16,
    direction: u8,
    brightness: u8,
) -> [[u8; 3]; 8] {
    let period = (period_ms.clamp(1000, 15_000) as f32) / 1000.0;
    let phase = (t_secs / period).rem_euclid(1.0);
    let mut out = [[0u8; 3]; 8];
    for (i, slot) in out.iter_mut().enumerate() {
        let pos = i as f32 / 8.0;
        let hue = match direction {
            6 => (pos + phase).rem_euclid(1.0),
            3 => ((i as f32 - 3.5).abs() / 4.0 - phase).rem_euclid(1.0),
            8 => ((i as f32 - 3.5).abs() / 4.0 + phase).rem_euclid(1.0),
            0 => phase,
            _ => (pos - phase).rem_euclid(1.0),
        };
        *slot = apply_brightness(hsv_to_rgb(hue, 1.0, 1.0), brightness);
    }
    out
}

/// Calcule une trame 8 LEDs réactive au niveau audio (VU-mètre stéréo symétrique).
pub fn render_audio_frame(
    peak: f32,
    left: f32,
    right: f32,
    color1: [u8; 3],
    color2: [u8; 3],
    brightness: u8,
) -> [[u8; 3]; 8] {
    let mut out = [[0u8; 3]; 8];
    let p = peak.clamp(0.0, 1.0);
    let l = left.clamp(0.0, 1.0).max(p * 0.85);
    let r = right.clamp(0.0, 1.0).max(p * 0.85);
    for (i, slot) in out.iter_mut().enumerate() {
        let level = if i < 4 {
            let threshold = (3 - i) as f32 / 4.0;
            ((l - threshold) * 4.0).clamp(0.0, 1.0)
        } else {
            let threshold = (i - 4) as f32 / 4.0;
            ((r - threshold) * 4.0).clamp(0.0, 1.0)
        };
        let t = if i < 4 {
            (3 - i) as f32 / 3.0
        } else {
            (i - 4) as f32 / 3.0
        };
        let base = lerp_rgb(color1, color2, t);
        let intensity = 0.08 + 0.92 * level;
        let lit = [
            (base[0] as f32 * intensity).round().clamp(0.0, 255.0) as u8,
            (base[1] as f32 * intensity).round().clamp(0.0, 255.0) as u8,
            (base[2] as f32 * intensity).round().clamp(0.0, 255.0) as u8,
        ];
        *slot = apply_brightness(lit, brightness);
    }
    out
}

/// Calcule une trame 8 LEDs pour un signal RGB externe (API / CLI / agents IA).
pub fn render_signal_frame(signal: &RgbSignal, t_secs: f32) -> [[u8; 3]; 8] {
    let speed = (signal.speed_ms.clamp(120, 10_000) as f32) / 1000.0;
    let phase = (t_secs / speed).rem_euclid(1.0);
    let tau = std::f32::consts::TAU;
    let base_leds = signal.leds.unwrap_or([signal.color; 8]);
    let off_color = signal.secondary_color.unwrap_or([0, 0, 0]);
    let brightness = signal.brightness.min(100);
    let mut out = [[0u8; 3]; 8];
    match signal.effect {
        SignalEffect::Solid => {
            for (i, slot) in out.iter_mut().enumerate() {
                *slot = apply_brightness(base_leds[i], brightness);
            }
        }
        SignalEffect::Blink => {
            let on = phase < 0.5;
            for (i, slot) in out.iter_mut().enumerate() {
                let raw = if on { base_leds[i] } else { off_color };
                *slot = apply_brightness(raw, brightness);
            }
        }
        SignalEffect::Flash => {
            // Double flash rapide suivi d'une courte pause.
            let on = (0.0..0.14).contains(&phase) || (0.24..0.38).contains(&phase);
            for (i, slot) in out.iter_mut().enumerate() {
                let raw = if on { base_leds[i] } else { off_color };
                *slot = apply_brightness(raw, brightness);
            }
        }
        SignalEffect::Pulse => {
            let wave = 0.5 + 0.5 * (phase * tau - std::f32::consts::FRAC_PI_2).sin();
            for (i, slot) in out.iter_mut().enumerate() {
                let raw = lerp_rgb(off_color, base_leds[i], 0.08 + 0.92 * wave);
                *slot = apply_brightness(raw, brightness);
            }
        }
        SignalEffect::Wave => {
            for (i, slot) in out.iter_mut().enumerate() {
                let pos = i as f32 / 8.0;
                let wave = 0.5 + 0.5 * ((pos - phase) * tau).sin();
                let raw = lerp_rgb(off_color, base_leds[i], wave);
                *slot = apply_brightness(raw, brightness);
            }
        }
        SignalEffect::Progress => {
            let progress = signal.progress.unwrap_or(0.0).clamp(0.0, 1.0);
            let filled = progress * 8.0;
            for (i, slot) in out.iter_mut().enumerate() {
                let frac = (filled - i as f32).clamp(0.0, 1.0);
                let raw = lerp_rgb(off_color, base_leds[i], frac);
                *slot = apply_brightness(raw, brightness);
            }
        }
    }
    out
}

#[cfg(windows)]
mod imp {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};

    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED,
        CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HALFTONE, ReleaseDC,
        SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_READ, KEY_SET_VALUE, REG_DWORD,
        REG_OPTION_NON_VOLATILE, RegCloseKey, RegCreateKeyExW, RegEnumKeyExW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, HWND_BROADCAST, SM_CXSCREEN, SM_CYSCREEN, SMTO_ABORTIFHUNG,
        SW_SHOWNORMAL, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };

    const LIGHTING_SUBKEY: &str = "Software\\Microsoft\\Lighting";
    const LIGHTING_DEVICES_SUBKEY: &str = "Software\\Microsoft\\Lighting\\Devices";
    const LIGHTING_VALUE: &str = "AmbientLightingEnabled";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_lighting_dword(key: HKEY) -> Option<bool> {
        unsafe {
            let value_name = wide(LIGHTING_VALUE);
            let mut data: u32 = 0;
            let mut size = size_of::<u32>() as u32;
            let mut kind: u32 = 0;
            let status = RegQueryValueExW(
                key,
                value_name.as_ptr(),
                null(),
                &mut kind,
                (&mut data as *mut u32).cast(),
                &mut size,
            );
            if status == ERROR_SUCCESS && kind == REG_DWORD {
                Some(data != 0)
            } else {
                None
            }
        }
    }

    fn write_lighting_dword(key: HKEY, enabled: bool) -> Result<(), u32> {
        unsafe {
            let value_name = wide(LIGHTING_VALUE);
            let value: u32 = if enabled { 1 } else { 0 };
            let status = RegSetValueExW(
                key,
                value_name.as_ptr(),
                0,
                REG_DWORD,
                (&value as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            if status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(status)
            }
        }
    }

    fn enum_lighting_device_subkeys() -> Vec<String> {
        let mut names = Vec::new();
        unsafe {
            let subkey = wide(LIGHTING_DEVICES_SUBKEY);
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_ENUMERATE_SUB_KEYS | KEY_READ,
                &mut key,
            ) != ERROR_SUCCESS
            {
                return names;
            }
            let mut idx = 0u32;
            let mut buf = [0u16; 512];
            loop {
                let mut len = buf.len() as u32;
                let status = RegEnumKeyExW(
                    key,
                    idx,
                    buf.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                if status != ERROR_SUCCESS {
                    break;
                }
                names.push(String::from_utf16_lossy(&buf[..len as usize]));
                idx += 1;
            }
            RegCloseKey(key);
        }
        names
    }

    pub fn windows_dynamic_lighting_enabled() -> Option<bool> {
        unsafe {
            let subkey = wide(LIGHTING_SUBKEY);
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return None;
            }
            let root_on = read_lighting_dword(key);
            RegCloseKey(key);
            if root_on == Some(true) {
                return Some(true);
            }
            let mut any_device_on = false;
            for child in enum_lighting_device_subkeys() {
                let child_path = wide(&format!("{LIGHTING_DEVICES_SUBKEY}\\{child}"));
                let mut child_key: HKEY = null_mut();
                if RegOpenKeyExW(HKEY_CURRENT_USER, child_path.as_ptr(), 0, KEY_READ, &mut child_key)
                    == ERROR_SUCCESS
                {
                    if read_lighting_dword(child_key) == Some(true) {
                        any_device_on = true;
                    }
                    RegCloseKey(child_key);
                }
                if any_device_on {
                    return Some(true);
                }
            }
            root_on
        }
    }

    pub fn set_windows_dynamic_lighting(enabled: bool) -> Result<(), String> {
        unsafe {
            let subkey = wide(LIGHTING_SUBKEY);
            let mut key: HKEY = null_mut();
            let mut disposition: u32 = 0;
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                null(),
                &mut key,
                &mut disposition,
            );
            if status != ERROR_SUCCESS {
                return Err(format!("ouverture de la clé Lighting impossible (code {status})"));
            }
            let write_res = write_lighting_dword(key, enabled);
            RegCloseKey(key);
            if let Err(code) = write_res {
                return Err(format!(
                    "écriture d'AmbientLightingEnabled impossible (code {code})"
                ));
            }
            for child in enum_lighting_device_subkeys() {
                let child_path = wide(&format!("{LIGHTING_DEVICES_SUBKEY}\\{child}"));
                let mut child_key: HKEY = null_mut();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    child_path.as_ptr(),
                    0,
                    KEY_SET_VALUE,
                    &mut child_key,
                ) == ERROR_SUCCESS
                {
                    let _ = write_lighting_dword(child_key, enabled);
                    RegCloseKey(child_key);
                }
            }
            let mut result: usize = 0;
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                subkey.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                500,
                &mut result,
            );
            Ok(())
        }
    }

    /// Détecte les processus susceptibles de reprendre le contrôle RGB en arrière-plan.
    pub fn detect_rgb_conflicts() -> Vec<String> {
        let mut found = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap == -1isize as _ {
                return found;
            }
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                    let label = if name == "lghub_agent.exe" {
                        Some("Logitech G HUB")
                    } else if name == "logi_lamparray_service.amd64.exe"
                        || name == "logi_lamparray_service.exe"
                    {
                        Some("Logitech LampArray")
                    } else {
                        None
                    };
                    if let Some(label) = label {
                        if !found.iter().any(|existing: &String| existing == label) {
                            found.push(label.to_string());
                        }
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        found
    }

    fn open_windows_lighting_settings_blocking() -> Result<(), String> {
        const URI: &str = "ms-settings:personalization-lighting";
        unsafe {
            let com_ok = CoInitializeEx(
                None,
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
            .is_ok();
            let verb = wide("open");
            let uri = wide(URI);
            let result = ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                uri.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if com_ok {
                CoUninitialize();
            }
            if result as isize > 32 {
                return Ok(());
            }
            match std::process::Command::new("explorer.exe").arg(URI).spawn() {
                Ok(_) => Ok(()),
                Err(err) => Err(format!(
                    "impossible d'ouvrir les paramètres Windows (code {}, repli explorer : {err})",
                    result as isize
                )),
            }
        }
    }

    /// Ouvre la page Windows « Éclairage dynamique » dans un thread dédié
    /// pour ne jamais pomper de messages Win32 de façon réentrante sur le
    /// thread UI GPUI (évite le crash `0xc0000409`).
    pub fn open_windows_lighting_settings_async(
        on_error: impl FnOnce(String) + Send + 'static,
    ) {
        let _ = std::thread::Builder::new()
            .name("dfwghub-win-settings".to_string())
            .spawn(move || {
                if let Err(err) = open_windows_lighting_settings_blocking() {
                    on_error(err);
                }
            });
    }

    /// Capture l'écran principal en 16×9 puis moyenne 8 bandes verticales.
    pub fn sample_screen_8() -> Option<[[u8; 3]; 8]> {
        const W: i32 = 16;
        const H: i32 = 9;
        unsafe {
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            if screen_w <= 0 || screen_h <= 0 {
                return None;
            }
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(null_mut(), screen_dc);
                return None;
            }
            let bmp = CreateCompatibleBitmap(screen_dc, W, H);
            if bmp.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return None;
            }
            let old_obj = SelectObject(mem_dc, bmp);
            SetStretchBltMode(mem_dc, HALFTONE);
            let ok = StretchBlt(mem_dc, 0, 0, W, H, screen_dc, 0, 0, screen_w, screen_h, SRCCOPY);
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = W;
            info.bmiHeader.biHeight = -H;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut pixels = vec![0u8; (W * H * 4) as usize];
            let lines = if ok != 0 {
                GetDIBits(mem_dc, bmp, 0, H as u32, pixels.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS)
            } else {
                0
            };
            SelectObject(mem_dc, old_obj);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
            if lines <= 0 {
                return None;
            }

            let mut out = [[0u8; 3]; 8];
            for band in 0..8usize {
                let mut r_sum = 0f32;
                let mut g_sum = 0f32;
                let mut b_sum = 0f32;
                let mut count = 0f32;
                for x in (band * 2)..(band * 2 + 2) {
                    for y in 0..(H as usize) {
                        let offset = (y * W as usize + x) * 4;
                        b_sum += pixels[offset] as f32;
                        g_sum += pixels[offset + 1] as f32;
                        r_sum += pixels[offset + 2] as f32;
                        count += 1.0;
                    }
                }
                let r = (r_sum / count).clamp(0.0, 255.0);
                let g = (g_sum / count).clamp(0.0, 255.0);
                let b = (b_sum / count).clamp(0.0, 255.0);
                // Léger boost de saturation pour éviter un blanc terne sur les bureaux clairs.
                let avg = (r + g + b) / 3.0;
                let sat = 1.35;
                out[band] = [
                    (avg + (r - avg) * sat).round().clamp(0.0, 255.0) as u8,
                    (avg + (g - avg) * sat).round().clamp(0.0, 255.0) as u8,
                    (avg + (b - avg) * sat).round().clamp(0.0, 255.0) as u8,
                ];
            }
            Some(out)
        }
    }

    pub struct AudioMeter {
        meter: Option<IAudioMeterInformation>,
        init_attempted: bool,
    }

    impl Default for AudioMeter {
        fn default() -> Self {
            Self {
                meter: None,
                init_attempted: false,
            }
        }
    }

    impl AudioMeter {
        fn ensure_init(&mut self) {
            if self.init_attempted {
                return;
            }
            self.init_attempted = true;
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let Ok(enumerator) =
                    CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                else {
                    return;
                };
                let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
                    return;
                };
                self.meter = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
            }
        }

        pub fn sample(&mut self) -> (f32, f32, f32) {
            self.ensure_init();
            let Some(meter) = &self.meter else {
                return (0.0, 0.0, 0.0);
            };
            unsafe {
                let peak = meter.GetPeakValue().unwrap_or(0.0).clamp(0.0, 1.0);
                let channels = meter.GetMeteringChannelCount().unwrap_or(0);
                if channels >= 2 {
                    let mut values = vec![0f32; channels as usize];
                    if meter.GetChannelsPeakValues(&mut values).is_ok() {
                        return (
                            peak,
                            values[0].clamp(0.0, 1.0),
                            values[1].clamp(0.0, 1.0),
                        );
                    }
                }
                (peak, peak, peak)
            }
        }
    }

    /// Moniteur paresseux de l'état muet du micro Windows (WASAPI).
    pub struct MicMuteMonitor {
        endpoint: Option<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume>,
        init_attempted: bool,
    }

    impl Default for MicMuteMonitor {
        fn default() -> Self {
            Self {
                endpoint: None,
                init_attempted: false,
            }
        }
    }

    impl MicMuteMonitor {
        fn ensure_init(&mut self) {
            if self.init_attempted {
                return;
            }
            self.init_attempted = true;
            unsafe {
                use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole};
                use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let Ok(enumerator) =
                    CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                else {
                    return;
                };
                let device = enumerator
                    .GetDefaultAudioEndpoint(eCapture, eCommunications)
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole));
                let Ok(device) = device else {
                    return;
                };
                self.endpoint = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
            }
        }

        pub fn is_muted(&mut self) -> Option<bool> {
            self.ensure_init();
            let ep = self.endpoint.as_ref()?;
            unsafe {
                match ep.GetMute() {
                    Ok(muted) => Some(muted.as_bool()),
                    Err(_) => {
                        // Le périphérique micro a pu changer : on retentera au prochain appel.
                        self.endpoint = None;
                        self.init_attempted = false;
                        None
                    }
                }
            }
        }

        pub fn toggle_mute(&mut self) -> Result<bool, String> {
            self.ensure_init();
            let Some(ep) = self.endpoint.as_ref() else {
                return Err("aucun périphérique micro Windows par défaut détecté".to_string());
            };
            unsafe {
                let current = ep
                    .GetMute()
                    .map_err(|e| format!("lecture état micro impossible : {e}"))?
                    .as_bool();
                let next = !current;
                ep.SetMute(next, std::ptr::null())
                    .map_err(|e| format!("bascule micro impossible : {e}"))?;
                Ok(next)
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn windows_dynamic_lighting_enabled() -> Option<bool> {
        None
    }

    pub fn set_windows_dynamic_lighting(_enabled: bool) -> Result<(), String> {
        Err("Éclairage dynamique Windows indisponible hors Windows.".to_string())
    }

    pub fn open_windows_lighting_settings_async(
        on_error: impl FnOnce(String) + Send + 'static,
    ) {
        on_error("Paramètres Windows indisponibles hors Windows.".to_string());
    }

    pub fn sample_screen_8() -> Option<[[u8; 3]; 8]> {
        None
    }

    pub fn detect_rgb_conflicts() -> Vec<String> {
        Vec::new()
    }

    #[derive(Default)]
    pub struct AudioMeter;

    impl AudioMeter {
        pub fn sample(&mut self) -> (f32, f32, f32) {
            (0.0, 0.0, 0.0)
        }
    }

    #[derive(Default)]
    pub struct MicMuteMonitor;

    impl MicMuteMonitor {
        pub fn is_muted(&mut self) -> Option<bool> {
            None
        }

        pub fn toggle_mute(&mut self) -> Result<bool, String> {
            Err("Bascule micro indisponible hors Windows.".to_string())
        }
    }
}

pub use imp::{
    AudioMeter, MicMuteMonitor, detect_rgb_conflicts, open_windows_lighting_settings_async,
    sample_screen_8, set_windows_dynamic_lighting, windows_dynamic_lighting_enabled,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_and_speed_conversions() {
        assert_eq!(apply_brightness([200, 100, 50], 50), [100, 50, 25]);
        assert_eq!(apply_brightness([200, 100, 50], 0), [0, 0, 0]);
        assert_eq!(apply_brightness([200, 100, 50], 100), [200, 100, 50]);

        assert_eq!(speed_pct_from_period(1000), 100);
        assert_eq!(speed_pct_from_period(15_000), 1);
        assert_eq!(period_ms_from_speed_pct(100), 1000);
        assert_eq!(period_ms_from_speed_pct(1), 15_000);
        let mid = period_ms_from_speed_pct(50);
        assert!((speed_pct_from_period(mid) as i16 - 50).abs() <= 1);
    }

    #[test]
    fn hsv_and_blend_produce_valid_colors() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(hsv_to_rgb(1.0 / 3.0, 1.0, 1.0), [0, 255, 0]);
        assert_eq!(hsv_to_rgb(2.0 / 3.0, 1.0, 1.0), [0, 0, 255]);
        let blended = blend_leds([[0, 0, 0]; 8], [[200, 100, 50]; 8], 0.5);
        assert_eq!(blended[0], [100, 50, 25]);
    }

    #[test]
    fn wave_frames_cover_all_directions() {
        for dir in [0u8, 1, 3, 6, 8] {
            let f0 = render_wave_frame(0.0, 4000, dir, 100);
            let f1 = render_wave_frame(1.0, 4000, dir, 100);
            assert_ne!(f0, f1, "direction {dir} should animate over time");
            if dir == 0 {
                assert!(f0.iter().all(|c| *c == f0[0]), "cycle should be uniform");
            } else if dir == 3 || dir == 8 {
                assert_eq!(f0[0], f0[7], "symmetric direction {dir}");
                assert_eq!(f0[3], f0[4], "symmetric direction {dir}");
            } else {
                assert_ne!(f0[0], f0[4], "directional wave {dir} should vary across LEDs");
            }
        }
    }

    #[test]
    fn all_animations_and_audio_frames_render() {
        for kind in RgbAnimationKind::ALL {
            let f0 = render_animation_frame(kind, 0.0, 4000, [0, 229, 255], [160, 60, 255], 80);
            let f1 = render_animation_frame(kind, 1.25, 4000, [0, 229, 255], [160, 60, 255], 80);
            assert_eq!(f0.len(), 8);
            assert_eq!(f1.len(), 8);
            assert!(f0.iter().chain(f1.iter()).any(|c| *c != [0, 0, 0]));
        }
        let silent = render_audio_frame(0.0, 0.0, 0.0, [0, 229, 255], [255, 40, 40], 100);
        let loud = render_audio_frame(1.0, 1.0, 1.0, [0, 229, 255], [255, 40, 40], 100);
        assert_ne!(silent[0], loud[0]);
    }

    #[test]
    fn signal_frames_cover_all_effects() {
        let base = RgbSignal {
            color: [255, 0, 0],
            secondary_color: Some([0, 0, 40]),
            speed_ms: 400,
            brightness: 100,
            progress: Some(0.5),
            ..RgbSignal::default()
        };
        for effect in SignalEffect::ALL {
            let sig = RgbSignal { effect, ..base.clone() };
            let f0 = render_signal_frame(&sig, 0.0);
            let f1 = render_signal_frame(&sig, 0.25);
            match effect {
                SignalEffect::Solid => assert_eq!(f0, [[255, 0, 0]; 8]),
                SignalEffect::Blink => {
                    assert_eq!(f0[0], [255, 0, 0]);
                    assert_eq!(f1[0], [0, 0, 40]);
                }
                SignalEffect::Flash => {
                    assert_eq!(f0[0], [255, 0, 0]);
                    let off = render_signal_frame(&sig, 0.30);
                    assert_eq!(off[0], [0, 0, 40]);
                }
                SignalEffect::Pulse => assert_ne!(f0[0], f1[0]),
                SignalEffect::Wave => assert_ne!(f0[0], f0[4]),
                SignalEffect::Progress => {
                    assert_eq!(f0[0], [255, 0, 0]);
                    assert_eq!(f0[3], [255, 0, 0]);
                    assert_eq!(f0[4], [0, 0, 40]);
                    assert_eq!(f0[7], [0, 0, 40]);
                }
            }
        }
    }
}
