use logi_hid::{
    BatteryInfo, Device, DeviceDescriptor, DeviceSnapshot, DpiInfo, OnboardInfo, ReportRateInfo,
    Result, RgbDiagInfo, RgbZoneEffect, SmartShiftInfo, Transport,
};

/// Opérations exposées par un périphérique, réel ou simulé.
/// Le moteur et la CLI ne manipulent que ce trait (objets-boîtes).
pub trait DeviceOps: Send {
    #[allow(dead_code)]
    fn descriptor(&self) -> &DeviceDescriptor;
    fn snapshot(&mut self) -> DeviceSnapshot;
    /// Relit la batterie (fonctions unifiées 0x1004 / 0x1000 / 0x1001).
    fn battery(&mut self) -> Result<Option<BatteryInfo>>;
    fn set_dpi(&mut self, dpi: u16) -> Result<Option<DpiInfo>>;
    fn report_rate(&mut self) -> Result<Option<ReportRateInfo>>;
    fn set_report_rate(&mut self, hz: u32) -> Result<Option<ReportRateInfo>>;
    fn set_smart_shift(&mut self, mode: u8, threshold: u8) -> Result<Option<SmartShiftInfo>>;
    fn set_onboard_mode(&mut self, profile: Option<u8>) -> Result<Option<OnboardInfo>>;
    fn rgb_set_color(&mut self, zone: u8, rgb: [u8; 3]) -> Result<bool>;
    fn rgb_set_effect(&mut self, zone: u8, effect: RgbZoneEffect) -> Result<bool>;
    fn rgb_prepare_per_led(&mut self) -> Result<bool>;
    fn rgb_set_per_led_frame(&mut self, leds: &[(u8, [u8; 3])], settle: bool) -> Result<bool>;
    fn rgb_release(&mut self) -> Result<bool>;
    #[allow(dead_code)]
    fn rgb_sw_control(&mut self) -> Result<Option<(u8, u8)>>;
    #[allow(dead_code)]
    fn rgb_timers(&mut self) -> Result<Option<(u16, u16)>>;
    #[allow(dead_code)]
    fn rgb_wake(&mut self) -> Result<bool>;
    #[allow(dead_code)]
    fn rgb_power_mode(&mut self) -> Result<Option<u8>>;
    fn rgb_diag(&mut self) -> Result<RgbDiagInfo>;
    /// Index de la fonction « espion de boutons » (0x8110), s'il existe.
    fn spy_index(&mut self) -> Result<Option<u8>>;
    /// Mappage des emplacements (un octet par emplacement, n° de bouton HID).
    fn spy_mapping(&mut self) -> Result<Vec<u8>>;
    /// Écrit le mappage des emplacements (mode hôte).
    fn spy_set_mapping(&mut self, mapping: &[u8]) -> Result<bool>;
    /// Démarre l'espion de boutons.
    fn spy_start(&mut self) -> Result<bool>;
    /// Arrête l'espion de boutons.
    fn spy_stop(&mut self) -> Result<bool>;
    /// Attend une notification de l'espion (masque d'emplacements appuyés).
    fn spy_poll(&mut self, spy_index: u8, timeout_ms: i32) -> Result<Option<u16>>;
    /// Code du mode 0x8100 (0x01 embarqué, 0x02 hôte).
    fn onboard_mode_code(&mut self) -> Result<Option<u8>>;
    /// État complet des profils embarqués (mode, profil actif, en-têtes).
    fn onboard_full(&mut self) -> Result<Option<OnboardInfo>>;
    /// Force le mode hôte (0x8100 fn 1 [0x02]).
    fn set_host_mode(&mut self) -> Result<bool>;
    /// Vide la file de notifications espion mises en tampon.
    fn clear_spy_notifications(&mut self);
    /// Simule une réinitialisation veille / reconnexion sur le périphérique simulé.
    #[allow(dead_code)]
    fn simulate_sleep_reset(&mut self, reset_onboard: bool);
}

impl<T: Transport + Send> DeviceOps for Device<T> {
    fn descriptor(&self) -> &DeviceDescriptor {
        &self.descriptor
    }

    fn snapshot(&mut self) -> DeviceSnapshot {
        Device::snapshot(self)
    }

    fn battery(&mut self) -> Result<Option<BatteryInfo>> {
        Device::battery(self)
    }

    fn set_dpi(&mut self, dpi: u16) -> Result<Option<DpiInfo>> {
        Device::set_dpi(self, dpi)
    }

    fn report_rate(&mut self) -> Result<Option<ReportRateInfo>> {
        Device::report_rate(self)
    }

    fn set_report_rate(&mut self, hz: u32) -> Result<Option<ReportRateInfo>> {
        Device::set_report_rate(self, hz)
    }

    fn set_smart_shift(&mut self, mode: u8, threshold: u8) -> Result<Option<SmartShiftInfo>> {
        Device::set_smart_shift(self, mode, threshold)
    }

    fn set_onboard_mode(&mut self, profile: Option<u8>) -> Result<Option<OnboardInfo>> {
        Device::set_onboard_mode(self, profile)
    }

    fn rgb_set_color(&mut self, zone: u8, rgb: [u8; 3]) -> Result<bool> {
        Device::rgb_set_color(self, zone, rgb)
    }

    fn rgb_set_effect(&mut self, zone: u8, effect: RgbZoneEffect) -> Result<bool> {
        Device::rgb_set_effect(self, zone, effect)
    }

    fn rgb_prepare_per_led(&mut self) -> Result<bool> {
        Device::rgb_prepare_per_led(self)
    }

    fn rgb_set_per_led_frame(&mut self, leds: &[(u8, [u8; 3])], settle: bool) -> Result<bool> {
        Device::rgb_set_per_led_frame(self, leds, settle)
    }

    fn rgb_release(&mut self) -> Result<bool> {
        Device::rgb_release(self)
    }

    fn rgb_sw_control(&mut self) -> Result<Option<(u8, u8)>> {
        Device::rgb_sw_control(self)
    }

    fn rgb_timers(&mut self) -> Result<Option<(u16, u16)>> {
        Device::rgb_timers(self)
    }

    fn rgb_wake(&mut self) -> Result<bool> {
        Device::rgb_wake(self)
    }

    fn rgb_power_mode(&mut self) -> Result<Option<u8>> {
        Device::rgb_power_mode(self)
    }

    fn rgb_diag(&mut self) -> Result<RgbDiagInfo> {
        Device::rgb_diag(self)
    }

    fn spy_index(&mut self) -> Result<Option<u8>> {
        Device::spy_index(self)
    }

    fn spy_mapping(&mut self) -> Result<Vec<u8>> {
        Device::spy_mapping(self)
    }

    fn spy_set_mapping(&mut self, mapping: &[u8]) -> Result<bool> {
        Device::spy_set_mapping(self, mapping)
    }

    fn spy_start(&mut self) -> Result<bool> {
        Device::spy_start(self)
    }

    fn spy_stop(&mut self) -> Result<bool> {
        Device::spy_stop(self)
    }

    fn spy_poll(&mut self, spy_index: u8, timeout_ms: i32) -> Result<Option<u16>> {
        Device::spy_poll(self, spy_index, timeout_ms)
    }

    fn onboard_mode_code(&mut self) -> Result<Option<u8>> {
        Device::onboard_mode_code(self)
    }

    fn onboard_full(&mut self) -> Result<Option<OnboardInfo>> {
        Device::onboard_full(self)
    }

    fn set_host_mode(&mut self) -> Result<bool> {
        Device::set_host_mode(self)
    }

    fn clear_spy_notifications(&mut self) {
        Device::clear_spy_notifications(self);
    }

    fn simulate_sleep_reset(&mut self, reset_onboard: bool) {
        Device::simulate_sleep_reset(self, reset_onboard);
    }
}

pub struct ManagedDevice {
    pub descriptor: DeviceDescriptor,
    pub ops: Box<dyn DeviceOps>,
}

impl ManagedDevice {
    pub fn new<T: Transport + Send + 'static>(device: Device<T>) -> Self {
        let descriptor = device.descriptor.clone();
        Self { descriptor, ops: Box::new(device) }
    }
}

/// Découvre les périphériques : le simulé en mode démo, les vrais en HID++ 2.0 sinon.
pub fn discover_devices(demo: bool) -> Vec<ManagedDevice> {
    if demo {
        return vec![ManagedDevice::new(logi_hid::mock::simulated_device())];
    }
    match logi_hid::discover() {
        Ok(devices) => devices.into_iter().map(ManagedDevice::new).collect::<Vec<ManagedDevice>>(),
        Err(_) => Vec::new(),
    }
}

/// Ouvre le périphérique d'index donné (0 par défaut), avec un message d'erreur explicite.
pub fn open_selected(demo: bool, index: usize) -> std::result::Result<ManagedDevice, String> {
    let mut devices = discover_devices(demo);
    if devices.is_empty() {
        return Err(if demo {
            "aucun périphérique simulé disponible".to_string()
        } else {
            "aucun périphérique HID++ 2.0 détecté (vérifiez que la souris est allumée, connectée et que G HUB est fermé ; utilisez --demo pour tester sans matériel)".to_string()
        });
    }
    if index >= devices.len() {
        return Err(format!(
            "périphérique {index} introuvable ({} détecté(s))",
            devices.len()
        ));
    }
    Ok(devices.swap_remove(index))
}

