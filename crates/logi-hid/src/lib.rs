pub mod client;
pub mod device;
pub mod error;
pub mod features;
pub mod mock;
pub mod protocol;
pub mod transport;

pub use client::Client;
pub use device::{discover, discover_from_api, open_path, Device, DeviceDescriptor, HidDevice, Connection, LOGITECH_VENDOR_ID};
pub use error::{Error, Result};
pub use features::*;
pub use transport::{HidTransport, Transport};
