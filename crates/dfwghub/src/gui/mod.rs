//! Interface graphique de DFWGHub (GPUI + gpui-kit).
//!
//! La présentation (thème, composants, dispositions) s'inspire d'OpenLogi
//! (MIT/Apache-2.0) ; toute la logique HID++, les profils, les macros et le
//! hook souris restent ceux de DFWGHub (`crate::engine`, `crate::platform`,
//! `crate::model`, `logi-hid`).

mod buttons;
mod devices;
mod lighting;
mod log;
mod profiles;
mod sensors;
mod theme;
mod updates;
mod widgets;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderScale, SliderState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logi_hid::DeviceSnapshot;

use crate::engine::{Command, EngineHandle, EnginePhase, LogLevel, SharedState};
use crate::model::{
    self, Binding, Config, MacroDef, MacroMouseButton, MacroPlayMode, MacroStep, Profile,
    ProfileBundle, RgbAnimationKind, RgbMode, RgbPresetEffect, RgbSetting, RgbSignal,
    SignalEffect, SmartShiftSetting, DEFAULT_PROFILE,
};
use crate::platform::{self, PlatformHandle};
use crate::rgb_api::RgbApiHandle;
use crate::rgb_live;
use crate::update::{self, UpdateStatus};

use self::theme::{Palette, Typography as _};
use self::widgets::{Tone, badge, callout, control_button, icon};

const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Devices, "Périphériques", "mouse"),
    (Tab::Sensors, "Capteurs", "gauge"),
    (Tab::Buttons, "Boutons", "mouse-pointer-click"),
    (Tab::Lighting, "Éclairage", "palette"),
    (Tab::Profiles, "Profils", "app-window"),
    (Tab::Log, "Journal", "scroll-text"),
    (Tab::Updates, "Mises à jour", "download"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Devices,
    Sensors,
    Buttons,
    Lighting,
    Profiles,
    Log,
    Updates,
}

/// Emplacement d'un curseur persistant : la clé identifie la source de vérité
/// (périphérique, mode, profil…) ; un changement de clé recrée le curseur.
struct SliderSlot {
    key: String,
    entity: Entity<SliderState>,
}

#[derive(Clone, Copy)]
enum SliderKind {
    Dpi,
    SmartShift,
    ProfileThreshold,
    RgbBrightness,
    RgbSpeed,
}

/// État conservé hors de la fenêtre : le moteur et la surveillance souris
/// continuent de tourner quand la fenêtre est détruite dans la zone de
/// notification, et l'interface est reconstruite à la demande.
struct UiMemory {
    weak: Option<WeakEntity<GHubApp>>,
    tab: Option<Tab>,
    device_idx: usize,
    profile_name: Option<String>,
    bounds: Option<WindowBounds>,
    display_id: Option<DisplayId>,
    ui_initialized: bool,
    trim_pending: bool,
}

fn sanitize_bounds(mut bounds: Bounds<Pixels>, visible: Bounds<Pixels>) -> Bounds<Pixels> {
    let max_w = visible.size.width;
    let max_h = visible.size.height;
    let min_w = px(theme::MIN_WINDOW_W).min(max_w);
    let min_h = px(theme::MIN_WINDOW_H).min(max_h);
    bounds.size.width = bounds.size.width.max(min_w).min(max_w);
    bounds.size.height = bounds.size.height.max(min_h).min(max_h);
    let center = bounds.center();
    let outside = center.x < visible.origin.x
        || center.x > visible.origin.x + visible.size.width
        || center.y < visible.origin.y
        || center.y > visible.origin.y + visible.size.height
        || bounds.origin.y < visible.origin.y;
    if outside {
        bounds = Bounds::centered_at(visible.center(), bounds.size);
    }
    bounds
}

fn resolve_window_placement(
    remembered: Option<WindowBounds>,
    remembered_display: Option<DisplayId>,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    let displays = cx.displays();
    let chosen = remembered_display
        .and_then(|id| displays.iter().find(|d| d.id() == id).cloned())
        .or_else(|| cx.primary_display());
    let resolved_display = chosen.as_ref().map(|d| d.id());
    let Some(visible) = chosen.as_ref().map(|d| d.visible_bounds()) else {
        let default_size = size(px(theme::DEFAULT_WINDOW_W), px(theme::DEFAULT_WINDOW_H));
        return (
            WindowBounds::Windowed(Bounds::centered(resolved_display, default_size, cx)),
            resolved_display,
        );
    };
    let default_size = size(px(theme::DEFAULT_WINDOW_W), px(theme::DEFAULT_WINDOW_H))
        .min(&visible.size);
    let resolved_bounds = match remembered {
        Some(WindowBounds::Windowed(b)) => {
            WindowBounds::Windowed(sanitize_bounds(b, visible))
        }
        Some(WindowBounds::Maximized(b)) => {
            WindowBounds::Maximized(sanitize_bounds(b, visible))
        }
        _ => WindowBounds::Windowed(Bounds::centered_at(visible.center(), default_size)),
    };
    (resolved_bounds, resolved_display)
}

struct RuntimeInner {
    engine: EngineHandle,
    _platform: PlatformHandle,
    rgb_api: RefCell<Option<RgbApiHandle>>,
    rgb_api_cfg: RefCell<(bool, u16, Option<String>)>,
    demo: bool,
    tray_error: Option<String>,
    ui: RefCell<UiMemory>,
}

#[derive(Clone)]
struct Runtime(Rc<RuntimeInner>);

impl Runtime {
    fn new(
        engine: EngineHandle,
        platform_handle: PlatformHandle,
        demo: bool,
        tray_error: Option<String>,
    ) -> Self {
        Self(Rc::new(RuntimeInner {
            engine,
            _platform: platform_handle,
            rgb_api: RefCell::new(None),
            rgb_api_cfg: RefCell::new((false, model::DEFAULT_RGB_API_PORT, None)),
            demo,
            tray_error,
            ui: RefCell::new(UiMemory {
                weak: None,
                tab: None,
                device_idx: 0,
                profile_name: None,
                bounds: None,
                display_id: None,
                ui_initialized: false,
                trim_pending: false,
            }),
        }))
    }

    fn sync_rgb_api(&self, config: &Config) {
        let desired = (
            config.rgb_api_enabled,
            config.rgb_api_port,
            config.rgb_api_token.clone(),
        );
        let current = self.0.rgb_api_cfg.borrow().clone();
        if current == desired
            && (desired.0 == self.0.rgb_api.borrow().is_some())
        {
            return;
        }
        if let Some(old) = self.0.rgb_api.borrow_mut().take() {
            old.shutdown();
        }
        *self.0.rgb_api_cfg.borrow_mut() = desired.clone();
        if !desired.0 {
            self.0.engine.send(Command::SetRgbApiStatus(
                crate::engine::RgbApiStatus {
                    enabled: false,
                    listening: false,
                    port: desired.1,
                    error: None,
                },
            ));
            return;
        }
        match RgbApiHandle::start(self.0.engine.clone(), desired.1, desired.2) {
            Ok(handle) => {
                *self.0.rgb_api.borrow_mut() = Some(handle);
            }
            Err(err) => {
                self.0.engine.send(Command::SetRgbApiStatus(
                    crate::engine::RgbApiStatus {
                        enabled: true,
                        listening: false,
                        port: desired.1,
                        error: Some(err.clone()),
                    },
                ));
                self.0.engine.send(Command::HostNotice {
                    level: LogLevel::Warn,
                    message: format!("API RGB locale : {err}"),
                });
            }
        }
    }

    fn shutdown_rgb_api(&self) {
        if let Some(api) = self.0.rgb_api.borrow_mut().take() {
            api.shutdown();
        }
    }

    fn live_app(&self) -> Option<Entity<GHubApp>> {
        self.0.ui.borrow().weak.as_ref().and_then(|weak| weak.upgrade())
    }

    fn remember_window_geometry(&self, bounds: WindowBounds, display_id: Option<DisplayId>) {
        let mut ui = self.0.ui.borrow_mut();
        ui.bounds = Some(bounds);
        ui.display_id = display_id;
    }

    fn mark_pending_trim(&self) {
        self.0.ui.borrow_mut().trim_pending = true;
    }

    /// Ouvre la fenêtre GPUI (ou la ramène au premier plan si elle existe
    /// déjà). Sans fenêtre, l'application reste vivante pour le tray et le
    /// moteur.
    fn open_window(&self, cx: &mut App) -> Result<(), String> {
        if let Some(entity) = self.live_app() {
            crate::tray::show_main_window();
            entity.update(cx, |_, cx| cx.notify());
            return Ok(());
        }
        // Initialisation paresseuse de gpui-kit et du thème : un démarrage
        // minimisé ne charge ni polices, ni thème, ni contexte DirectX tant
        // que l'utilisateur n'ouvre pas la fenêtre.
        let needs_init = !self.0.ui.borrow().ui_initialized;
        if needs_init {
            gpui_kit::init(cx);
            theme::init(cx);
            self.0.ui.borrow_mut().ui_initialized = true;
        }
        let (remembered_bounds, remembered_display) = {
            let ui = self.0.ui.borrow();
            (ui.bounds, ui.display_id)
        };
        let (bounds, display_id) = resolve_window_placement(remembered_bounds, remembered_display, cx);
        let options = WindowOptions {
            window_bounds: Some(bounds),
            display_id,
            window_min_size: Some(size(px(theme::MIN_WINDOW_W), px(theme::MIN_WINDOW_H))),
            titlebar: Some(TitlebarOptions {
                title: Some("DFWGHub".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let runtime_window = self.clone();
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            let hwnd = crate::tray::hwnd_of(window);
            crate::tray::set_main_window(hwnd);
            platform::apply_window_chrome(
                hwnd,
                theme::SURFACE_INSET_RGB,
                theme::CAPTION_TEXT_RGB,
                theme::BORDER_RGB,
            );
            let runtime_close = runtime_window.clone();
            // Le bouton Fermer de la barre de titre détruit la fenêtre pour
            // libérer son rendu (DirectX, polices, caches GPUI) ; le processus,
            // l'icône et les remappings restent actifs. Seul le menu de
            // l'icône « Quitter » arrête vraiment DFWGHub.
            window.on_window_should_close(cx, move |window, cx| {
                let display = window.display(cx).map(|d| d.id());
                runtime_close.remember_window_geometry(window.window_bounds(), display);
                if crate::tray::should_stay_in_tray() {
                    crate::tray::set_main_window(0);
                    runtime_close.mark_pending_trim();
                } else {
                    cx.quit();
                }
                // GPUI ferme la fenêtre lui-même (Drop de PlatformWindow ->
                // RevokeDragDrop puis DestroyWindow) au lieu de laisser
                // DefWindowProc détruire le HWND tout de suite : sinon
                // RevokeDragDrop échoue sur un HWND déjà détruit, le drop
                // target OLE garde son Rc<WindowsWindowInner> et le moteur
                // DirectX fuit (~42 Mo) à chaque fermeture/réouverture.
                window.remove_window();
                false
            });
            let runtime_app = runtime_window.clone();
            let config = model::load_config();
            cx.new(|cx| match GHubApp::new(cx, runtime_app.clone(), config) {
                Ok(app) => app,
                Err(message) => GHubApp::failed(runtime_app, Some(message)),
            })
        });
        match opened {
            Ok((_window, entity)) => {
                self.0.ui.borrow_mut().weak = Some(entity.downgrade());
                crate::tray::show_main_window();
                Ok(())
            }
            Err(err) => Err(format!("ouverture de la fenêtre : {err}")),
        }
    }

    /// Tâche périodique unique (indépendante de la fenêtre) : batterie en
    /// direct sur l'icône, événements du tray, mise à jour et nettoyage de la
    /// mémoire une fois la fenêtre détruite.
    fn tick(&self, cx: &mut AsyncApp) -> bool {
        let preferred = self.0.ui.borrow().device_idx;
        let battery = {
            let shared = self.0.engine.shared.lock().unwrap();
            crate::tray::pick_battery(&shared.snapshots, preferred)
        };
        match battery {
            Some((percent, charging)) => crate::tray::set_battery(Some(percent), charging),
            None => crate::tray::set_battery(None, false),
        }

        let trim = {
            let mut ui = self.0.ui.borrow_mut();
            if ui.trim_pending && ui.weak.as_ref().and_then(|weak| weak.upgrade()).is_none() {
                ui.trim_pending = false;
                ui.weak = None;
                true
            } else {
                false
            }
        };
        if trim {
            platform::trim_working_set();
        }

        if matches!(update::status(), UpdateStatus::Restarting) {
            crate::tray::begin_quit();
            let _ = cx.update(|cx| cx.quit());
            return false;
        }

        while let Some(event) = crate::tray::next_event() {
            match event {
                crate::tray::TrayEvent::Open => {
                    if let Err(err) = cx.update(|cx| self.open_window(cx)) {
                        self.0.engine.send(Command::HostNotice {
                            level: LogLevel::Warn,
                            message: format!("Réouverture de la fenêtre impossible : {err}"),
                        });
                    }
                }
                crate::tray::TrayEvent::ToggleRemap => self.toggle_remap(cx),
                crate::tray::TrayEvent::HotkeyClearSignal => {
                    self.0.engine.send(Command::ClearRgbSignal(None));
                }
                crate::tray::TrayEvent::HotkeyNextProfile => {
                    self.0
                        .engine
                        .send(Command::HostAction(crate::engine::HostAction::ProfileNext));
                }
                crate::tray::TrayEvent::Quit => {
                    crate::tray::begin_quit();
                    let _ = cx.update(|cx| cx.quit());
                    return false;
                }
            }
        }
        true
    }

    /// Bascule « Pause / Reprendre les remappings » demandée par l'icône :
    /// via l'interface si la fenêtre existe, sinon directement sur la
    /// configuration enregistrée et le moteur.
    fn toggle_remap(&self, cx: &mut AsyncApp) {
        if let Some(entity) = self.live_app() {
            cx.update(|cx| {
                entity.update(cx, |app, cx| {
                    let enabled = !app.config.routing_enabled;
                    app.set_routing_enabled(enabled, cx);
                    cx.notify();
                });
            });
            return;
        }
        let mut config = model::load_config();
        config.routing_enabled = !config.routing_enabled;
        config.normalize();
        if let Err(err) = model::save_config(&config) {
            self.0.engine.send(Command::HostNotice {
                level: LogLevel::Warn,
                message: format!("Sauvegarde impossible : {err}"),
            });
            return;
        }
        self.0
            .engine
            .send(Command::UpdateConfig(Box::new(config.clone())));
        crate::tray::set_state(config.routing_enabled);
    }
}

/// Lance l'interface graphique : moteur (démo ou matériel), hooks Windows et
/// zone de notification. Si `start_minimized` est vrai et que l'icône tray est
/// active, aucune fenêtre n'est créée (démarrage instantané, RAM minimale).
pub fn run(demo: bool, start_minimized: bool) -> Result<(), String> {
    // Après une mise à jour intégrée, efface l'ancien exécutable renommé.
    crate::update::cleanup_leftover();
    let config = model::load_config();
    let engine = crate::engine::spawn(demo, config.clone());
    let platform_handle =
        platform::start(engine.tx.clone(), engine.routing.clone(), engine.shared.clone());
    // L'icône de notification est indépendante de la fenêtre : même détruite,
    // l'application continue de piloter la souris et ses remappings.
    let tray_error = crate::tray::start(config.routing_enabled).err();
    let launch_hidden = start_minimized && tray_error.is_none();
    let update_repo = config.update_repo.clone();
    if !launch_hidden {
        update::check_async(update_repo.as_deref());
    }
    let open_error: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let error_slot = Rc::clone(&open_error);
    // Copie conservée hors de la closure pour rendre la souris à la sortie.
    let engine_for_shutdown = engine.clone();
    let runtime = Runtime::new(engine, platform_handle, demo, tray_error);
    sync_global_hotkeys(&config);
    runtime.sync_rgb_api(&config);
    let runtime_for_shutdown = runtime.clone();

    let app = gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(gpui_kit::assets::AllAssets);
    app.run(move |cx| {
        cx.set_app_identity("dev.dfw.dfwghub", "DFWGHub");
        if launch_hidden {
            let runtime_trim = runtime.clone();
            cx.spawn(async move |_cx| {
                _cx.background_executor().timer(Duration::from_secs(3)).await;
                if runtime_trim.live_app().is_none() {
                    platform::trim_working_set();
                }
            })
            .detach();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(20)).await;
                update::check_async(update_repo.as_deref());
            })
            .detach();
            if !demo && platform::is_elevated() {
                let _ = thread::Builder::new()
                    .name("dfwghub-migrate-admin-task".to_string())
                    .spawn(|| {
                        thread::sleep(Duration::from_secs(10));
                        if platform::is_admin_startup_installed()
                            && !platform::is_run_startup_entry_installed()
                        {
                            let _ = platform::install_admin_startup();
                        }
                    });
            }
        } else if let Err(err) = runtime.open_window(cx) {
            *error_slot.borrow_mut() = Some(err);
        }
        let runtime_for_poll = runtime.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if !runtime_for_poll.tick(cx) {
                    break;
                }
            }
        })
        .detach();
    });

    // Quelle que soit la façon dont l'interface s'arrête, le moteur doit
    // d'abord rendre la souris (fin du remap universel) avant la sortie.
    runtime_for_shutdown.shutdown_rgb_api();
    engine_for_shutdown.shutdown();

    let error = open_error.borrow_mut().take();
    match error {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BindingTarget {
    Direct(u16),
    MultiSlot(u16, usize),
}

impl BindingTarget {
    pub(super) fn cid(self) -> u16 {
        match self {
            BindingTarget::Direct(cid) | BindingTarget::MultiSlot(cid, _) => cid,
        }
    }
}

pub(super) enum FilePickTarget {
    BindingApp(BindingTarget),
    MacroAppStep(usize),
    ExportBundle,
    ImportBundle,
}

pub struct GHubApp {
    engine: EngineHandle,
    runtime: Runtime,
    demo: bool,
    config: Config,
    tab: Tab,
    device_idx: usize,
    notice: Option<String>,
    // Saisies persistantes (clé → état) et abonnements associés.
    inputs: HashMap<String, Entity<InputState>>,
    _subs: Vec<Subscription>,
    // Curseurs persistants.
    dpi_slider: Option<SliderSlot>,
    ss_slider: Option<SliderSlot>,
    profile_ss_slider: Option<SliderSlot>,
    profile_ss_gen: u64,
    // Onglet Capteurs & molette.
    dpi_edit: u16,
    dpi_edit_key: String,
    new_stage: String,
    ss_edit_key: String,
    ss_mode: u8,
    ss_threshold: u8,
    // Onglet Boutons & macros.
    buttons_section: usize,
    buttons_selected: u16,
    buttons_diagram_side: bool,
    buttons_key_cat: usize,
    buttons_gshift_layer: bool,
    multi_active_slot: usize,
    profile_name: String,
    macro_idx: usize,
    new_macro_name: String,
    step_sync_sig: String,
    key_capture_rx: Option<(BindingTarget, mpsc::Receiver<Result<String, String>>)>,
    file_pick_rx: Option<(FilePickTarget, mpsc::Receiver<Option<String>>)>,
    macro_recorder: Option<platform::MacroRecorderHandle>,
    macro_record_delays: bool,
    // Onglet Éclairage.
    rgb_setting: Option<(String, RgbSetting)>,
    rgb_hex_edit: String,
    rgb_hex2_edit: String,
    rgb_brightness_slider: Option<SliderSlot>,
    rgb_speed_slider: Option<SliderSlot>,
    rgb_freestyle_brush: bool,
    rgb_selected_leds: [bool; 8],
    rgb_win_lighting: Option<bool>,
    rgb_conflicts: Vec<String>,
    rgb_conflicts_checked: Instant,
    rgb_tab_api: bool,
    rgb_api_port_edit: String,
    custom_preset_name_edit: String,
    custom_preset_color_edit: String,
    custom_preset_desc_edit: String,
    custom_preset_effect: SignalEffect,
    seen_presets_rev: u64,
    hotkey_clear_edit: String,
    hotkey_profile_edit: String,
    // Onglet Profils & applications.
    new_profile_name: String,
    profile_rename: String,
    profile_rename_key: String,
    profile_edit_key: String,
    profile_app_edit: String,
    profile_title_edit: String,
    profile_menu_open: bool,
    last_seen_active_profile: String,
    pending_profile_switch: Option<String>,
    // Testeur Hz & clics (Capteurs, actif uniquement à la demande).
    tester_active: bool,
    tester_moves: VecDeque<Instant>,
    tester_peak_hz: u32,
    tester_last_hz: u32,
    tester_clicks: u32,
    tester_last_click: Option<Instant>,
    tester_min_click_ms: Option<u32>,
    // Onglet Mises à jour.
    update_status: UpdateStatus,
    update_repo_edit: String,
    // Onglet Journal.
    log_filter: Option<LogLevel>,
    // Mode administrateur & tâche planifiée.
    admin_relaunch_pending: bool,
    admin_startup_installed: bool,
    admin_startup_busy: bool,
}

const APP_LOGO_PNG: &[u8] = include_bytes!("../../assets/dfwghub_logo.png");

fn app_logo_image() -> std::sync::Arc<Image> {
    static IMAGE: std::sync::OnceLock<std::sync::Arc<Image>> = std::sync::OnceLock::new();
    IMAGE
        .get_or_init(|| {
            std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Png,
                APP_LOGO_PNG.to_vec(),
            ))
        })
        .clone()
}

impl GHubApp {
    fn new(
        cx: &mut Context<Self>,
        runtime: Runtime,
        mut config: Config,
    ) -> Result<Self, String> {
        config.normalize();
        let memory = runtime.0.ui.borrow();
        let tab = memory.tab.unwrap_or(Tab::Devices);
        let device_idx = memory.device_idx;
        let remembered_profile = memory.profile_name.clone();
        drop(memory);
        let profile_name = remembered_profile
            .filter(|name| config.profile(name).is_some())
            .unwrap_or_else(|| config.active_profile.clone());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this
                    .update(cx, |app, cx| {
                        app.poll_tray(cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let update_repo_edit = config.update_repo.clone().unwrap_or_default();
        let rgb_api_port_edit = config.rgb_api_port.to_string();
        let hotkey_clear_edit = config.hotkey_clear_signal.clone();
        let hotkey_profile_edit = config.hotkey_next_profile.clone();
        let engine = runtime.0.engine.clone();
        let demo = runtime.0.demo;
        let tray_error = runtime.0.tray_error.clone();
        if !demo && platform::is_elevated() {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = thread::Builder::new()
                .name("dfwghub-check-admin-task".to_string())
                .spawn(move || {
                    if platform::is_admin_startup_installed()
                        && !platform::is_run_startup_entry_installed()
                    {
                        let _ = platform::install_admin_startup();
                    }
                    let _ = tx.send(platform::is_admin_startup_active());
                });
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(80)).await;
                    match rx.try_recv() {
                        Ok(installed) => {
                            let _ = this.update(cx, |app, cx| {
                                app.admin_startup_installed = installed;
                                cx.notify();
                            });
                            break;
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {}
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            })
            .detach();
        }
        Ok(Self {
            engine,
            runtime,
            demo,
            config,
            tab,
            device_idx,
            notice: tray_error.map(|err| {
                format!(
                    "Zone de notification indisponible ({err}) : la fermeture de la fenêtre quittera DFWGHub."
                )
            }),
            inputs: HashMap::new(),
            _subs: Vec::new(),
            dpi_slider: None,
            ss_slider: None,
            profile_ss_slider: None,
            profile_ss_gen: 0,
            dpi_edit: 1600,
            dpi_edit_key: String::new(),
            new_stage: String::new(),
            ss_edit_key: String::new(),
            ss_mode: 0,
            ss_threshold: 25,
            buttons_section: 0,
            buttons_selected: 0x0052,
            buttons_diagram_side: false,
            buttons_key_cat: 0,
            buttons_gshift_layer: false,
            multi_active_slot: 0,
            profile_name: profile_name.clone(),
            profile_menu_open: false,
            last_seen_active_profile: profile_name,
            pending_profile_switch: None,
            macro_idx: 0,
            new_macro_name: String::new(),
            step_sync_sig: String::new(),
            key_capture_rx: None,
            file_pick_rx: None,
            macro_recorder: None,
            macro_record_delays: true,
            rgb_setting: None,
            rgb_hex_edit: String::new(),
            rgb_hex2_edit: String::new(),
            rgb_brightness_slider: None,
            rgb_speed_slider: None,
            rgb_freestyle_brush: false,
            rgb_selected_leds: [true; 8],
            rgb_win_lighting: if demo {
                Some(false)
            } else {
                rgb_live::windows_dynamic_lighting_enabled()
            },
            rgb_conflicts: if demo {
                Vec::new()
            } else {
                rgb_live::detect_rgb_conflicts()
            },
            rgb_conflicts_checked: Instant::now(),
            rgb_tab_api: false,
            rgb_api_port_edit,
            custom_preset_name_edit: String::new(),
            custom_preset_color_edit: "#FF6600".to_string(),
            custom_preset_desc_edit: String::new(),
            custom_preset_effect: SignalEffect::Pulse,
            seen_presets_rev: 0,
            hotkey_clear_edit,
            hotkey_profile_edit,
            new_profile_name: String::new(),
            profile_rename: String::new(),
            profile_rename_key: String::new(),
            profile_edit_key: String::new(),
            profile_app_edit: String::new(),
            profile_title_edit: String::new(),
            tester_active: false,
            tester_moves: VecDeque::new(),
            tester_peak_hz: 0,
            tester_last_hz: 0,
            tester_clicks: 0,
            tester_last_click: None,
            tester_min_click_ms: None,
            update_status: update::status(),
            update_repo_edit,
            log_filter: None,
            admin_relaunch_pending: false,
            admin_startup_installed: false,
            admin_startup_busy: false,
        })
    }

    /// Application de secours si la construction initiale a échoué.
    fn failed(runtime: Runtime, message: Option<String>) -> Self {
        let mut config = Config::default();
        config.normalize();
        let engine = runtime.0.engine.clone();
        let demo = runtime.0.demo;
        Self {
            engine,
            runtime,
            demo,
            config,
            tab: Tab::Log,
            device_idx: 0,
            notice: Some(
                message.unwrap_or_else(|| "L'interface n'a pas pu démarrer correctement.".to_string()),
            ),
            inputs: HashMap::new(),
            _subs: Vec::new(),
            dpi_slider: None,
            ss_slider: None,
            profile_ss_slider: None,
            profile_ss_gen: 0,
            dpi_edit: 1600,
            dpi_edit_key: String::new(),
            new_stage: String::new(),
            ss_edit_key: String::new(),
            ss_mode: 0,
            ss_threshold: 25,
            buttons_section: 0,
            buttons_selected: 0x0052,
            buttons_diagram_side: false,
            buttons_key_cat: 0,
            buttons_gshift_layer: false,
            multi_active_slot: 0,
            profile_name: DEFAULT_PROFILE.to_string(),
            profile_menu_open: false,
            last_seen_active_profile: DEFAULT_PROFILE.to_string(),
            pending_profile_switch: None,
            macro_idx: 0,
            new_macro_name: String::new(),
            step_sync_sig: String::new(),
            key_capture_rx: None,
            file_pick_rx: None,
            macro_recorder: None,
            macro_record_delays: true,
            rgb_setting: None,
            rgb_hex_edit: String::new(),
            rgb_hex2_edit: String::new(),
            rgb_brightness_slider: None,
            rgb_speed_slider: None,
            rgb_freestyle_brush: false,
            rgb_selected_leds: [true; 8],
            rgb_win_lighting: None,
            rgb_conflicts: Vec::new(),
            rgb_conflicts_checked: Instant::now(),
            rgb_tab_api: false,
            rgb_api_port_edit: model::DEFAULT_RGB_API_PORT.to_string(),
            custom_preset_name_edit: String::new(),
            custom_preset_color_edit: "#FF6600".to_string(),
            custom_preset_desc_edit: String::new(),
            custom_preset_effect: SignalEffect::Pulse,
            seen_presets_rev: 0,
            hotkey_clear_edit: "Ctrl+Alt+Backspace".to_string(),
            hotkey_profile_edit: String::new(),
            new_profile_name: String::new(),
            profile_rename: String::new(),
            profile_rename_key: String::new(),
            profile_edit_key: String::new(),
            profile_app_edit: String::new(),
            profile_title_edit: String::new(),
            tester_active: false,
            tester_moves: VecDeque::new(),
            tester_peak_hz: 0,
            tester_last_hz: 0,
            tester_clicks: 0,
            tester_last_click: None,
            tester_min_click_ms: None,
            update_status: update::status(),
            update_repo_edit: String::new(),
            log_filter: None,
            admin_relaunch_pending: false,
            admin_startup_installed: false,
            admin_startup_busy: false,
        }
    }

    /// Persiste la configuration et la transmet au moteur (liaisons + règles).
    fn commit(&mut self) {
        if self.config.profile(&self.profile_name).is_some() {
            self.config.active_profile = self.profile_name.clone();
        }
        self.config.normalize();
        self.notice = match model::save_config(&self.config) {
            Ok(()) => None,
            Err(err) => Some(format!("Sauvegarde impossible : {err}")),
        };
        self.engine
            .send(Command::UpdateConfig(Box::new(self.config.clone())));
        self.runtime.sync_rgb_api(&self.config);
        sync_global_hotkeys(&self.config);
    }

    fn toast(&mut self, level: LogLevel, message: impl Into<String>) {
        self.engine.send(Command::HostNotice {
            level,
            message: message.into(),
        });
    }

    fn current_snapshot(&self, shared: &SharedState) -> Option<DeviceSnapshot> {
        shared.snapshots.get(self.device_idx).cloned()
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.profile_menu_open = false;
        self.notice = None;
        if tab == Tab::Lighting {
            if !self.demo {
                self.rgb_win_lighting = rgb_live::windows_dynamic_lighting_enabled();
                self.rgb_conflicts = rgb_live::detect_rgb_conflicts();
            }
            self.rgb_conflicts_checked = Instant::now();
        }
        self.runtime.0.ui.borrow_mut().tab = Some(tab);
        cx.notify();
    }

    fn select_device(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.device_idx != index {
            self.device_idx = index;
            self.runtime.0.ui.borrow_mut().device_idx = index;
            self.rgb_setting = None;
            self.rgb_hex_edit.clear();
            self.rgb_hex2_edit.clear();
            self.dpi_edit_key.clear();
            self.ss_edit_key.clear();
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Aides de présentation partagées par les onglets
    // ------------------------------------------------------------------

    /// Adapte `Switch::on_click` (qui reçoit `&mut App`) à une méthode de `GHubApp`.
    fn on_switch<F>(
        cx: &mut Context<Self>,
        f: F,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static
    where
        F: Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    {
        let entity = cx.entity();
        move |checked, window, cx| {
            let checked = *checked;
            entity.update(cx, |this, cx| f(this, checked, window, cx));
        }
    }

    /// Titre d'onglet (niveau heading).
    fn view_title(&self, title: impl Into<SharedString>, pal: Palette) -> Div {
        div()
            .text_heading()
            .text_color(pal.text_primary)
            .child(title.into())
    }

    /// Conteneur défilant vertical standard d'un onglet.
    fn scroll_area(id: &'static str, content: impl IntoElement) -> Stateful<Div> {
        div()
            .id(id)
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .child(content)
    }

    // ------------------------------------------------------------------
    // Saisies : création, synchronisation et routage des événements
    // ------------------------------------------------------------------

    /// Retourne l'état de saisie associé à `key`, en le créant au besoin.
    fn input(
        &mut self,
        key: &str,
        initial: impl Into<String>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(state) = self.inputs.get(key) {
            return state.clone();
        }
        let initial = initial.into();
        let state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(initial)
        });
        let key_owned = key.to_string();
        let sub = cx.subscribe_in(&state, window, move |this, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => {
                    let value = this
                        .inputs
                        .get(&key_owned)
                        .map(|state| state.read(cx).value().to_string())
                        .unwrap_or_default();
                    this.on_input_change(&key_owned, value, window, cx);
                }
                InputEvent::PressEnter { .. } => this.on_input_enter(&key_owned, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }
        });
        self._subs.push(sub);
        self.inputs.insert(key.to_string(), state.clone());
        state
    }

    /// Aligne le contenu d'une saisie sur `value` sans déclencher d'écriture
    /// inutile (et sans toucher à une saisie déjà conforme, donc en cours d'édition).
    fn set_input_if_changed(
        &mut self,
        key: &str,
        value: impl Into<String>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = value.into();
        let state = self.input(key, value.clone(), placeholder, window, cx);
        if state.read(cx).value().as_ref() != value {
            state.update(cx, |state, cx| state.set_value(value, window, cx));
        }
    }

    fn on_input_change(
        &mut self,
        key: &str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "dpi" => {
                if let Ok(parsed) = value.trim().parse::<u16>() {
                    let clamped = match self.current_dpi_info(cx) {
                        Some(dpi) => parsed.clamp(dpi.min(), dpi.max()),
                        None => parsed,
                    };
                    self.dpi_edit = clamped;
                }
            }
            "new_stage" => self.new_stage = value,
            "macro_new" => self.new_macro_name = value,
            "profile_new" => self.new_profile_name = value,
            "update_repo" => self.update_repo_edit = value,
            "profile_rename" => self.profile_rename = value,
            "profile_app" => {
                if self.profile_app_edit != value {
                    self.profile_app_edit = value.clone();
                    let trimmed = value.trim().to_string();
                    let app = if trimmed.is_empty() { None } else { Some(trimmed) };
                    let name = self.profile_name.clone();
                    let mut changed = false;
                    if let Some(profile) = self.config.profile_mut(&name) {
                        if profile.app != app {
                            profile.app = app;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            "profile_dpi" => {
                if let Ok(parsed) = value.trim().parse::<u16>() {
                    let parsed = parsed.clamp(100, 30_000);
                    let name = self.profile_name.clone();
                    let mut changed = false;
                    if let Some(profile) = self.config.profile_mut(&name) {
                        if profile.dpi != Some(parsed) {
                            profile.dpi = Some(parsed);
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            "rgb_zone" => {
                if let Ok(parsed) = value.trim().parse::<u8>() {
                    let max_zone = self
                        .current_snapshot_from_engine()
                        .and_then(|snap| snap.rgb)
                        .map(|info| info.zone_count.saturating_sub(1))
                        .unwrap_or(0);
                    let parsed = parsed.min(max_zone);
                    if let Some((_, setting)) = self.rgb_setting.as_mut() {
                        setting.zone = parsed;
                    }
                }
            }
            "rgb_hex" => {
                self.rgb_hex_edit = value.clone();
                if let Some(rgb) = model::parse_rgb(&value) {
                    let changed = self
                        .rgb_setting
                        .as_ref()
                        .is_some_and(|(_, s)| s.color != rgb);
                    if changed {
                        if !self.ensure_lightsync_control(cx) {
                            cx.notify();
                            return;
                        }
                        if let Some((_, setting)) = self.rgb_setting.as_mut() {
                            setting.color = rgb;
                            if setting.mode == RgbMode::Freestyle && !self.rgb_freestyle_brush {
                                for (i, selected) in self.rgb_selected_leds.iter().enumerate() {
                                    if *selected {
                                        setting.freestyle_leds[i] = rgb;
                                    }
                                }
                            }
                        }
                        self.apply_rgb_setting(cx);
                    }
                }
            }
            "rgb_hex2" => {
                self.rgb_hex2_edit = value.clone();
                if let Some(rgb) = model::parse_rgb(&value) {
                    let changed = self
                        .rgb_setting
                        .as_ref()
                        .is_some_and(|(_, s)| s.secondary_color != rgb);
                    if changed {
                        if !self.ensure_lightsync_control(cx) {
                            cx.notify();
                            return;
                        }
                        if let Some((_, setting)) = self.rgb_setting.as_mut() {
                            setting.secondary_color = rgb;
                        }
                        self.apply_rgb_setting(cx);
                    }
                }
            }
            _ if key.starts_with("macro_name:") => {
                let id = &key["macro_name:".len()..];
                let mut changed = false;
                if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == id) {
                    if macro_def.name != value {
                        macro_def.name = value;
                        changed = true;
                    }
                }
                if changed {
                    self.commit();
                }
            }
            "rgb_api_port" => self.rgb_api_port_edit = value,
            "custom_preset_name" => self.custom_preset_name_edit = value,
            "custom_preset_color" => self.custom_preset_color_edit = value,
            "custom_preset_desc" => self.custom_preset_desc_edit = value,
            "hotkey_clear" => self.hotkey_clear_edit = value,
            "hotkey_profile" => self.hotkey_profile_edit = value,
            "profile_title" => {
                if self.profile_title_edit != value {
                    self.profile_title_edit = value.clone();
                    let trimmed = value.trim().to_string();
                    let title = if trimmed.is_empty() { None } else { Some(trimmed) };
                    let name = self.profile_name.clone();
                    let mut changed = false;
                    if let Some(profile) = self.config.profile_mut(&name) {
                        if profile.window_title != title {
                            profile.window_title = title;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("multi_hold_ms:") => {
                let cid_text = &key["multi_hold_ms:".len()..];
                if let Ok(cid) = u16::from_str_radix(cid_text, 16) {
                    if let Ok(parsed) = value.trim().parse::<u32>() {
                        let clamped = parsed.clamp(150, 2000);
                        let mut changed = false;
                        if let Some(map) = self.active_buttons_mut() {
                            if let Some(Binding::MultiAction { hold_ms, .. }) = map.get_mut(&cid) {
                                if *hold_ms != clamped {
                                    *hold_ms = clamped;
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            self.commit();
                        }
                    }
                }
            }
            _ if key.starts_with("step_key:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_key:") {
                    let mut changed = false;
                    if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                        if let Some(step) = macro_def.steps.get_mut(index) {
                            let slot = match step {
                                MacroStep::Tap { key, .. }
                                | MacroStep::KeyDown { key }
                                | MacroStep::KeyUp { key }
                                | MacroStep::Shortcut { key, .. } => Some(key),
                                _ => None,
                            };
                            if let Some(slot) = slot {
                                if *slot != value {
                                    *slot = value;
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("step_path:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_path:") {
                    let mut changed = false;
                    if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                        if let Some(MacroStep::LaunchApp { path, .. }) = macro_def.steps.get_mut(index) {
                            if *path != value {
                                *path = value;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("step_args:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_args:") {
                    let mut changed = false;
                    if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                        if let Some(MacroStep::LaunchApp { args, .. }) = macro_def.steps.get_mut(index) {
                            if *args != value {
                                *args = value;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("step_url:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_url:") {
                    let mut changed = false;
                    if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                        if let Some(MacroStep::OpenUrl { url }) = macro_def.steps.get_mut(index) {
                            if *url != value {
                                *url = value;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("step_cmd:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_cmd:") {
                    let mut changed = false;
                    if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                        if let Some(MacroStep::RunCommand { command, .. }) =
                            macro_def.steps.get_mut(index)
                        {
                            if *command != value {
                                *command = value;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("step_delta:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_delta:") {
                    if let Ok(parsed) = value.trim().parse::<i32>() {
                        let mut changed = false;
                        if let Some(macro_def) =
                            self.config.macros.iter_mut().find(|m| m.id == macro_id)
                        {
                            if let Some(MacroStep::MouseScroll { delta }) =
                                macro_def.steps.get_mut(index)
                            {
                                let clamped = parsed.clamp(-2400, 2400);
                                if *delta != clamped {
                                    *delta = clamped;
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            self.commit();
                        }
                    }
                }
            }
            _ if key.starts_with("step_text:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_text:") {
                    let mut changed = false;
                    if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                        if let Some(MacroStep::Text { text, .. }) = macro_def.steps.get_mut(index) {
                            if *text != value {
                                *text = value;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("step_ms:") => {
                if let Some((macro_id, index)) = parse_step_key(key, "step_ms:") {
                    if let Ok(parsed) = value.trim().parse::<u32>() {
                        let mut changed = false;
                        if let Some(macro_def) = self.config.macros.iter_mut().find(|m| m.id == macro_id) {
                            if let Some(step) = macro_def.steps.get_mut(index) {
                                match step {
                                    MacroStep::Tap { hold_ms, .. }
                                    | MacroStep::Text { hold_ms, .. }
                                    | MacroStep::Shortcut { hold_ms, .. }
                                    | MacroStep::MouseClick { hold_ms, .. } => {
                                        let v = parsed.clamp(1, 2000);
                                        if *hold_ms != v {
                                            *hold_ms = v;
                                            changed = true;
                                        }
                                    }
                                    MacroStep::Delay { ms } => {
                                        let v = parsed.clamp(1, 600_000);
                                        if *ms != v {
                                            *ms = v;
                                            changed = true;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if changed {
                            self.commit();
                        }
                    }
                }
            }
            _ if key.starts_with("binding_app_path:") => {
                let cid_text = &key["binding_app_path:".len()..];
                if let Ok(cid) = u16::from_str_radix(cid_text, 16) {
                    let mut changed = false;
                    if let Some(Binding::LaunchApp { path, .. }) =
                        self.target_binding_mut(BindingTarget::Direct(cid))
                    {
                        if *path != value {
                            *path = value;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("binding_app_args:") => {
                let cid_text = &key["binding_app_args:".len()..];
                if let Ok(cid) = u16::from_str_radix(cid_text, 16) {
                    let mut changed = false;
                    if let Some(Binding::LaunchApp { args, .. }) =
                        self.target_binding_mut(BindingTarget::Direct(cid))
                    {
                        if *args != value {
                            *args = value;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("binding_key:") => {
                let cid_text = &key["binding_key:".len()..];
                if let Ok(cid) = u16::from_str_radix(cid_text, 16) {
                    let mut changed = false;
                    if let Some(Binding::Key { key: slot, .. }) =
                        self.target_binding_mut(BindingTarget::Direct(cid))
                    {
                        if *slot != value {
                            *slot = value;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("multi_key:") => {
                if let Some((cid, slot)) = parse_multi_input_key(key, "multi_key:") {
                    let mut changed = false;
                    if let Some(Binding::Key { key: slot_key, .. }) =
                        self.target_binding_mut(BindingTarget::MultiSlot(cid, slot))
                    {
                        if *slot_key != value {
                            *slot_key = value;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("multi_app_path:") => {
                if let Some((cid, slot)) = parse_multi_input_key(key, "multi_app_path:") {
                    let mut changed = false;
                    if let Some(Binding::LaunchApp { path, .. }) =
                        self.target_binding_mut(BindingTarget::MultiSlot(cid, slot))
                    {
                        if *path != value {
                            *path = value;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ if key.starts_with("multi_app_args:") => {
                if let Some((cid, slot)) = parse_multi_input_key(key, "multi_app_args:") {
                    let mut changed = false;
                    if let Some(Binding::LaunchApp { args, .. }) =
                        self.target_binding_mut(BindingTarget::MultiSlot(cid, slot))
                    {
                        if *args != value {
                            *args = value;
                            changed = true;
                        }
                    }
                    if changed {
                        self.commit();
                    }
                }
            }
            _ => {
                let _ = window;
                let _ = cx;
            }
        }
    }

    fn on_input_enter(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            "dpi" => self.apply_dpi_edit(window, cx),
            "new_stage" => self.add_stage(window, cx),
            "macro_new" => self.create_macro(window, cx),
            "profile_new" => self.create_profile(window, cx),
            "update_repo" => self.save_update_repo(window, cx),
            "rgb_api_port" => self.apply_rgb_api_port(window, cx),
            "custom_preset_name" | "custom_preset_color" | "custom_preset_desc" => {
                self.add_custom_preset(window, cx)
            }
            "hotkey_clear" | "hotkey_profile" => self.apply_hotkeys(cx),
            "rgb_hex" | "rgb_hex2" => {
                if let Some((_, setting)) = self.rgb_setting.clone() {
                    self.rgb_hex_edit = model::format_rgb(setting.color);
                    self.rgb_hex2_edit = model::format_rgb(setting.secondary_color);
                    self.set_input_if_changed(
                        "rgb_hex",
                        self.rgb_hex_edit.clone(),
                        "#0066FF",
                        window,
                        cx,
                    );
                    self.set_input_if_changed(
                        "rgb_hex2",
                        self.rgb_hex2_edit.clone(),
                        "#A03CFF",
                        window,
                        cx,
                    );
                }
                self.apply_rgb_setting(cx);
            }
            _ => {}
        }
    }

    fn current_dpi_info(&self, cx: &App) -> Option<logi_hid::features::DpiInfo> {
        let _ = cx;
        self.current_snapshot_from_engine().and_then(|snap| snap.dpi)
    }

    fn current_snapshot_from_engine(&self) -> Option<DeviceSnapshot> {
        let shared = self.engine.shared.lock().unwrap();
        shared.snapshots.get(self.device_idx).cloned()
    }

    // ------------------------------------------------------------------
    // Curseurs persistants
    // ------------------------------------------------------------------

    fn slider_entity(
        &mut self,
        kind: SliderKind,
        key: String,
        min: f32,
        max: f32,
        step: f32,
        logarithmic: bool,
        initial: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SliderState> {
        let slot = match kind {
            SliderKind::Dpi => &self.dpi_slider,
            SliderKind::SmartShift => &self.ss_slider,
            SliderKind::ProfileThreshold => &self.profile_ss_slider,
            SliderKind::RgbBrightness => &self.rgb_brightness_slider,
            SliderKind::RgbSpeed => &self.rgb_speed_slider,
        };
        if let Some(slot) = slot {
            if slot.key == key {
                return slot.entity.clone();
            }
        }
        let entity = cx.new(|_| {
            let mut state = SliderState::new().min(min).max(max).step(step);
            if logarithmic {
                state = state.scale(SliderScale::Logarithmic);
            }
            state.default_value(initial)
        });
        let sub = cx.subscribe_in(&entity, window, move |this, _, event: &SliderEvent, window, cx| {
            this.on_slider_event(kind, event, window, cx);
        });
        self._subs.push(sub);
        let slot = SliderSlot {
            key,
            entity: entity.clone(),
        };
        match kind {
            SliderKind::Dpi => self.dpi_slider = Some(slot),
            SliderKind::SmartShift => self.ss_slider = Some(slot),
            SliderKind::ProfileThreshold => self.profile_ss_slider = Some(slot),
            SliderKind::RgbBrightness => self.rgb_brightness_slider = Some(slot),
            SliderKind::RgbSpeed => self.rgb_speed_slider = Some(slot),
        }
        entity
    }

    fn set_slider_value(
        &mut self,
        kind: SliderKind,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = match kind {
            SliderKind::Dpi => self.dpi_slider.as_ref(),
            SliderKind::SmartShift => self.ss_slider.as_ref(),
            SliderKind::ProfileThreshold => self.profile_ss_slider.as_ref(),
            SliderKind::RgbBrightness => self.rgb_brightness_slider.as_ref(),
            SliderKind::RgbSpeed => self.rgb_speed_slider.as_ref(),
        };
        if let Some(slot) = slot {
            slot.entity
                .update(cx, |state, cx| state.set_value(value, window, cx));
        }
    }

    fn on_slider_event(
        &mut self,
        kind: SliderKind,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (value, released) = match event {
            SliderEvent::Change(value) => (value.start(), false),
            SliderEvent::Release(value) => (value.start(), true),
        };
        match kind {
            SliderKind::Dpi => {
                let dpi_info = self.current_dpi_info(cx);
                let value = dpi_info
                    .as_ref()
                    .map(|dpi| (value.round() as u32).clamp(dpi.min() as u32, dpi.max() as u32) as u16)
                    .unwrap_or_else(|| value.round().clamp(100.0, 30_000.0) as u16);
                self.dpi_edit = value;
                self.set_input_if_changed("dpi", value.to_string(), "ex. 1600", window, cx);
                if released {
                    self.save_profile_dpi(value);
                    let device = self.device_idx;
                    self.engine.send(Command::SetDpi { device, dpi: value });
                }
                cx.notify();
            }
            SliderKind::SmartShift => {
                let threshold = (value.round() as u8).clamp(1, 100);
                self.ss_threshold = threshold;
                if released {
                    let device = self.device_idx;
                    let mode = self.ss_mode;
                    self.save_profile_smart_shift(mode, threshold);
                    self.engine.send(Command::SetSmartShift {
                        device,
                        mode,
                        threshold,
                    });
                }
                cx.notify();
            }
            SliderKind::ProfileThreshold => {
                let threshold = (value.round() as u8).clamp(1, 100);
                let name = self.profile_name.clone();
                let mut changed = false;
                if let Some(profile) = self.config.profile_mut(&name) {
                    if let Some(shift) = profile.smart_shift.as_mut() {
                        if shift.threshold != threshold {
                            shift.threshold = threshold;
                            changed = true;
                        }
                    }
                }
                if released && changed {
                    self.commit();
                }
                cx.notify();
            }
            SliderKind::RgbBrightness => {
                if !self.ensure_lightsync_control(cx) {
                    cx.notify();
                    return;
                }
                let brightness = value.round().clamp(0.0, 100.0) as u8;
                if let Some((_, setting)) = self.rgb_setting.as_mut() {
                    setting.brightness = brightness;
                }
                if released {
                    self.apply_rgb_setting(cx);
                } else {
                    cx.notify();
                }
            }
            SliderKind::RgbSpeed => {
                if !self.ensure_lightsync_control(cx) {
                    cx.notify();
                    return;
                }
                let pct = value.round().clamp(1.0, 100.0) as u8;
                let period_ms = rgb_live::period_ms_from_speed_pct(pct);
                if let Some((_, setting)) = self.rgb_setting.as_mut() {
                    setting.period_ms = period_ms;
                }
                if released {
                    self.apply_rgb_setting(cx);
                } else {
                    cx.notify();
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Actions : Capteurs & molette
    // ------------------------------------------------------------------

    fn save_profile_dpi(&mut self, dpi: u16) {
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            if profile.dpi != Some(dpi) {
                profile.dpi = Some(dpi);
                self.commit();
            }
        }
    }

    fn save_profile_smart_shift(&mut self, mode: u8, threshold: u8) {
        let name = self.profile_name.clone();
        let next = SmartShiftSetting { mode, threshold };
        if let Some(profile) = self.config.profile_mut(&name) {
            if profile.smart_shift != Some(next) {
                profile.smart_shift = Some(next);
                self.commit();
            }
        }
    }

    pub(super) fn set_smart_shift_mode(&mut self, mode: u8, cx: &mut Context<Self>) {
        self.ss_mode = mode;
        let device = self.device_idx;
        let threshold = self.ss_threshold;
        self.save_profile_smart_shift(mode, threshold);
        self.engine.send(Command::SetSmartShift {
            device,
            mode,
            threshold,
        });
        cx.notify();
    }

    fn apply_dpi_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = match self.current_dpi_info(cx) {
            Some(dpi) => self.dpi_edit.clamp(dpi.min(), dpi.max()),
            None => self.dpi_edit,
        };
        self.dpi_edit = value;
        self.set_input_if_changed("dpi", value.to_string(), "ex. 1600", window, cx);
        self.save_profile_dpi(value);
        let device = self.device_idx;
        self.engine.send(Command::SetDpi { device, dpi: value });
        cx.notify();
    }

    fn set_dpi_preset(&mut self, value: u16, window: &mut Window, cx: &mut Context<Self>) {
        self.dpi_edit = value;
        self.set_input_if_changed("dpi", value.to_string(), "ex. 1600", window, cx);
        self.set_slider_value(SliderKind::Dpi, value as f32, window, cx);
        self.save_profile_dpi(value);
        let device = self.device_idx;
        self.engine.send(Command::SetDpi { device, dpi: value });
        cx.notify();
    }

    fn add_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snap) = self.current_snapshot_from_engine() else {
            return;
        };
        match self.new_stage.trim().parse::<u16>() {
            Ok(value) if (100..=30_000).contains(&value) => {
                let mut stages = self
                    .config
                    .effective_dpi_stages(&self.profile_name, &snap.key);
                if !stages.contains(&value) {
                    stages.push(value);
                    stages.sort_unstable();
                }
                let is_default = self.profile_name == DEFAULT_PROFILE;
                let name = self.profile_name.clone();
                if let Some(profile) = self.config.profile_mut(&name) {
                    profile.dpi_stages = Some(stages.clone());
                }
                if is_default {
                    self.config
                        .devices
                        .entry(snap.key.clone())
                        .or_default()
                        .dpi_stages = stages;
                }
                self.new_stage.clear();
                self.set_input_if_changed("new_stage", "", "ex. 1600", window, cx);
                self.commit();
            }
            _ => {
                self.notice =
                    Some("Palier DPI invalide (entier entre 100 et 30000 attendu).".to_string());
            }
        }
        cx.notify();
    }

    fn remove_stage(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(snap) = self.current_snapshot_from_engine() {
            let mut stages = self
                .config
                .effective_dpi_stages(&self.profile_name, &snap.key);
            if index < stages.len() {
                stages.remove(index);
                let is_default = self.profile_name == DEFAULT_PROFILE;
                let name = self.profile_name.clone();
                if let Some(profile) = self.config.profile_mut(&name) {
                    profile.dpi_stages = Some(stages.clone());
                }
                if is_default {
                    self.config
                        .devices
                        .entry(snap.key.clone())
                        .or_default()
                        .dpi_stages = stages;
                }
                self.commit();
            }
        }
        cx.notify();
    }

    fn set_dpi_cycle(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(snap) = self.current_snapshot_from_engine() {
            let is_default = self.profile_name == DEFAULT_PROFILE;
            let name = self.profile_name.clone();
            if let Some(profile) = self.config.profile_mut(&name) {
                profile.dpi_cycle = Some(enabled);
            }
            if is_default {
                self.config
                    .devices
                    .entry(snap.key.clone())
                    .or_default()
                    .dpi_cycle = enabled;
            }
            self.commit();
        }
        cx.notify();
    }

    pub(super) fn set_report_rate(&mut self, hz: u32, cx: &mut Context<Self>) {
        if let Some(snap) = self.current_snapshot_from_engine() {
            let is_default = self.profile_name == DEFAULT_PROFILE;
            let name = self.profile_name.clone();
            if let Some(profile) = self.config.profile_mut(&name) {
                profile.report_rate_hz = Some(hz);
            }
            if is_default {
                self.config
                    .devices
                    .entry(snap.key.clone())
                    .or_default()
                    .report_rate_hz = Some(hz);
            }
            self.commit();
        }
        let device = self.device_idx;
        self.engine.send(Command::SetReportRate { device, hz });
        cx.notify();
    }

    pub(super) fn relaunch_as_admin(&mut self, cx: &mut Context<Self>) {
        if self.admin_relaunch_pending {
            return;
        }
        self.admin_relaunch_pending = true;
        let extra = if self.demo {
            Vec::new()
        } else {
            vec!["--enable-admin-startup".to_string()]
        };
        let rx = platform::relaunch_as_admin_async(extra);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                match rx.try_recv() {
                    Ok(Ok(())) => {
                        let _ = cx.update(|cx| {
                            crate::tray::begin_quit();
                            cx.quit();
                        });
                        break;
                    }
                    Ok(Err(err)) => {
                        let _ = this.update(cx, |app, cx| {
                            app.admin_relaunch_pending = false;
                            app.toast(
                                LogLevel::Warn,
                                format!("Relance en administrateur impossible : {err}"),
                            );
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |app, cx| {
                            app.admin_relaunch_pending = false;
                            cx.notify();
                        });
                        break;
                    }
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn toggle_admin_startup(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.demo {
            self.admin_startup_installed = enabled;
            cx.notify();
            return;
        }
        if self.admin_startup_busy {
            return;
        }
        self.admin_startup_busy = true;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = thread::Builder::new()
            .name("dfwghub-admin-task".to_string())
            .spawn(move || {
                let res = if enabled {
                    platform::install_admin_startup()
                } else {
                    platform::remove_admin_startup()
                };
                let _ = tx.send(res);
            });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                match rx.try_recv() {
                    Ok(Ok(())) => {
                        let _ = this.update(cx, |app, cx| {
                            app.admin_startup_busy = false;
                            app.admin_startup_installed = enabled;
                            app.toast(
                                LogLevel::Ok,
                                if enabled {
                                    "Démarrage administrateur sans UAC activé (tâche planifiée DFWGHub)."
                                } else {
                                    "Démarrage administrateur sans UAC désactivé."
                                },
                            );
                            cx.notify();
                        });
                        break;
                    }
                    Ok(Err(err)) => {
                        let _ = this.update(cx, |app, cx| {
                            app.admin_startup_busy = false;
                            app.notice = Some(err);
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |app, cx| {
                            app.admin_startup_busy = false;
                            cx.notify();
                        });
                        break;
                    }
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn add_step(&mut self, kind: usize, cx: &mut Context<Self>) {
        if let Some(macro_def) = self.config.macros.get_mut(self.macro_idx) {
            macro_def.steps.push(new_step(kind));
            self.step_sync_sig.clear();
            self.commit();
        }
        cx.notify();
    }

    fn remove_step(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(macro_def) = self.config.macros.get_mut(self.macro_idx) {
            if index < macro_def.steps.len() {
                macro_def.steps.remove(index);
                self.step_sync_sig.clear();
                self.commit();
            }
        }
        cx.notify();
    }

    fn convert_step_kind(&mut self, index: usize, kind: usize, cx: &mut Context<Self>) {
        let mut changed = false;
        if let Some(macro_def) = self.config.macros.get_mut(self.macro_idx) {
            if let Some(step) = macro_def.steps.get_mut(index) {
                let converted = convert_step(step, kind);
                if converted != *step {
                    *step = converted;
                    changed = true;
                }
            }
        }
        if changed {
            self.step_sync_sig.clear();
            self.commit();
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Actions : Boutons & macros
    // ------------------------------------------------------------------

    fn set_routing_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.config.routing_enabled != enabled {
            self.config.routing_enabled = enabled;
            self.commit();
            crate::tray::set_state(enabled);
            cx.notify();
        }
    }

    /// Suit l'état de la mise à jour intégrée pendant que la fenêtre est
    /// ouverte (la batterie, les événements du tray et le nettoyage mémoire
    /// sont gérés par la tâche `Runtime`, qui survit à la fermeture de la
    /// fenêtre).
    fn poll_tray(&mut self, cx: &mut Context<Self>) {
        let status = update::status();
        if status != self.update_status {
            self.update_status = status;
            if matches!(self.update_status, UpdateStatus::Restarting) {
                crate::tray::begin_quit();
                cx.quit();
            }
        }
        // Poll capture de touche en direct (uniquement si demandée).
        if let Some((target, rx)) = self.key_capture_rx.take() {
            match rx.try_recv() {
                Ok(Ok(key_name)) => {
                    let mut changed = false;
                    if let Some(Binding::Key { key: slot, .. }) = self.target_binding_mut(target) {
                        *slot = key_name.clone();
                        changed = true;
                    }
                    if changed {
                        self.commit();
                    }
                    self.toast(LogLevel::Ok, format!("Touche capturée : {key_name}."));
                }
                Ok(Err(err)) => {
                    self.toast(LogLevel::Warn, format!("Capture clavier : {err}"));
                }
                Err(TryRecvError::Empty) => {
                    self.key_capture_rx = Some((target, rx));
                }
                Err(TryRecvError::Disconnected) => {}
            }
        }
        // Poll boîtes de dialogue fichiers natives (Ouvrir / Enregistrer).
        if let Some((target, rx)) = self.file_pick_rx.take() {
            match rx.try_recv() {
                Ok(Some(path)) => match target {
                    FilePickTarget::BindingApp(binding_target) => {
                        if let Some(Binding::LaunchApp { path: slot, .. }) =
                            self.target_binding_mut(binding_target)
                        {
                            *slot = path.clone();
                        }
                        self.commit();
                    }
                    FilePickTarget::MacroAppStep(idx) => {
                        if let Some(m) = self.config.macros.get_mut(self.macro_idx) {
                            if let Some(MacroStep::LaunchApp { path: slot, .. }) = m.steps.get_mut(idx) {
                                *slot = path.clone();
                            }
                        }
                        self.step_sync_sig.clear();
                        self.commit();
                    }
                    FilePickTarget::ExportBundle => {
                        let bundle = self.config.export_bundle();
                        match serde_json::to_string_pretty(&bundle)
                            .map_err(|e| e.to_string())
                            .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()))
                        {
                            Ok(()) => self.toast(LogLevel::Ok, format!("Exporté vers {path}.")),
                            Err(err) => self.notice = Some(format!("Export échoué : {err}")),
                        }
                    }
                    FilePickTarget::ImportBundle => {
                        let res = std::fs::read_to_string(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|text| {
                                serde_json::from_str::<ProfileBundle>(text.trim_start_matches('\u{FEFF}'))
                                    .map_err(|e| e.to_string())
                            });
                        match res {
                            Ok(bundle) => {
                                let (p_count, m_count) = self.config.import_bundle(bundle);
                                self.step_sync_sig.clear();
                                self.commit();
                                self.toast(
                                    LogLevel::Ok,
                                    format!("Importé : {p_count} profil(s), {m_count} macro(s)."),
                                );
                            }
                            Err(err) => self.notice = Some(format!("Import échoué : {err}")),
                        }
                    }
                },
                Ok(None) => {}
                Err(TryRecvError::Empty) => {
                    self.file_pick_rx = Some((target, rx));
                }
                Err(TryRecvError::Disconnected) => {}
            }
        }
    }

    pub(super) fn active_buttons_map<'a>(&'a self, profile: &'a Profile) -> &'a std::collections::BTreeMap<u16, Binding> {
        if self.buttons_gshift_layer {
            &profile.gshift_buttons
        } else {
            &profile.buttons
        }
    }

    fn active_buttons_mut(&mut self) -> Option<&mut std::collections::BTreeMap<u16, Binding>> {
        let name = self.profile_name.clone();
        let gshift = self.buttons_gshift_layer;
        let profile = self.config.profile_mut(&name)?;
        Some(if gshift {
            &mut profile.gshift_buttons
        } else {
            &mut profile.buttons
        })
    }

    fn is_selected_gshift_locked(&self, cid: u16) -> bool {
        self.buttons_gshift_layer
            && self
                .config
                .profile(&self.profile_name)
                .is_some_and(|p| p.is_gshift_trigger(cid))
    }

    fn target_binding_mut(&mut self, target: BindingTarget) -> Option<&mut Binding> {
        if self.is_selected_gshift_locked(target.cid()) {
            return None;
        }
        match target {
            BindingTarget::Direct(cid) => self.active_buttons_mut()?.get_mut(&cid),
            BindingTarget::MultiSlot(cid, slot) => {
                let Binding::MultiAction {
                    tap,
                    hold,
                    double_tap,
                    ..
                } = self.active_buttons_mut()?.get_mut(&cid)?
                else {
                    return None;
                };
                match slot {
                    0 => Some(tap.as_mut()),
                    1 => hold.as_deref_mut(),
                    _ => double_tap.as_deref_mut(),
                }
            }
        }
    }

    fn start_key_capture(&mut self, target: BindingTarget, cx: &mut Context<Self>) {
        if self.key_capture_rx.is_some() || self.is_selected_gshift_locked(target.cid()) {
            return;
        }
        let rx = platform::capture_single_key_async();
        self.key_capture_rx = Some((target, rx));
        self.toast(LogLevel::Info, "Appuyez sur une touche (expiration dans 8 s)…");
        cx.notify();
    }

    fn browse_binding_app(&mut self, target: BindingTarget, cx: &mut Context<Self>) {
        if self.is_selected_gshift_locked(target.cid()) {
            return;
        }
        let rx = platform::pick_file_async(
            "Choisir une application",
            "Exécutables (*.exe)",
            "*.exe",
        );
        self.file_pick_rx = Some((FilePickTarget::BindingApp(target), rx));
        cx.notify();
    }

    fn browse_macro_app(&mut self, step_idx: usize, cx: &mut Context<Self>) {
        let rx = platform::pick_file_async(
            "Choisir une application",
            "Exécutables (*.exe)",
            "*.exe",
        );
        self.file_pick_rx = Some((FilePickTarget::MacroAppStep(step_idx), rx));
        cx.notify();
    }

    fn export_bundle_dialog(&mut self, cx: &mut Context<Self>) {
        let rx = platform::save_file_async(
            "Exporter profils et macros",
            "dfwghub-profiles.json",
            "Fichiers JSON (*.json)",
            "*.json",
        );
        self.file_pick_rx = Some((FilePickTarget::ExportBundle, rx));
        cx.notify();
    }

    fn import_bundle_dialog(&mut self, cx: &mut Context<Self>) {
        let rx = platform::pick_file_async(
            "Importer profils et macros",
            "Fichiers JSON (*.json)",
            "*.json",
        );
        self.file_pick_rx = Some((FilePickTarget::ImportBundle, rx));
        cx.notify();
    }

    fn toggle_macro_record(&mut self, cx: &mut Context<Self>) {
        if let Some(rec) = self.macro_recorder.take() {
            let captured = rec.stop();
            let count = captured.len();
            if count > 0 {
                if let Some(m) = self.config.macros.get_mut(self.macro_idx) {
                    m.steps.extend(captured);
                    self.step_sync_sig.clear();
                    self.commit();
                }
                self.toast(LogLevel::Ok, format!("{count} étape(s) enregistrée(s)."));
            } else {
                self.toast(LogLevel::Info, "Aucune action capturée.");
            }
        } else {
            match platform::start_macro_recording(self.macro_record_delays) {
                Ok(handle) => {
                    self.macro_recorder = Some(handle);
                    self.toast(LogLevel::Info, "Enregistrement actif : cliquez Arrêter pour finir.");
                }
                Err(err) => {
                    self.notice = Some(err);
                }
            }
        }
        cx.notify();
    }

    fn set_macro_play_mode(&mut self, mode: MacroPlayMode, cx: &mut Context<Self>) {
        if let Some(m) = self.config.macros.get_mut(self.macro_idx) {
            if m.play_mode != mode {
                m.play_mode = mode;
                self.commit();
            }
        }
        cx.notify();
    }

    fn set_multi_slot_kind(&mut self, cid: u16, slot: usize, kind: usize, cx: &mut Context<Self>) {
        if self.is_selected_gshift_locked(cid) {
            return;
        }
        self.multi_active_slot = slot.min(2);
        let macros: Vec<(String, String)> = self
            .config
            .macros
            .iter()
            .map(|m| (m.id.clone(), m.display_name().to_string()))
            .collect();
        let mut changed = false;
        if let Some(map) = self.active_buttons_mut() {
            if let Some(Binding::MultiAction {
                tap,
                hold,
                double_tap,
                ..
            }) = map.get_mut(&cid)
            {
                let current_slot = match slot {
                    0 => tap.as_ref(),
                    1 => hold.as_deref().unwrap_or(&Binding::Passthrough),
                    _ => double_tap.as_deref().unwrap_or(&Binding::Passthrough),
                };
                if binding_kind(current_slot) != kind {
                    let new_binding = binding_from_kind(kind, current_slot, &macros);
                    match slot {
                        0 => {
                            *tap = Box::new(new_binding);
                            changed = true;
                        }
                        1 => {
                            *hold = if matches!(new_binding, Binding::Passthrough) {
                                None
                            } else {
                                Some(Box::new(new_binding))
                            };
                            changed = true;
                        }
                        _ => {
                            *double_tap = if matches!(new_binding, Binding::Passthrough) {
                                None
                            } else {
                                Some(Box::new(new_binding))
                            };
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn assign_pave_g_as_gshift(&mut self, cx: &mut Context<Self>) {
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.buttons.insert(0x00C3, Binding::GShift);
            profile.gshift_buttons.remove(&0x00C3);
            self.commit();
            self.toast(LogLevel::Ok, "Pavé G défini comme déclencheur G-Shift.");
        }
        cx.notify();
    }

    fn open_gshift_secondary_editor(&mut self, trigger_cid: u16, cx: &mut Context<Self>) {
        self.buttons_gshift_layer = true;
        if self.buttons_selected == trigger_cid {
            let next_cid = if trigger_cid == 0x0052 { 0x0056 } else { 0x0052 };
            self.select_control(next_cid, cx);
        } else {
            cx.notify();
        }
    }

    fn cycle_stage_color(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(snap) = self.current_snapshot_from_engine() {
            let stages_len = self
                .config
                .effective_dpi_stages(&self.profile_name, &snap.key)
                .len()
                .max(index + 1);
            let mut colors = self
                .config
                .effective_dpi_stage_colors(&self.profile_name, &snap.key, stages_len);
            let cur = colors[index];
            let pos = model::DEFAULT_DPI_STAGE_COLORS
                .iter()
                .position(|&c| c == cur)
                .unwrap_or(0);
            colors[index] =
                model::DEFAULT_DPI_STAGE_COLORS[(pos + 1) % model::DEFAULT_DPI_STAGE_COLORS.len()];
            let is_default = self.profile_name == DEFAULT_PROFILE;
            let name = self.profile_name.clone();
            if let Some(profile) = self.config.profile_mut(&name) {
                profile.dpi_stage_colors = Some(colors.clone());
            }
            if is_default {
                self.config
                    .devices
                    .entry(snap.key.clone())
                    .or_default()
                    .dpi_stage_colors = colors;
            }
            self.commit();
        }
        cx.notify();
    }

    fn set_dpi_flash_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(snap) = self.current_snapshot_from_engine() {
            let is_default = self.profile_name == DEFAULT_PROFILE;
            let name = self.profile_name.clone();
            if let Some(profile) = self.config.profile_mut(&name) {
                profile.dpi_flash_enabled = Some(enabled);
            }
            if is_default {
                self.config
                    .devices
                    .entry(snap.key.clone())
                    .or_default()
                    .dpi_flash_enabled = enabled;
            }
            self.commit();
        }
        cx.notify();
    }

    fn set_rgb_mic_mute_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.config.rgb_mic_mute_enabled != enabled {
            self.config.rgb_mic_mute_enabled = enabled;
            self.commit();
        }
        cx.notify();
    }

    fn set_rgb_battery_alerts(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.config.rgb_battery_alerts != enabled {
            self.config.rgb_battery_alerts = enabled;
            self.commit();
        }
        cx.notify();
    }

    fn set_global_hotkeys_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.config.global_hotkeys_enabled != enabled {
            self.config.global_hotkeys_enabled = enabled;
            self.commit();
        }
        cx.notify();
    }

    fn apply_hotkeys(&mut self, cx: &mut Context<Self>) {
        let clear = self.hotkey_clear_edit.trim().to_string();
        let next = self.hotkey_profile_edit.trim().to_string();
        if !clear.is_empty() && model::parse_hotkey(&clear).is_none() {
            self.notice = Some(format!("Raccourci invalide : « {clear} » (ex. Ctrl+Alt+Backspace)."));
            cx.notify();
            return;
        }
        if !next.is_empty() && model::parse_hotkey(&next).is_none() {
            self.notice = Some(format!("Raccourci invalide : « {next} » (ex. Ctrl+Alt+P)."));
            cx.notify();
            return;
        }
        self.config.hotkey_clear_signal = clear;
        self.config.hotkey_next_profile = next;
        self.commit();
        self.toast(LogLevel::Ok, "Raccourcis globaux mis à jour.");
        cx.notify();
    }

    fn toggle_profile_rgb(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let current_rgb = self
            .current_snapshot_from_engine()
            .and_then(|s| self.config.devices.get(&s.key).and_then(|d| d.rgb));
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.rgb = if enabled {
                let mut setting = current_rgb.unwrap_or_default();
                setting.enabled = true;
                Some(setting)
            } else {
                None
            };
        }
        self.commit();
        cx.notify();
    }

    fn capture_profile_rgb(&mut self, cx: &mut Context<Self>) {
        let current_rgb = self
            .current_snapshot_from_engine()
            .and_then(|s| self.config.devices.get(&s.key).and_then(|d| d.rgb));
        let Some(mut setting) = current_rgb else {
            self.toast(LogLevel::Warn, "Configurez d'abord un éclairage dans l'onglet Éclairage.");
            cx.notify();
            return;
        };
        setting.enabled = true;
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.rgb = Some(setting);
        }
        self.commit();
        self.toast(LogLevel::Ok, "Éclairage actuel associé au profil.");
        cx.notify();
    }

    fn tester_record_move(&mut self, cx: &mut Context<Self>) {
        if !self.tester_active {
            return;
        }
        let now = Instant::now();
        self.tester_moves.push_back(now);
        while self
            .tester_moves
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.tester_moves.pop_front();
        }
        let hz = self.tester_moves.len() as u32;
        self.tester_last_hz = hz;
        if hz > self.tester_peak_hz {
            self.tester_peak_hz = hz;
        }
        cx.notify();
    }

    fn tester_record_click(&mut self, cx: &mut Context<Self>) {
        if !self.tester_active {
            return;
        }
        let now = Instant::now();
        self.tester_clicks = self.tester_clicks.saturating_add(1);
        if let Some(prev) = self.tester_last_click {
            let ms = now.duration_since(prev).as_millis() as u32;
            self.tester_min_click_ms = Some(
                self.tester_min_click_ms
                    .map_or(ms, |old| old.min(ms)),
            );
        }
        self.tester_last_click = Some(now);
        cx.notify();
    }

    fn tester_reset(&mut self, cx: &mut Context<Self>) {
        self.tester_moves.clear();
        self.tester_last_hz = 0;
        self.tester_peak_hz = 0;
        self.tester_clicks = 0;
        self.tester_last_click = None;
        self.tester_min_click_ms = None;
        cx.notify();
    }

    fn apply_binding_kind(&mut self, cid: u16, kind: usize, cx: &mut Context<Self>) {
        if self.is_selected_gshift_locked(cid) {
            return;
        }
        let macros: Vec<(String, String)> = self
            .config
            .macros
            .iter()
            .map(|m| (m.id.clone(), m.display_name().to_string()))
            .collect();
        let current = self
            .config
            .profile(&self.profile_name)
            .and_then(|profile| self.active_buttons_map(profile).get(&cid))
            .cloned()
            .unwrap_or(Binding::Passthrough);
        let updated = binding_from_kind(kind, &current, &macros);
        let setting_gshift_trigger =
            !self.buttons_gshift_layer && matches!(updated, Binding::GShift);
        let mut changed = false;
        if let Some(map) = self.active_buttons_mut() {
            if updated == Binding::Passthrough {
                changed = map.remove(&cid).is_some();
            } else if map.get(&cid) != Some(&updated) {
                map.insert(cid, updated);
                changed = true;
            }
        }
        if setting_gshift_trigger {
            let name = self.profile_name.clone();
            if let Some(profile) = self.config.profile_mut(&name) {
                if profile.gshift_buttons.remove(&cid).is_some() {
                    changed = true;
                }
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_target_key(
        &mut self,
        target: BindingTarget,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let Some(Binding::Key { key: slot, .. }) = self.target_binding_mut(target) {
            if *slot != key {
                *slot = key.to_string();
                changed = true;
            }
        }
        let input_key = match target {
            BindingTarget::Direct(cid) => format!("binding_key:{cid:04x}"),
            BindingTarget::MultiSlot(cid, slot) => format!("multi_key:{cid:04x}:{slot}"),
        };
        self.set_input_if_changed(&input_key, key.to_string(), "ex. F13, A, ESPACE", window, cx);
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_target_app_preset(
        &mut self,
        target: BindingTarget,
        path: &str,
        args: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let Some(Binding::LaunchApp {
            path: slot_path,
            args: slot_args,
        }) = self.target_binding_mut(target)
        {
            if slot_path != path || slot_args != args {
                *slot_path = path.to_string();
                *slot_args = args.to_string();
                changed = true;
            }
        }
        let (path_key, args_key) = match target {
            BindingTarget::Direct(cid) => (
                format!("binding_app_path:{cid:04x}"),
                format!("binding_app_args:{cid:04x}"),
            ),
            BindingTarget::MultiSlot(cid, slot) => (
                format!("multi_app_path:{cid:04x}:{slot}"),
                format!("multi_app_args:{cid:04x}:{slot}"),
            ),
        };
        self.set_input_if_changed(
            &path_key,
            path.to_string(),
            "ex. wt.exe ou C:\\...\\app.exe",
            window,
            cx,
        );
        self.set_input_if_changed(
            &args_key,
            args.to_string(),
            "arguments facultatifs",
            window,
            cx,
        );
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_step_modifier(
        &mut self,
        index: usize,
        which: usize,
        value: bool,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let Some(macro_def) = self.config.macros.get_mut(self.macro_idx) {
            if let Some(MacroStep::Shortcut {
                ctrl,
                alt,
                shift,
                win,
                ..
            }) = macro_def.steps.get_mut(index)
            {
                let slot = match which {
                    0 => ctrl,
                    1 => alt,
                    2 => shift,
                    _ => win,
                };
                if *slot != value {
                    *slot = value;
                    changed = true;
                }
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_step_hidden(&mut self, index: usize, hidden: bool, cx: &mut Context<Self>) {
        let mut changed = false;
        if let Some(macro_def) = self.config.macros.get_mut(self.macro_idx) {
            if let Some(MacroStep::RunCommand { hidden: slot, .. }) =
                macro_def.steps.get_mut(index)
            {
                if *slot != hidden {
                    *slot = hidden;
                    changed = true;
                }
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_step_mouse_button(
        &mut self,
        index: usize,
        button: MacroMouseButton,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let Some(macro_def) = self.config.macros.get_mut(self.macro_idx) {
            if let Some(MacroStep::MouseClick { button: slot, .. }) =
                macro_def.steps.get_mut(index)
            {
                if *slot != button {
                    *slot = button;
                    changed = true;
                }
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_target_macro(
        &mut self,
        target: BindingTarget,
        macro_id: String,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let Some(Binding::Macro { macro_id: slot }) = self.target_binding_mut(target) {
            if *slot != macro_id {
                *slot = macro_id;
                changed = true;
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn set_target_modifier(
        &mut self,
        target: BindingTarget,
        which: usize,
        value: bool,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if let Some(Binding::Key {
            ctrl,
            alt,
            shift,
            win,
            ..
        }) = self.target_binding_mut(target)
        {
            let slot = match which {
                0 => ctrl,
                1 => alt,
                2 => shift,
                _ => win,
            };
            if *slot != value {
                *slot = value;
                changed = true;
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn create_macro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_macro_name.trim().to_string();
        if name.is_empty() {
            self.notice = Some("Donnez un nom à la macro avant de la créer.".to_string());
        } else {
            let id = unique_macro_id(&self.config, &name);
            self.config.macros.push(MacroDef::new(id, name));
            self.macro_idx = self.config.macros.len() - 1;
            self.new_macro_name.clear();
            self.set_input_if_changed("macro_new", "", "Nom de la macro", window, cx);
            self.step_sync_sig.clear();
            self.commit();
        }
        cx.notify();
    }

    fn delete_macro(&mut self, cx: &mut Context<Self>) {
        if self.macro_idx < self.config.macros.len() {
            let removed = self.config.macros.remove(self.macro_idx);
            for profile in &mut self.config.profiles {
                profile.buttons.retain(|_, binding| {
                    !matches!(binding, Binding::Macro { macro_id } if *macro_id == removed.id)
                });
            }
            if self.macro_idx >= self.config.macros.len() {
                self.macro_idx = self.config.macros.len().saturating_sub(1);
            }
            self.step_sync_sig.clear();
            self.commit();
            self.toast(
                LogLevel::Info,
                format!(
                    "Macro « {} » supprimée ; les boutons qui l'utilisaient reviennent au comportement natif.",
                    removed.display_name()
                ),
            );
        }
        cx.notify();
    }

    fn run_macro(&mut self, name: String, steps: Vec<MacroStep>, cx: &mut Context<Self>) {
        cx.notify();
        self.toast(
            LogLevel::Info,
            format!("Macro « {name} » : démarrage dans 3 secondes…"),
        );
        let tx = self.engine.tx.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(3));
            let (level, message) = match platform::run_macro(&steps) {
                Ok(()) => (LogLevel::Ok, format!("Macro « {name} » exécutée.")),
                Err(err) => (LogLevel::Error, format!("Macro « {name} » : {err}")),
            };
            let _ = tx.send(Command::HostNotice { level, message });
        });
    }

    // ------------------------------------------------------------------
    // Actions : Éclairage
    // ------------------------------------------------------------------

    /// Garantit que DFWGHub a la main sur l'éclairage. Si « Paramètres Windows »
    /// est actif, le désactive automatiquement avant d'appliquer un réglage
    /// LIGHTSYNC. Renvoie `false` si la désactivation échoue (modification bloquée).
    fn ensure_lightsync_control(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rgb_win_lighting != Some(true) {
            return true;
        }
        if self.demo {
            self.rgb_win_lighting = Some(false);
            self.toast(
                LogLevel::Info,
                "Paramètres Windows désactivés automatiquement : LIGHTSYNC actif.",
            );
            let _ = cx;
            return true;
        }
        match rgb_live::set_windows_dynamic_lighting(false) {
            Ok(()) => {
                self.rgb_win_lighting = Some(false);
                self.toast(
                    LogLevel::Info,
                    "Paramètres Windows désactivés automatiquement : LIGHTSYNC actif.",
                );
                true
            }
            Err(err) => {
                self.notice = Some(format!(
                    "Impossible de désactiver les Paramètres Windows : {err}"
                ));
                false
            }
        }
    }

    fn apply_rgb_setting(&mut self, cx: &mut Context<Self>) {
        let Some(snap) = self.current_snapshot_from_engine() else {
            return;
        };
        if self.rgb_setting.is_none() {
            return;
        }
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        let Some((_, mut setting)) = self.rgb_setting.clone() else {
            return;
        };
        setting = setting.normalized();
        setting.enabled = true;
        if let Some((_, slot)) = self.rgb_setting.as_mut() {
            *slot = setting;
        }
        let device = self.device_idx;
        self.engine.send(Command::ApplyRgb { device, setting });
        let is_default = self.profile_name == DEFAULT_PROFILE;
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.rgb = Some(setting);
        }
        if is_default {
            let entry = self.config.devices.entry(snap.key.clone()).or_default();
            entry.rgb = Some(setting);
        }
        self.commit();
        cx.notify();
    }

    fn release_rgb(&mut self, cx: &mut Context<Self>) {
        if let Some(snap) = self.current_snapshot_from_engine() {
            let is_default = self.profile_name == DEFAULT_PROFILE;
            let name = self.profile_name.clone();
            if let Some(profile) = self.config.profile_mut(&name) {
                let mut setting = profile.rgb.unwrap_or_default();
                setting.enabled = false;
                profile.rgb = Some(setting);
            }
            if is_default {
                if let Some(entry) = self.config.devices.get_mut(&snap.key) {
                    if let Some(rgb) = entry.rgb.as_mut() {
                        rgb.enabled = false;
                    }
                }
            }
        }
        if let Some((_, slot)) = self.rgb_setting.as_mut() {
            slot.enabled = false;
        }
        self.commit();
        let device = self.device_idx;
        self.engine.send(Command::ReleaseRgb { device });
        cx.notify();
    }

    fn set_rgb_preset(&mut self, color: [u8; 3], window: &mut Window, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        let should_apply = if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.color = color;
            if setting.mode == RgbMode::Freestyle {
                if self.rgb_freestyle_brush {
                    false
                } else {
                    let mut any = false;
                    for (i, selected) in self.rgb_selected_leds.iter().enumerate() {
                        if *selected {
                            setting.freestyle_leds[i] = color;
                            any = true;
                        }
                    }
                    any
                }
            } else {
                true
            }
        } else {
            false
        };
        self.rgb_hex_edit = model::format_rgb(color);
        self.set_input_if_changed("rgb_hex", self.rgb_hex_edit.clone(), "#0066FF", window, cx);
        if should_apply {
            self.apply_rgb_setting(cx);
        } else {
            cx.notify();
        }
    }

    fn set_rgb_secondary_preset(
        &mut self,
        color: [u8; 3],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.secondary_color = color;
        }
        self.rgb_hex2_edit = model::format_rgb(color);
        self.set_input_if_changed("rgb_hex2", self.rgb_hex2_edit.clone(), "#A03CFF", window, cx);
        self.apply_rgb_setting(cx);
    }

    fn set_rgb_mode(&mut self, mode: RgbMode, cx: &mut Context<Self>) {
        self.rgb_tab_api = false;
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            if setting.mode != mode {
                setting.mode = mode;
            }
        }
        self.apply_rgb_setting(cx);
    }

    fn set_rgb_api_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.config.rgb_api_enabled != enabled {
            self.config.rgb_api_enabled = enabled;
            self.commit();
        }
        cx.notify();
    }

    fn apply_rgb_api_port(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.rgb_api_port_edit.trim().parse::<u16>() {
            Ok(port) if port >= 1024 => {
                self.config.rgb_api_port = port;
                self.rgb_api_port_edit = port.to_string();
                self.set_input_if_changed("rgb_api_port", port.to_string(), "27150", window, cx);
                self.commit();
            }
            _ => {
                self.notice = Some("Port API invalide (attendu : 1024 à 65535).".to_string());
            }
        }
        cx.notify();
    }

    fn trigger_test_signal(&mut self, preset: &str, cx: &mut Context<Self>) {
        if let Some(signal) = self.config.resolve_signal_preset(preset) {
            self.engine.send(Command::SetRgbSignal(signal));
        }
        cx.notify();
    }

    fn set_custom_preset_effect(&mut self, effect: SignalEffect, cx: &mut Context<Self>) {
        self.custom_preset_effect = effect;
        cx.notify();
    }

    fn add_custom_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_name = self.custom_preset_name_edit.trim().to_string();
        let color = match model::parse_color_name_or_hex(&self.custom_preset_color_edit) {
            Some(c) => c,
            None => {
                self.notice = Some(format!(
                    "Couleur invalide : « {} » (attendu : #RRGGBB ou nom FR/EN).",
                    self.custom_preset_color_edit
                ));
                cx.notify();
                return;
            }
        };
        let label = raw_name.clone();
        let preset = model::CustomRgbPreset {
            name: raw_name,
            label,
            description: self.custom_preset_desc_edit.trim().to_string(),
            color,
            secondary_color: None,
            effect: self.custom_preset_effect,
            speed_ms: 600,
            brightness: 100,
            duration_ms: Some(12_000),
            priority: 65,
            leds: None,
        };
        match self.config.upsert_custom_preset(preset) {
            Ok(saved) => {
                self.custom_preset_name_edit.clear();
                self.custom_preset_desc_edit.clear();
                self.set_input_if_changed("custom_preset_name", "", "ex. deploy", window, cx);
                self.set_input_if_changed(
                    "custom_preset_desc",
                    "",
                    "Quand (ex. Déploiement en cours)",
                    window,
                    cx,
                );
                self.commit();
                self.toast(
                    LogLevel::Ok,
                    format!("Préréglage RGB « {} » enregistré.", saved.name),
                );
            }
            Err(err) => {
                self.notice = Some(err);
            }
        }
        cx.notify();
    }

    fn remove_custom_preset(&mut self, name: String, cx: &mut Context<Self>) {
        if self.config.remove_custom_preset(&name) {
            self.commit();
            self.toast(LogLevel::Info, format!("Préréglage RGB « {name} » supprimé."));
        }
        cx.notify();
    }

    fn trigger_test_progress_signal(&mut self, cx: &mut Context<Self>) {
        self.engine.send(Command::SetRgbSignal(RgbSignal {
            id: "test_progress".into(),
            source: "ui".into(),
            label: Some("Progression 65 %".into()),
            color: [0, 229, 255],
            secondary_color: Some([12, 24, 38]),
            effect: SignalEffect::Progress,
            speed_ms: 800,
            brightness: 100,
            duration_ms: Some(10_000),
            priority: 80,
            progress: Some(0.65),
            leds: None,
        }));
        cx.notify();
    }

    fn clear_rgb_signal(&mut self, cx: &mut Context<Self>) {
        self.engine.send(Command::ClearRgbSignal(None));
        cx.notify();
    }

    fn copy_snippet(&mut self, label: &str, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.toast(LogLevel::Ok, format!("Copié : {label}."));
        cx.notify();
    }

    fn set_rgb_preset_effect(&mut self, effect: RgbPresetEffect, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.mode = RgbMode::Presets;
            setting.preset = effect;
        }
        self.apply_rgb_setting(cx);
    }

    fn set_rgb_animation(&mut self, anim: RgbAnimationKind, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.mode = RgbMode::Animations;
            setting.animation = anim;
        }
        self.apply_rgb_setting(cx);
    }

    fn set_rgb_direction(&mut self, direction: u8, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.direction = direction;
        }
        self.apply_rgb_setting(cx);
    }

    fn set_rgb_freestyle_tool(&mut self, brush: bool, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        self.rgb_freestyle_brush = brush;
        cx.notify();
    }

    fn freestyle_click_led(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= 8 {
            return;
        }
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if self.rgb_freestyle_brush {
            if let Some((_, setting)) = self.rgb_setting.as_mut() {
                setting.mode = RgbMode::Freestyle;
                setting.freestyle_leds[idx] = setting.color;
            }
            self.apply_rgb_setting(cx);
        } else {
            self.rgb_selected_leds[idx] = !self.rgb_selected_leds[idx];
            cx.notify();
        }
    }

    fn freestyle_select_all(&mut self, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        let all_on = self.rgb_selected_leds.iter().all(|selected| *selected);
        self.rgb_selected_leds = [!all_on; 8];
        cx.notify();
    }

    fn freestyle_paint_selected(&mut self, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.mode = RgbMode::Freestyle;
            let color = setting.color;
            let mut any = false;
            for (i, selected) in self.rgb_selected_leds.iter().enumerate() {
                if *selected {
                    setting.freestyle_leds[i] = color;
                    any = true;
                }
            }
            if !any {
                setting.freestyle_leds = [color; 8];
            }
        }
        self.apply_rgb_setting(cx);
    }

    fn freestyle_apply_gradient(&mut self, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.mode = RgbMode::Freestyle;
            let c1 = setting.color;
            let c2 = setting.secondary_color;
            for i in 0..8 {
                let t = i as f32 / 7.0;
                setting.freestyle_leds[i] = rgb_live::lerp_rgb(c1, c2, t);
            }
        }
        self.apply_rgb_setting(cx);
    }

    fn freestyle_apply_rainbow(&mut self, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.mode = RgbMode::Freestyle;
            for i in 0..8 {
                setting.freestyle_leds[i] = rgb_live::hsv_to_rgb(i as f32 / 8.0, 1.0, 1.0);
            }
        }
        self.apply_rgb_setting(cx);
    }

    fn freestyle_clear_all(&mut self, cx: &mut Context<Self>) {
        if !self.ensure_lightsync_control(cx) {
            cx.notify();
            return;
        }
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.mode = RgbMode::Freestyle;
            setting.freestyle_leds = [[0, 0, 0]; 8];
        }
        self.apply_rgb_setting(cx);
    }

    fn toggle_windows_lighting(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let result = if self.demo {
            Ok(())
        } else {
            rgb_live::set_windows_dynamic_lighting(enabled)
        };
        match result {
            Ok(()) => {
                self.rgb_win_lighting = Some(enabled);
                if enabled {
                    self.release_rgb(cx);
                    self.toast(
                        LogLevel::Info,
                        "Éclairage dynamique Windows activé : LIGHTSYNC mis en veille.",
                    );
                } else {
                    self.toast(
                        LogLevel::Info,
                        "Éclairage dynamique Windows désactivé : LIGHTSYNC piloté par DFWGHub.",
                    );
                    let supports_rgb = self
                        .current_snapshot_from_engine()
                        .and_then(|s| s.rgb)
                        .is_some();
                    if supports_rgb && self.rgb_setting.is_some() {
                        self.apply_rgb_setting(cx);
                    }
                }
            }
            Err(err) => {
                self.notice = Some(err);
            }
        }
        cx.notify();
    }

    fn open_windows_lighting(&mut self, _cx: &mut Context<Self>) {
        let tx = self.engine.tx.clone();
        rgb_live::open_windows_lighting_settings_async(move |err| {
            let _ = tx.send(Command::HostNotice {
                level: LogLevel::Warn,
                message: err,
            });
        });
    }

    // ------------------------------------------------------------------
    // Actions : Profils & applications
    // ------------------------------------------------------------------

    fn switch_active_profile(&mut self, name: String, cx: &mut Context<Self>) {
        if self.config.profile(&name).is_none() {
            return;
        }
        self.profile_menu_open = false;
        self.profile_name = name.clone();
        self.config.active_profile = name.clone();
        self.last_seen_active_profile = name.clone();
        self.pending_profile_switch = Some(name.clone());
        self.profile_rename_key.clear();
        self.profile_edit_key.clear();
        self.dpi_edit_key.clear();
        self.ss_edit_key.clear();
        self.rgb_setting = None;
        self.step_sync_sig.clear();
        self.multi_active_slot = 0;
        self.profile_ss_gen += 1;
        self.runtime.0.ui.borrow_mut().profile_name = Some(name.clone());
        self.commit();
        let device = self.device_idx;
        self.engine.send(Command::ApplyProfile { device, name });
        cx.notify();
    }

    fn create_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_profile_name.trim().to_string();
        if name.is_empty() {
            self.notice = Some("Indiquez un nom de profil avant de créer.".to_string());
        } else {
            let mut profile = Profile::default_profile();
            profile.name = name;
            let created = self.config.add_profile(profile);
            self.new_profile_name.clear();
            self.set_input_if_changed("profile_new", "", "nom du nouveau profil", window, cx);
            self.switch_active_profile(created, cx);
            return;
        }
        cx.notify();
    }

    fn duplicate_selected_profile(&mut self, cx: &mut Context<Self>) {
        let Some(mut copy) = self.config.profile(&self.profile_name).cloned() else {
            return;
        };
        copy.name = format!("{} (copie)", copy.name);
        copy.app = None;
        copy.window_title = None;
        let created = self.config.add_profile(copy);
        self.switch_active_profile(created, cx);
    }

    fn rename_selected_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let candidate = self.profile_rename.trim().to_string();
        let old = self.profile_name.clone();
        let actual = self.config.rename_profile(&old, &candidate);
        if actual != old {
            self.profile_name = actual.clone();
            self.last_seen_active_profile = actual.clone();
            self.pending_profile_switch = Some(actual.clone());
            self.profile_rename_key = actual.clone();
            self.profile_rename = actual.clone();
            self.profile_edit_key.clear();
            self.set_input_if_changed("profile_rename", actual, "nom du profil", window, cx);
            self.runtime.0.ui.borrow_mut().profile_name = Some(self.profile_name.clone());
            self.commit();
        } else {
            self.notice = Some(format!(
                "Renommage impossible : le nom « {candidate} » est déjà utilisé."
            ));
        }
        cx.notify();
    }

    fn remove_selected_profile(&mut self, cx: &mut Context<Self>) {
        let name = self.profile_name.clone();
        if self.config.remove_profile(&name) {
            self.switch_active_profile(DEFAULT_PROFILE.to_string(), cx);
            return;
        }
        cx.notify();
    }

    fn reset_profile_dpi_stages(&mut self, cx: &mut Context<Self>) {
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.dpi_stages = None;
            profile.dpi_stage_colors = None;
            profile.dpi_cycle = None;
            profile.dpi_flash_enabled = None;
            self.commit();
        }
        cx.notify();
    }

    fn toggle_profile_dpi(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let current_dpi = self.current_snapshot_from_engine().and_then(|snap| snap.dpi).map(|d| d.x);
        let name = self.profile_name.clone();
        let mut value = None;
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.dpi = if enabled {
                Some(current_dpi.unwrap_or(1600))
            } else {
                None
            };
            value = profile.dpi;
        }
        if let Some(value) = value {
            self.set_input_if_changed("profile_dpi", value.to_string(), "1600", window, cx);
        }
        self.commit();
        cx.notify();
    }

    fn set_profile_dpi_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.current_snapshot_from_engine().and_then(|snap| snap.dpi).map(|d| d.x) else {
            return;
        };
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.dpi = Some(current);
        }
        self.set_input_if_changed("profile_dpi", current.to_string(), "1600", window, cx);
        self.commit();
        cx.notify();
    }

    fn toggle_profile_rate(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let current_rate = self
            .current_snapshot_from_engine()
            .and_then(|snap| snap.report_rate)
            .map(|r| r.current_hz);
        let name = self.profile_name.clone();
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.report_rate_hz = if enabled {
                Some(current_rate.unwrap_or(1000))
            } else {
                None
            };
        }
        self.commit();
        cx.notify();
    }

    fn set_profile_rate(&mut self, hz: u32, cx: &mut Context<Self>) {
        let name = self.profile_name.clone();
        let mut changed = false;
        if let Some(profile) = self.config.profile_mut(&name) {
            if profile.report_rate_hz != Some(hz) {
                profile.report_rate_hz = Some(hz);
                changed = true;
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn toggle_profile_smart_shift(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.profile_name.clone();
        let mut threshold = None;
        if let Some(profile) = self.config.profile_mut(&name) {
            profile.smart_shift = if enabled {
                Some(SmartShiftSetting {
                    mode: 0,
                    threshold: 25,
                })
            } else {
                None
            };
            threshold = profile.smart_shift.map(|s| s.threshold);
        }
        self.profile_ss_gen += 1;
        if let Some(threshold) = threshold {
            self.set_slider_value(SliderKind::ProfileThreshold, threshold as f32, window, cx);
        }
        self.commit();
        cx.notify();
    }

    fn set_profile_smart_shift_mode(&mut self, mode: u8, cx: &mut Context<Self>) {
        let name = self.profile_name.clone();
        let mut changed = false;
        if let Some(profile) = self.config.profile_mut(&name) {
            if let Some(shift) = profile.smart_shift.as_mut() {
                if shift.mode != mode {
                    shift.mode = mode;
                    changed = true;
                }
            }
        }
        if changed {
            self.commit();
        }
        cx.notify();
    }

    fn apply_profile(&mut self, name: String, cx: &mut Context<Self>) {
        let device = self.device_idx;
        self.engine.send(Command::ApplyProfile { device, name });
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Cadre principal
    // ------------------------------------------------------------------

    fn top_bar(&mut self, shared: &SharedState, cx: &mut Context<Self>) -> Div {
        let pal = theme::palette(cx);
        // Marque : icône Stealth G502 officielle + nom.
        let brand = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .child(
                img(app_logo_image())
                    .size(px(28.))
                    .rounded(px(6.))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(pal.text_primary)
                    .child("DFWGHub"),
            );

        // Navigation en pilules : les 7 sections tiennent dans l'en-tête.
        let mut nav = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(12.))
            .border_1()
            .border_color(pal.border)
            .bg(pal.panel);
        for (index, (tab, label, icon_name)) in TABS.iter().enumerate() {
            let selected = self.tab == *tab;
            nav = nav.child(
                div()
                    .id(("nav-item", index))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(30.))
                    .px(px(6.))
                    .rounded(pal.control_radius)
                    .border_1()
                    .border_color(if selected {
                        theme::accent().opacity(0.42)
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if selected {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    })
                    .when(selected, |this| this.bg(theme::accent_tint()))
                    .hover(move |style| {
                        if selected {
                            style.bg(theme::accent_tint_hover())
                        } else {
                            style.bg(pal.control_hover)
                        }
                    })
                    .active(move |style| {
                        if selected {
                            style.bg(theme::accent_tint_active())
                        } else {
                            style.bg(pal.control_active)
                        }
                    })
                    .child(
                        icon(icon_name)
                            .size(px(15.))
                            .text_color(if selected {
                                theme::accent()
                            } else {
                                pal.text_muted
                            }),
                    )
                    .child(*label)
                    .when(
                        *tab == Tab::Updates
                            && matches!(self.update_status, UpdateStatus::Available(_)),
                        |this| {
                            this.child(
                                div()
                                    .size(px(6.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(theme::accent()),
                            )
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.select_tab(*tab, cx))),
            );
        }

        let mut device_area = h_flex()
            .flex_shrink_0()
            .min_w_0()
            .items_center()
            .gap_1()
            .overflow_hidden();
        if shared.snapshots.is_empty() {
            device_area = device_area.child(
                div()
                    .text_caption()
                    .text_color(pal.text_muted)
                    .child("Aucun périphérique"),
            );
        } else {
            for (index, snap) in shared.snapshots.iter().enumerate() {
                let selected = index == self.device_idx;
                let dot_color: Hsla = if snap.simulated {
                    rgb(theme::STATUS_CONNECTING).into()
                } else {
                    rgb(theme::STATUS_CONNECTED).into()
                };
                let hover = if selected {
                    theme::accent_tint_hover()
                } else {
                    pal.control_hover
                };
                let active = if selected {
                    theme::accent_tint_active()
                } else {
                    pal.control_active
                };
                let batt_pill = snap.battery.as_ref().and_then(|b| {
                    let pct = b.percentage?;
                    let color: Hsla = if pct <= 15 {
                        cx.theme().danger
                    } else if pct <= 35 {
                        cx.theme().warning
                    } else {
                        cx.theme().success
                    };
                    Some((pct, b.charging, color))
                });
                device_area = device_area.child(
                    div()
                        .id(("top-device", index))
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(5.))
                        .h(px(26.))
                        .px(px(8.))
                        .rounded(pal.control_radius)
                        .border_1()
                        .border_color(if selected {
                            theme::accent().opacity(0.65)
                        } else {
                            pal.border
                        })
                        .bg(if selected {
                            theme::accent_tint()
                        } else {
                            pal.control
                        })
                        .text_size(px(12.))
                        .line_height(relative(1.2))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(pal.text_primary)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(active))
                        .child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(dot_color))
                        .child(device_short_name(snap))
                        .when_some(batt_pill, |this, (pct, charging, color)| {
                            this.child(
                                div()
                                    .w(px(1.))
                                    .h(px(12.))
                                    .bg(pal.border),
                            )
                            .when(charging, |this| {
                                this.child(icon("zap").size(px(11.)).text_color(color))
                            })
                            .child(
                                div()
                                    .font_family(widgets::MONO)
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color)
                                    .child(format!("{pct}%")),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.select_device(index, cx))),
                );
            }
        }

        let profile_switcher = {
            let open = self.profile_menu_open;
            let is_custom = self.profile_name != DEFAULT_PROFILE;
            let label = ellipsize(&self.profile_name, 12);
            div()
                .id("top-profile-switcher")
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(5.))
                .h(px(26.))
                .max_w(px(126.))
                .px(px(8.))
                .rounded(pal.control_radius)
                .border_1()
                .border_color(if open || is_custom {
                    theme::accent().opacity(0.6)
                } else {
                    pal.border
                })
                .bg(if open {
                    theme::accent_tint()
                } else {
                    pal.control
                })
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if open {
                        theme::accent_tint_hover()
                    } else {
                        pal.control_hover
                    })
                })
                .child(
                    icon("app-window")
                        .size(px(13.))
                        .flex_shrink_0()
                        .text_color(theme::accent()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.text_primary)
                        .child(label),
                )
                .child(
                    icon("chevron-down")
                        .size(px(12.))
                        .flex_shrink_0()
                        .text_color(pal.text_muted),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.profile_menu_open = !this.profile_menu_open;
                    cx.notify();
                }))
        };

        h_flex()
            .h(px(theme::HEADER_H))
            .flex_shrink_0()
            .w_full()
            .px(px(14.))
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(pal.border)
            .bg(theme::surface_inset())
            .child(brand)
            .child(div().w(px(2.)))
            .child(nav)
            .child(div().flex_1().min_w_0())
            .child(profile_switcher)
            .child(device_area)
            .child(
                control_button("top-refresh")
                    .ghost()
                    .icon(icon("refresh-cw"))
                    .tooltip("Actualiser — relance la détection et relit tout l'état du périphérique")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.engine.send(Command::Refresh);
                        cx.notify();
                    })),
            )
    }


    fn notice_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let pal = theme::palette(cx);
        let Some(notice) = self.notice.clone() else {
            return div();
        };
        h_flex()
            .w_full()
            .flex_shrink_0()
            .px(px(14.))
            .py(px(6.))
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(pal.border)
            .bg(pal.panel)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_body()
                    .text_color(pal.text_primary)
                    .child(notice),
            )
            .child(
                control_button("notice-close")
                    .ghost()
                    .icon(icon("x"))
                    .tooltip("Masquer ce message")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notice = None;
                        cx.notify();
                    })),
            )
    }


    fn status_bar(&mut self, shared: &SharedState, cx: &mut Context<Self>) -> Div {
        let pal = theme::palette(cx);
        let dot_color: Hsla = match shared.phase {
            EnginePhase::Discovering => rgb(theme::STATUS_CONNECTING).into(),
            EnginePhase::Ready if shared.snapshots.is_empty() => rgb(theme::STATUS_OFFLINE).into(),
            EnginePhase::Ready => rgb(theme::STATUS_CONNECTED).into(),
        };
        let (state_label, state_tone) = if self.demo {
            ("DÉMO", Tone::Warning)
        } else if shared.phase == EnginePhase::Discovering {
            ("RECHERCHE…", Tone::Info)
        } else if shared.snapshots.is_empty() {
            ("AUCUN PÉRIPHÉRIQUE", Tone::Danger)
        } else {
            ("HID++ 2.0", Tone::Success)
        };
        let (hook_fg, hook_label) = if let Some(err) = &shared.hooks_error {
            (cx.theme().danger, format!("Hook : {err}"))
        } else if shared.hooks_active {
            (cx.theme().success, "Hook actif".to_string())
        } else {
            (pal.text_muted, "Hook : démarrage…".to_string())
        };
        let sep = || {
            div()
                .flex_shrink_0()
                .size(px(3.))
                .rounded_full()
                .bg(pal.text_muted.opacity(0.45))
        };
        h_flex()
            .h(px(theme::FOOTER_H))
            .flex_shrink_0()
            .w_full()
            .px(px(14.))
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(pal.border)
            .bg(theme::surface_inset())
            .child(div().size(px(6.)).rounded_full().bg(dot_color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_caption()
                    .text_color(pal.text_muted)
                    .truncate()
                    .child(shared.status.clone()),
            )
            .child(badge(cx, state_label, state_tone))
            .child(sep())
            .child(
                div()
                    .id("status-profile")
                    .flex_shrink_0()
                    .text_caption()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::accent())
                    .cursor_pointer()
                    .hover(move |style| style.text_color(pal.text_primary))
                    .child(format!(
                        "Profil : {}",
                        ellipsize(&shared.active_profile, 16)
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Profiles, cx))),
            )
            .child(sep())
            .child(
                div()
                    .id("status-autoswitch")
                    .flex_shrink_0()
                    .text_caption()
                    .text_color(if self.config.auto_switch {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    })
                    .cursor_pointer()
                    .hover(move |style| style.text_color(pal.text_primary))
                    .child(format!(
                        "Bascule app : {}",
                        if self.config.auto_switch {
                            "auto"
                        } else {
                            "off"
                        }
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Profiles, cx))),
            )
            .child(sep())
            .child(
                div()
                    .id("status-remap")
                    .flex_shrink_0()
                    .text_caption()
                    .text_color(if self.config.routing_enabled {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    })
                    .cursor_pointer()
                    .hover(move |style| style.text_color(pal.text_primary))
                    .child(format!(
                        "Remap : {}",
                        if self.config.routing_enabled {
                            "actif"
                        } else {
                            "en pause"
                        }
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Buttons, cx))),
            )
            .child(sep())
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(230.))
                    .text_caption()
                    .text_color(hook_fg)
                    .truncate()
                    .child(hook_label),
            )
            .child(sep())
            .child(
                div()
                    .id("status-log")
                    .flex_shrink_0()
                    .text_caption()
                    .text_color(pal.text_muted)
                    .cursor_pointer()
                    .hover(move |style| style.text_color(pal.text_primary))
                    .child(if shared.logs.len() == 1 {
                        "1 entrée".to_string()
                    } else {
                        format!("{} entrées", shared.logs.len())
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Log, cx))),
            )
    }


    /// Affiche la configuration, la progression ou les conseils quand aucun
    /// périphérique HID++ 2.0 n'est disponible.
    fn no_device_view(&mut self, shared: &SharedState, cx: &mut Context<Self>) -> Div {
        let pal = theme::palette(cx);
        let mut body = v_flex()
            .w_full()
            .max_w(px(560.))
            .gap_3()
            .items_start()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(icon("mouse-pointer-ban").size_6().text_color(pal.text_muted))
                    .child(
                        div()
                            .text_heading()
                            .text_color(pal.text_primary)
                            .child("Aucun périphérique HID++ 2.0"),
                    ),
            );
        if shared.phase == EnginePhase::Discovering {
            body = body.child(callout(cx, Tone::Info, "Recherche en cours…"));
        } else if self.demo {
            body = body.child(callout(
                cx,
                Tone::Warning,
                "Le périphérique simulé n'a pas pu être créé. Redémarrez DFWGHub.",
            ));
        } else {
            body = body
                .child(
                    div()
                        .text_body()
                        .text_color(pal.text_primary)
                        .child("DFWGHub n'a trouvé aucun périphérique Logitech HID++ 2.0."),
                )
                .child(
                    div()
                        .text_body()
                        .text_color(pal.text_muted)
                        .child("Vérifiez que la souris est allumée et associée à son récepteur LIGHTSPEED ou branchée en USB, puis cliquez sur Actualiser."),
                )
                .child(callout(
                    cx,
                    Tone::Warning,
                    "Si G HUB est installé, son agent peut occuper l'interface HID pendant la prise de contrôle : fermez-le si nécessaire.",
                ))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(pal.control_radius)
                        .bg(pal.muted)
                        .child(
                            div()
                                .text_body()
                                .font_family(widgets::MONO)
                                .text_color(pal.text_primary)
                                .child("DFWGHub --demo"),
                        )
                        .child(
                            div()
                                .text_caption()
                                .text_color(pal.text_muted)
                                .child("pour explorer l'interface sans matériel"),
                        ),
                );
        }
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .child(body)
    }

}

impl Render for GHubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shared = self.engine.snapshot_shared();
        if shared.custom_presets_rev != self.seen_presets_rev {
            self.seen_presets_rev = shared.custom_presets_rev;
            self.config.rgb_custom_presets = shared.custom_presets.clone();
        }
        if let Some(pending) = &self.pending_profile_switch {
            if shared.active_profile == *pending {
                self.pending_profile_switch = None;
                self.last_seen_active_profile = shared.active_profile.clone();
            }
        } else if shared.active_profile != self.last_seen_active_profile {
            self.last_seen_active_profile = shared.active_profile.clone();
            if self.config.profile(&shared.active_profile).is_some() {
                self.profile_name = shared.active_profile.clone();
                self.profile_rename_key.clear();
                self.profile_edit_key.clear();
                self.dpi_edit_key.clear();
                self.ss_edit_key.clear();
                self.rgb_setting = None;
                self.multi_active_slot = 0;
            }
        }
        if self.device_idx >= shared.snapshots.len() {
            self.device_idx = shared.snapshots.len().saturating_sub(1);
        }
        if self.macro_idx >= self.config.macros.len() {
            self.macro_idx = self.config.macros.len().saturating_sub(1);
        }
        if self.config.profile(&self.profile_name).is_none() {
            self.profile_name = if self.config.profile(&shared.active_profile).is_some() {
                shared.active_profile.clone()
            } else {
                DEFAULT_PROFILE.to_string()
            };
        }

        let pal = theme::palette(cx);
        let content = match self.tab {
            Tab::Devices => self.devices_view(&shared, window, cx).into_any_element(),
            Tab::Sensors => self.sensors_view(&shared, window, cx).into_any_element(),
            Tab::Buttons => self.buttons_view(&shared, window, cx).into_any_element(),
            Tab::Lighting => self.lighting_view(&shared, window, cx).into_any_element(),
            Tab::Profiles => self.profiles_view(&shared, window, cx).into_any_element(),
            Tab::Log => self.log_view(&shared, cx).into_any_element(),
            Tab::Updates => self.updates_view(window, cx).into_any_element(),
        };

        div()
            .relative()
            .size_full()
            .child(
                v_flex()
                    .size_full()
                    .bg(pal.page)
                    .text_color(pal.text_primary)
                    .child(self.top_bar(&shared, cx))
                    .when(self.notice.is_some(), |this| this.child(self.notice_bar(cx)))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(px(theme::SCREEN_PAD * 16.))
                                    .pt(px(10.))
                                    .pb(px(10.))
                                    .child(content),
                            ),
                    )
                    .child(self.status_bar(&shared, cx)),
            )
            .when(self.profile_menu_open, |this| {
                this.child(self.profile_menu_overlay(&shared, pal, cx))
            })
    }
}

impl GHubApp {
    #[inline(never)]
    fn profile_menu_overlay(
        &self,
        _shared: &SharedState,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut menu = v_flex()
            .id("profile-menu-card")
            .occlude()
            .absolute()
            .top(px(theme::HEADER_H - 2.))
            .right(px(172.))
            .w(px(236.))
            .p(px(6.))
            .gap(px(3.))
            .rounded(pal.card_radius)
            .border_1()
            .border_color(theme::accent().opacity(0.45))
            .bg(pal.panel)
            .shadow_lg()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .py(px(4.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_muted)
                            .child("PROFIL ACTIF"),
                    )
                    .child(badge(
                        cx,
                        format!("{}", self.config.profiles.len()),
                        Tone::Info,
                    )),
            );

        for (index, profile) in self.config.profiles.iter().enumerate() {
            let selected = profile.name == self.profile_name;
            let name_owned = profile.name.clone();
            let mut meta = Vec::new();
            if let Some(dpi) = profile.dpi {
                meta.push(format!("{dpi} DPI"));
            }
            if let Some(app) = profile.app_pattern() {
                meta.push(app.to_string());
            } else if profile.is_default() {
                meta.push("défaut".to_string());
            }
            let meta_str = meta.join(" · ");
            menu = menu.child(
                h_flex()
                    .id(("top-profile-opt", index))
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(pal.control_radius)
                    .when(selected, |this| this.bg(theme::accent_tint()))
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(if selected {
                            theme::accent_tint_hover()
                        } else {
                            pal.control_hover
                        })
                    })
                    .child(
                        div()
                            .w(px(14.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(selected, |this| {
                                this.child(icon("check").size(px(13.)).text_color(theme::accent()))
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_body()
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(pal.text_primary)
                                    .child(profile.name.clone()),
                            )
                            .when(!meta_str.is_empty(), |this| {
                                this.child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_caption()
                                        .text_color(pal.text_muted)
                                        .child(meta_str),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.switch_active_profile(name_owned.clone(), cx);
                    })),
            );
        }

        menu = menu
            .child(div().w_full().h(px(1.)).bg(pal.border).my(px(2.)))
            .child(
                h_flex()
                    .id("top-profile-manage")
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(pal.control_radius)
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.control_hover))
                    .child(
                        icon("plus")
                            .size(px(13.))
                            .flex_shrink_0()
                            .text_color(theme::accent()),
                    )
                    .child(
                        div()
                            .text_body()
                            .text_color(pal.text_primary)
                            .child("Gérer les profils…"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.profile_menu_open = false;
                        this.select_tab(Tab::Profiles, cx);
                    })),
            );

        div()
            .id("profile-menu-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.profile_menu_open = false;
                cx.notify();
            }))
            .child(menu)
    }
}

// ----------------------------------------------------------------------
// Aides partagées par les onglets
// ----------------------------------------------------------------------

/// Titre lisible d'un périphérique : nom HID++ (ou produit) — liaison.
pub(super) fn device_title(snapshot: &DeviceSnapshot) -> String {
    let name = if snapshot.name.trim().is_empty() {
        snapshot.product_name.as_str()
    } else {
        snapshot.name.as_str()
    };
    format!("{name} — {}", snapshot.connection)
}

/// Nom court d'un périphérique pour la pilule d'en-tête.
pub(super) fn device_short_name(snapshot: &DeviceSnapshot) -> String {
    let name = if snapshot.name.trim().is_empty() {
        snapshot.product_name.as_str()
    } else {
        snapshot.name.as_str()
    };
    ellipsize(name, 12)
}

/// Tronque un texte trop long pour un emplacement étroit.
pub(super) fn ellipsize(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Étiquette de l'onglet Journal pour un niveau de message.
pub(super) fn level_tone(level: LogLevel) -> Tone {
    match level {
        LogLevel::Info => Tone::Info,
        LogLevel::Ok => Tone::Success,
        LogLevel::Warn => Tone::Warning,
        LogLevel::Error => Tone::Danger,
    }
}

fn sync_global_hotkeys(config: &Config) {
    if !config.global_hotkeys_enabled {
        crate::tray::set_hotkeys(None, None);
        return;
    }
    let clear = model::parse_hotkey(&config.hotkey_clear_signal);
    let next = model::parse_hotkey(&config.hotkey_next_profile);
    crate::tray::set_hotkeys(clear, next);
}

pub(super) const BINDING_KINDS: [&str; 11] = [
    "Défaut (natif)",
    "Désactivé",
    "Touche / raccourci",
    "Macro",
    "Lancer une app",
    "G-Shift",
    "Multi-action",
    "Palier DPI suivant",
    "Basculer SmartShift",
    "Profil suivant",
    "Basculer micro",
];

pub(super) const LEAF_BINDING_KINDS: [(usize, &str); 7] = [
    (0, "Aucune / natif"),
    (2, "Touche"),
    (3, "Macro"),
    (4, "App"),
    (7, "DPI+"),
    (9, "Profil+"),
    (10, "Micro"),
];

pub(super) fn binding_kind(binding: &Binding) -> usize {
    match binding {
        Binding::Passthrough => 0,
        Binding::Disabled => 1,
        Binding::Key { .. } => 2,
        Binding::Macro { .. } => 3,
        Binding::LaunchApp { .. } => 4,
        Binding::GShift => 5,
        Binding::MultiAction { .. } => 6,
        Binding::DpiCycle => 7,
        Binding::SmartShiftToggle => 8,
        Binding::ProfileNext => 9,
        Binding::MicMuteToggle => 10,
    }
}

pub(super) fn binding_from_kind(
    kind: usize,
    current: &Binding,
    macros: &[(String, String)],
) -> Binding {
    match kind {
        0 => Binding::Passthrough,
        1 => Binding::Disabled,
        2 => match current {
            Binding::Key { .. } => current.clone(),
            _ => Binding::Key {
                key: "F13".to_string(),
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            },
        },
        3 => match current {
            Binding::Macro { .. } => current.clone(),
            _ => Binding::Macro {
                macro_id: macros.first().map(|(id, _)| id.clone()).unwrap_or_default(),
            },
        },
        4 => match current {
            Binding::LaunchApp { .. } => current.clone(),
            _ => Binding::LaunchApp {
                path: "wt.exe".to_string(),
                args: String::new(),
            },
        },
        5 => Binding::GShift,
        6 => match current {
            Binding::MultiAction { .. } => current.clone(),
            _ => Binding::MultiAction {
                tap: Box::new(Binding::Key {
                    key: "F13".to_string(),
                    ctrl: false,
                    alt: false,
                    shift: false,
                    win: false,
                }),
                hold: None,
                double_tap: None,
                hold_ms: 350,
            },
        },
        7 => Binding::DpiCycle,
        8 => Binding::SmartShiftToggle,
        9 => Binding::ProfileNext,
        _ => Binding::MicMuteToggle,
    }
}

pub(super) const STEP_KINDS: [&str; 11] = [
    "Appui",
    "Maintenir",
    "Relâcher",
    "Pause",
    "Texte",
    "Raccourci",
    "Lancer app",
    "Ouvrir URL",
    "Commande",
    "Clic souris",
    "Molette",
];

pub(super) fn step_kind(step: &MacroStep) -> usize {
    match step {
        MacroStep::Tap { .. } => 0,
        MacroStep::KeyDown { .. } => 1,
        MacroStep::KeyUp { .. } => 2,
        MacroStep::Delay { .. } => 3,
        MacroStep::Text { .. } => 4,
        MacroStep::Shortcut { .. } => 5,
        MacroStep::LaunchApp { .. } => 6,
        MacroStep::OpenUrl { .. } => 7,
        MacroStep::RunCommand { .. } => 8,
        MacroStep::MouseClick { .. } => 9,
        MacroStep::MouseScroll { .. } => 10,
    }
}

pub(super) fn new_step(kind: usize) -> MacroStep {
    match kind {
        0 => MacroStep::Tap {
            key: "F13".to_string(),
            hold_ms: 20,
        },
        1 => MacroStep::KeyDown {
            key: "F13".to_string(),
        },
        2 => MacroStep::KeyUp {
            key: "F13".to_string(),
        },
        3 => MacroStep::Delay { ms: 100 },
        4 => MacroStep::Text {
            text: String::new(),
            hold_ms: 10,
        },
        5 => MacroStep::Shortcut {
            key: "C".to_string(),
            ctrl: true,
            alt: false,
            shift: false,
            win: false,
            hold_ms: 30,
        },
        6 => MacroStep::LaunchApp {
            path: "wt.exe".to_string(),
            args: String::new(),
        },
        7 => MacroStep::OpenUrl {
            url: "https://".to_string(),
        },
        8 => MacroStep::RunCommand {
            command: String::new(),
            hidden: true,
        },
        9 => MacroStep::MouseClick {
            button: MacroMouseButton::Left,
            hold_ms: 30,
        },
        _ => MacroStep::MouseScroll { delta: -120 },
    }
}

/// Convertit une étape vers un autre type en conservant ce qui peut l'être.
pub(super) fn convert_step(step: &MacroStep, kind: usize) -> MacroStep {
    if step_kind(step) == kind {
        return step.clone();
    }
    let key = match step {
        MacroStep::Tap { key, .. }
        | MacroStep::KeyDown { key }
        | MacroStep::KeyUp { key }
        | MacroStep::Shortcut { key, .. } => key.clone(),
        _ => "F13".to_string(),
    };
    let ms = match step {
        MacroStep::Tap { hold_ms, .. }
        | MacroStep::Text { hold_ms, .. }
        | MacroStep::Shortcut { hold_ms, .. }
        | MacroStep::MouseClick { hold_ms, .. } => *hold_ms,
        MacroStep::Delay { ms } => *ms,
        _ => 20,
    };
    match kind {
        0 => MacroStep::Tap {
            key,
            hold_ms: ms.max(1),
        },
        1 => MacroStep::KeyDown { key },
        2 => MacroStep::KeyUp { key },
        3 => MacroStep::Delay { ms: ms.max(1) },
        4 => MacroStep::Text {
            text: String::new(),
            hold_ms: 10,
        },
        5 => MacroStep::Shortcut {
            key,
            ctrl: true,
            alt: false,
            shift: false,
            win: false,
            hold_ms: ms.max(1),
        },
        6 => MacroStep::LaunchApp {
            path: "wt.exe".to_string(),
            args: String::new(),
        },
        7 => MacroStep::OpenUrl {
            url: "https://".to_string(),
        },
        8 => MacroStep::RunCommand {
            command: String::new(),
            hidden: true,
        },
        9 => MacroStep::MouseClick {
            button: MacroMouseButton::Left,
            hold_ms: ms.max(1),
        },
        _ => MacroStep::MouseScroll { delta: -120 },
    }
}

/// Identifiant de macro dérivé du nom (minuscules, alphanumériques et tirets).
pub(super) fn slugify(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "macro".to_string()
    } else {
        out
    }
}

pub(super) fn unique_macro_id(config: &Config, name: &str) -> String {
    let base = slugify(name);
    if !config.macros.iter().any(|m| m.id == base) {
        return base;
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !config.macros.iter().any(|m| m.id == candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

/// Décompose une clé de saisie `prefixe:<id_macro>:<index>`.
fn parse_step_key(key: &str, prefix: &str) -> Option<(String, usize)> {
    let rest = key.strip_prefix(prefix)?;
    let (macro_id, index) = rest.rsplit_once(':')?;
    Some((macro_id.to_string(), index.parse::<usize>().ok()?))
}

fn parse_multi_input_key(key: &str, prefix: &str) -> Option<(u16, usize)> {
    let rest = key.strip_prefix(prefix)?;
    let (cid_text, slot_text) = rest.split_once(':')?;
    let cid = u16::from_str_radix(cid_text, 16).ok()?;
    let slot = slot_text.parse::<usize>().ok()?;
    (slot <= 2).then_some((cid, slot))
}
