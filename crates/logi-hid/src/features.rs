use serde::{Deserialize, Serialize};

use crate::device::Device;
use crate::error::{Error, Result};
use crate::protocol::{be_u16, feature_id, Reply};
use crate::transport::Transport;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FeatureEntry {
    pub id: u16,
    pub name: String,
    pub index: u8,
    pub kind: u8,
    pub version: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FirmwareEntity {
    pub level: u8,
    pub name: String,
    pub version: String,
    pub extras: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BatteryInfo {
    pub percentage: Option<u8>,
    pub level_label: String,
    pub status_code: u8,
    pub status_label: String,
    pub charging: bool,
    pub voltage_mv: Option<u16>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DpiInfo {
    pub feature: u16,
    pub x: u16,
    pub y: Option<u16>,
    pub default_x: Option<u16>,
    pub lod: Option<u8>,
    pub supported: Vec<u16>,
}

impl DpiInfo {
    pub fn min(&self) -> u16 {
        self.supported.first().copied().unwrap_or(100)
    }
    pub fn max(&self) -> u16 {
        self.supported.last().copied().unwrap_or(25600)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReportRateInfo {
    pub feature: u16,
    pub current_hz: u32,
    pub supported_hz: Vec<u32>,
    pub raw: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SmartShiftInfo {
    pub feature: u16,
    pub mode: u8,
    pub threshold: u8,
    pub torque: Option<u8>,
}

impl SmartShiftInfo {
    pub fn mode_label(&self) -> &'static str {
        match self.mode {
            0 => "SmartShift (automatic)",
            1 => "Free spin",
            2 => "Ratchet",
            _ => "Unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileHeader {
    pub sector: u16,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OnboardInfo {
    pub memory_model: u8,
    pub profile_format: u8,
    pub macro_format: u8,
    pub profile_count: u8,
    pub buttons: u8,
    pub sectors: u8,
    pub sector_size: u16,
    pub onboard_mode: bool,
    pub active_profile: Option<u8>,
    pub active_sector: u8,
    pub headers: Vec<ProfileHeader>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RgbEffectEntry {
    pub index: u8,
    pub id: u16,
    pub capabilities: u16,
    pub period: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RgbZoneInfo {
    pub index: u8,
    pub location: u16,
    pub effects: Vec<RgbEffectEntry>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum RgbZoneEffect {
    Off,
    Fixed {
        color: [u8; 3],
        brightness: u8,
    },
    Cycle {
        period_ms: u16,
        brightness: u8,
    },
    Breathing {
        color: [u8; 3],
        period_ms: u16,
        brightness: u8,
    },
    Wave {
        period_ms: u16,
        brightness: u8,
        direction: u8,
    },
    Ripple {
        color: [u8; 3],
        period_ms: u16,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RgbDiagInfo {
    pub onboard_mode: Option<u8>,
    pub sw_control_raw: Option<Vec<u8>>,
    pub timers_raw: Option<Vec<u8>>,
    pub power_mode_raw: Option<Vec<u8>>,
    pub rgb_info: Option<RgbInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RgbInfo {
    pub zone_count: u8,
    pub readable: bool,
    pub mode: u8,
    pub last_color: Option<[u8; 3]>,
    #[serde(default)]
    pub zones: Vec<RgbZoneInfo>,
    #[serde(default)]
    pub led_ids: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_leds: Option<[[u8; 3]; 8]>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ButtonInfo {
    pub index: u8,
    pub cid: u16,
    pub task_id: u16,
    pub name: String,
    pub flags: u16,
    pub position: u8,
    pub group: u8,
    pub group_mask: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DeviceSnapshot {
    pub key: String,
    pub name: String,
    pub product_name: String,
    pub connection: String,
    pub device_index: u8,
    pub product_id: u16,
    pub simulated: bool,
    pub firmware: Vec<FirmwareEntity>,
    pub battery: Option<BatteryInfo>,
    pub dpi: Option<DpiInfo>,
    pub report_rate: Option<ReportRateInfo>,
    pub smart_shift: Option<SmartShiftInfo>,
    pub onboard: Option<OnboardInfo>,
    pub rgb: Option<RgbInfo>,
    pub buttons: Vec<ButtonInfo>,
    pub features: Vec<FeatureEntry>,
    pub errors: Vec<String>,
}

pub fn feature_name(id: u16) -> String {
    match id {
        feature_id::ROOT => "Root".into(),
        feature_id::FEATURE_SET => "Feature set".into(),
        feature_id::DEVICE_FW_VERSION => "Firmware version".into(),
        feature_id::DEVICE_NAME => "Device name".into(),
        feature_id::BATTERY_STATUS => "Battery status".into(),
        feature_id::BATTERY_VOLTAGE => "Battery voltage".into(),
        feature_id::UNIFIED_BATTERY => "Unified battery".into(),
        feature_id::CHANGE_HOST => "Easy-Switch hosts".into(),
        feature_id::REPROG_CONTROLS_V4 => "Reprogrammable controls".into(),
        feature_id::SMART_SHIFT => "SmartShift".into(),
        feature_id::SMART_SHIFT_ENHANCED => "SmartShift (enhanced)".into(),
        feature_id::HIRES_WHEEL => "Hi-res wheel".into(),
        feature_id::ADJUSTABLE_DPI => "Adjustable DPI".into(),
        feature_id::EXTENDED_ADJUSTABLE_DPI => "Extended DPI".into(),
        feature_id::REPORT_RATE => "Report rate".into(),
        feature_id::EXTENDED_REPORT_RATE => "Extended report rate".into(),
        feature_id::COLOR_LED_EFFECTS => "Color LED effects".into(),
        feature_id::RGB_EFFECTS => "RGB effects".into(),
        feature_id::PER_KEY_LIGHTING => "Per-key lighting".into(),
        feature_id::PER_KEY_LIGHTING_V2 => "Per-key lighting V2".into(),
        feature_id::ONBOARD_PROFILES => "Onboard profiles".into(),
        feature_id::PROFILE_MANAGEMENT => "Profile management".into(),
        feature_id::MOUSE_BUTTON_SPY => "Mouse button spy".into(),
        other => format!("Feature {other:04X}"),
    }
}

pub fn control_name(cid: u16) -> String {
    match cid {
        0x0001 => "Volume up (legacy)".into(),
        0x0002 => "Volume down (legacy)".into(),
        0x0003 => "Mute".into(),
        0x0005 => "Next track".into(),
        0x0006 => "Previous track".into(),
        0x0007 => "Stop".into(),
        0x0008 => "Application switcher".into(),
        0x000A => "Calculator".into(),
        0x000C => "Close".into(),
        0x000E => "Mail".into(),
        0x0023 => "Windows key".into(),
        0x0034 => "Fn key".into(),
        0x003B => "Record".into(),
        0x003E => "Search".into(),
        0x0040 => "Sleep".into(),
        0x004C => "Print screen".into(),
        0x004F => "Contextual menu".into(),
        0x0050 => "Left click".into(),
        0x0051 => "Right click".into(),
        0x0052 => "Middle click".into(),
        0x0053 => "Back (mouse button 4)".into(),
        0x0054 => "Back (HID)".into(),
        0x0056 => "Forward (mouse button 5)".into(),
        0x0057 => "Forward (HID)".into(),
        0x0059 => "Button 6".into(),
        0x005A => "Tilt left as button 7".into(),
        0x005B => "Scroll left".into(),
        0x005C => "Tilt right as button 8".into(),
        0x005D => "Scroll right".into(),
        0x005E => "Button 9".into(),
        0x005F => "Button 10".into(),
        0x0060 => "Gesture button".into(),
        0x00C3 => "Gesture button".into(),
        0x00C4 => "SmartShift / DPI switch".into(),
        0x00C5 => "DPI switch".into(),
        0x00C6 => "DPI switch".into(),
        0x00C7 => "DPI switch".into(),
        0x00C8 => "DPI switch".into(),
        0x00C9 => "DPI switch".into(),
        0x00CD => "SmartShift".into(),
        0x00D7 => "Multi-platform / OS switch".into(),
        0x00E5 => "Host switch".into(),
        other => format!("Control {other:04X}"),
    }
}

pub fn battery_status_label(code: u8) -> &'static str {
    match code {
        0x00 => "Discharging",
        0x01 => "Recharging",
        0x02 => "Almost full",
        0x03 => "Full",
        0x04 => "Slow recharge",
        0x05 => "Invalid battery",
        0x06 => "Thermal error",
        _ => "Unknown",
    }
}

pub fn estimate_battery_percentage(voltage_mv: u16) -> u8 {
    const TABLE: [(u16, u8); 13] = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3646, 5),
        (3579, 2),
        (3500, 0),
    ];
    if voltage_mv >= TABLE[0].0 {
        return TABLE[0].1;
    }
    if voltage_mv <= TABLE[TABLE.len() - 1].0 {
        return TABLE[TABLE.len() - 1].1;
    }
    for pair in TABLE.windows(2) {
        let (v_high, p_high) = pair[0];
        let (v_low, p_low) = pair[1];
        if (v_low..=v_high).contains(&voltage_mv) {
            let percent = p_low as f32
                + (p_high as f32 - p_low as f32) * (voltage_mv as f32 - v_low as f32)
                    / (v_high as f32 - v_low as f32);
            return percent.round().clamp(0.0, 100.0) as u8;
        }
    }
    0
}

pub fn decode_dpi_list(bytes: &[u8]) -> Vec<u16> {
    let mut list = Vec::new();
    let mut i = 0usize;
    while i + 1 < bytes.len() && list.len() < 1024 {
        let val = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
        if val == 0 {
            break;
        }
        if val >> 13 == 0b111 {
            let step = val & 0x1FFF;
            let Some(last) = be_u16(bytes, i + 2) else { break };
            if step == 0 || list.is_empty() {
                break;
            }
            let mut next = *list.last().unwrap() as u32 + step as u32;
            while next <= last as u32 && list.len() < 1024 {
                list.push(next as u16);
                next += step as u32;
            }
            i += 4;
        } else {
            list.push(val);
            i += 2;
        }
    }
    list
}

fn unified_level_label(level: u8) -> &'static str {
    match level {
        8 => "Full",
        4 => "Good",
        2 => "Low",
        1 => "Critical",
        _ => "Empty",
    }
}

impl<T: Transport> Device<T> {
    pub fn name(&mut self) -> Result<Option<String>> {
        let Some(info) = self.client.feature(feature_id::DEVICE_NAME)? else {
            return Ok(None);
        };
        let length_reply = self.client.request_raw(info.index, 0, &[])?;
        let length = length_reply.byte(0).unwrap_or(0) as usize;
        if length == 0 {
            return Ok(None);
        }
        let length = length.min(128);
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            let reply = self.client.request_raw(info.index, 1, &[bytes.len() as u8])?;
            if reply.data.is_empty() {
                break;
            }
            let remaining = length - bytes.len();
            bytes.extend_from_slice(&reply.data[..reply.data.len().min(remaining)]);
        }
        let text = String::from_utf8_lossy(&bytes).trim_end_matches('\0').trim().to_string();
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(text))
        }
    }

    pub fn device_kind_code(&mut self) -> Result<Option<u8>> {
        let Some(info) = self.client.feature(feature_id::DEVICE_NAME)? else {
            return Ok(None);
        };
        let reply = self.client.request_raw(info.index, 2, &[])?;
        Ok(reply.byte(0))
    }

    pub fn firmware(&mut self) -> Result<Vec<FirmwareEntity>> {
        let Some(info) = self.client.feature(feature_id::DEVICE_FW_VERSION)? else {
            return Ok(Vec::new());
        };
        let count_reply = self.client.request_raw(info.index, 0, &[])?;
        let count = count_reply.byte(0).unwrap_or(0).min(16);
        let mut entities = Vec::new();
        for index in 0..count {
            let reply = match self.client.request_raw(info.index, 1, &[index]) {
                Ok(r) => r,
                Err(Error::DeviceError { .. }) => continue,
                Err(err) => return Err(err),
            };
            let Some(first) = reply.byte(0) else { continue };
            let level = first & 0x0F;
            if level > 2 {
                // Entités « autres » (3..=15) : aucune information de version
                // exploitable (la G502 X PLUS en expose une dizaine).
                continue;
            }
            let entity = match level {
                0 | 1 => {
                    let name_bytes = reply.data.get(1..4).unwrap_or(&[]);
                    let name: String = name_bytes.iter().map(|b| *b as char).collect();
                    let major = reply.byte(4).unwrap_or(0);
                    let minor = reply.byte(5).unwrap_or(0);
                    let build = be_u16(&reply.data, 6).unwrap_or(0);
                    let mut version = format!("{major:02X}.{minor:02X}");
                    if build != 0 {
                        version.push_str(&format!(".B{build:04X}"));
                    }
                    // Octets 9.. : trPid (2 octets) puis extraVer éventuel (5
                    // octets, 0x00 si non implémenté) ; affichés en hexadécimal.
                    let mut raw_extra = reply.data.get(9..).unwrap_or(&[]);
                    while raw_extra.last() == Some(&0) {
                        raw_extra = &raw_extra[..raw_extra.len() - 1];
                    }
                    let extras = if raw_extra.is_empty() {
                        None
                    } else {
                        Some(raw_extra.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "))
                    };
                    FirmwareEntity {
                        level,
                        name: name.trim_end_matches('\0').to_string(),
                        version,
                        extras: extras.filter(|s| !s.is_empty()),
                    }
                }
                2 => FirmwareEntity {
                    level,
                    name: "Hardware".into(),
                    version: reply.byte(1).unwrap_or(0).to_string(),
                    extras: None,
                },
                _ => FirmwareEntity {
                    level,
                    name: format!("Entity {index}"),
                    version: String::new(),
                    extras: None,
                },
            };
            entities.push(entity);
        }
        Ok(entities)
    }

    pub fn battery(&mut self) -> Result<Option<BatteryInfo>> {
        if let Some(reply) = self.client.feature_call_optional(feature_id::UNIFIED_BATTERY, 1, &[])? {
            if let (Some(discharge), Some(level), Some(status)) = (reply.byte(0), reply.byte(1), reply.byte(2)) {
                let label = unified_level_label(level);
                let (percentage, level_label) = if discharge > 0 {
                    (Some(discharge.min(100)), format!("{discharge}%"))
                } else {
                    (None, label.to_string())
                };
                return Ok(Some(BatteryInfo {
                    percentage,
                    level_label,
                    status_code: status,
                    status_label: battery_status_label(status).to_string(),
                    charging: matches!(status, 0x01 | 0x02 | 0x03 | 0x04),
                    voltage_mv: None,
                    source: "Unified battery (0x1004)".into(),
                }));
            }
        }
        if let Some(reply) = self.client.feature_call_optional(feature_id::BATTERY_STATUS, 0, &[])? {
            if let (Some(level), Some(status)) = (reply.byte(0), reply.byte(2)) {
                if level > 0 || status != 0 {
                    return Ok(Some(BatteryInfo {
                        percentage: if level > 0 { Some(level.min(100)) } else { None },
                        level_label: if level > 0 { format!("{level}%") } else { "Unknown".into() },
                        status_code: status,
                        status_label: battery_status_label(status).to_string(),
                        charging: matches!(status, 0x01 | 0x02 | 0x03 | 0x04),
                        voltage_mv: None,
                        source: "Battery status (0x1000)".into(),
                    }));
                }
            }
        }
        if let Some(reply) = self.client.feature_call_optional(feature_id::BATTERY_VOLTAGE, 0, &[])? {
            if let Some(voltage) = be_u16(&reply.data, 0) {
                let flags = reply.byte(2).unwrap_or(0);
                let status = if flags & 0x80 != 0 { 0x01 } else { 0x00 };
                let percent = (voltage >= 3000 && voltage <= 4500).then(|| estimate_battery_percentage(voltage));
                return Ok(Some(BatteryInfo {
                    percentage: percent,
                    level_label: percent.map(|p| format!("{p}% (estimated)")).unwrap_or_else(|| "Unknown".into()),
                    status_code: status,
                    status_label: battery_status_label(status).to_string(),
                    charging: flags & 0x80 != 0,
                    voltage_mv: Some(voltage),
                    source: "Battery voltage (0x1001)".into(),
                }));
            }
        }
        Ok(None)
    }

    fn dpi_list_2201(&mut self, feature_index: u8) -> Result<Vec<u16>> {
        let mut bytes = Vec::new();
        for i in 0..=0xFFu8 {
            let reply = match self.client.request_raw(feature_index, 1, &[0x00, 0x00, i]) {
                Ok(r) => r,
                Err(Error::DeviceError { .. }) => break,
                Err(err) => return Err(err),
            };
            if reply.data.len() < 2 {
                break;
            }
            bytes.extend_from_slice(&reply.data[1..]);
            if bytes.len() >= 2 && bytes[bytes.len() - 2..] == [0, 0] {
                break;
            }
        }
        Ok(decode_dpi_list(&bytes))
    }

    fn dpi_list_2202(&mut self, feature_index: u8) -> Result<Vec<u16>> {
        let mut bytes = Vec::new();
        for i in 0..=0xFFu8 {
            let reply = match self.client.request_raw(feature_index, 2, &[0x00, 0x00, i]) {
                Ok(r) => r,
                Err(Error::DeviceError { .. }) => break,
                Err(err) => return Err(err),
            };
            if reply.data.len() < 3 {
                break;
            }
            bytes.extend_from_slice(&reply.data[3..]);
            if bytes.len() >= 2 && bytes[bytes.len() - 2..] == [0, 0] {
                break;
            }
        }
        Ok(decode_dpi_list(&bytes))
    }

    pub fn dpi(&mut self) -> Result<Option<DpiInfo>> {
        if let Some(info) = self.client.feature(feature_id::EXTENDED_ADJUSTABLE_DPI)? {
            let reply = self.client.request_raw(info.index, 5, &[0x00])?;
            if reply.data.len() >= 10 {
                let cur_x = be_u16(&reply.data, 1).unwrap_or(0);
                let def_x = be_u16(&reply.data, 3).unwrap_or(0);
                let cur_y = be_u16(&reply.data, 5).unwrap_or(0);
                let supported = self.dpi_list_2202(info.index)?;
                return Ok(Some(DpiInfo {
                    feature: feature_id::EXTENDED_ADJUSTABLE_DPI,
                    x: if cur_x == 0 { def_x } else { cur_x },
                    y: Some(if cur_y == 0 { be_u16(&reply.data, 7).unwrap_or(cur_y) } else { cur_y }),
                    default_x: (def_x != 0).then_some(def_x),
                    lod: Some(reply.data[9]),
                    supported,
                }));
            }
        }
        if let Some(info) = self.client.feature(feature_id::ADJUSTABLE_DPI)? {
            let reply = self.client.request_raw(info.index, 2, &[0x00])?;
            if reply.data.len() >= 5 {
                let cur = be_u16(&reply.data, 1).unwrap_or(0);
                let def = be_u16(&reply.data, 3).unwrap_or(0);
                let supported = self.dpi_list_2201(info.index)?;
                return Ok(Some(DpiInfo {
                    feature: feature_id::ADJUSTABLE_DPI,
                    x: if cur == 0 { def } else { cur },
                    y: None,
                    default_x: (def != 0).then_some(def),
                    lod: None,
                    supported,
                }));
            }
        }
        Ok(None)
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<Option<DpiInfo>> {
        let bytes = dpi.to_be_bytes();
        if let Some(info) = self.client.feature(feature_id::EXTENDED_ADJUSTABLE_DPI)? {
            let current = self.dpi()?;
            let (y, lod) = match current {
                Some(ref c) if c.feature == feature_id::EXTENDED_ADJUSTABLE_DPI => {
                    (c.y.unwrap_or(dpi), c.lod.unwrap_or(0))
                }
                _ => (dpi, 0),
            };
            let yb = y.to_be_bytes();
            self.client
                .request_raw(info.index, 6, &[0x00, bytes[0], bytes[1], yb[0], yb[1], lod])?;
        } else if let Some(info) = self.client.feature(feature_id::ADJUSTABLE_DPI)? {
            self.client.request_raw(info.index, 3, &[0x00, bytes[0], bytes[1]])?;
        } else {
            return Ok(None);
        }
        self.dpi()
    }

    pub fn report_rate(&mut self) -> Result<Option<ReportRateInfo>> {
        if let Some(info) = self.client.feature(feature_id::EXTENDED_REPORT_RATE)? {
            let caps = self.client.request_raw(info.index, 1, &[])?;
            let mask = be_u16(&caps.data, 0).unwrap_or(0);
            let mut supported = Vec::new();
            for bit in 0..7u16 {
                if mask & (1 << bit) != 0 {
                    supported.push(match bit {
                        0 => 125,
                        1 => 250,
                        2 => 500,
                        3 => 1000,
                        4 => 2000,
                        5 => 4000,
                        _ => 8000,
                    });
                }
            }
            let current = self.client.request_raw(info.index, 2, &[])?;
            let raw = current.byte(0).unwrap_or(0);
            let hz = match raw {
                0 => 125,
                1 => 250,
                2 => 500,
                3 => 1000,
                4 => 2000,
                5 => 4000,
                6 => 8000,
                _ => 0,
            };
            return Ok(Some(ReportRateInfo {
                feature: feature_id::EXTENDED_REPORT_RATE,
                current_hz: hz,
                supported_hz: supported,
                raw,
            }));
        }
        if let Some(info) = self.client.feature(feature_id::REPORT_RATE)? {
            let caps = self.client.request_raw(info.index, 0, &[])?;
            let mask = caps.byte(0).unwrap_or(0);
            let mut supported = Vec::new();
            for bit in 0..8u8 {
                if mask & (1 << bit) != 0 {
                    supported.push(1000 / (bit as u32 + 1));
                }
            }
            let current = self.client.request_raw(info.index, 1, &[])?;
            let raw = current.byte(0).unwrap_or(0);
            let hz = if (1..=8).contains(&raw) { 1000 / raw as u32 } else { 0 };
            return Ok(Some(ReportRateInfo {
                feature: feature_id::REPORT_RATE,
                current_hz: hz,
                supported_hz: supported,
                raw,
            }));
        }
        Ok(None)
    }

    /// Repasse en mode hôte (logiciel) si un profil embarqué est actif.
    fn ensure_host_mode(&mut self) -> Result<()> {
        let Some(info) = self.client.feature(feature_id::ONBOARD_PROFILES)? else {
            return Ok(());
        };
        let mode = self.client.request_raw(info.index, 2, &[])?;
        if mode.byte(0) == Some(0x01) {
            self.client.request_raw(info.index, 1, &[0x02])?;
        }
        Ok(())
    }

    pub fn set_report_rate(&mut self, hz: u32) -> Result<Option<ReportRateInfo>> {
        let Some(current) = self.report_rate()? else {
            return Ok(None);
        };
        // En mode embarqué, la souris n'accepte pas l'écriture du taux de
        // rapport et ne répond pas (timeout constaté sur G502 X PLUS réelle).
        // Solaar recommande de désactiver les profils embarqués ; on repasse
        // donc automatiquement en mode hôte pour que le réglage s'applique.
        self.ensure_host_mode()?;
        match current.feature {
            feature_id::EXTENDED_REPORT_RATE => {
                let index = match hz {
                    125 => 0u8,
                    250 => 1,
                    500 => 2,
                    1000 => 3,
                    2000 => 4,
                    4000 => 5,
                    8000 => 6,
                    _ => return Err(Error::InvalidResponse(format!("unsupported report rate {hz} Hz"))),
                };
                let info = self.client.feature_index(feature_id::EXTENDED_REPORT_RATE)?;
                self.client.request_raw(info, 3, &[index])?;
            }
            feature_id::REPORT_RATE => {
                let ms = match hz {
                    1000 => 1u8,
                    500 => 2,
                    333 => 3,
                    250 => 4,
                    200 => 5,
                    167 => 6,
                    143 => 7,
                    125 => 8,
                    _ => return Err(Error::InvalidResponse(format!("unsupported report rate {hz} Hz"))),
                };
                let info = self.client.feature_index(feature_id::REPORT_RATE)?;
                self.client.request_raw(info, 2, &[ms])?;
            }
            other => return Err(Error::Unsupported(other)),
        }
        self.report_rate()
    }

    pub fn smart_shift(&mut self) -> Result<Option<SmartShiftInfo>> {
        if let Some(info) = self.client.feature(feature_id::SMART_SHIFT_ENHANCED)? {
            let reply = self.client.request_raw(info.index, 1, &[])?;
            return Ok(Some(SmartShiftInfo {
                feature: feature_id::SMART_SHIFT_ENHANCED,
                mode: reply.byte(0).unwrap_or(0),
                threshold: reply.byte(1).unwrap_or(0),
                torque: reply.byte(2),
            }));
        }
        if let Some(info) = self.client.feature(feature_id::SMART_SHIFT)? {
            let reply = self.client.request_raw(info.index, 0, &[])?;
            return Ok(Some(SmartShiftInfo {
                feature: feature_id::SMART_SHIFT,
                mode: reply.byte(0).unwrap_or(0),
                threshold: reply.byte(1).unwrap_or(0),
                torque: None,
            }));
        }
        // Certaines souris (G502 X PLUS) n'exposent pas SMART_SHIFT mais
        // HIRES_WHEEL (0x2121), dont la fonction 3 lit le commutateur de
        // crantage : roue libre (1) ou roue crantée (2). La fonction 4
        // (écriture) n'est pas implémentée sur la G502 X PLUS (commutateur
        // physique) mais l'est sur d'autres modèles (MX Master 4).
        if let Some(info) = self.client.feature(feature_id::HIRES_WHEEL)? {
            let caps = self.client.request_raw(info.index, 0, &[])?;
            if caps.byte(1).unwrap_or(0) & 0x04 == 0 {
                return Ok(None);
            }
            let reply = self.client.request_raw(info.index, 3, &[])?;
            let ratchet = reply.byte(0).unwrap_or(0) & 0x01 != 0;
            return Ok(Some(SmartShiftInfo {
                feature: feature_id::HIRES_WHEEL,
                mode: if ratchet { 2 } else { 1 },
                threshold: 0,
                torque: None,
            }));
        }
        Ok(None)
    }

    pub fn set_smart_shift(&mut self, mode: u8, threshold: u8) -> Result<Option<SmartShiftInfo>> {
        if let Some(info) = self.client.feature(feature_id::SMART_SHIFT_ENHANCED)? {
            let mut params = [0u8; 3];
            params[0] = mode;
            params[1] = threshold;
            if let Some(current) = self.smart_shift()? {
                if let Some(torque) = current.torque {
                    params[2] = torque;
                }
            }
            self.client.request_raw(info.index, 2, &params)?;
            return self.smart_shift();
        }
        if let Some(info) = self.client.feature(feature_id::SMART_SHIFT)? {
            self.client.request_raw(info.index, 1, &[mode, threshold])?;
            return self.smart_shift();
        }
        if let Some(info) = self.client.feature(feature_id::HIRES_WHEEL)? {
            let caps = self.client.request_raw(info.index, 0, &[])?;
            if caps.byte(1).unwrap_or(0) & 0x04 == 0 {
                return Ok(None);
            }
            let ratchet = match mode {
                1 => 0x00u8,
                2 => 0x01u8,
                _ => {
                    return Err(Error::InvalidResponse(
                        "SmartShift automatique non pris en charge par ce matériel : choisissez roue libre ou roue crantée".into(),
                    ))
                }
            };
            match self.client.request_raw(info.index, 4, &[ratchet]) {
                Ok(_) => return self.smart_shift(),
                // G502 X PLUS : fn 4 ne répond jamais (testé avec [00], [00 00],
                // [01], [01 00]) ; le crantage y est un commutateur physique.
                Err(Error::Timeout { .. }) => {
                    return Err(Error::InvalidResponse(
                        "crantage de la molette en lecture seule sur ce périphérique (commutateur physique) : impossible à modifier par logiciel".into(),
                    ))
                }
                Err(err) => return Err(err),
            }
        }
        Ok(None)
    }

    pub fn onboard(&mut self) -> Result<Option<OnboardInfo>> {
        let Some(info) = self.client.feature(feature_id::ONBOARD_PROFILES)? else {
            return Ok(None);
        };
        let reply = self.client.request_raw(info.index, 0, &[])?;
        if reply.data.len() < 10 {
            return Ok(None);
        }
        let onboard = OnboardInfo {
            memory_model: reply.data[0],
            profile_format: reply.data[1],
            macro_format: reply.data[2],
            profile_count: reply.data[3],
            buttons: reply.data[5],
            sectors: reply.data[6],
            sector_size: be_u16(&reply.data, 7).unwrap_or(0),
            onboard_mode: false,
            active_profile: None,
            active_sector: 0,
            headers: Vec::new(),
        };
        Ok(Some(onboard))
    }

    pub fn onboard_full(&mut self) -> Result<Option<OnboardInfo>> {
        let Some(mut onboard) = self.onboard()? else {
            return Ok(None);
        };
        let index = self.client.feature_index(feature_id::ONBOARD_PROFILES)?;
        let mode_reply = self.client.request_raw(index, 2, &[])?;
        onboard.onboard_mode = mode_reply.byte(0) == Some(0x01);
        if onboard.onboard_mode {
            if let Ok(active) = self.client.request_raw(index, 4, &[]) {
                if active.data.len() >= 2 {
                    onboard.active_sector = active.data[0];
                    onboard.active_profile = Some(active.data[1]);
                }
            }
        }
        let mut sector_base = 0x00u8;
        let mut offset = 0u8;
        let mut headers = Vec::new();
        for _ in 0..32 {
            let reply = match self.client.request_raw(index, 5, &[sector_base, 0x00, 0x00, offset]) {
                Ok(r) => r,
                Err(Error::DeviceError { .. }) => break,
                Err(err) => return Err(err),
            };
            if offset == 0 && headers.is_empty() && offset == 0 {
                let first_four = reply.data.get(0..4).unwrap_or(&[]);
                if first_four == [0, 0, 0, 0] || first_four == [0xFF, 0xFF, 0xFF, 0xFF] {
                    sector_base = 0x01;
                    let reply_rom = self.client.request_raw(index, 5, &[sector_base, 0x00, 0x00, offset])?;
                    if let Some(header) = parse_profile_header(&reply_rom) {
                        headers.push(header);
                    }
                    offset = offset.wrapping_add(4);
                    continue;
                }
            }
            match parse_profile_header(&reply) {
                Some(header) => headers.push(header),
                None => break,
            }
            offset = offset.saturating_add(4);
        }
        onboard.headers = headers;
        Ok(Some(onboard))
    }

    /// Probes RGB_EFFECTS (0x8071) and PER_KEY_LIGHTING_V2 (0x8081).
    pub fn rgb_info(&mut self) -> Result<Option<RgbInfo>> {
        let rgb_feat = self.client.feature(feature_id::RGB_EFFECTS)?;
        let pk_feat = self.client.feature(feature_id::PER_KEY_LIGHTING_V2)?;
        if rgb_feat.is_none() && pk_feat.is_none() {
            return Ok(None);
        }

        let mut zone_count = 0u8;
        let mut readable = false;
        let mut zones = Vec::new();
        if let Some(info) = rgb_feat {
            let reply = self.client.request_raw(info.index, 0, &[0xFF, 0xFF, 0x00])?;
            zone_count = reply.byte(2).unwrap_or(0);
            let caps_lo = be_u16(&reply.data, 3).unwrap_or(0);
            let caps_hi = be_u16(&reply.data, 5).unwrap_or(0);
            readable = ((caps_hi | caps_lo) & 0x01) != 0;
            for zone in 0..zone_count.min(8) {
                let zreply = match self.client.request_raw(info.index, 0, &[zone, 0xFF, 0x00]) {
                    Ok(r) => r,
                    Err(Error::DeviceError { .. }) => continue,
                    Err(err) => return Err(err),
                };
                let location = be_u16(&zreply.data, 2).unwrap_or(0);
                let count = zreply.byte(4).unwrap_or(0).min(16);
                let mut effects = Vec::new();
                for effect in 0..count {
                    let ereply = match self.client.request_raw(info.index, 0, &[zone, effect, 0x00]) {
                        Ok(r) => r,
                        Err(Error::DeviceError { .. }) => continue,
                        Err(err) => return Err(err),
                    };
                    if let Some(id) = be_u16(&ereply.data, 2) {
                        effects.push(RgbEffectEntry {
                            index: effect,
                            id,
                            capabilities: be_u16(&ereply.data, 4).unwrap_or(0),
                            period: be_u16(&ereply.data, 6).unwrap_or(0),
                        });
                    }
                }
                zones.push(RgbZoneInfo {
                    index: zone,
                    location,
                    effects,
                });
            }
        }

        let mut led_ids = Vec::new();
        if let Some(pk) = pk_feat {
            let mut bitmap = Vec::new();
            for page in 0..3u8 {
                let reply = match self.client.request_raw(pk.index, 0, &[0x00, page]) {
                    Ok(r) => r,
                    Err(Error::DeviceError { .. }) => break,
                    Err(err) => return Err(err),
                };
                if reply.data.len() > 2 {
                    bitmap.extend_from_slice(&reply.data[2..]);
                }
            }
            for i in 1..255usize {
                let byte_idx = i / 8;
                let bit_idx = i % 8;
                if let Some(byte) = bitmap.get(byte_idx) {
                    if (byte >> bit_idx) & 0x01 != 0 {
                        led_ids.push(i as u8);
                    }
                }
            }
        }

        Ok(Some(RgbInfo {
            zone_count,
            readable,
            mode: 0,
            last_color: None,
            zones,
            led_ids,
            live_leds: None,
        }))
    }

    /// Requête HID++ avec nouvelle tentative sur erreur transitoire BUSY (0x08).
    fn request_with_busy_retry(
        &mut self,
        feature_index: u8,
        function: u8,
        params: &[u8],
    ) -> Result<Reply> {
        const BACKOFF_MS: [u64; 3] = [30, 60, 90];
        let mut last_err = None;
        for attempt in 0..=BACKOFF_MS.len() {
            match self.client.request_raw(feature_index, function, params) {
                Ok(reply) => return Ok(reply),
                Err(err @ Error::DeviceError { code: 0x08, .. }) if attempt < BACKOFF_MS.len() => {
                    last_err = Some(err);
                    std::thread::sleep(std::time::Duration::from_millis(BACKOFF_MS[attempt]));
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err.unwrap_or(Error::DeviceError {
            feature: feature_index,
            function,
            code: 0x08,
        }))
    }

    fn rgb_zone_effects(&mut self, feature_index: u8, zone: u8) -> Result<Vec<RgbEffectEntry>> {
        let info = self.client.request_raw(feature_index, 0, &[zone, 0xFF, 0x00])?;
        let count = info.byte(4).unwrap_or(0).min(16);
        let mut effects = Vec::new();
        for effect in 0..count {
            let reply = match self.client.request_raw(feature_index, 0, &[zone, effect, 0x00]) {
                Ok(reply) => reply,
                Err(Error::DeviceError { .. }) => continue,
                Err(err) => return Err(err),
            };
            if let Some(id) = be_u16(&reply.data, 2) {
                effects.push(RgbEffectEntry {
                    index: effect,
                    id,
                    capabilities: be_u16(&reply.data, 4).unwrap_or(0),
                    period: be_u16(&reply.data, 6).unwrap_or(0),
                });
            }
        }
        Ok(effects)
    }

    fn scale_rgb(color: [u8; 3], brightness: u8) -> [u8; 3] {
        let scale = brightness.min(100) as u32;
        [
            ((color[0] as u32 * scale + 50) / 100) as u8,
            ((color[1] as u32 * scale + 50) / 100) as u8,
            ((color[2] as u32 * scale + 50) / 100) as u8,
        ]
    }

    /// Lit l'état de contrôle logiciel RGB (`0x8071 fn 5 [0x00]`).
    /// Renvoie `(mode, flags)` où `mode == 3` signifie contrôle logiciel actif.
    pub fn rgb_sw_control(&mut self) -> Result<Option<(u8, u8)>> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(None);
        };
        let reply = self.request_with_busy_retry(info.index, 5, &[0x00])?;
        Ok(Some((
            reply.byte(1).unwrap_or(0),
            reply.byte(2).unwrap_or(0),
        )))
    }

    /// Lit les délais firmware d'inactivité et de veille RGB (`0x8071 fn 7 [0x00]`).
    /// Renvoie `(idle_secs, sleep_secs)`.
    pub fn rgb_timers(&mut self) -> Result<Option<(u16, u16)>> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(None);
        };
        let reply = self.request_with_busy_retry(info.index, 7, &[0x00])?;
        if reply.data.len() < 7 {
            return Ok(None);
        }
        let idle = be_u16(&reply.data, 3).unwrap_or(0);
        let sleep = be_u16(&reply.data, 5).unwrap_or(0);
        Ok(Some((idle, sleep)))
    }

    /// Lit le mode d'alimentation RGB (`0x8071 fn 8 [0x00]`).
    /// Renvoie `Some(1)` (actif) ou `Some(3)` (en veille), ou `None` si indisponible.
    pub fn rgb_power_mode(&mut self) -> Result<Option<u8>> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(None);
        };
        match self.request_with_busy_retry(info.index, 8, &[0x00]) {
            Ok(reply) => Ok(reply.byte(1)),
            Err(Error::DeviceError { .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Réveille le sous-système RGB si le firmware est en veille (`0x8071 fn 8 [0x01, 0x01, 0x00]`).
    pub fn rgb_wake(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(false);
        };
        match self.request_with_busy_retry(info.index, 8, &[0x01, 0x01, 0x00]) {
            Ok(_) => Ok(true),
            Err(Error::DeviceError { .. }) => Ok(false),
            Err(err) => Err(err),
        }
    }

    /// Requête de diagnostic brute sur l'état RGB (`0x8071 fn 5/7/8`, `0x8100 fn 2`, `rgb_info`).
    pub fn rgb_diag(&mut self) -> Result<RgbDiagInfo> {
        let onboard_mode = self.onboard_mode_code().ok().flatten();
        let (sw_control_raw, timers_raw, power_mode_raw) =
            if let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? {
                let sw = self
                    .request_with_busy_retry(info.index, 5, &[0x00])
                    .ok()
                    .map(|r| r.data);
                let timers = self
                    .request_with_busy_retry(info.index, 7, &[0x00])
                    .ok()
                    .map(|r| r.data);
                let power = self
                    .request_with_busy_retry(info.index, 8, &[0x00])
                    .ok()
                    .map(|r| r.data);
                (sw, timers, power)
            } else {
                (None, None, None)
            };
        let rgb_info = self.rgb_info().ok().flatten();
        Ok(RgbDiagInfo {
            onboard_mode,
            sw_control_raw,
            timers_raw,
            power_mode_raw,
            rgb_info,
        })
    }

    /// Prend le contrôle logiciel RGB en suivant la séquence Solaar :
    /// désactive la gestion embarquée (`0x8101 fn 6 [0x05]` ou `0x8100 fn 1 [0x02]`),
    /// réveille l'éclairage uniquement s'il était en veille (`0x8071 fn 8`),
    /// puis réclame `0x8071 fn 5 [0x01, 0x03, 0x04]`.
    pub fn rgb_claim(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(false);
        };
        if let Some(pm) = self.client.feature(feature_id::PROFILE_MANAGEMENT)? {
            self.request_with_busy_retry(pm.index, 6, &[0x05])?;
        } else if let Some(onb) = self.client.feature(feature_id::ONBOARD_PROFILES)? {
            if self.onboard_mode_code()? == Some(0x01) {
                self.request_with_busy_retry(onb.index, 1, &[0x02])?;
            }
        }
        let was_sleeping = matches!(self.rgb_power_mode().ok().flatten(), Some(mode) if mode != 1);
        if was_sleeping {
            let _ = self.rgb_wake();
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        self.request_with_busy_retry(info.index, 5, &[0x01, 0x03, 0x04])?;
        Ok(true)
    }

    /// Applique un effet RGB complet (0x8071) sur une zone selon les formats de
    /// paramètres documentés par Solaar. Renvoie `Ok(false)` si la fonction ou
    /// l'effet demandé n'est pas exposé par la zone.
    pub fn rgb_set_effect(&mut self, zone: u8, effect: RgbZoneEffect) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(false);
        };
        if zone >= 8 {
            return Err(Error::InvalidResponse(format!(
                "RGB zone index {zone} is out of range"
            )));
        }
        let entries = self.rgb_zone_effects(info.index, zone)?;
        let find_id = |target: u16| entries.iter().find(|entry| entry.id == target).map(|e| (e.index, e.id));

        let mut params = [0u8; 10];
        let Some((effect_idx, _matched_id)) = (match effect {
            RgbZoneEffect::Off => find_id(0x0000).or_else(|| find_id(0x0001)),
            RgbZoneEffect::Fixed { color, brightness } => {
                let scaled = Self::scale_rgb(color, brightness);
                params[0] = scaled[0];
                params[1] = scaled[1];
                params[2] = scaled[2];
                params[3] = 0x02;
                find_id(0x0001)
            }
            RgbZoneEffect::Cycle { period_ms, brightness } => {
                let p = period_ms.max(100).to_be_bytes();
                let bright = brightness.min(100);
                if let Some(found) = find_id(0x0015) {
                    params[1] = 255;
                    params[6] = p[0];
                    params[7] = p[1];
                    params[8] = bright;
                    Some(found)
                } else if let Some(found) = find_id(0x0003) {
                    params[5] = p[0];
                    params[6] = p[1];
                    params[7] = bright;
                    Some(found)
                } else {
                    None
                }
            }
            RgbZoneEffect::Breathing {
                color,
                period_ms,
                brightness,
            } => {
                let p = period_ms.max(100).to_be_bytes();
                params[0] = color[0];
                params[1] = color[1];
                params[2] = color[2];
                params[3] = p[0];
                params[4] = p[1];
                params[6] = brightness.min(100);
                find_id(0x000A)
            }
            RgbZoneEffect::Wave {
                period_ms,
                brightness,
                direction,
            } => {
                let p = period_ms.max(100).to_be_bytes();
                let bright = brightness.min(100);
                if let Some(found) = find_id(0x0016) {
                    params[1] = 255;
                    params[6] = p[0];
                    params[7] = p[1];
                    params[8] = bright;
                    params[9] = direction;
                    Some(found)
                } else if let Some(found) = find_id(0x0004) {
                    params[6] = p[0];
                    params[7] = p[1];
                    params[9] = direction;
                    Some(found)
                } else {
                    None
                }
            }
            RgbZoneEffect::Ripple { color, period_ms } => {
                let rp = (period_ms / 100).clamp(2, 200).to_be_bytes();
                if let Some(found) = find_id(0x0017) {
                    params[0] = color[0];
                    params[1] = color[1];
                    params[2] = color[2];
                    params[3] = 255;
                    params[6] = rp[0];
                    params[7] = rp[1];
                    Some(found)
                } else if let Some(found) = find_id(0x000B) {
                    params[0] = color[0];
                    params[1] = color[1];
                    params[2] = color[2];
                    params[4] = rp[0];
                    params[5] = rp[1];
                    Some(found)
                } else {
                    None
                }
            }
        }) else {
            return Ok(false);
        };

        self.rgb_claim()?;
        let mut payload = [0u8; 13];
        payload[0] = zone;
        payload[1] = effect_idx;
        payload[2..12].copy_from_slice(&params);
        payload[12] = 0x01;
        self.request_with_busy_retry(info.index, 1, &payload)?;
        Ok(true)
    }

    /// Couleur fixe contrôlée par l'hôte via `rgb_set_effect`.
    pub fn rgb_set_color(&mut self, zone: u8, rgb: [u8; 3]) -> Result<bool> {
        self.rgb_set_effect(
            zone,
            RgbZoneEffect::Fixed {
                color: rgb,
                brightness: 100,
            },
        )
    }

    /// Prend le contrôle logiciel 0x8071 et désactive le moteur d'effets
    /// interne pour permettre l'adressage LED par LED (0x8081) sur G502 X PLUS.
    pub fn rgb_prepare_per_led(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(self.client.feature(feature_id::PER_KEY_LIGHTING_V2)?.is_some());
        };
        let count = self
            .client
            .request_raw(info.index, 0, &[0x00, 0xFF, 0x00])
            .ok()
            .and_then(|r| r.byte(4))
            .unwrap_or(0);
        self.rgb_claim()?;
        let payload = [0xFF, count, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01];
        match self.request_with_busy_retry(info.index, 1, &payload) {
            Ok(_) | Err(Error::DeviceError { .. }) => Ok(true),
            Err(err) => Err(err),
        }
    }

    /// Envoie une trame couleur LED par LED (0x8081, paquets de 4 LEDs puis
    /// FrameEnd fn 7). Si `0x8081` est absente, applique la moyenne en fixe.
    pub fn rgb_set_per_led_frame(&mut self, leds: &[(u8, [u8; 3])], settle: bool) -> Result<bool> {
        if leds.is_empty() {
            return Ok(false);
        }
        if let Some(pk) = self.client.feature(feature_id::PER_KEY_LIGHTING_V2)? {
            let passes = if settle { 2 } else { 1 };
            for _ in 0..passes {
                for chunk in leds.chunks(4) {
                    let mut data = Vec::with_capacity(chunk.len() * 4);
                    for (id, color) in chunk {
                        data.push(*id);
                        data.push(color[0]);
                        data.push(color[1]);
                        data.push(color[2]);
                    }
                    self.request_with_busy_retry(pk.index, 1, &data)?;
                }
                self.request_with_busy_retry(pk.index, 7, &[0x00])?;
            }
            return Ok(true);
        }
        if self.client.feature(feature_id::RGB_EFFECTS)?.is_some() {
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            for (_, c) in leds {
                r += c[0] as u32;
                g += c[1] as u32;
                b += c[2] as u32;
            }
            let n = leds.len() as u32;
            let avg = [(r / n) as u8, (g / n) as u8, (b / n) as u8];
            return self.rgb_set_effect(
                0,
                RgbZoneEffect::Fixed {
                    color: avg,
                    brightness: 100,
                },
            );
        }
        Ok(false)
    }

    /// Returns lighting control to the onboard firmware.
    pub fn rgb_release(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::RGB_EFFECTS)? else {
            return Ok(false);
        };
        self.client.request_raw(info.index, 5, &[0x01, 0x00, 0x00])?;
        Ok(true)
    }

    pub fn set_onboard_mode(&mut self, profile: Option<u8>) -> Result<Option<OnboardInfo>> {
        let Some(index) = self.client.feature(feature_id::ONBOARD_PROFILES)?.map(|i| i.index) else {
            return Ok(None);
        };
        match profile {
            None => {
                self.client.request_raw(index, 1, &[0x02])?;
            }
            Some(slot) => {
                self.client.request_raw(index, 1, &[0x01])?;
                self.client.request_raw(index, 3, &[0x00, slot])?;
            }
        }
        self.onboard_full()
    }

    pub fn buttons(&mut self) -> Result<Vec<ButtonInfo>> {
        let Some(info) = self.client.feature(feature_id::REPROG_CONTROLS_V4)? else {
            return Ok(Vec::new());
        };
        let count_reply = self.client.request_raw(info.index, 0, &[])?;
        let count = count_reply.byte(0).unwrap_or(0).min(64);
        let mut buttons = Vec::new();
        for index in 0..count {
            let reply = match self.client.request_raw(info.index, 1, &[index]) {
                Ok(r) => r,
                Err(Error::DeviceError { .. }) => continue,
                Err(err) => return Err(err),
            };
            if reply.data.len() < 9 {
                continue;
            }
            let cid = (reply.data[0] as u16) << 8 | reply.data[1] as u16;
            let task_id = (reply.data[2] as u16) << 8 | reply.data[3] as u16;
            buttons.push(ButtonInfo {
                index,
                cid,
                task_id,
                name: control_name(cid),
                flags: reply.data[4] as u16 | (reply.data[8] as u16) << 8,
                position: reply.data[5],
                group: reply.data[6],
                group_mask: reply.data[7],
            });
        }
        Ok(buttons)
    }

    pub fn snapshot(&mut self) -> DeviceSnapshot {
        let mut errors = Vec::new();
        let mut snap = DeviceSnapshot {
            key: self.descriptor.key(),
            name: String::new(),
            product_name: self.descriptor.display_name(),
            connection: self.descriptor.connection.label().to_string(),
            device_index: self.descriptor.device_index,
            product_id: self.descriptor.product_id,
            simulated: self.descriptor.simulated,
            ..Default::default()
        };
        match self.name() {
            Ok(name) => snap.name = name.unwrap_or_default(),
            Err(err) => errors.push(format!("name: {err}")),
        }
        match self.firmware() {
            Ok(fw) => snap.firmware = fw,
            Err(err) => errors.push(format!("firmware: {err}")),
        }
        match self.battery() {
            Ok(b) => snap.battery = b,
            Err(err) => errors.push(format!("battery: {err}")),
        }
        match self.dpi() {
            Ok(d) => snap.dpi = d,
            Err(err) => errors.push(format!("dpi: {err}")),
        }
        match self.report_rate() {
            Ok(r) => snap.report_rate = r,
            Err(err) => errors.push(format!("report rate: {err}")),
        }
        match self.smart_shift() {
            Ok(s) => snap.smart_shift = s,
            Err(err) => errors.push(format!("smart shift: {err}")),
        }
        match self.onboard_full() {
            Ok(o) => snap.onboard = o,
            Err(err) => errors.push(format!("onboard: {err}")),
        }
        match self.rgb_info() {
            Ok(rgb) => snap.rgb = rgb,
            Err(err) => errors.push(format!("rgb: {err}")),
        }
        match self.buttons() {
            Ok(b) => snap.buttons = b,
            Err(err) => errors.push(format!("buttons: {err}")),
        }
        match self.client.feature_table() {
            Ok(table) => {
                snap.features = table
                    .into_iter()
                    .map(|f| FeatureEntry {
                        id: f.id,
                        name: feature_name(f.id),
                        index: f.index,
                        kind: f.kind,
                        version: f.version,
                    })
                    .collect();
            }
            Err(err) => errors.push(format!("features: {err}")),
        }
        snap.errors = errors;
        snap
    }
}


// ---------------------------------------------------------------------------
// 0x8110 — Mouse button spy (espion de boutons)
// ---------------------------------------------------------------------------
//
// Protocole vérifié en direct sur une G502 X PLUS (récepteur LIGHTSPEED) et
// recoupé avec les relevés matériels publiés (OpenLogi, G502 X PLUS) :
//   fn 0  : nombre d'emplacements (0x0B sur la G502 X PLUS)
//   fn 1  : démarre l'espion (paramètre [0x00])
//   fn 2  : arrête l'espion
//   fn 3  : lit le mappage courant (un octet par emplacement = n° de bouton
//           HID envoyé au système en mode hôte, 0 = muet)
//   fn 4  : écrit le mappage (16 octets, octets excédentaires à 0)
//
// Notifications (rapport long, non sollicitées, id d'événement 0) :
//   11 <idx> <spy> 00 <mask_hi> <mask_lo> ...
//   Le masque est un bitmap des emplacements actuellement tenus : bit S-1 =
//   emplacement S (bit 0 = clic gauche, …, bit 10 = G7). L'espion est une
//   simple écoute : il signale tous les boutons physiques, y compris ceux
//   laissés en entrée directe ; en mode hôte, le mappage 0x8110 (0 = muet)
//   décide ce qui atteint Windows. Les premiers relevés lisaient le masque
//   un octet trop loin (bits 9 à 16) : seuls les emplacements 1 à 8
//   paraissaient suivis et les rapports des emplacements 9 à 11 étaient
//   rejetés.

/// Premier emplacement suivi par l'espion (bit 0 de la notification).
pub const SPY_SLOT_FIRST: u8 = 1;
/// Nombre maximal d'emplacements représentables dans le masque de 16 bits.
pub const SPY_SLOT_COUNT: u8 = 16;

/// Masque de notification de l'emplacement `slot` (1..=16) : bit `slot - 1`.
pub fn spy_slot_bit(slot: u8) -> Option<u16> {
    if (SPY_SLOT_FIRST..=SPY_SLOT_COUNT).contains(&slot) {
        Some(1u16 << (slot - 1))
    } else {
        None
    }
}

/// Emplacements tenus d'après un masque d'espion (bit S-1 = emplacement S).
pub fn spy_slots_of_mask(mask: u16) -> Vec<u8> {
    (SPY_SLOT_FIRST..=SPY_SLOT_COUNT)
        .filter(|slot| mask & spy_slot_bit(*slot).unwrap_or(0) != 0)
        .collect()
}

/// Interprète une notification de l'espion (rapport long). Renvoie le masque
/// des emplacements tenus (0 = tout relâché), ou `None` si le rapport n'est
/// pas une notification de l'espion.
pub fn parse_spy_notification(report: &[u8], device_index: u8, spy_index: u8) -> Option<u16> {
    if report.len() < 6 || report[0] != crate::protocol::REPORT_LONG {
        return None;
    }
    if !crate::protocol::report_is_for_device(report, device_index) {
        return None;
    }
    if report[2] != spy_index || report[3] != 0x00 {
        return None;
    }
    Some(u16::from_be_bytes([report[4], report[5]]))
}

impl<T: Transport> Device<T> {
    /// Vrai si le périphérique expose l'espion de boutons (0x8110).
    pub fn has_spy(&mut self) -> bool {
        matches!(self.client.feature(feature_id::MOUSE_BUTTON_SPY), Ok(Some(_)))
    }

    /// Index de la fonction 0x8110, s'il existe.
    pub fn spy_index(&mut self) -> Result<Option<u8>> {
        Ok(self.client.feature(feature_id::MOUSE_BUTTON_SPY)?.map(|info| info.index))
    }

    /// Nombre d'emplacements de boutons suivis (fn 0). 0 si la fonction est absente.
    pub fn spy_count(&mut self) -> Result<u8> {
        let Some(info) = self.client.feature(feature_id::MOUSE_BUTTON_SPY)? else {
            return Ok(0);
        };
        let reply = self.client.request_raw(info.index, 0, &[])?;
        Ok(reply.byte(0).unwrap_or(0))
    }

    /// Démarre l'espion (fn 1). Renvoie faux si la fonction 0x8110 est absente.
    pub fn spy_start(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::MOUSE_BUTTON_SPY)? else {
            return Ok(false);
        };
        self.request_with_busy_retry(info.index, 1, &[0x00])?;
        Ok(true)
    }

    /// Arrête l'espion (fn 2). Tolérant : une erreur de périphérique (espion
    /// déjà arrêté) n'est pas remontée.
    pub fn spy_stop(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::MOUSE_BUTTON_SPY)? else {
            return Ok(false);
        };
        match self.request_with_busy_retry(info.index, 2, &[]) {
            Ok(_) | Err(Error::DeviceError { .. }) => Ok(true),
            Err(err) => Err(err),
        }
    }

    /// Lit le mappage courant (fn 3) : un octet par emplacement (n° de bouton
    /// HID émis en mode hôte, 0 = muet). Vide si la fonction est absente.
    pub fn spy_mapping(&mut self) -> Result<Vec<u8>> {
        let Some(info) = self.client.feature(feature_id::MOUSE_BUTTON_SPY)? else {
            return Ok(Vec::new());
        };
        let reply = self.request_with_busy_retry(info.index, 3, &[])?;
        Ok(reply.data.into_iter().take(16).collect())
    }

    /// Écrit le mappage (fn 4). `mapping` : un octet par emplacement dans
    /// l'ordre des emplacements 1..N ; complété à 16 octets par des zéros.
    /// Un octet à 0 rend l'emplacement muet côté hôte (l'espion continue de
    /// signaler ses appuis).
    pub fn spy_set_mapping(&mut self, mapping: &[u8]) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::MOUSE_BUTTON_SPY)? else {
            return Ok(false);
        };
        if mapping.len() > 16 {
            return Err(Error::InvalidResponse(format!(
                "spy mapping has {} entries, at most 16 are allowed",
                mapping.len()
            )));
        }
        let mut params = [0u8; 16];
        params[..mapping.len()].copy_from_slice(mapping);
        self.request_with_busy_retry(info.index, 4, &params)?;
        Ok(true)
    }

    /// Dépile d'abord les notifications mises en tampon pendant d'autres
    /// requêtes HID++, puis lit le transport en mode non bloquant (FIFO) et
    /// attend au plus `timeout_ms` si rien n'est prêt. Propage les erreurs
    /// de transport réelles au lieu de les avaler.
    pub fn spy_poll(&mut self, spy_index: u8, timeout_ms: i32) -> Result<Option<u16>> {
        let timeout_ms = timeout_ms.clamp(0, 1000);
        // 1. Notifications espion préservées pendant les requêtes HID++ entrelacées.
        while let Some(report) = self.client.pop_notification() {
            if let Some(mask) =
                parse_spy_notification(&report, self.client.device_index, spy_index)
            {
                return Ok(Some(mask));
            }
        }
        let mut buf = [0u8; 64];
        // 2. Vidange non bloquante FIFO : retourne le premier événement espion
        //    et met les suivants en file d'attente pour ne perdre aucun clic/relâchement.
        let mut first: Option<u16> = None;
        for _ in 0..16 {
            match self.client.transport_mut().recv(&mut buf, 0) {
                Ok(0) => break,
                Ok(n) => {
                    if let Some(mask) =
                        parse_spy_notification(&buf[..n], self.client.device_index, spy_index)
                    {
                        if first.is_none() {
                            first = Some(mask);
                        } else {
                            self.client.push_notification(buf[..n].to_vec());
                        }
                    }
                }
                Err(err) => {
                    if let Some(mask) = first {
                        return Ok(Some(mask));
                    }
                    return Err(err);
                }
            }
        }
        if let Some(mask) = first {
            return Ok(Some(mask));
        }
        if timeout_ms <= 0 {
            return Ok(None);
        }
        let started = std::time::Instant::now();
        loop {
            let remaining = timeout_ms as i64 - started.elapsed().as_millis() as i64;
            if remaining <= 0 {
                return Ok(None);
            }
            match self.client.transport_mut().recv(&mut buf, remaining as i32) {
                Ok(0) => return Ok(None),
                Ok(n) => {
                    if let Some(mask) =
                        parse_spy_notification(&buf[..n], self.client.device_index, spy_index)
                    {
                        return Ok(Some(mask));
                    }
                    // Rapport sans rapport (keepalive, autre notification) : on continue.
                }
                Err(err) => return Err(err),
            }
        }
    }

    pub fn clear_spy_notifications(&mut self) {
        self.client.clear_notifications();
    }

    pub fn simulate_sleep_reset(&mut self, reset_onboard: bool) {
        self.client.transport_mut().simulate_sleep_reset(reset_onboard);
    }

    /// Force le mode hôte (logiciel) : fn 1 [0x02] de 0x8100. Sans effet si
    /// le périphérique n'expose pas les profils embarqués.
    pub fn set_host_mode(&mut self) -> Result<bool> {
        let Some(info) = self.client.feature(feature_id::ONBOARD_PROFILES)? else {
            return Ok(false);
        };
        self.request_with_busy_retry(info.index, 1, &[0x02])?;
        Ok(true)
    }

    /// Lit le mode courant de 0x8100 (fn 2) : 0x01 = embarqué, 0x02 = hôte.
    pub fn onboard_mode_code(&mut self) -> Result<Option<u8>> {
        let Some(info) = self.client.feature(feature_id::ONBOARD_PROFILES)? else {
            return Ok(None);
        };
        let reply = self.request_with_busy_retry(info.index, 2, &[])?;
        Ok(reply.byte(0))
    }
}

fn parse_profile_header(reply: &Reply) -> Option<ProfileHeader> {
    if reply.data.len() < 3 {
        return None;
    }
    let sector = be_u16(&reply.data, 0)?;
    if sector == 0xFFFF {
        return None;
    }
    Some(ProfileHeader {
        sector,
        enabled: reply.data[2] != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_plain_and_ranged_dpi_entries() {
        let mut bytes = Vec::new();
        for dpi in [400u16, 800, 1200] {
            bytes.extend_from_slice(&dpi.to_be_bytes());
        }
        bytes.extend_from_slice(&(0xE000u16 | 200).to_be_bytes());
        bytes.extend_from_slice(&(10000u16).to_be_bytes());
        bytes.extend_from_slice(&[0, 0]);
        let list = decode_dpi_list(&bytes);
        assert_eq!(&list[..3], &[400, 800, 1200]);
        assert!(list.contains(&10000));
        assert_eq!(list[list.len() - 1], 10000);
        assert!(list.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn stops_decoding_at_zero_terminator() {
        let list = decode_dpi_list(&[0x03, 0x20, 0x06, 0x40, 0x00, 0x00, 0x0C, 0x80]);
        assert_eq!(list, vec![800, 1600]);
    }

    #[test]
    fn ignores_malformed_range_entry() {
        let list = decode_dpi_list(&[0xE0, 0x00, 0x10, 0x00]);
        assert!(list.is_empty());
    }

    #[test]
    fn estimates_battery_percentage_endpoints_and_midpoint() {
        assert_eq!(estimate_battery_percentage(5000), 100);
        assert_eq!(estimate_battery_percentage(3000), 0);
        assert_eq!(estimate_battery_percentage(4186), 100);
        assert_eq!(estimate_battery_percentage(3500), 0);
        let mid = estimate_battery_percentage(3778);
        assert_eq!(mid, 40);
        let between = estimate_battery_percentage(3794);
        assert!((44..=46).contains(&between));
    }

    #[test]
    fn spy_slot_bit_and_mask_layout() {
        assert_eq!(spy_slot_bit(0), None);
        assert_eq!(spy_slot_bit(1), Some(0x0001));
        assert_eq!(spy_slot_bit(2), Some(0x0002));
        assert_eq!(spy_slot_bit(3), Some(0x0004));
        assert_eq!(spy_slot_bit(4), Some(0x0008));
        assert_eq!(spy_slot_bit(5), Some(0x0010));
        assert_eq!(spy_slot_bit(9), Some(0x0100));
        assert_eq!(spy_slot_bit(10), Some(0x0200));
        assert_eq!(spy_slot_bit(11), Some(0x0400));
        assert_eq!(spy_slot_bit(12), Some(0x0800));
        assert_eq!(spy_slot_bit(16), Some(0x8000));
        assert_eq!(spy_slot_bit(17), None);
        assert_eq!(spy_slots_of_mask(0x0010), vec![5]);
        assert_eq!(spy_slots_of_mask(0x0410), vec![5, 11]);
        assert_eq!(spy_slots_of_mask(0x0001), vec![1]);
        assert!(spy_slots_of_mask(0).is_empty());
        // Les 11 boutons de la G502 X PLUS tiennent dans les bits 0 à 10.
        let all: Vec<u8> = (1..=11).collect();
        assert_eq!(spy_slots_of_mask(0x07FF), all);
    }

    #[test]
    fn parses_spy_notification_reports() {
        let mut report = [0u8; 20];
        report[0] = crate::protocol::REPORT_LONG;
        report[1] = 0x01;
        report[2] = 0x0C;
        report[3] = 0x00;
        report[4] = 0x00;
        report[5] = 0x10;
        assert_eq!(parse_spy_notification(&report, 0x01, 0x0C), Some(0x0010));
        // Appui simultané de G9 (bit 8) et G5 (bit 4) : octet haut non nul.
        report[4] = 0x01;
        report[5] = 0x10;
        assert_eq!(parse_spy_notification(&report, 0x01, 0x0C), Some(0x0110));
        // Mauvais emplacement de fonction, autre périphérique, autre sous-ID.
        assert_eq!(parse_spy_notification(&report, 0x01, 0x0B), None);
        assert_eq!(parse_spy_notification(&report, 0x02, 0x0C), None);
        report[3] = 0x08;
        assert_eq!(parse_spy_notification(&report, 0x01, 0x0C), None);
        // Relâchement.
        report[3] = 0x00;
        report[4] = 0x00;
        report[5] = 0x00;
        assert_eq!(parse_spy_notification(&report, 0x01, 0x0C), Some(0));
        assert_eq!(parse_spy_notification(&report[..6], 0x01, 0x0C), Some(0));
        assert_eq!(parse_spy_notification(&report[..5], 0x01, 0x0C), None);
    }

    #[test]
    fn labels_known_controls_and_falls_back() {
        assert_eq!(control_name(0x0050), "Left click");
        assert!(control_name(0xABCD).contains("ABCD"));
    }

    #[test]
    fn spy_notifications_survive_interleaved_requests() {
        use crate::protocol::{function_byte, REPORT_LONG, SW_ID};
        use crate::transport::testing::ScriptedTransport;

        let make_spy = |mask: u16| -> Vec<u8> {
            let mut r = vec![0u8; 20];
            r[0] = REPORT_LONG;
            r[1] = 0xFF;
            r[2] = 11;
            r[3] = 0x00;
            r[4..6].copy_from_slice(&mask.to_be_bytes());
            r
        };

        let mut onboard_reply = vec![0u8; 20];
        onboard_reply[0] = REPORT_LONG;
        onboard_reply[1] = 0xFF;
        onboard_reply[2] = 9;
        onboard_reply[3] = function_byte(2, SW_ID);
        onboard_reply[4] = 0x02;

        let transport = ScriptedTransport::new([
            make_spy(0x0010),
            make_spy(0x0000),
            onboard_reply,
        ]);
        let mut client = crate::client::Client::new(transport, 0xFF);
        let reply = client.request_raw(9, 2, &[]).unwrap();
        assert_eq!(reply.byte(0), Some(0x02));

        let desc = crate::mock::simulated_descriptor();
        let mut device = Device::new(client, desc);
        assert_eq!(device.spy_poll(11, 0).unwrap(), Some(0x0010));
        assert_eq!(device.spy_poll(11, 0).unwrap(), Some(0x0000));
        assert_eq!(device.spy_poll(11, 0).unwrap(), None);
    }
}
