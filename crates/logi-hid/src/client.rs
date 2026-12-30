use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::protocol::*;
use crate::transport::Transport;

/// Les récepteurs LIGHTSPEED peuvent mettre plus de 500 ms à relayer une requête
/// vers une souris sans fil : le délai par défaut garde une marge confortable.
pub const DEFAULT_TIMEOUT_MS: u64 = 1500;
const MAX_ATTEMPTS: u8 = 3;
const MAX_PENDING_NOTIFICATIONS: usize = 64;

pub struct Client<T: Transport> {
    transport: T,
    pub device_index: u8,
    sw_id: u8,
    timeout_ms: u64,
    max_attempts: u8,
    feature_cache: HashMap<u16, Option<FeatureInfo>>,
    pending_notifications: VecDeque<Vec<u8>>,
    pub label: String,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T, device_index: u8) -> Self {
        Self {
            transport,
            device_index,
            sw_id: SW_ID,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_attempts: MAX_ATTEMPTS,
            feature_cache: HashMap::new(),
            pending_notifications: VecDeque::new(),
            label: String::new(),
        }
    }

    pub fn push_notification(&mut self, report: Vec<u8>) {
        if self.pending_notifications.len() >= MAX_PENDING_NOTIFICATIONS {
            self.pending_notifications.pop_front();
        }
        self.pending_notifications.push_back(report);
    }

    pub fn pop_notification(&mut self) -> Option<Vec<u8>> {
        self.pending_notifications.pop_front()
    }

    pub fn clear_notifications(&mut self) {
        self.pending_notifications.clear();
    }

    pub fn with_timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms.max(50);
        self
    }

    pub fn with_attempts(mut self, attempts: u8) -> Self {
        self.max_attempts = attempts.clamp(1, 8);
        self
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    pub fn clear_feature_cache(&mut self) {
        self.feature_cache.clear();
    }

    pub fn request_raw(&mut self, feature_index: u8, function: u8, params: &[u8]) -> Result<Reply> {
        let request = encode_long_request(self.device_index, feature_index, function, self.sw_id, params)?;
        for attempt in 0..self.max_attempts {
            self.transport.send(&request)?;
            let started = Instant::now();
            let limit = Duration::from_millis(self.timeout_ms);
            let mut buf = [0u8; 64];
            loop {
                let elapsed = started.elapsed();
                if elapsed >= limit {
                    break;
                }
                let remaining = (limit - elapsed).as_millis().clamp(1, i32::MAX as u128) as i32;
                let n = self.transport.recv(&mut buf, remaining)?;
                if n == 0 {
                    break;
                }
                match parse_report(&buf[..n], self.device_index, feature_index, function, self.sw_id) {
                    ParsedReport::Reply(reply) => return Ok(reply),
                    ParsedReport::DeviceError { code } => {
                        return Err(Error::DeviceError {
                            feature: feature_index,
                            function,
                            code,
                        });
                    }
                    ParsedReport::Unrelated => {
                        self.push_notification(buf[..n].to_vec());
                        continue;
                    }
                }
            }
            if attempt + 1 == self.max_attempts {
                return Err(Error::Timeout {
                    device: self.device_index,
                    feature: feature_index,
                    function,
                });
            }
        }
        Err(Error::Timeout {
            device: self.device_index,
            feature: feature_index,
            function,
        })
    }

    pub fn feature(&mut self, feature_id: u16) -> Result<Option<FeatureInfo>> {
        if let Some(cached) = self.feature_cache.get(&feature_id) {
            return Ok(cached.clone());
        }
        let reply = self.request_raw(0x00, 0, &feature_id.to_be_bytes())?;
        let info = match (reply.byte(0), reply.byte(1), reply.byte(2)) {
            (Some(index), Some(kind), Some(version)) if index != 0 => Some(FeatureInfo {
                id: feature_id,
                index,
                kind,
                version,
            }),
            _ => None,
        };
        self.feature_cache.insert(feature_id, info.clone());
        Ok(info)
    }

    pub fn has_feature(&mut self, feature_id: u16) -> Result<bool> {
        Ok(self.feature(feature_id)?.is_some())
    }

    pub fn feature_index(&mut self, feature_id: u16) -> Result<u8> {
        match self.feature(feature_id)? {
            Some(info) => Ok(info.index),
            None => Err(Error::Unsupported(feature_id)),
        }
    }

    pub fn feature_call(&mut self, feature_id: u16, function: u8, params: &[u8]) -> Result<Reply> {
        let index = self.feature_index(feature_id)?;
        self.request_raw(index, function, params)
    }

    pub fn feature_call_optional(&mut self, feature_id: u16, function: u8, params: &[u8]) -> Result<Option<Reply>> {
        match self.feature(feature_id)? {
            Some(info) => Ok(Some(self.request_raw(info.index, function, params)?)),
            None => Ok(None),
        }
    }

    pub fn feature_table(&mut self) -> Result<Vec<FeatureInfo>> {
        let feature_set_index = self.feature_index(feature_id::FEATURE_SET)?;
        let count_reply = self.request_raw(feature_set_index, 0, &[])?;
        let count = count_reply.byte(0).ok_or_else(|| {
            Error::InvalidResponse("FeatureSet.getCount returned no data".into())
        })? as usize;
        let mut table = Vec::with_capacity(count + 1);
        table.push(FeatureInfo {
            id: feature_id::ROOT,
            index: 0,
            kind: 0,
            version: 0,
        });
        for index in 1..=count {
            match self.request_raw(feature_set_index, 1, &[index as u8]) {
                Ok(reply) => {
                    if let (Some(hi), Some(lo)) = (reply.byte(0), reply.byte(1)) {
                        let id = u16::from_be_bytes([hi, lo]);
                        let info = FeatureInfo {
                            id,
                            index: index as u8,
                            kind: reply.byte(2).unwrap_or(0),
                            version: reply.byte(3).unwrap_or(0),
                        };
                        self.feature_cache.insert(id, Some(info.clone()));
                        table.push(info);
                    }
                }
                Err(Error::DeviceError { .. }) => continue,
                Err(err) => return Err(err),
            }
        }
        for info in &table {
            self.feature_cache.insert(info.id, Some(info.clone()));
        }
        Ok(table)
    }

    pub fn ping(&mut self) -> bool {
        self.request_raw(0x00, 1, &[0x00, 0x00, 0x00, 0x5A]).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::testing::ScriptedTransport;

    fn reply(feature: u8, function: u8, data: &[u8]) -> Vec<u8> {
        let mut report = vec![0u8; 20];
        report[0] = REPORT_LONG;
        report[1] = 0xFF;
        report[2] = feature;
        report[3] = function_byte(function, SW_ID);
        report[4..4 + data.len()].copy_from_slice(data);
        report
    }

    #[test]
    fn skips_unrelated_reports_until_match() {
        let mut notification = reply(0x07, 2, &[0x99]);
        notification[3] |= 0x01;
        let transport = ScriptedTransport::new(vec![
            notification,
            reply(0x07, 2, &[0x11, 0x22]),
        ]);
        let mut client = Client::new(transport, 0xFF).with_timeout(200);
        let r = client.request_raw(0x07, 2, &[]).unwrap();
        assert_eq!(r.data[0], 0x11);
    }

    #[test]
    fn retries_after_timeout() {
        let transport = ScriptedTransport::new(vec![Vec::new(), reply(0x03, 0, &[0x2A])]);
        let mut client = Client::new(transport, 0xFF).with_timeout(50);
        let r = client.request_raw(0x03, 0, &[]).unwrap();
        assert_eq!(r.byte(0), Some(0x2A));
        assert_eq!(client.transport().sent.len(), 2);
    }

    #[test]
    fn surfaces_device_errors_without_retry() {
        let mut error = vec![0u8; 20];
        error[0] = REPORT_LONG;
        error[1] = 0xFF;
        error[2] = 0xFF;
        error[3] = function_byte(1, SW_ID);
        error[4] = 0x09;
        error[5] = 0x01;
        error[6] = 0x02;
        let transport = ScriptedTransport::new(vec![error]);
        let mut client = Client::new(transport, 0xFF).with_timeout(50);
        let err = client.request_raw(0x09, 1, &[]).unwrap_err();
        assert_eq!(err.device_error_code(), Some(0x02));
        assert_eq!(client.transport().sent.len(), 1);
    }

    #[test]
    fn caches_absent_features() {
        let transport = ScriptedTransport::new(vec![reply(0x00, 0, &[0x00, 0x00, 0x00])]);
        let mut client = Client::new(transport, 0xFF).with_timeout(50);
        assert!(client.feature(0x9999).unwrap().is_none());
        assert!(client.feature(0x9999).unwrap().is_none());
        assert_eq!(client.transport().sent.len(), 1);
    }
}
