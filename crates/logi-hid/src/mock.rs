use std::collections::{BTreeMap, VecDeque};

use crate::client::Client;
use crate::device::{Connection, Device, DeviceDescriptor};
use crate::error::{Error, Result};
use crate::protocol::*;
use crate::transport::Transport;

const SIM_NAME: &str = "G502 X PLUS (Simulated)";
const SIM_PID: u16 = 0xC099;
const SIM_FEATURE_COUNT: u8 = 12;

struct SimButton {
    cid: u16,
    flags: u8,
    position: u8,
    group: u8,
    group_mask: u8,
    flags2: u8,
}

pub struct SimulatedDevice {
    device_index: u8,
    pending: VecDeque<Vec<u8>>,
    dpi: u16,
    dpi_default: u16,
    report_rate_index: u8,
    smart_shift_mode: u8,
    smart_shift_threshold: u8,
    battery_percent: u8,
    onboard_mode: bool,
    active_profile: u8,
    profile_headers: Vec<(u16, bool)>,
    buttons: Vec<SimButton>,
    sent_requests: u64,
    pub sw_control: bool,
    pub sw_flags: u8,
    pub idle_secs: u16,
    pub sleep_secs: u16,
    pub power_mode: u8,
    pub rgb_color: Option<[u8; 3]>,
    pub rgb_effect_id: Option<u16>,
    pub per_led_colors: BTreeMap<u8, [u8; 3]>,
    /// Espion de boutons (0x8110) : état et mappage simulés.
    spy_running: bool,
    pub spy_mapping: [u8; 16],
    /// Appuis simulés (masques de notification) délivrés aux appels `recv`.
    pub spy_events: VecDeque<u16>,
}

impl Default for SimulatedDevice {
    fn default() -> Self {
        Self::new(0xFF)
    }
}

impl SimulatedDevice {
    pub fn new(device_index: u8) -> Self {
        let buttons = vec![
            (0x0050, 0x00, 0x50, 0x10, 0x01, 0x00),
            (0x0051, 0x00, 0x51, 0x10, 0x02, 0x00),
            (0x0052, 0x00, 0x52, 0x10, 0x04, 0x00),
            (0x0053, 0x00, 0x53, 0x20, 0x01, 0x00),
            (0x0056, 0x00, 0x56, 0x20, 0x02, 0x00),
            (0x00C4, 0x00, 0x54, 0x40, 0x01, 0x00),
            (0x00C3, 0x00, 0x55, 0x40, 0x02, 0x00),
            (0x00CD, 0x00, 0x57, 0x40, 0x04, 0x00),
            (0x005B, 0x00, 0x58, 0x80, 0x01, 0x00),
        ]
        .into_iter()
        .map(|(cid, flags, position, group, group_mask, flags2)| SimButton {
            cid,
            flags,
            position,
            group,
            group_mask,
            flags2,
        })
        .collect();
        Self {
            device_index,
            pending: VecDeque::new(),
            dpi: 1600,
            dpi_default: 800,
            report_rate_index: 3,
            smart_shift_mode: 0,
            smart_shift_threshold: 25,
            battery_percent: 76,
            onboard_mode: false,
            active_profile: 0,
            profile_headers: vec![(1, true), (2, true), (3, true), (4, true), (5, false)],
            buttons,
            sent_requests: 0,
            sw_control: false,
            sw_flags: 0,
            idle_secs: 60,
            sleep_secs: 300,
            power_mode: 1,
            rgb_color: Some([0x00, 0x66, 0xFF]),
            rgb_effect_id: Some(0x0001),
            per_led_colors: BTreeMap::new(),
            spy_running: false,
            spy_mapping: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 0, 0, 0, 0],
            spy_events: VecDeque::new(),
        }
    }

    pub fn request_count(&self) -> u64 {
        self.sent_requests
    }

    fn feature_id_at(index: u8) -> Option<u16> {
        match index {
            0 => Some(feature_id::ROOT),
            1 => Some(feature_id::FEATURE_SET),
            2 => Some(feature_id::DEVICE_FW_VERSION),
            3 => Some(feature_id::DEVICE_NAME),
            4 => Some(feature_id::UNIFIED_BATTERY),
            5 => Some(feature_id::REPROG_CONTROLS_V4),
            6 => Some(feature_id::SMART_SHIFT),
            7 => Some(feature_id::ADJUSTABLE_DPI),
            8 => Some(feature_id::EXTENDED_REPORT_RATE),
            9 => Some(feature_id::ONBOARD_PROFILES),
            10 => Some(feature_id::RGB_EFFECTS),
            11 => Some(feature_id::MOUSE_BUTTON_SPY),
            12 => Some(feature_id::PER_KEY_LIGHTING_V2),
            _ => None,
        }
    }

    fn feature_index(feature: u16) -> Option<u8> {
        (0..=SIM_FEATURE_COUNT).find(|index| Self::feature_id_at(*index) == Some(feature))
    }

    fn feature_kind_version(feature: u16) -> (u8, u8) {
        match feature {
            feature_id::ROOT => (0x00, 0x02),
            feature_id::FEATURE_SET => (0x00, 0x01),
            feature_id::DEVICE_FW_VERSION => (0x00, 0x05),
            feature_id::DEVICE_NAME => (0x00, 0x01),
            feature_id::UNIFIED_BATTERY => (0x00, 0x04),
            feature_id::REPROG_CONTROLS_V4 => (0x00, 0x05),
            feature_id::SMART_SHIFT => (0x00, 0x01),
            feature_id::ADJUSTABLE_DPI => (0x00, 0x05),
            feature_id::EXTENDED_REPORT_RATE => (0x00, 0x02),
            feature_id::ONBOARD_PROFILES => (0x00, 0x05),
            feature_id::RGB_EFFECTS => (0x00, 0x03),
            feature_id::MOUSE_BUTTON_SPY => (0x00, 0x00),
            feature_id::PER_KEY_LIGHTING_V2 => (0x00, 0x00),
            _ => (0x00, 0x00),
        }
    }

    fn dpi_list_bytes() -> Vec<u8> {
        let mut list = Vec::new();
        for dpi in [100u16, 200, 400, 800, 1200, 1600] {
            list.extend_from_slice(&dpi.to_be_bytes());
        }
        list.extend_from_slice(&(0xE000 | 100u16).to_be_bytes());
        list.extend_from_slice(&25600u16.to_be_bytes());
        list.extend_from_slice(&[0, 0]);
        list
    }

    fn push_reply(&mut self, request: &[u8], feature_index: u8, function: u8, data: &[u8]) {
        let mut report = vec![0u8; 20];
        report[0] = REPORT_LONG;
        report[1] = request[1];
        report[2] = feature_index;
        report[3] = function_byte(function, request[3] & 0x0F);
        let n = data.len().min(16);
        report[4..4 + n].copy_from_slice(&data[..n]);
        self.pending.push_back(report);
    }

    fn push_error(&mut self, request: &[u8], feature_index: u8, function: u8, code: u8) {
        let mut report = vec![0u8; 20];
        report[0] = REPORT_LONG;
        report[1] = request[1];
        report[2] = 0xFF;
        report[3] = function_byte(function, request[3] & 0x0F);
        report[4] = feature_index;
        report[5] = function;
        report[6] = code;
        self.pending.push_back(report);
    }

    fn handle(&mut self, request: &[u8]) {
        let feature_index = request[2];
        let function = request[3] >> 4;
        let params = &request[4..];
        let Some(feature) = Self::feature_id_at(feature_index) else {
            self.push_error(request, feature_index, function, 0x08);
            return;
        };
        match feature {
            feature_id::ROOT => self.handle_root(request, function, params),
            feature_id::FEATURE_SET => self.handle_feature_set(request, function, params),
            feature_id::DEVICE_FW_VERSION => self.handle_firmware(request, function, params),
            feature_id::DEVICE_NAME => self.handle_name(request, function, params),
            feature_id::UNIFIED_BATTERY => self.handle_battery(request, function),
            feature_id::REPROG_CONTROLS_V4 => self.handle_buttons(request, function, params),
            feature_id::SMART_SHIFT => self.handle_smart_shift(request, function, params),
            feature_id::ADJUSTABLE_DPI => self.handle_dpi(request, function, params),
            feature_id::EXTENDED_REPORT_RATE => self.handle_report_rate(request, function, params),
            feature_id::ONBOARD_PROFILES => self.handle_onboard(request, function, params),
            feature_id::RGB_EFFECTS => self.handle_rgb(request, function, params),
            feature_id::MOUSE_BUTTON_SPY => self.handle_spy(request, function, params),
            feature_id::PER_KEY_LIGHTING_V2 => self.handle_per_key(request, function, params),
            _ => self.push_error(request, feature_index, function, 0x09),
        }
    }

    fn handle_root(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => {
                let id = be_u16(params, 0).unwrap_or(0);
                let data = if let Some(index) = Self::feature_index(id) {
                    let (kind, version) = Self::feature_kind_version(id);
                    vec![index, kind, version]
                } else {
                    vec![0, 0, 0]
                };
                self.push_reply(request, 0, function, &data);
            }
            1 => self.push_reply(request, 0, function, &[0x00, 0x00, 0x00, 0x5A]),
            _ => self.push_error(request, 0, function, 0x09),
        }
    }

    fn handle_feature_set(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => self.push_reply(request, 1, function, &[SIM_FEATURE_COUNT]),
            1 => {
                let index = params.first().copied().unwrap_or(0xFF);
                match Self::feature_id_at(index) {
                    Some(id) => {
                        let (kind, version) = Self::feature_kind_version(id);
                        self.push_reply(
                            request,
                            1,
                            function,
                            &[id.to_be_bytes()[0], id.to_be_bytes()[1], kind, version],
                        );
                    }
                    None => self.push_error(request, 1, function, 0x02),
                }
            }
            _ => self.push_error(request, 1, function, 0x09),
        }
    }

    fn handle_firmware(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => self.push_reply(request, 2, function, &[3]),
            1 => {
                let entity = params.first().copied().unwrap_or(0xFF);
                let mut data = vec![0u8; 16];
                match entity {
                    0 => {
                        data[0] = 0x00;
                        data[1..4].copy_from_slice(b"RQR");
                        data[4] = 0x0E;
                        data[5] = 0x02;
                        data[6..8].copy_from_slice(&0x0001u16.to_be_bytes());
                        data[9..12].copy_from_slice(b"SIM");
                        self.push_reply(request, 2, function, &data);
                    }
                    1 => {
                        data[0] = 0x01;
                        data[1..4].copy_from_slice(b"BL1");
                        data[4] = 0x40;
                        data[5] = 0x01;
                        data[9..12].copy_from_slice(b"SIM");
                        self.push_reply(request, 2, function, &data);
                    }
                    2 => {
                        data[0] = 0x02;
                        data[1] = 0x01;
                        self.push_reply(request, 2, function, &data);
                    }
                    _ => self.push_error(request, 2, function, 0x02),
                }
            }
            _ => self.push_error(request, 2, function, 0x09),
        }
    }

    fn handle_name(&mut self, request: &[u8], function: u8, params: &[u8]) {
        let bytes = SIM_NAME.as_bytes();
        match function {
            0 => self.push_reply(request, 3, function, &[bytes.len() as u8]),
            1 => {
                let offset = params.first().copied().unwrap_or(0) as usize;
                let mut data = [0u8; 16];
                if offset < bytes.len() {
                    let chunk = &bytes[offset..(offset + 16).min(bytes.len())];
                    data[..chunk.len()].copy_from_slice(chunk);
                }
                self.push_reply(request, 3, function, &data);
            }
            2 => self.push_reply(request, 3, function, &[0x03]),
            _ => self.push_error(request, 3, function, 0x09),
        }
    }

    fn handle_battery(&mut self, request: &[u8], function: u8) {
        match function {
            0 => {
                let level = if self.battery_percent >= 80 { 8 } else if self.battery_percent >= 40 { 4 } else if self.battery_percent >= 20 { 2 } else { 1 };
                self.push_reply(request, 4, function, &[self.battery_percent, level, 0x00, 0x00]);
            }
            1 => {
                let level = if self.battery_percent >= 80 { 8 } else if self.battery_percent >= 40 { 4 } else if self.battery_percent >= 20 { 2 } else { 1 };
                self.push_reply(request, 4, function, &[self.battery_percent, level, 0x00, 0x00]);
            }
            _ => self.push_error(request, 4, function, 0x09),
        }
    }

    fn handle_buttons(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => self.push_reply(request, 5, function, &[self.buttons.len() as u8]),
            1 => {
                let index = params.first().copied().unwrap_or(0xFF) as usize;
                match self.buttons.get(index) {
                    Some(button) => {
                        let mut data = vec![0u8; 11];
                        data[0..2].copy_from_slice(&button.cid.to_be_bytes());
                        data[2..4].copy_from_slice(&0u16.to_be_bytes());
                        data[4] = button.flags;
                        data[5] = button.position;
                        data[6] = button.group;
                        data[7] = button.group_mask;
                        data[8] = button.flags2;
                        self.push_reply(request, 5, function, &data);
                    }
                    None => self.push_error(request, 5, function, 0x02),
                }
            }
            _ => self.push_error(request, 5, function, 0x09),
        }
    }

    fn handle_smart_shift(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => self.push_reply(
                request,
                6,
                function,
                &[self.smart_shift_mode, self.smart_shift_threshold, 0x00, 0x00],
            ),
            1 => {
                let mode = params.first().copied().unwrap_or(0xFF);
                let threshold = params.get(1).copied().unwrap_or(self.smart_shift_threshold);
                if mode > 2 {
                    self.push_error(request, 6, function, 0x02);
                    return;
                }
                self.smart_shift_mode = mode;
                self.smart_shift_threshold = threshold;
                self.push_reply(
                    request,
                    6,
                    function,
                    &[self.smart_shift_mode, self.smart_shift_threshold],
                );
            }
            _ => self.push_error(request, 6, function, 0x09),
        }
    }

    fn handle_dpi(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => self.push_reply(request, 7, function, &[1]),
            1 => {
                let index = params.get(2).copied().unwrap_or(0) as usize;
                let list = Self::dpi_list_bytes();
                let start = index * 15;
                if start >= list.len() {
                    self.push_error(request, 7, function, 0x02);
                    return;
                }
                let mut data = vec![0u8; 16];
                data[0] = 0x00;
                let chunk = &list[start..(start + 15).min(list.len())];
                data[1..1 + chunk.len()].copy_from_slice(chunk);
                self.push_reply(request, 7, function, &data);
            }
            2 | 3 => {
                if function == 3 {
                    let dpi = be_u16(params, 1).unwrap_or(self.dpi);
                    if !(100..=25600).contains(&dpi) {
                        self.push_error(request, 7, function, 0x02);
                        return;
                    }
                    self.dpi = dpi;
                }
                let mut data = [0u8; 8];
                data[0] = 0x00;
                data[1..3].copy_from_slice(&self.dpi.to_be_bytes());
                data[3..5].copy_from_slice(&self.dpi_default.to_be_bytes());
                self.push_reply(request, 7, function, &data);
            }
            _ => self.push_error(request, 7, function, 0x09),
        }
    }

    fn handle_report_rate(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            1 => self.push_reply(request, 8, function, &[0x00, 0x7F]),
            2 => self.push_reply(request, 8, function, &[self.report_rate_index, 0x00]),
            3 => {
                // Même comportement que la G502 X PLUS réelle : en mode
                // embarqué, l'écriture du taux de rapport est refusée.
                if self.onboard_mode {
                    self.push_error(request, 8, function, 0x05);
                    return;
                }
                let index = params.first().copied().unwrap_or(0xFF);
                if index > 6 {
                    self.push_error(request, 8, function, 0x02);
                    return;
                }
                self.report_rate_index = index;
                self.push_reply(request, 8, function, &[index]);
            }
            _ => self.push_error(request, 8, function, 0x09),
        }
    }

    fn handle_onboard(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => {
                let mut data = vec![0u8; 16];
                data[0] = 0x01;
                data[1] = 0x02;
                data[2] = 0x01;
                data[3] = self.profile_headers.len() as u8;
                data[4] = 0x00;
                data[5] = self.buttons.len() as u8;
                data[6] = 0x06;
                data[7..9].copy_from_slice(&0x0100u16.to_be_bytes());
                data[9] = 0x00;
                self.push_reply(request, 9, function, &data);
            }
            1 => {
                let mode = params.first().copied().unwrap_or(0x02);
                self.onboard_mode = mode == 0x01;
                if self.onboard_mode {
                    self.sw_control = false;
                    self.sw_flags = 0;
                }
                self.push_reply(request, 9, function, &[if self.onboard_mode { 0x01 } else { 0x02 }]);
            }
            // Mode courant : 0x01 = embarqué, 0x02 = hôte (comportement réel).
            2 => self.push_reply(request, 9, function, &[if self.onboard_mode { 0x01 } else { 0x02 }]),
            3 => {
                let profile = params.get(1).copied().unwrap_or(0);
                self.active_profile = profile;
                self.push_reply(request, 9, function, &[0x00, profile]);
            }
            4 => self.push_reply(request, 9, function, &[0x00, self.active_profile]),
            5 => {
                let offset = params.get(3).copied().unwrap_or(0) as usize;
                let index = offset / 4;
                let mut data = [0u8; 16];
                match self.profile_headers.get(index) {
                    Some((sector, enabled)) => {
                        data[0..2].copy_from_slice(&sector.to_be_bytes());
                        data[2] = if *enabled { 0x01 } else { 0x00 };
                    }
                    None => {
                        data[0] = 0xFF;
                        data[1] = 0xFF;
                    }
                }
                self.push_reply(request, 9, function, &data);
            }
            _ => self.push_error(request, 9, function, 0x09),
        }
    }

    fn handle_rgb(&mut self, request: &[u8], function: u8, params: &[u8]) {
        const EFFECTS: [(u16, u16); 6] = [
            (0x0000, 0),      // Off
            (0x0001, 0),      // Static
            (0x000A, 5000),   // Breathe
            (0x0015, 5000),   // Cycle
            (0x0016, 5000),   // Wave
            (0x0017, 20),     // Ripple
        ];
        match function {
            0 => {
                let zone = params.first().copied().unwrap_or(0);
                let selector = params.get(1).copied().unwrap_or(0xFF);
                if zone == 0xFF {
                    // [0xFF, 0xFF, zone_count, 0, 0, caps_hi, caps_lo] (bit 0 = readable)
                    self.push_reply(request, 10, function, &[0xFF, 0xFF, 0x01, 0x00, 0x00, 0x00, 0x01]);
                } else if selector == 0xFF {
                    // [zone, 0, location_hi, location_lo, effect_count]
                    self.push_reply(request, 10, function, &[zone, 0, 0x00, 0x01, EFFECTS.len() as u8]);
                } else {
                    let Some(&(id, period)) = EFFECTS.get(selector as usize) else {
                        self.push_error(request, 10, function, 0x02);
                        return;
                    };
                    let idb = id.to_be_bytes();
                    let pb = period.to_be_bytes();
                    self.push_reply(
                        request,
                        10,
                        function,
                        &[zone, selector, idb[0], idb[1], 0x00, 0x00, pb[0], pb[1]],
                    );
                }
            }
            1 => {
                let zone = params.first().copied().unwrap_or(0);
                if params.len() < 13 || params[12] != 0x01 {
                    self.push_error(request, 10, function, 0x02);
                    return;
                }
                if !self.sw_control {
                    self.push_error(request, 10, function, 0x08);
                    return;
                }
                if zone == 0xFF {
                    // Artanis per-LED prep handshake
                    self.rgb_effect_id = None;
                    self.push_reply(request, 10, function, &[zone]);
                    return;
                }
                if zone != 0 {
                    self.push_error(request, 10, function, 0x03);
                    return;
                }
                let Some(&(id, _)) = EFFECTS.get(params[1] as usize) else {
                    self.push_error(request, 10, function, 0x02);
                    return;
                };
                self.rgb_effect_id = Some(id);
                if matches!(id, 0x0001 | 0x000A | 0x0017) {
                    self.rgb_color = Some([params[2], params[3], params[4]]);
                } else if id == 0x0000 {
                    self.rgb_color = Some([0, 0, 0]);
                }
                self.push_reply(request, 10, function, &[zone]);
            }
            5 => {
                // GetSWControl / SetSWControl:
                //   [0x00] -> [0x00, mode(0|3), flags]
                //   [0x01, mode, flags] -> [0x01, mode, flags]
                match params.first().copied().unwrap_or(0x00) {
                    0x00 => {
                        let mode = if self.sw_control { 3 } else { 0 };
                        self.push_reply(request, 10, function, &[0x00, mode, self.sw_flags]);
                    }
                    0x01 => {
                        let mode = params.get(1).copied().unwrap_or(0);
                        self.sw_control = mode != 0;
                        self.sw_flags = if self.sw_control { 0x03 } else { 0x00 };
                        self.push_reply(request, 10, function, &[0x01, mode, self.sw_flags]);
                    }
                    _ => self.push_error(request, 10, function, 0x02),
                }
            }
            7 => {
                // GetTimers: [0x00] -> [0, 0, 0, idle_hi, idle_lo, sleep_hi, sleep_lo]
                if params.first().copied().unwrap_or(0x00) == 0x00 {
                    let idle = self.idle_secs.to_be_bytes();
                    let sleep = self.sleep_secs.to_be_bytes();
                    self.push_reply(
                        request,
                        10,
                        function,
                        &[0x00, 0x00, 0x00, idle[0], idle[1], sleep[0], sleep[1]],
                    );
                } else {
                    self.push_error(request, 10, function, 0x02);
                }
            }
            8 => {
                // PowerMode: [0x00] read, [0x01, mode, 0x00] write (1=active, 3=sleeping)
                match params.first().copied().unwrap_or(0x00) {
                    0x00 => {
                        self.push_reply(request, 10, function, &[0x00, self.power_mode, 0x00]);
                    }
                    0x01 => {
                        self.power_mode = params.get(1).copied().unwrap_or(1);
                        self.push_reply(request, 10, function, &[0x01, self.power_mode, 0x00]);
                    }
                    _ => self.push_error(request, 10, function, 0x02),
                }
            }
            _ => self.push_error(request, 10, function, 0x09),
        }
    }

    fn handle_per_key(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => {
                let page = params.get(1).copied().unwrap_or(0);
                let mut data = [0u8; 16];
                data[1] = page;
                if page == 0 {
                    // Bits 1..=8 set -> 8 addressable LEDs (1..=8)
                    data[2] = 0xFE;
                    data[3] = 0x01;
                }
                self.push_reply(request, 12, function, &data);
            }
            1 => {
                for chunk in params.chunks_exact(4) {
                    if chunk[0] != 0 {
                        self.per_led_colors.insert(chunk[0], [chunk[1], chunk[2], chunk[3]]);
                    }
                }
                self.push_reply(request, 12, function, &[0x00]);
            }
            5 | 6 | 7 => {
                self.push_reply(request, 12, function, &[0x00]);
            }
            _ => self.push_error(request, 12, function, 0x09),
        }
    }

    fn handle_spy(&mut self, request: &[u8], function: u8, params: &[u8]) {
        match function {
            0 => self.push_reply(request, 11, function, &[11]),
            1 => {
                self.spy_running = params.first().copied().unwrap_or(0) == 0x00;
                self.push_reply(request, 11, function, &[if self.spy_running { 0 } else { 1 }]);
            }
            2 => {
                self.spy_running = false;
                self.push_reply(request, 11, function, &[0x00, 0x00]);
            }
            3 => {
                let mapping = self.spy_mapping;
                self.push_reply(request, 11, function, &mapping);
            }
            4 => {
                let n = params.len().min(16);
                self.spy_mapping = [0u8; 16];
                self.spy_mapping[..n].copy_from_slice(&params[..n]);
                self.push_reply(request, 11, function, &[0x00, 0x00, 0x00, 0x00]);
            }
            _ => self.push_error(request, 11, function, 0x09),
        }
    }

    /// Simule un appui (masque de bits) ou un relâchement (0) sur l'espion.
    pub fn push_spy_mask(&mut self, mask: u16) {
        self.spy_events.push_back(mask);
    }
}

impl Transport for SimulatedDevice {
    fn send(&mut self, report: &[u8]) -> Result<()> {
        if report.len() < 20 || report[0] != REPORT_LONG {
            return Err(Error::InvalidResponse("simulated device expects HID++ 2.0 long reports".into()));
        }
        self.sent_requests += 1;
        if report[1] != self.device_index {
            return Ok(());
        }
        self.handle(report);
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
        if let Some(reply) = self.pending.pop_front() {
            let n = reply.len().min(buf.len());
            buf[..n].copy_from_slice(&reply[..n]);
            return Ok(n);
        }
        if self.spy_running {
            if let Some(mask) = self.spy_events.pop_front() {
                let mut report = vec![0u8; 20];
                report[0] = REPORT_LONG;
                report[1] = self.device_index;
                report[2] = 11;
                report[3] = 0x00;
                report[4..6].copy_from_slice(&mask.to_be_bytes());
                let n = report.len().min(buf.len());
                buf[..n].copy_from_slice(&report[..n]);
                return Ok(n);
            }
        }
        Ok(0)
    }

    fn simulate_sleep_reset(&mut self, reset_onboard: bool) {
        self.spy_running = false;
        self.spy_mapping = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 0, 0, 0, 0];
        if reset_onboard {
            self.onboard_mode = true;
        }
    }
}

pub fn simulated_descriptor() -> DeviceDescriptor {
    DeviceDescriptor {
        path: "sim://g502x-plus".into(),
        vendor_id: crate::device::LOGITECH_VENDOR_ID,
        product_id: SIM_PID,
        product_name: "G502 X PLUS (Simulated)".into(),
        manufacturer: Some("Logitech (simulated)".into()),
        serial: Some("SIM-0001".into()),
        usage_page: crate::device::HIDPP_USAGE_PAGE,
        usage: 1,
        interface: 2,
        device_index: 0xFF,
        connection: Connection::Direct,
        simulated: true,
    }
}

pub fn simulated_client() -> Client<SimulatedDevice> {
    Client::new(SimulatedDevice::new(0xFF), 0xFF).with_label("sim://g502x-plus")
}

pub fn simulated_device() -> Device<SimulatedDevice> {
    Device::new(simulated_client(), simulated_descriptor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_device_answers_discovery_and_identity() {
        let mut device = simulated_device();
        assert_eq!(device.descriptor.display_name(), "G502 X PLUS (Simulated)");
        assert_eq!(device.name().unwrap().as_deref(), Some(SIM_NAME));
        assert!(device.client.ping());
        let table = device.supported_features();
        assert!(table.iter().any(|f| f.id == feature_id::ADJUSTABLE_DPI));
        assert!(table.iter().any(|f| f.id == feature_id::ONBOARD_PROFILES));
        assert!(table.iter().any(|f| f.id == feature_id::RGB_EFFECTS));
        assert!(!table.iter().any(|f| f.id == feature_id::EXTENDED_ADJUSTABLE_DPI));
    }

    #[test]
    fn simulated_device_handles_stateful_writes() {
        let mut device = simulated_device();
        let dpi = device.set_dpi(3200).unwrap().unwrap();
        assert_eq!(dpi.x, 3200);
        assert!(dpi.supported.contains(&3200));
        assert_eq!(dpi.min(), 100);
        assert_eq!(dpi.max(), 25600);

        let rate = device.set_report_rate(4000).unwrap().unwrap();
        assert_eq!(rate.current_hz, 4000);
        assert!(rate.supported_hz.contains(&8000));

        let shift = device.set_smart_shift(2, 40).unwrap().unwrap();
        assert_eq!(shift.mode, 2);
        assert_eq!(shift.threshold, 40);
        assert_eq!(shift.mode_label(), "Ratchet");

        let onboard = device.set_onboard_mode(Some(2)).unwrap().unwrap();
        assert!(onboard.onboard_mode);
        assert_eq!(onboard.active_profile, Some(2));
        assert_eq!(onboard.headers.len(), 5);
    }

    #[test]
    fn report_rate_write_switches_onboard_device_to_host_mode() {
        let mut device = simulated_device();
        let onboard = device.set_onboard_mode(Some(2)).unwrap().unwrap();
        assert!(onboard.onboard_mode);
        // En mode embarqué la souris refuse l'écriture : set_report_rate doit
        // repasser en mode hôte puis réussir.
        let rate = device.set_report_rate(500).unwrap().unwrap();
        assert_eq!(rate.current_hz, 500);
        let onboard = device.onboard().unwrap().unwrap();
        assert!(!onboard.onboard_mode);
    }

    #[test]
    fn simulated_battery_and_buttons() {
        let mut device = simulated_device();
        let battery = device.battery().unwrap().unwrap();
        assert_eq!(battery.percentage, Some(76));
        let buttons = device.buttons().unwrap();
        assert_eq!(buttons.len(), 9);
        assert_eq!(buttons[0].name, "Left click");
    }

    #[test]
    fn simulated_rgb_requires_sw_control_then_stores_color() {
        let mut device = simulated_device();
        let payload = [0u8, 0x01, 1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0x01];
        assert!(device.client.request_raw(10, 1, &payload).is_err());
        let info = device.rgb_info().unwrap().unwrap();
        assert_eq!(info.zone_count, 1);
        assert!(info.readable);
        assert_eq!(info.zones.len(), 1);
        assert_eq!(info.zones[0].effects.len(), 6);
        assert_eq!(info.led_ids, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(device.rgb_set_color(0, [10, 20, 30]).unwrap());
        assert_eq!(device.client.transport().rgb_color, Some([10, 20, 30]));
        assert!(device.rgb_release().unwrap());
        assert!(!device.client.transport().sw_control);
    }

    #[test]
    fn simulated_rgb_effects_and_per_led_frame() {
        use crate::features::RgbZoneEffect;
        let mut device = simulated_device();
        assert!(device.rgb_set_effect(0, RgbZoneEffect::Off).unwrap());
        assert_eq!(device.client.transport().rgb_effect_id, Some(0x0000));
        assert!(
            device
                .rgb_set_effect(0, RgbZoneEffect::Fixed { color: [100, 150, 200], brightness: 50 })
                .unwrap()
        );
        assert_eq!(device.client.transport().rgb_effect_id, Some(0x0001));
        assert_eq!(device.client.transport().rgb_color, Some([50, 75, 100]));
        assert!(
            device
                .rgb_set_effect(0, RgbZoneEffect::Cycle { period_ms: 4000, brightness: 80 })
                .unwrap()
        );
        assert_eq!(device.client.transport().rgb_effect_id, Some(0x0015));
        assert!(
            device
                .rgb_set_effect(
                    0,
                    RgbZoneEffect::Breathing { color: [10, 20, 30], period_ms: 3000, brightness: 90 }
                )
                .unwrap()
        );
        assert_eq!(device.client.transport().rgb_effect_id, Some(0x000A));
        assert!(
            device
                .rgb_set_effect(
                    0,
                    RgbZoneEffect::Wave { period_ms: 5000, brightness: 100, direction: 1 }
                )
                .unwrap()
        );
        assert_eq!(device.client.transport().rgb_effect_id, Some(0x0016));
        assert!(
            device
                .rgb_set_effect(0, RgbZoneEffect::Ripple { color: [255, 0, 128], period_ms: 2500 })
                .unwrap()
        );
        assert_eq!(device.client.transport().rgb_effect_id, Some(0x0017));

        assert!(device.rgb_prepare_per_led().unwrap());
        let leds: Vec<(u8, [u8; 3])> = (1..=8).map(|id| (id, [id * 20, 100, 255 - id * 20])).collect();
        assert!(device.rgb_set_per_led_frame(&leds, true).unwrap());
        for (id, color) in leds {
            assert_eq!(device.client.transport().per_led_colors.get(&id), Some(&color));
        }
    }

    #[test]
    fn simulated_rgb_claim_switches_onboard_and_wakes_sleep() {
        let mut device = simulated_device();
        assert!(device.set_onboard_mode(Some(1)).unwrap().unwrap().onboard_mode);
        assert_eq!(device.rgb_sw_control().unwrap(), Some((0, 0)));
        device.client.transport_mut().power_mode = 3;
        assert_eq!(device.rgb_timers().unwrap(), Some((60, 300)));
        assert_eq!(device.rgb_power_mode().unwrap(), Some(3));

        assert!(device.rgb_claim().unwrap());
        assert_eq!(device.onboard_mode_code().unwrap(), Some(0x02));
        assert_eq!(device.rgb_sw_control().unwrap(), Some((3, 3)));
        assert_eq!(device.rgb_power_mode().unwrap(), Some(1));

        assert!(device.set_onboard_mode(Some(1)).unwrap().unwrap().onboard_mode);
        assert_eq!(device.rgb_sw_control().unwrap(), Some((0, 0)));
    }

    #[test]
    fn simulated_spy_count_mapping_and_start_stop() {
        let mut device = simulated_device();
        assert!(device.has_spy());
        assert_eq!(device.spy_count().unwrap(), 11);
        assert_eq!(device.spy_mapping().unwrap(), vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 0, 0, 0, 0]);
        assert!(device.spy_set_mapping(&[6, 7, 8, 9, 10, 11, 12, 13, 3, 4, 5]).unwrap());
        assert_eq!(&device.spy_mapping().unwrap()[..11], &[6, 7, 8, 9, 10, 11, 12, 13, 3, 4, 5]);
        assert!(device.spy_start().unwrap());
        device.client.transport_mut().push_spy_mask(0x0100);
        let spy_index = device.spy_index().unwrap().unwrap();
        assert_eq!(device.spy_poll(spy_index, 20).unwrap(), Some(0x0100));
        // Sans notification en attente, le sondage expire.
        assert_eq!(device.spy_poll(spy_index, 5).unwrap(), None);
        assert!(device.spy_stop().unwrap());
        // Espion arrêté : les appuis simulés ne sont plus délivrés.
        device.client.transport_mut().push_spy_mask(0x0200);
        assert_eq!(device.spy_poll(spy_index, 5).unwrap(), None);
    }

    #[test]
    fn simulated_firmware_lists_entities() {
        let mut device = simulated_device();
        let firmware = device.firmware().unwrap();
        assert_eq!(firmware.len(), 3);
        assert_eq!(firmware[0].name, "RQR");
        assert_eq!(firmware[0].version, "0E.02.B0001");
    }
}
