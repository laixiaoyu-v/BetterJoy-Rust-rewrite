#![cfg_attr(windows, windows_subsystem = "windows")]

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::UdpSocket;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

struct SlotAutoBias {
    mac: [u8; 6],
    tracker: AutoBiasTracker,
}

type ImuBias = ([f32; 3], [f32; 3]);

const ZERO_IMU_BIAS: ImuBias = ([0.0; 3], [0.0; 3]);

fn add_bias_axis(left: [f32; 3], right: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|axis| left[axis] + right[axis])
}

/// Total applied IMU bias = manual calibration + automatic drift correction
/// (when automatic compensation is enabled).
fn combined_imu_bias(manual: ImuBias, auto: ImuBias, auto_enabled: bool) -> ImuBias {
    if auto_enabled {
        (
            add_bias_axis(manual.0, auto.0),
            add_bias_axis(manual.1, auto.1),
        )
    } else {
        manual
    }
}

struct CalibrationSession {
    mac: [u8; 6],
    started: Instant,
    last_timestamp: u64,
    gyro: [Vec<f32>; 3],
    accel: [Vec<f32>; 3],
}

impl CalibrationSession {
    fn new(mac: [u8; 6], started: Instant) -> Self {
        Self {
            mac,
            started,
            last_timestamp: u64::MAX,
            gyro: std::array::from_fn(|_| Vec::new()),
            accel: std::array::from_fn(|_| Vec::new()),
        }
    }
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    let mid = values.len() / 2;
    if values.len().is_multiple_of(2) {
        (values[mid - 1] + values[mid]) * 0.5
    } else {
        values[mid]
    }
}

fn mac_key(mac: [u8; 6]) -> String {
    mac.iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn load_imu_calibrations(path: &std::path::Path) -> HashMap<String, ([f32; 3], [f32; 3])> {
    let mut result = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            let parts: Vec<_> = line.split(',').collect();
            if parts.len() == 7 {
                if let (Ok(gx), Ok(gy), Ok(gz), Ok(ax), Ok(ay), Ok(az)) = (
                    parts[1].parse(),
                    parts[2].parse(),
                    parts[3].parse(),
                    parts[4].parse(),
                    parts[5].parse(),
                    parts[6].parse(),
                ) {
                    result.insert(parts[0].to_owned(), ([gx, gy, gz], [ax, ay, az]));
                }
            }
        }
    }
    result
}

fn save_imu_calibrations(
    path: &std::path::Path,
    values: &HashMap<String, ([f32; 3], [f32; 3])>,
) -> std::io::Result<()> {
    let mut entries: Vec<_> = values.iter().collect();
    entries.sort_by_key(|(key, _)| *key);
    let text = entries
        .into_iter()
        .map(|(mac, (gyro, accel))| {
            format!(
                "{mac},{},{},{},{},{},{}",
                gyro[0], gyro[1], gyro[2], accel[0], accel[1], accel[2]
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(path, text)
}

use betterjoy::auto_bias::{AutoBiasTracker, GRAVITY_MPS2};
use betterjoy::config::{Config, GyroOutputMode, MappingConfig};
use betterjoy::controller::ControllerInfo;
use betterjoy::dsu::{self, Subscription};
use betterjoy::hid::ControllerManager;
use betterjoy::keyinput;
use betterjoy::keymap::{Event as KeymapEvent, Keymap, Mapping as RuntimeMapping};
#[cfg(windows)]
use betterjoy::main_window::{self, UiCommand, UiUpdate};
use betterjoy::mouse::{GyroMouse, GyroStick, StickTarget};
use betterjoy::report::Button;
use betterjoy::xoutput::XboxOutput;
#[cfg(windows)]
use std::sync::mpsc::{Receiver, Sender};

#[cfg(windows)]
fn refresh_controllers(manager: &mut ControllerManager, ui_updates: &Option<Sender<UiUpdate>>) {
    if let Ok(messages) = manager.refresh() {
        for message in messages {
            if let Some(updates) = ui_updates {
                let _ = updates.send(UiUpdate::Log(message));
            }
        }
    }
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    if matches!(first.as_deref(), Some("--help" | "-h")) {
        let help = "BetterJoyR\n用法：betterjoy [IP:端口] [--config 文件]\n      betterjoy --config 文件\n      betterjoy --write-default-config 文件\n默认读取程序目录的 betterjoy.toml；命令行地址优先于配置。";
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                MessageBoxW, MB_ICONINFORMATION, MB_OK,
            };
            let text: Vec<u16> = help.encode_utf16().chain(std::iter::once(0)).collect();
            let title: Vec<u16> = "BetterJoyR"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        #[cfg(not(windows))]
        println!("{help}");
        return Ok(());
    }
    if first.as_deref() == Some("--write-default-config") {
        let path = args
            .next()
            .ok_or_else(|| std::io::Error::other("缺少配置文件路径"))?;
        // Creating a sample must never overwrite an existing user configuration.
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        file.write_all(Config::default().serialize_documented().as_bytes())?;
        return Ok(());
    }
    let mut config_path = std::env::current_exe()?.with_file_name("betterjoy.toml");
    let mut explicit_config = false;
    let mut address_override = None;
    let mut pending = first;
    while let Some(arg) = pending {
        if arg == "--config" {
            config_path = PathBuf::from(
                args.next()
                    .ok_or_else(|| std::io::Error::other("--config 缺少路径"))?,
            );
            explicit_config = true;
        } else if !arg.starts_with('-') && address_override.is_none() {
            address_override = Some(arg);
        } else {
            return Err(std::io::Error::other(format!("无法识别参数：{arg}")));
        }
        pending = args.next();
    }
    let mut config = match std::fs::read_to_string(&config_path) {
        Ok(text) => Config::parse(&text).map_err(std::io::Error::other)?,
        Err(error) if !explicit_config && error.kind() == std::io::ErrorKind::NotFound => {
            Config::default()
        }
        Err(error) => return Err(error),
    };
    // A previously applied non-default profile lives in its own file; resolve
    // it here so the runtime starts with the same settings shown in the UI.
    #[cfg(windows)]
    if let Some(active) = main_window::load_active_profile_config(&config_path) {
        config = active;
    }
    if let Some(address) = address_override {
        config.dsu_listen_address = address;
    }
    config.validate().map_err(std::io::Error::other)?;
    #[cfg(windows)]
    return main_window::run(
        config_path.clone(),
        config.clone(),
        move |updates, commands| {
            let log = updates.clone();
            if let Err(error) = run_runtime(config, config_path, Some(updates), Some(commands)) {
                eprintln!("BetterJoyR 运行失败：{error}");
                let _ = log.send(UiUpdate::Log(format!("BetterJoyR 启动失败：{error}")));
            }
        },
    );
    #[cfg(not(windows))]
    run_runtime(
        config,
        config_path,
        #[cfg(windows)]
        None,
        #[cfg(windows)]
        None,
    )
}

fn run_runtime(
    mut config: Config,
    config_path: PathBuf,
    #[cfg(windows)] ui_updates: Option<Sender<UiUpdate>>,
    #[cfg(windows)] ui_commands: Option<Receiver<UiCommand>>,
) -> std::io::Result<()> {
    let address = &config.dsu_listen_address;
    let mut socket = if config.enable_dsu {
        let socket = UdpSocket::bind(address)?;
        // 非阻塞：输入主循环不能被 DSU 的 recv 超时拖慢（原实现 5ms 超时会增加手柄延迟）。
        socket.set_nonblocking(true)?;
        println!("BetterJoyR 核心已启动，DSU 监听 {address}");
        if let Some(updates) = &ui_updates {
            let _ = updates.send(UiUpdate::Log(format!("DSU 服务器已监听 {address}。")));
        }
        Some(socket)
    } else {
        println!("BetterJoyR 核心已启动，DSU 服务已禁用");
        if let Some(updates) = &ui_updates {
            let _ = updates.send(UiUpdate::Log("DSU 服务已禁用。".to_owned()));
        }
        None
    };
    let server_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    let mut manager = ControllerManager::new()
        .map_err(|error| std::io::Error::other(format!("HID 初始化失败：{error}")))?;
    manager.set_use_filtered_imu(config.use_filtered_imu);
    manager.set_stick_deadzones(config.stick_deadzone_left, config.stick_deadzone_right);
    manager.set_rumble_frequency(config.low_freq_rumble, config.high_freq_rumble);
    manager.set_ahrs_beta(config.ahrs_beta);
    manager.set_led_options(config.home_led_on, config.use_incremental_lights);
    let guardian_message = manager.set_hide_physical_controller(config.hide_physical_controller);
    println!("{guardian_message}");
    if let Some(updates) = &ui_updates {
        let _ = updates.send(UiUpdate::Log(guardian_message));
    }
    for message in manager
        .refresh()
        .map_err(|error| std::io::Error::other(format!("HID 枚举失败：{error}")))?
    {
        println!("{message}");
        if let Some(updates) = &ui_updates {
            let _ = updates.send(UiUpdate::Log(message));
        }
    }

    let mut buffer = [0u8; 1024];
    let mut last_scan = Instant::now();
    #[cfg(windows)]
    let mut pending_refresh = false;
    let mut subscriptions: HashMap<std::net::SocketAddr, Subscription> = HashMap::new();
    let mut xbox_output = XboxOutput::default();
    xbox_output.set_button_swaps(config.swap_ab, config.swap_xy);
    let mut gyro_mouse = GyroMouse::default();
    let mut gyro_stick = GyroStick::default();
    let mut gyro_activation = GyroActivation::default();
    let mut gyro_mouse_options = betterjoy::mouse::GyroMouseOptions {
        sensitivity_x: config.gyro_mouse_sensitivity_x,
        sensitivity_y: config.gyro_mouse_sensitivity_y,
        use_filtered_imu: config.use_filtered_imu,
    };
    let mut gyro_stick_options = betterjoy::mouse::GyroStickOptions {
        sensitivity_x: config.gyro_stick_sensitivity_x,
        sensitivity_y: config.gyro_stick_sensitivity_y,
        reduction: config.gyro_stick_reduction,
        smoothing: config.gyro_stick_smoothing,
    };
    let mut keymaps: HashMap<u8, Keymap> = HashMap::new();
    let mut pending_key_events: VecDeque<KeymapEvent> = VecDeque::new();
    let mut next_keyinput_retry = Instant::now();
    let mut last_diagnostics = Instant::now();
    #[cfg(windows)]
    let mut last_ui_update = Instant::now();
    #[cfg(windows)]
    let mut locate_stop: HashMap<u8, Instant> = HashMap::new();
    let mut last_buttons: HashMap<u8, u32> = HashMap::new();
    let mut last_activity: HashMap<u8, Instant> = HashMap::new();
    let mut home_held_since: HashMap<u8, Instant> = HashMap::new();
    let mut power_off_sent: HashSet<u8> = HashSet::new();
    let mut reset_mouse_was_down = false;
    let mut last_dsu_push = Instant::now() - Duration::from_millis(5);
    let calibration_path = config_path.with_file_name("imu-calibration.csv");
    let mut imu_calibrations = load_imu_calibrations(&calibration_path);
    let auto_calibration_path = config_path.with_file_name("imu-auto-calibration.csv");
    let mut auto_imu_bias = load_imu_calibrations(&auto_calibration_path);
    let mut auto_bias_trackers: HashMap<u8, SlotAutoBias> = HashMap::new();
    let mut auto_bias_dirty = false;
    let mut last_auto_bias_save = Instant::now();
    let mut calibration_session: Option<CalibrationSession> = None;
    loop {
        #[cfg(windows)]
        if let Some(commands) = &ui_commands {
            while let Ok(command) = commands.try_recv() {
                match command {
                    UiCommand::Locate(slot) => {
                        manager.set_rumble(slot, 255);
                        locate_stop.insert(slot, Instant::now() + Duration::from_millis(300));
                    }
                    UiCommand::Refresh => {
                        if last_scan.elapsed() >= Duration::from_millis(300) {
                            pending_refresh = false;
                            refresh_controllers(&mut manager, &ui_updates);
                            last_scan = Instant::now();
                        } else {
                            // Coalesce bursty device notifications instead of dropping them.
                            pending_refresh = true;
                        }
                    }
                    UiCommand::CalibrateMotion => {
                        let connected: Vec<_> = manager
                            .controllers()
                            .into_iter()
                            .filter(|pad| pad.state.connected)
                            .collect();
                        if connected.len() != 1 {
                            let text = if connected.is_empty() {
                                "请先连接一只 Pro 手柄。"
                            } else {
                                "体感校准时请只连接一只手柄。"
                            };
                            let _ = ui_updates
                                .as_ref()
                                .unwrap()
                                .send(UiUpdate::Log(text.to_owned()));
                        } else {
                            // Pause automatic learning while the manual
                            // calibration takes its stationary sample.
                            auto_bias_trackers.clear();
                            calibration_session =
                                Some(CalibrationSession::new(connected[0].mac, Instant::now()));
                            let _ = ui_updates.as_ref().unwrap().send(UiUpdate::Log(
                                "请将手柄平放并保持静止；4 秒后开始采样。".to_owned(),
                            ));
                        }
                    }
                    UiCommand::ResetAutoBias => {
                        auto_imu_bias.clear();
                        auto_bias_trackers.clear();
                        auto_bias_dirty = false;
                        last_auto_bias_save = Instant::now();
                        let save_result =
                            save_imu_calibrations(&auto_calibration_path, &auto_imu_bias);
                        let pads = manager.controllers();
                        for pad in pads.iter().filter(|pad| pad.state.connected) {
                            let manual = imu_calibrations
                                .get(&mac_key(pad.mac))
                                .copied()
                                .unwrap_or(ZERO_IMU_BIAS);
                            let _ = manager.update_imu_bias(pad.mac, manual.0, manual.1);
                        }
                        let text = match save_result {
                            Ok(()) => "已清除所有手柄的自动偏置补偿；手动校准保持不变。".to_owned(),
                            Err(error) => format!("自动偏置补偿已清除，但保存文件失败：{error}"),
                        };
                        eprintln!("{text}");
                        if let Some(updates) = &ui_updates {
                            let _ = updates.send(UiUpdate::Log(text));
                        }
                    }
                    UiCommand::ApplyConfig(updated) => {
                        if auto_bias_dirty {
                            let _ = save_imu_calibrations(&auto_calibration_path, &auto_imu_bias);
                            auto_bias_dirty = false;
                            last_auto_bias_save = Instant::now();
                        }
                        if updated.dsu_listen_address != config.dsu_listen_address
                            || updated.enable_dsu != config.enable_dsu
                        {
                            let replacement = if updated.enable_dsu {
                                match UdpSocket::bind(&updated.dsu_listen_address).and_then(
                                    |socket| {
                                        socket.set_nonblocking(true)?;
                                        Ok(socket)
                                    },
                                ) {
                                    Ok(socket) => Some(socket),
                                    Err(error) => {
                                        if let Some(updates) = &ui_updates {
                                            let _ = updates.send(UiUpdate::Log(format!(
                                                "DSU 地址/开关未能应用，保留原监听状态：{error}"
                                            )));
                                        }
                                        None
                                    }
                                }
                            } else {
                                None
                            };
                            if !updated.enable_dsu || replacement.is_some() {
                                socket = replacement;
                            }
                        }
                        config = updated;
                        gyro_mouse_options = betterjoy::mouse::GyroMouseOptions {
                            sensitivity_x: config.gyro_mouse_sensitivity_x,
                            sensitivity_y: config.gyro_mouse_sensitivity_y,
                            use_filtered_imu: config.use_filtered_imu,
                        };
                        gyro_stick_options = betterjoy::mouse::GyroStickOptions {
                            sensitivity_x: config.gyro_stick_sensitivity_x,
                            sensitivity_y: config.gyro_stick_sensitivity_y,
                            reduction: config.gyro_stick_reduction,
                            smoothing: config.gyro_stick_smoothing,
                        };
                        manager.set_use_filtered_imu(config.use_filtered_imu);
                        manager.set_stick_deadzones(
                            config.stick_deadzone_left,
                            config.stick_deadzone_right,
                        );
                        manager
                            .set_rumble_frequency(config.low_freq_rumble, config.high_freq_rumble);
                        manager.set_ahrs_beta(config.ahrs_beta);
                        manager.set_led_options(config.home_led_on, config.use_incremental_lights);
                        let guardian =
                            manager.set_hide_physical_controller(config.hide_physical_controller);
                        xbox_output.set_button_swaps(config.swap_ab, config.swap_xy);
                        if !config.enable_xbox_output {
                            for message in xbox_output.update(&[]) {
                                if let Some(updates) = &ui_updates {
                                    let _ = updates.send(UiUpdate::Log(message));
                                }
                            }
                        }
                        gyro_mouse.reset();
                        gyro_stick.reset();
                        gyro_activation.reset();
                        auto_bias_trackers.clear();
                        reset_mouse_was_down = false;
                        if let Some(updates) = &ui_updates {
                            let _ =
                                updates.send(UiUpdate::Log(format!("配置已热应用。{guardian}")));
                        }
                    }
                    UiCommand::SetMappings {
                        capture,
                        home,
                        reset_mouse,
                        active_gyro,
                    } => {
                        let mappings_changed =
                            config.active_gyro != active_gyro || config.reset_mouse != reset_mouse;
                        config.capture = capture;
                        config.home = home;
                        config.reset_mouse = reset_mouse;
                        config.active_gyro = active_gyro;
                        reset_mouse_was_down = false;
                        if mappings_changed {
                            gyro_mouse.reset();
                            gyro_stick.reset();
                            gyro_activation.reset();
                        }
                        if let Some(updates) = &ui_updates {
                            let _ = updates.send(UiUpdate::Log("按键映射已更新。".to_owned()));
                        }
                    }
                    UiCommand::Shutdown => {
                        manager.cleanup_hidhide();
                        if config.auto_power_off {
                            manager.power_off_all();
                            let _ = manager.poll(Duration::from_millis(0));
                        }
                        return Ok(());
                    }
                }
            }
        }
        #[cfg(windows)]
        if pending_refresh && last_scan.elapsed() >= Duration::from_millis(300) {
            pending_refresh = false;
            refresh_controllers(&mut manager, &ui_updates);
            last_scan = Instant::now();
        }
        #[cfg(windows)]
        for slot in locate_stop
            .iter()
            .filter_map(|(slot, until)| (Instant::now() >= *until).then_some(*slot))
            .collect::<Vec<_>>()
        {
            manager.set_rumble(slot, 0);
            locate_stop.remove(&slot);
        }
        // Never poll HID enumeration on a timer. SetupAPI/hidapi enumerates (and
        // briefly opens) every HID device, which disturbs the system HID stack
        // and makes the mouse freeze periodically when no controller is
        // connected. New controllers are discovered on demand through the
        // window's device-arrival notifications and the "添加手柄" button.
        // Apply the current total IMU bias (manual + enabled automatic
        // correction) before polling so this loop's report already uses the
        // latest bias. The smooth update keeps any fused orientation intact;
        // manual calibration resets it explicitly.
        let biased = manager.controllers();
        for pad in biased.iter().filter(|pad| pad.state.connected) {
            let key = mac_key(pad.mac);
            let manual = imu_calibrations.get(&key).copied().unwrap_or(ZERO_IMU_BIAS);
            let auto = auto_imu_bias.get(&key).copied().unwrap_or(ZERO_IMU_BIAS);
            let (gyro, accel) = combined_imu_bias(manual, auto, config.auto_imu_bias);
            let _ = manager.update_imu_bias(pad.mac, gyro, accel);
        }
        for message in manager.poll(Duration::from_millis(1)) {
            eprintln!("{message}");
            if let Some(updates) = &ui_updates {
                let _ = updates.send(UiUpdate::Log(message));
            }
        }
        let mut controllers = manager.controllers();
        let now = Instant::now();
        if let Some(session) = calibration_session.as_mut() {
            let pad = controllers
                .iter()
                .find(|pad| pad.mac == session.mac && pad.state.connected);
            if let Some(pad) = pad {
                if now.duration_since(session.started) >= Duration::from_secs(4) {
                    if pad.state.motion_timestamp_us != session.last_timestamp {
                        session.last_timestamp = pad.state.motion_timestamp_us;
                        session.gyro[0].push(pad.state.gyro[0]);
                        session.gyro[1].push(pad.state.gyro[1]);
                        session.gyro[2].push(pad.state.gyro[2]);
                        session.accel[0].push(pad.state.accel[0]);
                        session.accel[1].push(pad.state.accel[1]);
                        session.accel[2].push(pad.state.accel[2]);
                    }
                    if now.duration_since(session.started) >= Duration::from_secs(7) {
                        let key = mac_key(session.mac);
                        if session.gyro[0].len() < 20 {
                            if let Some(updates) = &ui_updates {
                                let _ = updates.send(UiUpdate::Log(
                                    "校准失败：有效 IMU 样本不足，请重试。".to_owned(),
                                ));
                            }
                            calibration_session = None;
                            continue;
                        }
                        let manual_prev =
                            imu_calibrations.get(&key).copied().unwrap_or(ZERO_IMU_BIAS);
                        let auto_prev = auto_imu_bias.get(&key).copied().unwrap_or(ZERO_IMU_BIAS);
                        let applied =
                            combined_imu_bias(manual_prev, auto_prev, config.auto_imu_bias);
                        let gyro = std::array::from_fn(|axis| {
                            applied.0[axis] + median(&mut session.gyro[axis])
                        });
                        let mut accel = std::array::from_fn(|axis| {
                            applied.1[axis] + median(&mut session.accel[axis])
                        });
                        accel[2] -= GRAVITY_MPS2;
                        let mac = session.mac;
                        imu_calibrations.insert(key.clone(), (gyro, accel));
                        // Manual calibration establishes a fresh authoritative
                        // baseline; clear automatic drift correction for this pad.
                        auto_imu_bias.remove(&key);
                        auto_bias_dirty = false;
                        last_auto_bias_save = Instant::now();
                        auto_bias_trackers.clear();
                        let _ = manager.set_imu_bias(mac, gyro, accel);
                        if let Err(error) =
                            save_imu_calibrations(&calibration_path, &imu_calibrations)
                        {
                            if let Some(updates) = &ui_updates {
                                let _ = updates.send(UiUpdate::Log(format!(
                                    "校准已生效，但保存失败：{error}"
                                )));
                            }
                        }
                        if let Err(error) =
                            save_imu_calibrations(&auto_calibration_path, &auto_imu_bias)
                        {
                            if let Some(updates) = &ui_updates {
                                let _ = updates.send(UiUpdate::Log(format!(
                                    "自动补偿记录清除后保存失败：{error}"
                                )));
                            }
                        }
                        if let Some(updates) = &ui_updates {
                            let _ = updates.send(UiUpdate::Log(
                                "体感校准完成，已按手柄地址保存并立即生效；该手柄的自动偏置补偿已重置。"
                                    .to_owned(),
                            ));
                        }
                        calibration_session = None;
                    }
                }
            } else {
                calibration_session = None;
                if let Some(updates) = &ui_updates {
                    let _ = updates.send(UiUpdate::Log("校准中断：手柄已断开。".to_owned()));
                }
            }
        }
        if config.auto_imu_bias && calibration_session.is_none() {
            for pad in controllers.iter().filter(|pad| pad.state.connected) {
                let entry = auto_bias_trackers
                    .entry(pad.slot)
                    .or_insert_with(|| SlotAutoBias {
                        mac: pad.mac,
                        tracker: AutoBiasTracker::new(),
                    });
                if entry.mac != pad.mac {
                    entry.mac = pad.mac;
                    entry.tracker.reset();
                }
                let Some(update) = entry.tracker.observe(&pad.state, now) else {
                    continue;
                };
                let key = mac_key(pad.mac);
                let auto = auto_imu_bias.entry(key.clone()).or_insert(ZERO_IMU_BIAS);
                auto.0 = add_bias_axis(auto.0, update.gyro_delta);
                if let Some(delta) = update.accel_delta {
                    auto.1 = add_bias_axis(auto.1, delta);
                }
                let auto_total = *auto;
                let manual = imu_calibrations.get(&key).copied().unwrap_or(ZERO_IMU_BIAS);
                let (gyro, accel) = combined_imu_bias(manual, auto_total, true);
                if update.initial {
                    // The startup acquisition removes the integrated initial
                    // bias error by starting the orientation filter fresh;
                    // later drift corrections must not reset DSU attitude.
                    let _ = manager.set_imu_bias(pad.mac, gyro, accel);
                } else {
                    let _ = manager.update_imu_bias(pad.mac, gyro, accel);
                }
                auto_bias_dirty = true;
                if update.initial {
                    let message = format!(
                        "自动偏置补偿：slot={} 已完成初始校准，陀螺残差=({:.4},{:.4},{:.4})，累计自动偏置=({:.4},{:.4},{:.4} | {:.4},{:.4},{:.4})",
                        pad.slot,
                        update.gyro_delta[0],
                        update.gyro_delta[1],
                        update.gyro_delta[2],
                        auto_total.0[0],
                        auto_total.0[1],
                        auto_total.0[2],
                        auto_total.1[0],
                        auto_total.1[1],
                        auto_total.1[2],
                    );
                    eprintln!("{message}");
                    if let Some(updates) = &ui_updates {
                        let _ = updates.send(UiUpdate::Log(message));
                    }
                    match save_imu_calibrations(&auto_calibration_path, &auto_imu_bias) {
                        Ok(()) => {
                            auto_bias_dirty = false;
                            last_auto_bias_save = now;
                        }
                        Err(error) => {
                            let message = format!("自动偏置补偿已生效，但保存失败：{error}");
                            eprintln!("{message}");
                            if let Some(updates) = &ui_updates {
                                let _ = updates.send(UiUpdate::Log(message));
                            }
                        }
                    }
                } else if update.is_significant() {
                    let message = format!(
                        "自动偏置补偿：slot={} 慢速更新漂移，累计自动偏置=({:.4},{:.4},{:.4} | {:.4},{:.4},{:.4})",
                        pad.slot,
                        auto_total.0[0],
                        auto_total.0[1],
                        auto_total.0[2],
                        auto_total.1[0],
                        auto_total.1[1],
                        auto_total.1[2],
                    );
                    eprintln!("{message}");
                    if let Some(updates) = &ui_updates {
                        let _ = updates.send(UiUpdate::Log(message));
                    }
                }
            }
        } else {
            auto_bias_trackers.clear();
        }
        auto_bias_trackers.retain(|slot, entry| {
            controllers
                .iter()
                .any(|pad| pad.state.connected && pad.slot == *slot && pad.mac == entry.mac)
        });
        if auto_bias_dirty && last_auto_bias_save.elapsed() >= Duration::from_secs(10) {
            if let Err(error) = save_imu_calibrations(&auto_calibration_path, &auto_imu_bias) {
                eprintln!("保存自动偏置补偿失败：{error}");
            }
            auto_bias_dirty = false;
            last_auto_bias_save = Instant::now();
        }
        for controller in controllers.iter().filter(|pad| pad.state.connected) {
            let slot = controller.slot;
            let buttons = controller.state.buttons;
            let changed = last_buttons.insert(slot, buttons) != Some(buttons);
            if changed {
                last_activity.insert(slot, now);
                home_held_since.remove(&slot);
            }
            if power_off_sent.contains(&slot) {
                continue;
            }
            let home_held = button_pressed(buttons, Button::Home);
            if home_held {
                home_held_since.entry(slot).or_insert(now);
            } else {
                home_held_since.remove(&slot);
            }
            let long_home = config.home_long_power_off
                && home_held_since
                    .get(&slot)
                    .is_some_and(|since| now.duration_since(*since) >= Duration::from_secs(2));
            let inactive = config.power_off_inactivity > 0
                && last_activity.get(&slot).is_some_and(|since| {
                    now.duration_since(*since)
                        >= Duration::from_secs(config.power_off_inactivity as u64 * 60)
                });
            if long_home || inactive {
                manager.power_off(slot);
                power_off_sent.insert(slot);
            }
        }
        {
            let active_slots: HashSet<u8> = controllers
                .iter()
                .filter(|pad| pad.state.connected)
                .map(|pad| pad.slot)
                .collect();
            last_buttons.retain(|slot, _| active_slots.contains(slot));
            last_activity.retain(|slot, _| active_slots.contains(slot));
            home_held_since.retain(|slot, _| active_slots.contains(slot));
            power_off_sent.retain(|slot| active_slots.contains(slot));
        }
        // 重新居中只属于体感鼠标模式；右/左摇杆模式下不触碰系统鼠标。
        let reset_down = config.gyro_output_mode == GyroOutputMode::Mouse
            && mapping_pressed(config.reset_mouse, &controllers);
        if reset_down && !reset_mouse_was_down {
            keyinput::recenter_cursor();
        }
        reset_mouse_was_down = reset_down;
        let gyro_active = gyro_output_active(&config, &controllers, &mut gyro_activation);
        if gyro_active {
            match config.gyro_output_mode {
                GyroOutputMode::LeftStick => gyro_stick.apply(
                    &mut controllers,
                    StickTarget::Left,
                    config.use_filtered_imu,
                    gyro_stick_options,
                ),
                GyroOutputMode::RightStick => gyro_stick.apply(
                    &mut controllers,
                    StickTarget::Right,
                    config.use_filtered_imu,
                    gyro_stick_options,
                ),
                _ => gyro_stick.reset(),
            }
        } else {
            gyro_stick.reset();
        }
        #[cfg(windows)]
        if last_ui_update.elapsed() >= Duration::from_millis(250) {
            if let Some(updates) = &ui_updates {
                let _ = updates.send(UiUpdate::Controllers(controllers.clone()));
            }
            last_ui_update = Instant::now();
        }
        let mappings = [
            runtime_mapping(config.capture),
            runtime_mapping(config.home),
        ];
        let active_slots: HashSet<_> = controllers
            .iter()
            .filter(|controller| controller.state.connected)
            .map(|controller| controller.slot)
            .collect();
        keymaps.retain(|slot, keymap| {
            if active_slots.contains(slot) {
                true
            } else {
                pending_key_events.extend(keymap.disconnect());
                false
            }
        });
        for controller in controllers.iter_mut().filter(|pad| pad.state.connected) {
            let pressed = special_button_state(controller);
            let keymap = keymaps.entry(controller.slot).or_default();
            let events = keymap.update(pressed, mappings);
            pending_key_events.extend(events);
            controller.state.buttons |= keymap.target_button_mask();
        }
        if !pending_key_events.is_empty() && Instant::now() >= next_keyinput_retry {
            let events: Vec<_> = pending_key_events.iter().copied().collect();
            match keyinput::apply(&events) {
                Ok(()) => {
                    pending_key_events.clear();
                    next_keyinput_retry = Instant::now();
                }
                Err(keyinput::InputError::SendInputFailed {
                    event_index,
                    retry_event,
                }) => {
                    pending_key_events.drain(..event_index);
                    if let Some(retry_event) = retry_event {
                        if let Some(front) = pending_key_events.front_mut() {
                            *front = retry_event;
                        }
                    }
                    next_keyinput_retry = Instant::now() + Duration::from_millis(100);
                    eprintln!("Windows SendInput 失败，未确认的按键映射事件将在约 100ms 后重试");
                }
                Err(keyinput::InputError::InvalidMouseButton {
                    event_index,
                    button,
                }) => {
                    pending_key_events.drain(..=event_index);
                    next_keyinput_retry = Instant::now();
                    eprintln!("不支持的鼠标按钮映射 mse_{button}，已忽略该输入事件");
                }
            }
        }
        if gyro_active && config.gyro_output_mode == GyroOutputMode::Mouse {
            gyro_mouse.update(&controllers, gyro_mouse_options);
        } else {
            gyro_mouse.reset();
        }
        if config.enable_xbox_output {
            for message in xbox_output.update(&controllers) {
                println!("{message}");
            }
            for (slot, amplitude) in xbox_output.take_rumble() {
                if config.enable_rumble {
                    manager.set_rumble(slot, amplitude);
                }
            }
        }
        if config.enable_diagnostics
            && last_diagnostics.elapsed() >= Duration::from_millis(config.diagnostics_interval_ms)
        {
            for (controller, diagnostics) in controllers.iter().zip(manager.diagnostics()) {
                let auto = if config.auto_imu_bias {
                    auto_imu_bias
                        .get(&mac_key(controller.mac))
                        .copied()
                        .unwrap_or(ZERO_IMU_BIAS)
                } else {
                    ZERO_IMU_BIAS
                };
                let line = format!(
                    "诊断 slot={} connected={} reports={} invalid={} report_id={:?} buttons=0x{:05X} sticks={:?} gyro_active={} motion_us={} gyro=({:.2},{:.2},{:.2}) auto_bias=({:.4},{:.4},{:.4} | {:.4},{:.4},{:.4}) battery={}/4",
                    controller.slot,
                    controller.state.connected,
                    diagnostics.reports_received,
                    diagnostics.invalid_reports,
                    diagnostics.last_report_id,
                    controller.state.buttons,
                    controller.state.sticks,
                    gyro_active,
                    controller.state.motion_timestamp_us,
                    controller.state.gyro[0],
                    controller.state.gyro[1],
                    controller.state.gyro[2],
                    auto.0[0],
                    auto.0[1],
                    auto.0[2],
                    auto.1[0],
                    auto.1[1],
                    auto.1[2],
                    controller.state.battery,
                );
                println!("{line}");
                if let Some(updates) = &ui_updates {
                    let _ = updates.send(UiUpdate::Log(line));
                }
            }
            last_diagnostics = Instant::now();
        }

        if let Some(socket) = &socket {
            match socket.recv_from(&mut buffer) {
                Ok((length, peer)) => {
                    let request = match dsu::decode(&buffer[..length]) {
                        Ok(packet) => packet,
                        Err(_) => continue,
                    };
                    if request.message_type == dsu::PAD_DATA_REQUEST {
                        let subscription = subscriptions.entry(peer).or_default();
                        if !subscription.update(&request.payload) {
                            subscriptions.remove(&peer);
                        }
                    }
                    for bytes in dsu::respond(&request, server_id, &controllers) {
                        let _ = socket.send_to(&bytes, peer);
                    }
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut =>
                {
                    // Keep the loop moving so active DSU subscriptions receive
                    // reports even when no new request arrives this tick.
                }
                Err(error) => return Err(error),
            }

            subscriptions.retain(|_, subscription| {
                subscription.last_seen.elapsed() < Duration::from_secs(5)
            });
            if last_dsu_push.elapsed() >= Duration::from_millis(5) {
                for (peer, subscription) in &subscriptions {
                    for controller in controllers.iter().filter(|pad| subscription.wants(pad)) {
                        let counter = (controller.state.motion_timestamp_us / 5_000) as u32;
                        let request = dsu::Packet {
                            protocol_version: dsu::MAX_PROTOCOL_VERSION,
                            client_id: 0,
                            message_type: dsu::PAD_DATA_REQUEST,
                            payload: Vec::new(),
                        };
                        let bytes =
                            dsu::pad_data_response(&request, server_id, controller, counter);
                        let _ = socket.send_to(&bytes, peer);
                    }
                }
                last_dsu_push = Instant::now();
            }
        }
        if controllers.iter().all(|pad| !pad.state.connected) {
            thread::sleep(Duration::from_millis(1));
        }
    }
}

fn button_pressed(buttons: u32, button: Button) -> bool {
    buttons & (1u32 << button as u8) != 0
}

/// Edge/hold tracking for the configured `active_gyro` trigger. In hold mode
/// (`gyro_hold_toggle=true`) gyro is active while the trigger is held; in
/// toggle mode each press flips the latched state.
#[derive(Default)]
struct GyroActivation {
    latched: bool,
    previous_pressed: bool,
}

impl GyroActivation {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Whether gyro mouse/stick output is active for this frame. The master switch
/// must be on; an unconfigured `active_gyro` mapping means always active.
fn gyro_output_active(
    config: &Config,
    controllers: &[ControllerInfo],
    activation: &mut GyroActivation,
) -> bool {
    if !config.enable_gyro {
        activation.reset();
        return false;
    }
    match config.active_gyro {
        MappingConfig::Disabled => true,
        mapping => {
            let pressed = mapping_pressed(mapping, controllers);
            if config.gyro_hold_toggle {
                activation.reset();
                activation.previous_pressed = pressed;
                pressed
            } else {
                if pressed && !activation.previous_pressed {
                    activation.latched = !activation.latched;
                }
                activation.previous_pressed = pressed;
                activation.latched
            }
        }
    }
}

/// Whether a dynamic mapping source (keyboard, mouse or controller button)
/// is currently held. Used for `reset_mouse` and `active_gyro`.
fn mapping_pressed(mapping: MappingConfig, controllers: &[ControllerInfo]) -> bool {
    match mapping {
        MappingConfig::Disabled => false,
        MappingConfig::Key(vk) => keyinput::is_key_down(vk),
        MappingConfig::Mouse(button) => keyinput::is_mouse_button_down(button),
        MappingConfig::TargetButton(bit) => {
            bit < 32
                && controllers
                    .iter()
                    .any(|pad| pad.state.connected && pad.state.buttons & (1u32 << bit) != 0)
        }
    }
}

fn special_button_state(controller: &ControllerInfo) -> [bool; 2] {
    let buttons = controller.state.buttons;
    [
        button_pressed(buttons, Button::Capture),
        button_pressed(buttons, Button::Home),
    ]
}

fn runtime_mapping(mapping: betterjoy::config::MappingConfig) -> RuntimeMapping {
    match mapping {
        betterjoy::config::MappingConfig::Disabled => RuntimeMapping::Disabled,
        betterjoy::config::MappingConfig::Key(code) => RuntimeMapping::Key(code),
        betterjoy::config::MappingConfig::Mouse(button) => RuntimeMapping::Mouse(button),
        betterjoy::config::MappingConfig::TargetButton(index) => {
            RuntimeMapping::TargetButton(index)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use betterjoy::controller::ControllerState;

    fn controller(buttons: u32) -> ControllerInfo {
        ControllerInfo {
            slot: 0,
            mac: [0; 6],
            state: ControllerState {
                connected: true,
                buttons,
                ..ControllerState::default()
            },
        }
    }

    #[test]
    fn special_button_sources_are_capture_and_home() {
        let buttons = (1 << Button::Capture as u8) | (1 << Button::Home as u8);
        assert_eq!(special_button_state(&controller(buttons)), [true, true]);
        assert_eq!(
            special_button_state(&controller(1 << Button::Capture as u8)),
            [true, false]
        );
        assert_eq!(special_button_state(&controller(0)), [false, false]);
    }

    #[test]
    fn config_mappings_convert_without_changing_codes() {
        assert_eq!(
            runtime_mapping(betterjoy::config::MappingConfig::Key(0x41)),
            RuntimeMapping::Key(0x41)
        );
        assert_eq!(
            runtime_mapping(betterjoy::config::MappingConfig::Mouse(5)),
            RuntimeMapping::Mouse(5)
        );
        assert_eq!(
            runtime_mapping(betterjoy::config::MappingConfig::TargetButton(19)),
            RuntimeMapping::TargetButton(19)
        );
    }

    #[test]
    fn imu_calibration_uses_median_and_round_trips_by_mac() {
        let manual = ([0.1, 0.2, 0.3], [0.4, 0.5, 0.6]);
        let auto = ([0.01, -0.02, 0.03], [-0.04, 0.05, -0.06]);
        assert_eq!(combined_imu_bias(manual, auto, false), manual);
        let total = combined_imu_bias(manual, auto, true);
        for (actual, expected) in total.0.iter().zip([0.11, 0.18, 0.33]) {
            assert!((actual - expected).abs() < 1e-6);
        }
        assert!((total.1[0] - 0.36).abs() < 1e-6);
        assert!((total.1[1] - 0.55).abs() < 1e-6);
        assert!((total.1[2] - 0.54).abs() < 1e-6);
        let summed = add_bias_axis([0.1, 0.2, 0.3], [0.02, -0.03, 0.04]);
        for (actual, expected) in summed.iter().zip([0.12, 0.17, 0.34]) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn imu_calibration_round_trips_by_mac() {
        let mut samples = [9.0, 1.0, 3.0, 2.0];
        assert_eq!(median(&mut samples), 2.5);
        let path = std::env::temp_dir().join(format!(
            "betterjoy-imu-calibration-{}.csv",
            std::process::id()
        ));
        let mut values = HashMap::new();
        values.insert(
            mac_key([1, 2, 3, 4, 5, 6]),
            ([0.1, 0.2, 0.3], [0.4, 0.5, 0.6]),
        );
        save_imu_calibrations(&path, &values).unwrap();
        assert_eq!(load_imu_calibrations(&path), values);
        let _ = std::fs::remove_file(path);
    }

    fn controller_with_buttons(connected: bool, buttons: u32) -> ControllerInfo {
        ControllerInfo {
            slot: 0,
            mac: [0; 6],
            state: betterjoy::controller::ControllerState {
                connected,
                buttons,
                ..betterjoy::controller::ControllerState::default()
            },
        }
    }

    #[test]
    fn gyro_output_respects_enable_switch_hold_mapping_and_mouse_mode() {
        let controller = controller_with_buttons(true, 0);
        let controllers = [controller.clone()];
        let mut config = Config {
            gyro_output_mode: GyroOutputMode::Mouse,
            ..Config::default()
        };

        let mut activation = GyroActivation::default();
        // Unconfigured active_gyro means always active when master switch is on.
        assert!(gyro_output_active(&config, &controllers, &mut activation));

        // Master switch disables gyro regardless of mapping/held button.
        config.enable_gyro = false;
        config.active_gyro = MappingConfig::TargetButton(12);
        let held = [controller_with_buttons(true, 1 << 12)];
        assert!(!gyro_output_active(&config, &held, &mut activation));

        // With master switch on, a configured button activates only while held.
        config.enable_gyro = true;
        assert!(!gyro_output_active(&config, &controllers, &mut activation));
        assert!(gyro_output_active(&config, &held, &mut activation));
        assert!(!gyro_output_active(
            &config,
            &[controller_with_buttons(false, 1 << 12)],
            &mut activation
        ));
    }

    #[test]
    fn gyro_activation_toggle_mode_latches_until_next_press() {
        let mut config = Config {
            active_gyro: MappingConfig::TargetButton(12),
            gyro_hold_toggle: false,
            ..Config::default()
        };
        let idle = [controller_with_buttons(true, 0)];
        let held = [controller_with_buttons(true, 1 << 12)];
        let mut activation = GyroActivation::default();
        assert!(!gyro_output_active(&config, &idle, &mut activation));
        assert!(gyro_output_active(&config, &held, &mut activation));
        assert!(gyro_output_active(&config, &idle, &mut activation));
        assert!(!gyro_output_active(&config, &held, &mut activation));
        assert!(!gyro_output_active(&config, &idle, &mut activation));

        // Hold mode overrides latch behaviour.
        config.gyro_hold_toggle = true;
        activation.reset();
        assert!(!gyro_output_active(&config, &idle, &mut activation));
        assert!(gyro_output_active(&config, &held, &mut activation));
        assert!(!gyro_output_active(&config, &idle, &mut activation));
    }
}
