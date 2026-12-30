use std::ffi::CStr;

use crate::error::Result;

pub trait Transport {
    fn send(&mut self, report: &[u8]) -> Result<()>;
    fn recv(&mut self, buf: &mut [u8], timeout_ms: i32) -> Result<usize>;
    fn simulate_sleep_reset(&mut self, _reset_onboard: bool) {}
}

pub struct HidTransport {
    device: hidapi::HidDevice,
}

impl HidTransport {
    pub fn open_path(api: &hidapi::HidApi, path: &CStr) -> Result<Self> {
        let device = api.open_path(path)?;
        Ok(Self { device })
    }
}

impl Transport for HidTransport {
    fn send(&mut self, report: &[u8]) -> Result<()> {
        self.device.write(report)?;
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        let n = self.device.read_timeout(buf, timeout_ms)?;
        Ok(n)
    }
}

#[cfg(test)]
pub mod testing {
    use std::collections::VecDeque;

    use super::*;

    pub struct ScriptedTransport {
        pub sent: Vec<Vec<u8>>,
        replies: VecDeque<Vec<u8>>,
    }

    impl ScriptedTransport {
        pub fn new(replies: impl IntoIterator<Item = Vec<u8>>) -> Self {
            Self {
                sent: Vec::new(),
                replies: replies.into_iter().collect(),
            }
        }
    }

    impl Transport for ScriptedTransport {
        fn send(&mut self, report: &[u8]) -> Result<()> {
            self.sent.push(report.to_vec());
            Ok(())
        }

        fn recv(&mut self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize> {
            match self.replies.pop_front() {
                Some(reply) => {
                    let n = reply.len().min(buf.len());
                    buf[..n].copy_from_slice(&reply[..n]);
                    Ok(n)
                }
                None => Ok(0),
            }
        }
    }
}
