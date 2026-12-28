use logi_hid::discover;

fn main() {
    let devices = match discover() {
        Ok(devices) => devices,
        Err(err) => {
            eprintln!("discovery failed: {err}");
            std::process::exit(1);
        }
    };
    if devices.is_empty() {
        eprintln!("no HID++ 2.0 Logitech device found");
        std::process::exit(2);
    }
    let mut snapshots = Vec::new();
    for mut device in devices {
        let descriptor = device.descriptor.clone();
        let snapshot = device.snapshot();
        eprintln!(
            "probed {} ({:?}, slot {:#04x})",
            descriptor.display_name(),
            descriptor.connection,
            descriptor.device_index
        );
        snapshots.push(snapshot);
    }
    println!("{}", serde_json::to_string_pretty(&snapshots).unwrap());
}
