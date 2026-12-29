use crate::error::{Error, Result};

/// HID++ 2.0 short report: report ID 0x10, 7 bytes total (3 data bytes).
pub const REPORT_SHORT: u8 = 0x10;
/// HID++ 2.0 long report: report ID 0x11, 20 bytes total (16 data bytes).
pub const REPORT_LONG: u8 = 0x11;
/// HID++ 2.0 very long report: report ID 0x12 (64 bytes total on the wire).
pub const REPORT_VERY_LONG: u8 = 0x12;
pub const LONG_REPORT_LEN: usize = 20;
pub const SHORT_REPORT_LEN: usize = 7;
pub const REPLY_LONG_LEN: usize = 20;
pub const REPLY_SHORT_LEN: usize = 7;
pub const MAX_PARAM_LEN: usize = 16;
pub const SW_ID: u8 = 0x08;
pub const ERROR_FEATURE_INDEX: u8 = 0xFF;
pub const HIDPP10_ERROR_SUB_ID: u8 = 0x8F;

pub mod feature_id {
    pub const ROOT: u16 = 0x0000;
    pub const FEATURE_SET: u16 = 0x0001;
    pub const DEVICE_FW_VERSION: u16 = 0x0003;
    pub const DEVICE_NAME: u16 = 0x0005;
    pub const BATTERY_STATUS: u16 = 0x1000;
    pub const BATTERY_VOLTAGE: u16 = 0x1001;
    pub const UNIFIED_BATTERY: u16 = 0x1004;
    pub const CHANGE_HOST: u16 = 0x1814;
    pub const REPROG_CONTROLS_V4: u16 = 0x1B04;
    pub const SMART_SHIFT: u16 = 0x2110;
    pub const SMART_SHIFT_ENHANCED: u16 = 0x2111;
    pub const HIRES_WHEEL: u16 = 0x2121;
    pub const ADJUSTABLE_DPI: u16 = 0x2201;
    pub const EXTENDED_ADJUSTABLE_DPI: u16 = 0x2202;
    pub const REPORT_RATE: u16 = 0x8060;
    pub const EXTENDED_REPORT_RATE: u16 = 0x8061;
    pub const COLOR_LED_EFFECTS: u16 = 0x8070;
    pub const RGB_EFFECTS: u16 = 0x8071;
    pub const PER_KEY_LIGHTING: u16 = 0x8080;
    pub const PER_KEY_LIGHTING_V2: u16 = 0x8081;
    pub const ONBOARD_PROFILES: u16 = 0x8100;
    pub const PROFILE_MANAGEMENT: u16 = 0x8101;
    /// 0x8110 : espion de boutons (mappage des emplacements ↔ boutons HID).
    pub const MOUSE_BUTTON_SPY: u16 = 0x8110;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureInfo {
    pub id: u16,
    pub index: u8,
    pub kind: u8,
    pub version: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub feature_index: u8,
    pub function: u8,
    pub data: Vec<u8>,
}

impl Reply {
    pub fn byte(&self, index: usize) -> Option<u8> {
        self.data.get(index).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedReport {
    Reply(Reply),
    DeviceError { code: u8 },
    Unrelated,
}

pub fn function_byte(function: u8, sw_id: u8) -> u8 {
    ((function & 0x0F) << 4) | (sw_id & 0x0F)
}

pub fn encode_long_request(
    device_index: u8,
    feature_index: u8,
    function: u8,
    sw_id: u8,
    params: &[u8],
) -> Result<[u8; LONG_REPORT_LEN]> {
    if params.len() > MAX_PARAM_LEN {
        return Err(Error::InvalidResponse(format!(
            "request has {} parameter bytes, HID++ 2.0 long reports allow at most {MAX_PARAM_LEN}",
            params.len()
        )));
    }
    let mut report = [0u8; LONG_REPORT_LEN];
    report[0] = REPORT_LONG;
    report[1] = device_index;
    report[2] = feature_index;
    report[3] = function_byte(function, sw_id);
    report[4..4 + params.len()].copy_from_slice(params);
    Ok(report)
}

pub fn report_is_for_device(report: &[u8], device_index: u8) -> bool {
    report.len() >= 4 && (report[1] == device_index || report[1] == (device_index ^ 0xFF))
}

pub fn parse_report(
    report: &[u8],
    device_index: u8,
    feature_index: u8,
    function: u8,
    sw_id: u8,
) -> ParsedReport {
    if report.len() < 4 || !report_is_for_device(report, device_index) {
        return ParsedReport::Unrelated;
    }
    let expected_function = function_byte(function, sw_id);
    let report_id = report[0];
    let payload_len = match report_id {
        REPORT_LONG => LONG_REPORT_LEN,
        REPORT_SHORT => SHORT_REPORT_LEN,
        REPORT_VERY_LONG => 64,
        _ => return ParsedReport::Unrelated,
    };
    let available = report.len().min(payload_len);
    if available < 4 {
        return ParsedReport::Unrelated;
    }
    if report[2] == ERROR_FEATURE_INDEX && report[3] == expected_function {
        if available >= 7 && report[4] == feature_index {
            return ParsedReport::DeviceError { code: report[6] };
        }
        if available >= 5 {
            return ParsedReport::DeviceError { code: report[4] };
        }
        return ParsedReport::Unrelated;
    }
    if report[2] == feature_index && report[3] == expected_function {
        return ParsedReport::Reply(Reply {
            feature_index,
            function,
            data: report[4..available].to_vec(),
        });
    }
    ParsedReport::Unrelated
}

pub fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes([
        *bytes.get(offset)?,
        *bytes.get(offset + 1)?,
    ]))
}

pub fn slice(bytes: &[u8], offset: usize, len: usize) -> Option<&[u8]> {
    bytes.get(offset..offset + len)
}

pub fn crc32_ccitt(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in data {
        crc ^= (*byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_long_request_like_hidpp20() {
        let report = encode_long_request(0xFF, 0x00, 0, SW_ID, &[0x00, 0x01]).unwrap();
        assert_eq!(report[0], REPORT_LONG);
        assert_eq!(report[1], 0xFF);
        assert_eq!(report[2], 0x00);
        assert_eq!(report[3], 0x08);
        assert_eq!(&report[4..6], &[0x00, 0x01]);
        assert!(report[6..].iter().all(|b| *b == 0));
    }

    #[test]
    fn function_byte_uses_high_nibble_for_function() {
        assert_eq!(function_byte(1, 0x08), 0x18);
        assert_eq!(function_byte(0x0F, 0x0A), 0xFA);
    }

    #[test]
    fn rejects_too_many_parameters() {
        let params = [0u8; 17];
        assert!(encode_long_request(0xFF, 0x05, 1, SW_ID, &params).is_err());
    }

    #[test]
    fn parses_long_reply() {
        let mut report = [0u8; 20];
        report[0] = REPORT_LONG;
        report[1] = 0x01;
        report[2] = 0x07;
        report[3] = function_byte(2, SW_ID);
        report[4] = 0xAA;
        report[5] = 0xBB;
        let parsed = parse_report(&report, 0x01, 0x07, 2, SW_ID);
        match parsed {
            ParsedReport::Reply(r) => {
                assert_eq!(r.data.len(), 16);
                assert_eq!(&r.data[..2], &[0xAA, 0xBB]);
            }
            other => panic!("unexpected parse: {other:?}"),
        }
    }

    #[test]
    fn parses_short_reply() {
        let mut report = [0u8; 7];
        report[0] = REPORT_SHORT;
        report[1] = 0xFF;
        report[2] = 0x03;
        report[3] = function_byte(0, SW_ID);
        report[4] = 0x2A;
        let parsed = parse_report(&report, 0xFF, 0x03, 0, SW_ID);
        match parsed {
            ParsedReport::Reply(r) => assert_eq!(r.data, vec![0x2A, 0x00, 0x00]),
            other => panic!("unexpected parse: {other:?}"),
        }
    }

    #[test]
    fn parses_device_error() {
        let report = [REPORT_LONG, 0x02, 0xFF, function_byte(3, SW_ID), 0x05, 0x03, 0x09, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            parse_report(&report, 0x02, 0x05, 3, SW_ID),
            ParsedReport::DeviceError { code: 0x09 }
        );
    }

    #[test]
    fn ignores_reports_for_other_devices_or_notifications() {
        let mut report = [0u8; 20];
        report[0] = REPORT_LONG;
        report[1] = 0x02;
        report[2] = 0x07;
        report[3] = function_byte(2, SW_ID);
        assert_eq!(parse_report(&report, 0x01, 0x07, 2, SW_ID), ParsedReport::Unrelated);
        report[1] = 0x01;
        report[3] = function_byte(2, SW_ID) | 0x01;
        assert_eq!(parse_report(&report, 0x01, 0x07, 2, SW_ID), ParsedReport::Unrelated);
    }

    #[test]
    fn accepts_bluetooth_zero_device_index() {
        let mut report = [0u8; 7];
        report[0] = REPORT_SHORT;
        report[1] = 0x00;
        report[2] = 0x00;
        report[3] = function_byte(0, SW_ID);
        report[4] = 0x04;
        assert!(matches!(parse_report(&report, 0xFF, 0x00, 0, SW_ID), ParsedReport::Reply(_)));
    }

    #[test]
    fn crc_matches_known_vector() {
        assert_eq!(crc32_ccitt(b"123456789"), 0xFC89_1918);
    }
}
