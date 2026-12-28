use std::fmt;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HID transport error: {0}")]
    Hid(String),
    #[error("HID++ request timed out (device {device:#04x}, feature {feature:#04x}, function {function})")]
    Timeout { device: u8, feature: u8, function: u8 },
    #[error("HID++ device returned error {code:#04x} for feature {feature:#04x} function {function}")]
    DeviceError { feature: u8, function: u8, code: u8 },
    #[error("feature {0:#06x} is not supported by this device")]
    Unsupported(u16),
    #[error("invalid HID++ response: {0}")]
    InvalidResponse(String),
    #[error("no HID++ device found")]
    NotFound,
}

impl Error {
    pub fn is_timeout(&self) -> bool {
        matches!(self, Error::Timeout { .. })
    }
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Error::Unsupported(_))
    }
    pub fn device_error_code(&self) -> Option<u8> {
        match self {
            Error::DeviceError { code, .. } => Some(*code),
            _ => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<hidapi::HidError> for Error {
    fn from(value: hidapi::HidError) -> Self {
        Error::Hid(value.to_string())
    }
}

pub fn hex(bytes: &[u8]) -> impl fmt::Display + '_ {
    struct Hex<'a>(&'a [u8]);
    impl fmt::Display for Hex<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            for (i, b) in self.0.iter().enumerate() {
                if i > 0 {
                    write!(f, " ")?;
                }
                write!(f, "{b:02x}")?;
            }
            Ok(())
        }
    }
    Hex(bytes)
}
