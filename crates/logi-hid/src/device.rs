use std::collections::HashSet;
use std::ffi::CString;
use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi};
use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::error::{Error, Result};
use crate::protocol::{
    encode_long_request, feature_id, function_byte, FeatureInfo, REPLY_LONG_LEN, REPORT_LONG, SW_ID,
};
use crate::transport::{HidTransport, Transport};

pub const LOGITECH_VENDOR_ID: u16 = 0x046D;
pub const HIDPP_USAGE_PAGE: u16 = 0xFF00;
pub const RECEIVER_SLOTS: std::ops::RangeInclusive<u8> = 1..=6;
/// Délai laissé à un périphérique USB/Bluetooth direct pour répondre à un ping.
pub const DIRECT_PROBE_TIMEOUT_MS: u64 = 300;
/// Fenêtre de réponse d'un récepteur LIGHTSPEED : une souris sans fil en veille
/// peut mettre plus de 500 ms à répondre au premier ping.
pub const RECEIVER_PROBE_TIMEOUT_MS: u64 = 1800;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    Direct,
    Receiver,
}

impl Connection {
    pub fn label(self) -> &'static str {
        match self {
            Connection::Direct => "USB / Bluetooth",
            Connection::Receiver => "LIGHTSPEED receiver",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceDescriptor {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product_name: String,
    pub manufacturer: Option<String>,
    pub serial: Option<String>,
    pub usage_page: u16,
    pub usage: u16,
    pub interface: i32,
    pub device_index: u8,
    pub connection: Connection,
    pub simulated: bool,
}

impl DeviceDescriptor {
    pub fn key(&self) -> String {
        let identity = self.serial.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
            if self.device_index == 0xFF {
                format!("{:04x}", self.product_id)
            } else {
                format!("{:04x}-slot{}", self.product_id, self.device_index)
            }
        });
        format!(
            "{:04x}-{:02x}-{}",
            self.product_id, self.device_index, sanitize_key(&identity)
        )
    }

    pub fn display_name(&self) -> String {
        if self.product_name.trim().is_empty() {
            format!("Logitech {:04X}:{:04X}", self.vendor_id, self.product_id)
        } else {
            self.product_name.clone()
        }
    }

    pub fn receiver_pid(&self) -> Option<u16> {
        match self.connection {
            Connection::Receiver => Some(self.product_id),
            Connection::Direct => None,
        }
    }
}

fn sanitize_key(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

#[derive(Debug, Clone)]
pub struct InterfaceCandidate {
    pub path: CString,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product_name: String,
    pub manufacturer: Option<String>,
    pub serial: Option<String>,
    pub usage_page: u16,
    pub usage: u16,
    pub interface: i32,
}

impl InterfaceCandidate {
    fn from_hid_info(info: &DeviceInfo) -> Self {
        Self {
            path: info.path().to_owned(),
            vendor_id: info.vendor_id(),
            product_id: info.product_id(),
            product_name: info.product_string().unwrap_or("").to_string(),
            manufacturer: info.manufacturer_string().map(str::to_string),
            serial: info.serial_number().map(str::to_string),
            usage_page: info.usage_page(),
            usage: info.usage(),
            interface: info.interface_number(),
        }
    }

    fn path_string(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

pub fn hidpp_candidates(api: &HidApi) -> Vec<InterfaceCandidate> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != LOGITECH_VENDOR_ID || info.usage_page() != HIDPP_USAGE_PAGE {
            continue;
        }
        let candidate = InterfaceCandidate::from_hid_info(info);
        let dedupe_key = (candidate.path_string(), candidate.usage);
        if seen.insert(dedupe_key) {
            out.push(candidate);
        }
    }
    out
}

fn probe_direct(api: &HidApi, candidate: &InterfaceCandidate, timeout_ms: u64) -> Option<Client<HidTransport>> {
    let transport = HidTransport::open_path(api, &candidate.path).ok()?;
    let mut client = Client::new(transport, 0xFF)
        .with_timeout(timeout_ms)
        .with_attempts(1);
    if client.ping() {
        Some(client)
    } else {
        None
    }
}

/// Envoie un ping HID++ 2.0 à tous les slots du récepteur, puis attend les
/// réponses en une seule fenêtre de temps. Les slots vides ne répondent pas :
/// les interroger un par un avec un long délai rendrait la découverte très lente.
fn probe_receiver_slots(api: &HidApi, candidate: &InterfaceCandidate, timeout_ms: u64) -> Vec<(u8, Client<HidTransport>)> {
    let Ok(mut transport) = HidTransport::open_path(api, &candidate.path) else {
        return Vec::new();
    };
    let mut sent = Vec::new();
    for slot in RECEIVER_SLOTS {
        let Ok(request) = encode_long_request(slot, 0, 1, SW_ID, &[0x00, 0x00, 0x00, 0x5A]) else {
            continue;
        };
        if transport.send(&request).is_ok() {
            sent.push(slot);
        }
    }
    let mut pending: HashSet<u8> = sent.iter().copied().collect();
    let started = Instant::now();
    let limit = Duration::from_millis(timeout_ms);
    let mut buf = [0u8; 64];
    let (mut transport, mut other) = (Some(transport), Vec::new());
    while !pending.is_empty() {
        let elapsed = started.elapsed();
        if elapsed >= limit {
            break;
        }
        let remaining = (limit - elapsed).as_millis().clamp(1, i32::MAX as u128) as i32;
        let Some(active) = transport.as_mut() else { break };
        let n = match active.recv(&mut buf, remaining) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n < 4 {
            // 0 = fin du délai de lecture ; sinon rapport trop court, on ignore.
            if n == 0 {
                break;
            }
            continue;
        }
        let report = &buf[..n.min(REPLY_LONG_LEN)];
        let is_ping_reply = report[0] == REPORT_LONG
            && report[2] == 0x00
            && report[3] == function_byte(1, SW_ID);
        if is_ping_reply && pending.remove(&report[1]) {
            other.push(report[1]);
        }
    }
    let mut found = Vec::new();
    let mut first = transport.take();
    for slot in sent {
        if !other.contains(&slot) {
            continue;
        }
        let client_transport = match first.take() {
            Some(transport) => transport,
            None => match HidTransport::open_path(api, &candidate.path) {
                Ok(transport) => transport,
                Err(_) => continue,
            },
        };
        let client = Client::new(client_transport, slot).with_timeout(timeout_ms);
        found.push((slot, client));
    }
    found
}

fn descriptor_for(candidate: &InterfaceCandidate, device_index: u8, connection: Connection) -> DeviceDescriptor {
    DeviceDescriptor {
        path: candidate.path_string(),
        vendor_id: candidate.vendor_id,
        product_id: candidate.product_id,
        product_name: candidate.product_name.clone(),
        manufacturer: candidate.manufacturer.clone(),
        serial: candidate.serial.clone(),
        usage_page: candidate.usage_page,
        usage: candidate.usage,
        interface: candidate.interface,
        device_index,
        connection,
        simulated: false,
    }
}

pub fn discover_from_api(api: &HidApi) -> Vec<HidDevice> {
    let mut found = Vec::new();
    for candidate in hidpp_candidates(api) {
        if let Some(client) = probe_direct(api, &candidate, DIRECT_PROBE_TIMEOUT_MS) {
            found.push(Device::new(
                client,
                descriptor_for(&candidate, 0xFF, Connection::Direct),
            ));
            continue;
        }
        for (slot, client) in probe_receiver_slots(api, &candidate, RECEIVER_PROBE_TIMEOUT_MS) {
            let mut descriptor = descriptor_for(&candidate, slot, Connection::Receiver);
            let mut device = Device::new(client, descriptor.clone());
            // Le nom HID est celui du récepteur (« USB Receiver ») : on le
            // remplace par le nom HID++ 2.0 de l'appareil appairé s'il répond.
            if let Ok(Some(name)) = device.name() {
                descriptor.product_name = name.clone();
                device.descriptor.product_name = name;
            }
            found.push(device);
        }
    }
    found
}

pub fn discover() -> Result<Vec<HidDevice>> {
    let api = HidApi::new().map_err(|e| Error::Hid(e.to_string()))?;
    Ok(discover_from_api(&api))
}

pub fn open_path(path: &str, device_index: u8) -> Result<HidDevice> {
    let api = HidApi::new().map_err(|e| Error::Hid(e.to_string()))?;
    let c_path = CString::new(path).map_err(|_| Error::Hid("path contains NUL".into()))?;
    let transport = HidTransport::open_path(&api, &c_path)?;
    let mut client = Client::new(transport, device_index).with_timeout(crate::client::DEFAULT_TIMEOUT_MS);
    client.feature(feature_id::FEATURE_SET)?.ok_or(Error::NotFound)?;
    let usage_page = HIDPP_USAGE_PAGE;
    let descriptor = DeviceDescriptor {
        path: path.to_string(),
        vendor_id: LOGITECH_VENDOR_ID,
        product_id: 0,
        product_name: String::new(),
        manufacturer: None,
        serial: None,
        usage_page,
        usage: 0,
        interface: -1,
        device_index,
        connection: if device_index == 0xFF { Connection::Direct } else { Connection::Receiver },
        simulated: false,
    };
    Ok(Device::new(client, descriptor))
}

pub struct Device<T: Transport> {
    pub descriptor: DeviceDescriptor,
    pub client: Client<T>,
}

impl<T: Transport> Device<T> {
    pub fn new(client: Client<T>, descriptor: DeviceDescriptor) -> Self {
        Self { descriptor, client }
    }

    pub fn transport_mut(&mut self) -> &mut T {
        self.client.transport_mut()
    }

    pub fn feature_info(&mut self, id: u16) -> Option<FeatureInfo> {
        self.client.feature(id).ok().flatten()
    }

    pub fn supported_features(&mut self) -> Vec<FeatureInfo> {
        self.client.feature_table().unwrap_or_default()
    }
}

pub type HidDevice = Device<HidTransport>;
