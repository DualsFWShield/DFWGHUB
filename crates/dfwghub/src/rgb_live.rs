//! Moteur RGB temps réel (animations logicielles 8 LEDs, échantillonneur
//! d'écran, visualiseur audio) et intégration Windows Dynamic Lighting.

use crate::model::RgbAnimationKind;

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

#[cfg(windows)]
mod imp {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};

    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HALFTONE, ReleaseDC,
        SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE,
        RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNORMAL,
    };

    const LIGHTING_SUBKEY: &str = "Software\\Microsoft\\Lighting";
    const LIGHTING_VALUE: &str = "AmbientLightingEnabled";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn windows_dynamic_lighting_enabled() -> Option<bool> {
        unsafe {
            let subkey = wide(LIGHTING_SUBKEY);
            let value_name = wide(LIGHTING_VALUE);
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return None;
            }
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
            RegCloseKey(key);
            if status == ERROR_SUCCESS && kind == REG_DWORD {
                Some(data != 0)
            } else {
                None
            }
        }
    }

    pub fn set_windows_dynamic_lighting(enabled: bool) -> Result<(), String> {
        unsafe {
            let subkey = wide(LIGHTING_SUBKEY);
            let value_name = wide(LIGHTING_VALUE);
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
            let value: u32 = if enabled { 1 } else { 0 };
            let write_status = RegSetValueExW(
                key,
                value_name.as_ptr(),
                0,
                REG_DWORD,
                (&value as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            RegCloseKey(key);
            if write_status != ERROR_SUCCESS {
                return Err(format!(
                    "écriture d'AmbientLightingEnabled impossible (code {write_status})"
                ));
            }
            Ok(())
        }
    }

    pub fn open_windows_lighting_settings() -> Result<(), String> {
        unsafe {
            let verb = wide("open");
            let uri = wide("ms-settings:personalization-lighting");
            let result = ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                uri.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if result as isize > 32 {
                Ok(())
            } else {
                Err(format!(
                    "impossible d'ouvrir les paramètres Windows (code {})",
                    result as isize
                ))
            }
        }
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
}

#[cfg(not(windows))]
mod imp {
    pub fn windows_dynamic_lighting_enabled() -> Option<bool> {
        None
    }

    pub fn set_windows_dynamic_lighting(_enabled: bool) -> Result<(), String> {
        Err("Éclairage dynamique Windows indisponible hors Windows.".to_string())
    }

    pub fn open_windows_lighting_settings() -> Result<(), String> {
        Err("Paramètres Windows indisponibles hors Windows.".to_string())
    }

    pub fn sample_screen_8() -> Option<[[u8; 3]; 8]> {
        None
    }

    #[derive(Default)]
    pub struct AudioMeter;

    impl AudioMeter {
        pub fn sample(&mut self) -> (f32, f32, f32) {
            (0.0, 0.0, 0.0)
        }
    }
}

pub use imp::{
    AudioMeter, open_windows_lighting_settings, sample_screen_8, set_windows_dynamic_lighting,
    windows_dynamic_lighting_enabled,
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
}
