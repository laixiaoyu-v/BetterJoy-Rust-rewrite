//! 应用配置：无第三方依赖的 UTF-8 `key=value` 配置解析与序列化。
//!
//! 配置 schema 由 [`Config`] 的字段和 [`Config::serialize_documented`] 定义：
//!
//! - `dsu_listen_address`：DSU 协议 UDP 监听地址（`IP:端口`，IPv6 写作 `[::1]:26760`），
//!   端口不能为 0。
//! - `enable_diagnostics`：是否启用周期性诊断（默认 false；关闭时不执行诊断）。
//! - `enable_detailed_gyro_diagnostics`：是否逐份报告记录高详细度体感 CSV（独立于周期诊断，默认 false）。
//! - `show_log`：是否显示主界面的日志框（默认 true；关闭时隐藏日志框）。
//! - `diagnostics_interval_ms`：诊断日志输出间隔（毫秒），范围
//!   [`MIN_DIAGNOSTICS_INTERVAL_MS`]..=[`MAX_DIAGNOSTICS_INTERVAL_MS`]。
//! - `enable_xbox_output`：是否启用虚拟 Xbox 360 手柄输出。
//! - `enable_dsu`：是否启用 DSU/Cemuhook UDP 手柄与体感数据服务（原版 `MotionServer`，默认 true）。
//! - `enable_rumble`：是否把虚拟 Xbox 手柄的震动反馈转交给实体手柄（原版 `EnableRumble`，默认 true）。
//! - `low_freq_rumble`、`high_freq_rumble`：HD 震动低/高频（Hz，原版 `LowFreqRumble`/`HighFreqRumble`，
//!   默认 40/120）。
//! - `swap_ab`、`swap_xy`：交换虚拟 Xbox 手柄的 A/B、X/Y（原版 `SwapAB`/`SwapXY`，默认 false）。
//! - `enable_gyro`：体感总开关（默认 true；关闭后不输出体感鼠标或体感摇杆）。
//! - `gyro_output_mode`：体感输出模式（原版 `GyroToJoyOrMouse`，默认
//!   `joy_right` 右摇杆）：`none`（关闭）、`mouse`（系统鼠标）、`joy_left`（左摇杆）、
//!   `joy_right`（右摇杆）；旧键 `enable_gyro_mouse=true/false` 仍兼容（分别映射
//!   `mouse`/`none`），也接受 `gyro_to_joy_or_mouse` 别名。
//! - `gyro_mouse_sensitivity_x`、`gyro_mouse_sensitivity_y`：体感鼠标 X/Y 灵敏度（原版
//!   `GyroMouseSensitivityX`/`GyroMouseSensitivityY`，像素/弧度，默认 1200/800，范围
//!   [`MIN_GYRO_MOUSE_SENSITIVITY`]..=[`MAX_GYRO_MOUSE_SENSITIVITY`]；旧键
//!   `gyro_mouse_sensitivity` 仍被读取并同时作为 X/Y 值）。
//! - `use_filtered_imu`：体感输出是否使用融合后的姿态（原版 `UseFilteredIMU`，默认 true；
//!   false 时直接使用原始角速度）。
//! - `gyro_stick_gain_x`、`gyro_stick_gain_y`、`gyro_stick_reduction`：
//!   体感摇杆倍率与物理摇杆缩减系数（默认 0.2/0.05/1.5）。角速度（rad/s）直接乘以倍率。
//! - `stick_deadzone_left`、`stick_deadzone_right`：物理摇杆径向死区覆盖值
//!   （原始 12 位坐标，`0` 表示自动使用手柄出厂死区，缺省回退 200；最大
//!   [`MAX_STICK_DEADZONE`]）。死区只作用于物理摇杆，不削减体感偏移。
//! - `output_deadzone_left`、`output_deadzone_right`：虚拟 Xbox 最终摇杆输出的
//!   径向死区补偿半径（`0` 表示关闭，范围
//!   [`MIN_OUTPUT_DEADZONE`]..=[`MAX_OUTPUT_DEADZONE`]）。按游戏右/左摇杆死区半径
//!   设置；补偿发生在物理摇杆与体感合成之后，不影响 DSU 或界面内部摇杆状态。
//! - `ahrs_beta`：Madgwick AHRS 的 beta 参数（原版 `AHRS_beta`，默认 0.05，范围
//!   [`MIN_AHRS_BETA`]..=[`MAX_AHRS_BETA`]）。
//! - `hide_physical_controller`：连接手柄后是否通过 HidHide 自动屏蔽实体手柄，
//!   只让游戏看到虚拟 Xbox 手柄（默认 false；安装包内置 HidHide 驱动，无需运行时 UAC）。
//!   旧键 `use_hidg` 仍兼容。
//! - `home_led_on`、`use_incremental_lights`：Pro 手柄 HOME LED 与玩家指示灯（原版
//!   `HomeLEDOn`/`UseIncrementalLights`，默认 true）。
//! - `auto_power_off`、`power_off_inactivity`、`home_long_power_off`：自动关机策略
//!   （原版 `AutoPowerOff`/`PowerOffInactivity`/`HomeLongPowerOff`，默认 false/-1/true；
//!   `power_off_inactivity` 单位为分钟，-1 表示不超时）。
//! - `capture`、`home`：两个 Pro 手柄特殊按键的映射
//!   （[`MappingConfig`]，默认全部为 [`MappingConfig::Disabled`]）。取值格式：
//!   `0`（或 `disabled`）表示禁用；`key_<u16十进制虚拟键码>` 表示键盘按键；
//!   `mse_<0..=5>` 表示 WindowsInput 鼠标按钮；`joy_<u8目标位索引>`（`0..=31`）表示虚拟
//!   手柄按钮位。键码按原始数值保存，不做旧版 KeyCode 到 Win32 VK 的转换。
//! - `reset_mouse`、`active_gyro`：体感鼠标重新居中与体感激活触发（原版动态设置
//!   `reset_mouse`/`active_gyro`，格式同 [`MappingConfig`]）。默认均为 `0`（未配置）；
//!   `reset_mouse` 未配置表示关闭重新居中，`active_gyro` 未配置表示始终激活体感（仍受
//!   `enable_gyro` 总开关控制）。
//!
//! 解析容错规则：忽略行首/行尾空白、UTF-8 BOM、空行、`#` 行注释与行内 `#` 注释、
//! 未知键以及不含 `=` 的行；缺失的键使用默认值；重复键以最后一个合法值为准。
//! 已知键的值不合法时返回 [`ConfigError`]。

use std::fmt;
use std::net::SocketAddr;
use std::str::FromStr;

/// 体感输出目标（原版 `GyroToJoyOrMouse`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GyroOutputMode {
    /// 关闭体感输出（`none`）。
    None,
    /// 驱动系统鼠标（`mouse`）。
    Mouse,
    /// 驱动左摇杆（`joy_left`）。
    LeftStick,
    /// 驱动右摇杆（`joy_right`，默认）。
    #[default]
    RightStick,
}

impl GyroOutputMode {
    /// 解析配置值（忽略大小写与首尾空白）。
    pub fn parse(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "none" | "false" | "off" | "0" => Some(Self::None),
            "mouse" | "true" | "on" | "1" => Some(Self::Mouse),
            "joy_left" | "left" | "left_stick" => Some(Self::LeftStick),
            "joy_right" | "right" | "right_stick" => Some(Self::RightStick),
            _ => None,
        }
    }

    /// 规范序列化文本。
    pub fn serialize(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Mouse => "mouse",
            Self::LeftStick => "joy_left",
            Self::RightStick => "joy_right",
        }
    }
}

impl FromStr for GyroOutputMode {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or(())
    }
}

impl fmt::Display for GyroOutputMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.serialize())
    }
}

/// 默认的 DSU 监听地址。
pub const DEFAULT_DSU_LISTEN_ADDRESS: &str = "127.0.0.1:26760";
/// 默认的诊断日志输出间隔（毫秒）。
pub const DEFAULT_DIAGNOSTICS_INTERVAL_MS: u64 = 2_000;
/// 默认是否启用虚拟 Xbox 手柄输出。
pub const DEFAULT_ENABLE_XBOX_OUTPUT: bool = true;
/// 默认是否启用 DSU/Cemuhook UDP 服务（原版 `MotionServer`）。
pub const DEFAULT_ENABLE_DSU: bool = true;
/// 默认是否转发虚拟 Xbox 手柄的震动反馈（原版 `EnableRumble`）。
pub const DEFAULT_ENABLE_RUMBLE: bool = true;
/// 默认 HD 震动低频（Hz，原版 `LowFreqRumble`）。
pub const DEFAULT_LOW_FREQ_RUMBLE: u16 = 40;
/// 默认 HD 震动高频（Hz，原版 `HighFreqRumble`）。
pub const DEFAULT_HIGH_FREQ_RUMBLE: u16 = 120;
/// 允许的最小震动频率（Hz）。
pub const MIN_RUMBLE_FREQUENCY: u16 = 1;
/// 允许的最大震动频率（Hz）。
pub const MAX_RUMBLE_FREQUENCY: u16 = 1252;
/// 默认体感输出是否使用融合姿态（原版 `UseFilteredIMU`）。
pub const DEFAULT_USE_FILTERED_IMU: bool = true;
/// 默认 AHRS beta（原版 `AHRS_beta`）。
pub const DEFAULT_AHRS_BETA: f32 = 0.05;
/// 允许的最小 AHRS beta。
pub const MIN_AHRS_BETA: f32 = 0.0;
/// 允许的最大 AHRS beta。
pub const MAX_AHRS_BETA: f32 = 10.0;
/// 默认是否自动通过 HidHide 屏蔽实体手柄（与原版 `UseHIDG` 一致，默认关闭）。
pub const DEFAULT_HIDE_PHYSICAL_CONTROLLER: bool = false;
/// 默认是否常亮 HOME LED（原版 `HomeLEDOn`）。
pub const DEFAULT_HOME_LED_ON: bool = true;
/// 默认是否使用递增玩家指示灯（原版 `UseIncrementalLights`）。
pub const DEFAULT_USE_INCREMENTAL_LIGHTS: bool = true;
/// 默认是否退出时自动关闭手柄（原版 `AutoPowerOff`）。
pub const DEFAULT_AUTO_POWER_OFF: bool = false;
/// 默认无任何操作自动关机超时（分钟，原版 `PowerOffInactivity`）。
pub const DEFAULT_POWER_OFF_INACTIVITY: i32 = -1;
/// 允许的最小自动关机超时（-1 表示禁用）。
pub const MIN_POWER_OFF_INACTIVITY: i32 = -1;
/// 允许的最大自动关机超时（分钟，24 小时）。
pub const MAX_POWER_OFF_INACTIVITY: i32 = 1440;
/// 默认是否长按 HOME/Capture 关机（原版 `HomeLongPowerOff`）。
pub const DEFAULT_HOME_LONG_POWER_OFF: bool = true;
/// 允许的最小诊断间隔（毫秒），避免过于频繁地刷屏。
pub const MIN_DIAGNOSTICS_INTERVAL_MS: u64 = 10;
/// 允许的最大诊断间隔（毫秒，一小时）。
pub const MAX_DIAGNOSTICS_INTERVAL_MS: u64 = 3_600_000;
/// 默认的体感鼠标 X 灵敏度（像素/弧度，原版 `GyroMouseSensitivityX`）。
pub const DEFAULT_GYRO_MOUSE_SENSITIVITY_X: u16 = 1200;
/// 默认的体感鼠标 Y 灵敏度（像素/弧度，原版 `GyroMouseSensitivityY`）。
pub const DEFAULT_GYRO_MOUSE_SENSITIVITY_Y: u16 = 800;
/// 默认的体感摇杆 X 灵敏度（原版 `GyroStickSensitivityX`）。
pub const DEFAULT_GYRO_STICK_SENSITIVITY_X: f32 = 0.2;
/// 默认的体感摇杆 Y 灵敏度（原版 `GyroStickSensitivityY`）。
pub const DEFAULT_GYRO_STICK_SENSITIVITY_Y: f32 = 0.05;
/// 默认的体感摇杆物理范围缩减系数（原版 `GyroStickReduction`）。
pub const DEFAULT_GYRO_STICK_REDUCTION: f32 = 1.5;
/// 允许的最小体感摇杆灵敏度（允许负值反转方向）。
pub const MIN_GYRO_STICK_SENSITIVITY: f32 = -5.0;
/// 允许的最大体感摇杆灵敏度。
pub const MAX_GYRO_STICK_SENSITIVITY: f32 = 5.0;
/// 允许的最小体感摇杆缩减系数。
pub const MIN_GYRO_STICK_REDUCTION: f32 = 0.1;
/// 允许的最大体感摇杆缩减系数。
pub const MAX_GYRO_STICK_REDUCTION: f32 = 10.0;
/// 默认是否按住激活体感（原版 `GyroHoldToggle=true` 为按住，false 为切换）。
pub const DEFAULT_GYRO_HOLD_TOGGLE: bool = true;
/// 默认物理摇杆死区覆盖值（`0` 表示自动：优先使用手柄出厂死区，失败回退 200）。
pub const DEFAULT_STICK_DEADZONE: u16 = 0;
/// 允许的最大物理摇杆径向死区（原始 12 位坐标）。
pub const MAX_STICK_DEADZONE: u16 = 1000;
/// 默认的虚拟 Xbox 最终输出死区补偿半径（`0` 表示关闭）。
pub const DEFAULT_OUTPUT_DEADZONE: f32 = 0.0;
/// 允许的最小最终输出死区补偿半径。
pub const MIN_OUTPUT_DEADZONE: f32 = 0.0;
/// 允许的最大最终输出死区补偿半径（归一化满行程比例）。
pub const MAX_OUTPUT_DEADZONE: f32 = 0.8;
/// 允许的最小体感鼠标灵敏度（像素/弧度）。
pub const MIN_GYRO_MOUSE_SENSITIVITY: u16 = 50;
/// 允许的最大体感鼠标灵敏度（像素/弧度）。
pub const MAX_GYRO_MOUSE_SENSITIVITY: u16 = 2000;

/// 特殊按键来源数量。
pub const MAPPING_SOURCE_COUNT: usize = 2;
/// 特殊按键来源对应的配置键名，顺序与 [`Config`] 的映射字段一致。
pub const MAPPING_SOURCE_KEYS: [&str; MAPPING_SOURCE_COUNT] = ["capture", "home"];
/// 虚拟手柄目标按钮位的数量（`joy_` 索引有效范围 `0..MAPPING_TARGET_BUTTON_BITS`）。
pub const MAPPING_TARGET_BUTTON_BITS: u8 = 32;
/// 允许的最大目标按钮位索引。
pub const MAX_MAPPING_TARGET_BUTTON_INDEX: u8 = MAPPING_TARGET_BUTTON_BITS - 1;
/// 禁用的映射在配置文件中的规范编码。
pub const DISABLED_MAPPING_CODE: &str = "0";

/// 单个特殊按键来源的映射配置。
///
/// 对应配置值格式：`disabled`/`0`、`key_<u16>`、`mse_<0..=5>`、`joy_<0..=31>`。
/// `Key` 与 `Mouse` 的数值按原样保存，不在本模块进行键码或鼠标按钮编号转换。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MappingConfig {
    /// 不产生任何输出（序列化为 `0`）。
    #[default]
    Disabled,
    /// 键盘按键，值为十进制虚拟键码（`key_<u16>`）。
    Key(u16),
    /// 鼠标按钮，值为 WindowsInput `ButtonCode`（0 无操作，1..=5 为五种按钮）。
    Mouse(u16),
    /// 目标手柄按钮位索引，有效范围 `0..=31`（`joy_<u8>`）。
    TargetButton(u8),
}

/// [`MappingConfig`] 的解析或校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MappingConfigError {
    /// 无法识别的映射值。
    Invalid {
        /// 去除首尾空白后的原始文本。
        value: String,
    },
    /// `joy_` 目标位索引超出 `0..=31`。
    TargetButtonOutOfRange {
        /// 越界的索引值。
        index: u8,
    },
    /// Mouse button code is not a pressable WindowsInput button.
    MouseButtonOutOfRange {
        /// Unsupported numeric button code.
        button: u16,
    },
}

impl fmt::Display for MappingConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid { value } => write!(
                f,
                "无效映射值 {value:?}（应为 0/disabled、key_<u16 十进制虚拟键码>、mse_<0..=5 WindowsInput 鼠标按钮码> 或 joy_<0..={MAX_MAPPING_TARGET_BUTTON_INDEX} 目标位索引>）"
            ),
            Self::TargetButtonOutOfRange { index } => write!(
                f,
                "joy_{index} 的目标按钮位索引超出允许范围 0..={MAX_MAPPING_TARGET_BUTTON_INDEX}"
            ),
            Self::MouseButtonOutOfRange { button } => write!(
                f,
                "mse_{button} 不是受支持的鼠标按钮码；请使用 WindowsInput ButtonCode 0（无操作）或 1..=5（左、右、中、侧键 1/2）"
            ),
        }
    }
}

impl std::error::Error for MappingConfigError {}

impl MappingConfig {
    /// 解析单个映射配置值（忽略首尾空白）。
    ///
    /// 接受 `0`、`disabled`（不区分大小写）、`key_<u16十进制>`、
    /// `mse_<0..=5>` 与 `joy_<0..=31>`。
    pub fn parse(input: &str) -> Result<Self, MappingConfigError> {
        let value = input.trim();
        if value == DISABLED_MAPPING_CODE || value.eq_ignore_ascii_case("disabled") {
            return Ok(Self::Disabled);
        }
        if let Some(raw) = value.strip_prefix("key_") {
            return raw
                .parse::<u16>()
                .map(Self::Key)
                .map_err(|_| MappingConfigError::Invalid {
                    value: value.to_owned(),
                });
        }
        if let Some(raw) = value.strip_prefix("mse_") {
            let button = raw.parse::<u16>().map_err(|_| MappingConfigError::Invalid {
                value: value.to_owned(),
            });
            let mapping = Self::Mouse(button?);
            mapping.validate()?;
            return Ok(mapping);
        }
        if let Some(raw) = value.strip_prefix("joy_") {
            let index = raw.parse::<u8>().map_err(|_| MappingConfigError::Invalid {
                value: value.to_owned(),
            })?;
            let mapping = Self::TargetButton(index);
            mapping.validate()?;
            return Ok(mapping);
        }
        Err(MappingConfigError::Invalid {
            value: value.to_owned(),
        })
    }

    /// 校验目标按钮索引与可按下的 WindowsInput 鼠标按钮号。
    pub fn validate(&self) -> Result<(), MappingConfigError> {
        match *self {
            Self::Mouse(button) if button > 5 => {
                Err(MappingConfigError::MouseButtonOutOfRange { button })
            }
            Self::TargetButton(index) if index >= MAPPING_TARGET_BUTTON_BITS => {
                Err(MappingConfigError::TargetButtonOutOfRange { index })
            }
            _ => Ok(()),
        }
    }

    /// 序列化为规范配置值：`0`、`key_<u16>`、`mse_<0..=5>` 或 `joy_<0..=31>`。
    pub fn serialize(&self) -> String {
        match *self {
            Self::Disabled => DISABLED_MAPPING_CODE.to_owned(),
            Self::Key(code) => format!("key_{code}"),
            Self::Mouse(button) => format!("mse_{button}"),
            Self::TargetButton(index) => format!("joy_{index}"),
        }
    }
}

impl FromStr for MappingConfig {
    type Err = MappingConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for MappingConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.serialize())
    }
}

/// 应用配置。
///
/// 所有字段都是公开的，GUI、安装器和命令行入口可以直接构造、修改后调用
/// [`Config::validate`]；从文本加载推荐使用 [`Config::parse`] 或 `str::parse`，
/// 写入文本使用 [`Config::serialize`] 或 [`Config::serialize_documented`]。
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// DSU 手柄/体感数据服务的 UDP 监听地址，必须是带非零端口的 [`SocketAddr`]，
    /// 例如 `127.0.0.1:26760` 或 `[::1]:26760`。
    pub dsu_listen_address: String,
    /// 是否启用 DSU/Cemuhook UDP 服务（原版 `MotionServer`）。
    pub enable_dsu: bool,
    /// 是否启用周期性诊断（启用后按 `diagnostics_interval_ms` 生成诊断行并写入日志；
    /// 关闭时不执行诊断，默认 false）。
    pub enable_diagnostics: bool,
    /// 是否逐手柄报告写入高详细度体感诊断 CSV（独立于周期性诊断，默认 false）。
    pub enable_detailed_gyro_diagnostics: bool,
    /// 是否在主界面显示日志框（默认 true；关闭时隐藏日志框）。
    pub show_log: bool,
    /// 诊断日志输出间隔（毫秒），有效范围
    /// [`MIN_DIAGNOSTICS_INTERVAL_MS`]..=[`MAX_DIAGNOSTICS_INTERVAL_MS`]。
    pub diagnostics_interval_ms: u64,
    /// 是否启用 ViGEm 虚拟 Xbox 360 手柄输出。
    pub enable_xbox_output: bool,
    /// 是否转发虚拟 Xbox 手柄的震动反馈到实体手柄（原版 `EnableRumble`）。
    pub enable_rumble: bool,
    /// HD 震动低频（Hz，原版 `LowFreqRumble`）。
    pub low_freq_rumble: u16,
    /// HD 震动高频（Hz，原版 `HighFreqRumble`）。
    pub high_freq_rumble: u16,
    /// 是否交换虚拟 Xbox 手柄的 A/B（原版 `SwapAB`）。
    pub swap_ab: bool,
    /// 是否交换虚拟 Xbox 手柄的 X/Y（原版 `SwapXY`）。
    pub swap_xy: bool,
    /// Whether to discover newly connected controllers automatically through
    /// device-arrival notifications (no periodic HID polling).
    pub passive_scan: bool,
    /// Whether the main dashboard should start hidden in the notification area.
    pub start_in_tray: bool,
    /// 是否启用体感输出（总开关，默认 true；关闭后不输出体感鼠标或体感摇杆）。
    pub enable_gyro: bool,
    /// 体感输出模式（原版 `GyroToJoyOrMouse`，默认右摇杆）。
    pub gyro_output_mode: GyroOutputMode,
    /// 体感鼠标 X 灵敏度（像素/弧度），默认
    /// [`DEFAULT_GYRO_MOUSE_SENSITIVITY_X`]，有效范围
    /// [`MIN_GYRO_MOUSE_SENSITIVITY`]..=[`MAX_GYRO_MOUSE_SENSITIVITY`]。
    pub gyro_mouse_sensitivity_x: u16,
    /// 体感鼠标 Y 灵敏度（像素/弧度），默认
    /// [`DEFAULT_GYRO_MOUSE_SENSITIVITY_Y`]，有效范围
    /// [`MIN_GYRO_MOUSE_SENSITIVITY`]..=[`MAX_GYRO_MOUSE_SENSITIVITY`]。
    pub gyro_mouse_sensitivity_y: u16,
    /// 体感摇杆 X 倍率（默认 0.2）。
    pub gyro_stick_sensitivity_x: f32,
    /// 体感摇杆 Y 倍率（默认 0.05，可为负）。
    pub gyro_stick_sensitivity_y: f32,
    /// 体感摇杆物理范围缩减系数（原版 `GyroStickReduction`，默认 1.5）。
    pub gyro_stick_reduction: f32,
    /// 左摇杆物理径向死区覆盖值（原始 12 位坐标；0 表示自动使用出厂值）。
    pub stick_deadzone_left: u16,
    /// 右摇杆物理径向死区覆盖值（原始 12 位坐标；0 表示自动使用出厂值）。
    pub stick_deadzone_right: u16,
    /// 虚拟 Xbox 左摇杆最终输出径向死区补偿半径（0 表示关闭）。
    pub output_deadzone_left: f32,
    /// 虚拟 Xbox 右摇杆最终输出径向死区补偿半径（0 表示关闭）。
    pub output_deadzone_right: f32,
    /// 体感输出是否使用融合姿态（原版 `UseFilteredIMU`，默认 true）。
    pub use_filtered_imu: bool,
    /// Madgwick AHRS beta（原版 `AHRS_beta`，默认 0.05）。
    pub ahrs_beta: f32,
    /// 是否通过 HidHide 自动屏蔽实体手柄（原版 `UseHIDG`，默认 false）。
    pub hide_physical_controller: bool,
    /// 是否常亮 HOME LED（原版 `HomeLEDOn`）。
    pub home_led_on: bool,
    /// 是否使用递增玩家指示灯（原版 `UseIncrementalLights`）。
    pub use_incremental_lights: bool,
    /// 是否在主程序退出时自动关闭手柄（原版 `AutoPowerOff`）。
    pub auto_power_off: bool,
    /// 无操作自动关机超时（分钟，原版 `PowerOffInactivity`，-1 表示禁用）。
    pub power_off_inactivity: i32,
    /// 是否长按 HOME/Capture 两秒关机（原版 `HomeLongPowerOff`）。
    pub home_long_power_off: bool,
    /// Capture 按钮映射（配置键 `capture`，默认禁用）。
    pub capture: MappingConfig,
    /// Home 按钮映射（配置键 `home`，默认禁用）。
    pub home: MappingConfig,
    /// 体感鼠标重新居中触发（配置键 `reset_mouse`，默认未配置 `0`）。
    pub reset_mouse: MappingConfig,
    /// 激活体感触发（配置键 `active_gyro`，默认未配置 `0`，表示始终激活）。
    pub active_gyro: MappingConfig,
    /// 体感激活方式（配置键 `gyro_hold_toggle`：true 按住激活，false 按一下切换）。
    pub gyro_hold_toggle: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dsu_listen_address: DEFAULT_DSU_LISTEN_ADDRESS.to_owned(),
            enable_dsu: DEFAULT_ENABLE_DSU,
            diagnostics_interval_ms: DEFAULT_DIAGNOSTICS_INTERVAL_MS,
            enable_diagnostics: false,
            enable_detailed_gyro_diagnostics: false,
            show_log: true,
            enable_xbox_output: DEFAULT_ENABLE_XBOX_OUTPUT,
            enable_rumble: DEFAULT_ENABLE_RUMBLE,
            low_freq_rumble: DEFAULT_LOW_FREQ_RUMBLE,
            high_freq_rumble: DEFAULT_HIGH_FREQ_RUMBLE,
            swap_ab: false,
            swap_xy: false,
            passive_scan: true,
            start_in_tray: false,
            enable_gyro: true,
            gyro_output_mode: GyroOutputMode::RightStick,
            gyro_mouse_sensitivity_x: DEFAULT_GYRO_MOUSE_SENSITIVITY_X,
            gyro_mouse_sensitivity_y: DEFAULT_GYRO_MOUSE_SENSITIVITY_Y,
            gyro_stick_sensitivity_x: DEFAULT_GYRO_STICK_SENSITIVITY_X,
            gyro_stick_sensitivity_y: DEFAULT_GYRO_STICK_SENSITIVITY_Y,
            gyro_stick_reduction: DEFAULT_GYRO_STICK_REDUCTION,
            stick_deadzone_left: DEFAULT_STICK_DEADZONE,
            stick_deadzone_right: DEFAULT_STICK_DEADZONE,
            output_deadzone_left: DEFAULT_OUTPUT_DEADZONE,
            output_deadzone_right: DEFAULT_OUTPUT_DEADZONE,
            use_filtered_imu: DEFAULT_USE_FILTERED_IMU,
            ahrs_beta: DEFAULT_AHRS_BETA,
            hide_physical_controller: DEFAULT_HIDE_PHYSICAL_CONTROLLER,
            home_led_on: DEFAULT_HOME_LED_ON,
            use_incremental_lights: DEFAULT_USE_INCREMENTAL_LIGHTS,
            auto_power_off: DEFAULT_AUTO_POWER_OFF,
            power_off_inactivity: DEFAULT_POWER_OFF_INACTIVITY,
            home_long_power_off: DEFAULT_HOME_LONG_POWER_OFF,
            capture: MappingConfig::Disabled,
            home: MappingConfig::Disabled,
            reset_mouse: MappingConfig::Disabled,
            active_gyro: MappingConfig::Disabled,
            gyro_hold_toggle: DEFAULT_GYRO_HOLD_TOGGLE,
        }
    }
}

/// 配置解析或校验失败的原因。
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigError {
    /// `dsu_listen_address` 不是合法的 `IP:端口`，或端口为 0。
    InvalidDsuListenAddress(String),
    /// `diagnostics_interval_ms` 不是非负整数。
    InvalidDiagnosticsInterval { value: String },
    /// `diagnostics_interval_ms` 超出允许范围。
    DiagnosticsIntervalOutOfRange(u64),
    /// `enable_xbox_output` 不是可识别的布尔值。
    InvalidEnableXboxOutput(String),
    /// `gyro_output_mode`（或旧键 `enable_gyro_mouse`）不是可识别的模式。
    InvalidEnableGyroMouse(String),
    /// A generic boolean option was not parseable.
    InvalidBoolean { key: &'static str, value: String },
    /// `gyro_mouse_sensitivity_x` 不是有效的 `u16` 整数。
    InvalidGyroMouseSensitivity {
        /// 原始文本值。
        value: String,
    },
    /// `gyro_mouse_sensitivity_x` 超出允许范围。
    GyroMouseSensitivityOutOfRange(u16),
    /// `gyro_mouse_sensitivity_y` 不是有效的 `u16` 整数。
    InvalidGyroMouseSensitivityY {
        /// 原始文本值。
        value: String,
    },
    /// `gyro_mouse_sensitivity_y` 超出允许范围。
    GyroMouseSensitivityYOutOfRange(u16),
    /// 体感摇杆灵敏度不是有效数值。
    InvalidGyroStickSensitivity {
        /// 配置键名（`gyro_stick_sensitivity_x` 或 `_y`）。
        key: &'static str,
        /// 原始文本值。
        value: String,
    },
    /// 体感摇杆灵敏度超出允许范围或不是有限数值。
    GyroStickSensitivityOutOfRange {
        /// 配置键名。
        key: &'static str,
        /// 越界数值。
        value: f32,
    },
    /// `gyro_stick_reduction` 不是有效数值。
    InvalidGyroStickReduction {
        /// 原始文本值。
        value: String,
    },
    /// `gyro_stick_reduction` 超出允许范围或不是有限数值。
    GyroStickReductionOutOfRange(f32),
    /// 摇杆死区不是有效的非负整数。
    InvalidStickDeadzone {
        /// 配置键名（`stick_deadzone_left` 或 `_right`）。
        key: &'static str,
        /// 原始文本值。
        value: String,
    },
    /// 摇杆死区超出允许范围。
    StickDeadzoneOutOfRange {
        /// 配置键名。
        key: &'static str,
        /// 越界数值。
        value: u16,
    },
    /// 最终输出死区补偿半径不是有效数值。
    InvalidOutputDeadzone {
        /// 配置键名（`output_deadzone_left` 或 `_right`）。
        key: &'static str,
        /// 原始文本值。
        value: String,
    },
    /// 最终输出死区补偿半径超出允许范围或不是有限数值。
    OutputDeadzoneOutOfRange {
        /// 配置键名。
        key: &'static str,
        /// 越界数值。
        value: f32,
    },
    /// 震动频率配置不是有效的无符号整数。
    InvalidRumbleFrequency {
        /// 配置键名（`low_freq_rumble` 或 `high_freq_rumble`）。
        key: &'static str,
        /// 原始文本值。
        value: String,
    },
    /// 震动频率配置超出允许范围。
    RumbleFrequencyOutOfRange {
        /// 配置键名（`low_freq_rumble` 或 `high_freq_rumble`）。
        key: &'static str,
        /// 越界数值。
        value: u16,
    },
    /// `ahrs_beta` 不是有效的浮点数。
    InvalidAhrsBeta {
        /// 原始文本值。
        value: String,
    },
    /// `ahrs_beta` 超出允许范围。
    AhrsBetaOutOfRange(f32),
    /// `power_off_inactivity` 不是有效的整数。
    InvalidPowerOffInactivity {
        /// 原始文本值。
        value: String,
    },
    /// `power_off_inactivity` 超出允许范围。
    PowerOffInactivityOutOfRange(i32),
    /// 两个特殊按键映射（`capture`/`home`）之一无效。
    InvalidMapping {
        /// 配置键名（[`MAPPING_SOURCE_KEYS`] 之一）。
        source: &'static str,
        /// 具体解析或校验错误。
        error: MappingConfigError,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDsuListenAddress(value) => write!(
                f,
                "DSU 监听地址无效：{value:?}（应为 IP:端口，例如 127.0.0.1:26760，端口不能为 0）"
            ),
            Self::InvalidDiagnosticsInterval { value } => {
                write!(f, "诊断间隔不是有效的非负整数：{value:?}")
            }
            Self::DiagnosticsIntervalOutOfRange(value) => write!(
                f,
                "诊断间隔 {value} ms 超出允许范围 {MIN_DIAGNOSTICS_INTERVAL_MS}..={MAX_DIAGNOSTICS_INTERVAL_MS} ms"
            ),
            Self::InvalidEnableXboxOutput(value) => write!(
                f,
                "enable_xbox_output 不是有效的布尔值：{value:?}（应为 true/false，也接受 1/0、yes/no、on/off）"
            ),
            Self::InvalidEnableGyroMouse(value) => write!(
                f,
                "gyro_output_mode 不是有效的模式：{value:?}（应为 none、mouse、joy_left 或 joy_right；旧键 enable_gyro_mouse 接受 true/false）"
            ),
            Self::InvalidBoolean { key, value } => write!(
                f,
                "{key} 不是有效的布尔值：{value:?}（应为 true/false，也接受 1/0、yes/no、on/off）"
            ),
            Self::InvalidGyroMouseSensitivity { value } => write!(
                f,
                "gyro_mouse_sensitivity_x 不是有效的整数：{value:?}（应为 {MIN_GYRO_MOUSE_SENSITIVITY}..={MAX_GYRO_MOUSE_SENSITIVITY} 之间的整数，单位像素/弧度）"
            ),
            Self::GyroMouseSensitivityOutOfRange(value) => write!(
                f,
                "gyro_mouse_sensitivity_x={value} 超出允许范围 {MIN_GYRO_MOUSE_SENSITIVITY}..={MAX_GYRO_MOUSE_SENSITIVITY} 像素/弧度"
            ),
            Self::InvalidGyroMouseSensitivityY { value } => write!(
                f,
                "gyro_mouse_sensitivity_y 不是有效的整数：{value:?}（应为 {MIN_GYRO_MOUSE_SENSITIVITY}..={MAX_GYRO_MOUSE_SENSITIVITY} 之间的整数，单位像素/弧度）"
            ),
            Self::GyroMouseSensitivityYOutOfRange(value) => write!(
                f,
                "gyro_mouse_sensitivity_y={value} 超出允许范围 {MIN_GYRO_MOUSE_SENSITIVITY}..={MAX_GYRO_MOUSE_SENSITIVITY} 像素/弧度"
            ),
            Self::InvalidGyroStickSensitivity { key, value } => write!(
                f,
                "{key} 不是有效的数值：{value:?}（应为 {MIN_GYRO_STICK_SENSITIVITY}..={MAX_GYRO_STICK_SENSITIVITY} 之间的数值）"
            ),
            Self::GyroStickSensitivityOutOfRange { key, value } => write!(
                f,
                "{key}={value} 超出允许范围 {MIN_GYRO_STICK_SENSITIVITY}..={MAX_GYRO_STICK_SENSITIVITY}"
            ),
            Self::InvalidGyroStickReduction { value } => write!(
                f,
                "gyro_stick_reduction 不是有效的数值：{value:?}（应为 {MIN_GYRO_STICK_REDUCTION}..={MAX_GYRO_STICK_REDUCTION} 之间的小数）"
            ),
            Self::GyroStickReductionOutOfRange(value) => write!(
                f,
                "gyro_stick_reduction={value} 超出允许范围 {MIN_GYRO_STICK_REDUCTION}..={MAX_GYRO_STICK_REDUCTION}"
            ),
            Self::InvalidStickDeadzone { key, value } => write!(
                f,
                "{key} 不是有效的整数：{value:?}（应为 0..={MAX_STICK_DEADZONE} 之间的原始 12 位死区值，0 表示自动使用出厂死区）"
            ),
            Self::StickDeadzoneOutOfRange { key, value } => write!(
                f,
                "{key}={value} 超出允许范围 0..={MAX_STICK_DEADZONE}"
            ),
            Self::InvalidOutputDeadzone { key, value } => write!(
                f,
                "{key} 不是有效的数值：{value:?}（应为 {MIN_OUTPUT_DEADZONE}..={MAX_OUTPUT_DEADZONE} 之间的小数，0 表示关闭）"
            ),
            Self::OutputDeadzoneOutOfRange { key, value } => write!(
                f,
                "{key}={value} 超出允许范围 {MIN_OUTPUT_DEADZONE}..={MAX_OUTPUT_DEADZONE}"
            ),
            Self::InvalidRumbleFrequency { key, value } => write!(
                f,
                "{key} 不是有效的整数：{value:?}（应为 {MIN_RUMBLE_FREQUENCY}..={MAX_RUMBLE_FREQUENCY} 之间的整数，单位 Hz）"
            ),
            Self::RumbleFrequencyOutOfRange { key, value } => write!(
                f,
                "{key}={value} 超出允许范围 {MIN_RUMBLE_FREQUENCY}..={MAX_RUMBLE_FREQUENCY} Hz"
            ),
            Self::InvalidAhrsBeta { value } => write!(
                f,
                "ahrs_beta 不是有效的数值：{value:?}（应为 {MIN_AHRS_BETA}..={MAX_AHRS_BETA} 之间的小数）"
            ),
            Self::AhrsBetaOutOfRange(value) => write!(
                f,
                "ahrs_beta={value} 超出允许范围 {MIN_AHRS_BETA}..={MAX_AHRS_BETA}"
            ),
            Self::InvalidPowerOffInactivity { value } => write!(
                f,
                "power_off_inactivity 不是有效的整数：{value:?}（应为 {MIN_POWER_OFF_INACTIVITY}..={MAX_POWER_OFF_INACTIVITY} 之间的分钟数，-1 表示禁用）"
            ),
            Self::PowerOffInactivityOutOfRange(value) => write!(
                f,
                "power_off_inactivity={value} 超出允许范围 {MIN_POWER_OFF_INACTIVITY}..={MAX_POWER_OFF_INACTIVITY} 分钟"
            ),
            Self::InvalidMapping { source, error } => {
                write!(f, "{source} 映射配置无效：{error}")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// 解析 `key=value` 文本；未出现的键保留默认值。
    ///
    /// 语法层面的噪声（空行、注释、未知键、缺少 `=` 的行）会被忽略，
    /// 但已知键的值不合法或最终校验失败时返回错误。
    pub fn parse(input: &str) -> Result<Self, ConfigError> {
        let mut config = Self::default();
        for raw_line in input.lines() {
            // 容忍 Windows 记事本写入的 UTF-8 BOM。
            let line = raw_line.trim_start_matches('\u{feff}').trim();
            // 支持整行注释和行内注释（值中不包含 `#`）。
            let line = match line.split_once('#') {
                Some((before, _)) => before.trim(),
                None => line,
            };
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                // 缺少 `=` 的行按噪声忽略，保持旧配置或手工编辑的容错性。
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "dsu_listen_address" => {
                    config.dsu_listen_address = value.to_owned();
                }
                "enable_dsu" => {
                    config.enable_dsu =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "enable_dsu",
                            value: value.to_owned(),
                        })?;
                }
                "enable_diagnostics" => {
                    config.enable_diagnostics =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "enable_diagnostics",
                            value: value.to_owned(),
                        })?;
                }
                "enable_detailed_gyro_diagnostics" => {
                    config.enable_detailed_gyro_diagnostics =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "enable_detailed_gyro_diagnostics",
                            value: value.to_owned(),
                        })?;
                }
                "show_log" => {
                    config.show_log =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "show_log",
                            value: value.to_owned(),
                        })?;
                }
                "diagnostics_interval_ms" => {
                    config.diagnostics_interval_ms = value.parse::<u64>().map_err(|_| {
                        ConfigError::InvalidDiagnosticsInterval {
                            value: value.to_owned(),
                        }
                    })?;
                }
                "enable_xbox_output" => {
                    config.enable_xbox_output = parse_bool(value)
                        .ok_or_else(|| ConfigError::InvalidEnableXboxOutput(value.to_owned()))?;
                }
                "enable_rumble" => {
                    config.enable_rumble =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "enable_rumble",
                            value: value.to_owned(),
                        })?;
                }
                "low_freq_rumble" => {
                    config.low_freq_rumble = parse_rumble_frequency("low_freq_rumble", value)?;
                }
                "high_freq_rumble" => {
                    config.high_freq_rumble = parse_rumble_frequency("high_freq_rumble", value)?;
                }
                "swap_ab" => {
                    config.swap_ab =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "swap_ab",
                            value: value.to_owned(),
                        })?;
                }
                "swap_xy" => {
                    config.swap_xy =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "swap_xy",
                            value: value.to_owned(),
                        })?;
                }
                "passive_scan" => {
                    config.passive_scan =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "passive_scan",
                            value: value.to_owned(),
                        })?;
                }
                "start_in_tray" => {
                    config.start_in_tray =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "start_in_tray",
                            value: value.to_owned(),
                        })?;
                }
                "enable_gyro" => {
                    config.enable_gyro = parse_bool_option("enable_gyro", value)?;
                }
                "gyro_output_mode" | "gyro_to_joy_or_mouse" => {
                    config.gyro_output_mode = GyroOutputMode::parse(value)
                        .ok_or_else(|| ConfigError::InvalidEnableGyroMouse(value.to_owned()))?;
                }
                // 兼容旧版布尔键：true 表示体感鼠标，false 表示关闭。
                "enable_gyro_mouse" => {
                    let enabled = parse_bool(value)
                        .ok_or_else(|| ConfigError::InvalidEnableGyroMouse(value.to_owned()))?;
                    config.gyro_output_mode = if enabled {
                        GyroOutputMode::Mouse
                    } else {
                        GyroOutputMode::None
                    };
                }
                // 兼容旧版单一灵敏度配置：同时设定 X/Y 两个方向。
                "gyro_mouse_sensitivity" => {
                    let sensitivity = parse_gyro_mouse_sensitivity_x(value)?;
                    config.gyro_mouse_sensitivity_x = sensitivity;
                    config.gyro_mouse_sensitivity_y = sensitivity;
                }
                "gyro_mouse_sensitivity_x" => {
                    config.gyro_mouse_sensitivity_x = parse_gyro_mouse_sensitivity_x(value)?;
                }
                "gyro_mouse_sensitivity_y" => {
                    config.gyro_mouse_sensitivity_y = value.parse::<u16>().map_err(|_| {
                        ConfigError::InvalidGyroMouseSensitivityY {
                            value: value.to_owned(),
                        }
                    })?;
                }
                "gyro_stick_gain_x" | "gyro_stick_sensitivity_x" => {
                    config.gyro_stick_sensitivity_x = parse_gyro_stick_sensitivity(
                        "gyro_stick_gain_x",
                        value,
                        key == "gyro_stick_sensitivity_x",
                    )?;
                }
                "gyro_stick_gain_y" | "gyro_stick_sensitivity_y" => {
                    config.gyro_stick_sensitivity_y = parse_gyro_stick_sensitivity(
                        "gyro_stick_gain_y",
                        value,
                        key == "gyro_stick_sensitivity_y",
                    )?;
                }
                "gyro_stick_reduction" => {
                    config.gyro_stick_reduction = parse_gyro_stick_reduction(value)?;
                }
                "stick_deadzone_left" => {
                    config.stick_deadzone_left =
                        parse_stick_deadzone("stick_deadzone_left", value)?;
                }
                "stick_deadzone_right" => {
                    config.stick_deadzone_right =
                        parse_stick_deadzone("stick_deadzone_right", value)?;
                }
                "output_deadzone_left" => {
                    config.output_deadzone_left =
                        parse_output_deadzone("output_deadzone_left", value)?;
                }
                "output_deadzone_right" => {
                    config.output_deadzone_right =
                        parse_output_deadzone("output_deadzone_right", value)?;
                }
                "gyro_hold_toggle" => {
                    config.gyro_hold_toggle = parse_bool_option("gyro_hold_toggle", value)?;
                }
                "use_filtered_imu" => {
                    config.use_filtered_imu =
                        parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
                            key: "use_filtered_imu",
                            value: value.to_owned(),
                        })?;
                }
                "ahrs_beta" => {
                    config.ahrs_beta = parse_ahrs_beta(value)?;
                }
                "hide_physical_controller" | "use_hidg" => {
                    config.hide_physical_controller =
                        parse_bool_option("hide_physical_controller", value)?;
                }
                "home_led_on" => {
                    config.home_led_on = parse_bool_option("home_led_on", value)?;
                }
                "use_incremental_lights" => {
                    config.use_incremental_lights =
                        parse_bool_option("use_incremental_lights", value)?;
                }
                "auto_power_off" => {
                    config.auto_power_off = parse_bool_option("auto_power_off", value)?;
                }
                "power_off_inactivity" => {
                    config.power_off_inactivity = parse_power_off_inactivity(value)?;
                }
                "home_long_power_off" => {
                    config.home_long_power_off = parse_bool_option("home_long_power_off", value)?;
                }
                "capture" => config.capture = parse_mapping_value("capture", value)?,
                "home" => config.home = parse_mapping_value("home", value)?,
                "reset_mouse" => config.reset_mouse = parse_mapping_value("reset_mouse", value)?,
                "active_gyro" => config.active_gyro = parse_mapping_value("active_gyro", value)?,
                // 未知键忽略，允许新版本配置文件被旧版本读取。
                _ => {}
            }
        }
        config.validate()?;
        Ok(config)
    }

    /// 校验所有字段是否满足约束；手工构造或修改配置后应调用。
    pub fn validate(&self) -> Result<(), ConfigError> {
        let address_valid = self
            .dsu_listen_address
            .parse::<SocketAddr>()
            .is_ok_and(|address| address.port() != 0);
        if !address_valid {
            return Err(ConfigError::InvalidDsuListenAddress(
                self.dsu_listen_address.clone(),
            ));
        }
        if !(MIN_DIAGNOSTICS_INTERVAL_MS..=MAX_DIAGNOSTICS_INTERVAL_MS)
            .contains(&self.diagnostics_interval_ms)
        {
            return Err(ConfigError::DiagnosticsIntervalOutOfRange(
                self.diagnostics_interval_ms,
            ));
        }
        if !(MIN_GYRO_MOUSE_SENSITIVITY..=MAX_GYRO_MOUSE_SENSITIVITY)
            .contains(&self.gyro_mouse_sensitivity_x)
        {
            return Err(ConfigError::GyroMouseSensitivityOutOfRange(
                self.gyro_mouse_sensitivity_x,
            ));
        }
        if !(MIN_GYRO_MOUSE_SENSITIVITY..=MAX_GYRO_MOUSE_SENSITIVITY)
            .contains(&self.gyro_mouse_sensitivity_y)
        {
            return Err(ConfigError::GyroMouseSensitivityYOutOfRange(
                self.gyro_mouse_sensitivity_y,
            ));
        }
        for (key, sensitivity) in [
            ("gyro_stick_gain_x", self.gyro_stick_sensitivity_x),
            ("gyro_stick_gain_y", self.gyro_stick_sensitivity_y),
        ] {
            if !sensitivity.is_finite()
                || !(MIN_GYRO_STICK_SENSITIVITY..=MAX_GYRO_STICK_SENSITIVITY).contains(&sensitivity)
            {
                return Err(ConfigError::GyroStickSensitivityOutOfRange {
                    key,
                    value: sensitivity,
                });
            }
        }
        if !self.gyro_stick_reduction.is_finite()
            || !(MIN_GYRO_STICK_REDUCTION..=MAX_GYRO_STICK_REDUCTION)
                .contains(&self.gyro_stick_reduction)
        {
            return Err(ConfigError::GyroStickReductionOutOfRange(
                self.gyro_stick_reduction,
            ));
        }
        for (key, deadzone) in [
            ("stick_deadzone_left", self.stick_deadzone_left),
            ("stick_deadzone_right", self.stick_deadzone_right),
        ] {
            if deadzone > MAX_STICK_DEADZONE {
                return Err(ConfigError::StickDeadzoneOutOfRange {
                    key,
                    value: deadzone,
                });
            }
        }
        for (key, deadzone) in [
            ("output_deadzone_left", self.output_deadzone_left),
            ("output_deadzone_right", self.output_deadzone_right),
        ] {
            if !deadzone.is_finite()
                || !(MIN_OUTPUT_DEADZONE..=MAX_OUTPUT_DEADZONE).contains(&deadzone)
            {
                return Err(ConfigError::OutputDeadzoneOutOfRange {
                    key,
                    value: deadzone,
                });
            }
        }
        for (key, frequency) in [
            ("low_freq_rumble", self.low_freq_rumble),
            ("high_freq_rumble", self.high_freq_rumble),
        ] {
            if !(MIN_RUMBLE_FREQUENCY..=MAX_RUMBLE_FREQUENCY).contains(&frequency) {
                return Err(ConfigError::RumbleFrequencyOutOfRange {
                    key,
                    value: frequency,
                });
            }
        }
        if !(MIN_AHRS_BETA..=MAX_AHRS_BETA).contains(&self.ahrs_beta) {
            return Err(ConfigError::AhrsBetaOutOfRange(self.ahrs_beta));
        }
        if !(MIN_POWER_OFF_INACTIVITY..=MAX_POWER_OFF_INACTIVITY)
            .contains(&self.power_off_inactivity)
        {
            return Err(ConfigError::PowerOffInactivityOutOfRange(
                self.power_off_inactivity,
            ));
        }
        for (source, mapping) in [
            ("capture", self.capture),
            ("home", self.home),
            ("reset_mouse", self.reset_mouse),
            ("active_gyro", self.active_gyro),
        ] {
            mapping
                .validate()
                .map_err(|error| ConfigError::InvalidMapping { source, error })?;
        }
        Ok(())
    }

    /// 序列化为规范的 `key=value` 文本（不含注释，每行以 `\n` 结尾）。
    pub fn serialize(&self) -> String {
        self.to_string()
    }

    /// 序列化为带 schema 注释的 UTF-8 文本，适合作为首次生成的配置文件。
    pub fn serialize_documented(&self) -> String {
        format!(
            "\
# BetterJoyR 配置文件（UTF-8，每行 key=value）
# 空行、以 # 开头的注释、行内 # 注释、未知键以及不含 = 的行会被忽略。
# 缺失的键使用默认值；重复键以最后一个合法值为准。

# DSU 手柄/体感数据服务的 UDP 监听地址（原版 MotionServer；IP:端口；IPv6 写作 [::1]:26760；端口不能为 0）
dsu_listen_address={address}
# 是否启用 DSU/Cemuhook UDP 手柄与体感数据服务（原版 MotionServer，默认 true）
enable_dsu={enable_dsu}
# 是否启用周期性诊断（启用后按诊断间隔写入日志；关闭时不执行诊断，默认 false）
enable_diagnostics={enable_diagnostics}
# 是否逐份手柄报告写入高详细度体感 CSV（独立于周期诊断；默认 false）
enable_detailed_gyro_diagnostics={enable_detailed_gyro_diagnostics}
# 是否显示主界面的日志框（默认 true；关闭时隐藏日志框）
show_log={show_log}
# 诊断日志输出间隔（毫秒，范围 {min}..={max}）
diagnostics_interval_ms={interval}
# 是否启用虚拟 Xbox 360 手柄输出（原版 ShowAsXInput，true/false，也接受 1/0、yes/no、on/off）
enable_xbox_output={xbox}
# 是否把虚拟 Xbox 手柄的震动反馈转交给实体手柄（原版 EnableRumble，默认 true）
enable_rumble={enable_rumble}
# HD 震动低频（Hz，原版 LowFreqRumble，范围 {rumble_min}..={rumble_max}，默认 {rumble_low_default}）
low_freq_rumble={low_freq_rumble}
# HD 震动高频（Hz，原版 HighFreqRumble，范围 {rumble_min}..={rumble_max}，默认 {rumble_high_default}）
high_freq_rumble={high_freq_rumble}
# 是否交换虚拟 Xbox 手柄的 A/B（原版 SwapAB，默认 false）
swap_ab={swap_ab}
# 是否交换虚拟 Xbox 手柄的 X/Y（原版 SwapXY，默认 false）
swap_xy={swap_xy}
# 是否自动发现新连接的手柄（通过系统设备通知，不轮询 HID）
passive_scan={passive_scan}
# 是否启动时最小化到托盘
start_in_tray={start_in_tray}
# 是否启用体感输出（总开关；关闭后不输出体感鼠标或体感摇杆，默认 true）
enable_gyro={enable_gyro}
# 体感输出模式（原版 GyroToJoyOrMouse：none/mouse/joy_left/joy_right，默认 joy_right 右摇杆）
gyro_output_mode={gyro_mode}
# 体感鼠标 X 灵敏度（像素/弧度，范围 {gyro_min}..={gyro_max}，默认 {gyro_default_x}）
gyro_mouse_sensitivity_x={gyro_sensitivity_x}
# 体感鼠标 Y 灵敏度（像素/弧度，范围 {gyro_min}..={gyro_max}，默认 {gyro_default_y}）
gyro_mouse_sensitivity_y={gyro_sensitivity_y}
# 体感摇杆 X/Y 倍率（角速度 rad/s × 倍率；默认 0.2/0.05；范围 -5 到 5；负值反转）
gyro_stick_gain_x={gyro_stick_sensitivity_x}
gyro_stick_gain_y={gyro_stick_sensitivity_y}
# 体感摇杆物理范围缩减系数（原版 GyroStickReduction，范围 {stick_reduction_min}..={stick_reduction_max}，默认 {stick_reduction_default}）
gyro_stick_reduction={gyro_stick_reduction}
# 物理摇杆径向死区覆盖（原始 12 位坐标，范围 0..={stick_deadzone_max}；0=自动使用手柄出厂死区，缺省回退 200）
stick_deadzone_left={stick_deadzone_left}
stick_deadzone_right={stick_deadzone_right}
# 虚拟 Xbox 最终输出径向死区补偿（0=关闭；范围 {output_deadzone_min}..={output_deadzone_max}；按游戏右/左摇杆死区半径填写，如 0.20）
output_deadzone_left={output_deadzone_left}
output_deadzone_right={output_deadzone_right}
# 体感输出是否使用融合姿态（原版 UseFilteredIMU，false 时直接使用原始角速度；默认 true）
use_filtered_imu={use_filtered_imu}
# Madgwick AHRS beta（原版 AHRS_beta，范围 {beta_min}..={beta_max}，默认 {beta_default}）
ahrs_beta={ahrs_beta}
# 是否连接后自动通过 HidHide 屏蔽实体手柄，只保留虚拟 Xbox 手柄（原版 UseHIDG，默认 false；驱动由安装包内置，无需运行时 UAC）
hide_physical_controller={hide_physical_controller}
# 是否常亮 HOME LED（原版 HomeLEDOn，默认 true）
home_led_on={home_led_on}
# 是否使用递增玩家指示灯（原版 UseIncrementalLights，默认 true）
use_incremental_lights={use_incremental_lights}
# 是否在主程序退出时自动关闭手柄（原版 AutoPowerOff，默认 false）
auto_power_off={auto_power_off}
# 无操作自动关机超时（分钟，原版 PowerOffInactivity，-1 表示禁用）
power_off_inactivity={power_off_inactivity}
# 是否长按 HOME/Capture 两秒关机（原版 HomeLongPowerOff，默认 true）
home_long_power_off={home_long_power_off}
# 特殊按键映射（配置键：capture、home；默认全部禁用）
# 取值：0 或 disabled 表示禁用；key_<u16 十进制虚拟键码>；mse_<0..=5 WindowsInput ButtonCode>；joy_<0..=31 目标位索引>
# 键码按原始数值保存，不做旧版 KeyCode 到 Win32 VK 的转换
capture={capture}
home={home}
# 体感鼠标重新居中触发（格式同上；默认未配置 0 表示关闭）
reset_mouse={reset_mouse}
# 激活体感触发（格式同上；默认未配置 0 表示始终激活，仍受 enable_gyro 总开关控制）
active_gyro={active_gyro}
# 体感激活方式（true=按住激活，false=按一下切换；active_gyro 未配置时始终激活）
gyro_hold_toggle={gyro_hold_toggle}
",
            address = self.dsu_listen_address,
            enable_dsu = self.enable_dsu,
            enable_diagnostics = self.enable_diagnostics,
            enable_detailed_gyro_diagnostics = self.enable_detailed_gyro_diagnostics,
            show_log = self.show_log,
            min = MIN_DIAGNOSTICS_INTERVAL_MS,
            max = MAX_DIAGNOSTICS_INTERVAL_MS,
            interval = self.diagnostics_interval_ms,
            xbox = self.enable_xbox_output,
            enable_rumble = self.enable_rumble,
            rumble_min = MIN_RUMBLE_FREQUENCY,
            rumble_max = MAX_RUMBLE_FREQUENCY,
            rumble_low_default = DEFAULT_LOW_FREQ_RUMBLE,
            rumble_high_default = DEFAULT_HIGH_FREQ_RUMBLE,
            low_freq_rumble = self.low_freq_rumble,
            high_freq_rumble = self.high_freq_rumble,
            swap_ab = self.swap_ab,
            swap_xy = self.swap_xy,
            passive_scan = self.passive_scan,
            start_in_tray = self.start_in_tray,
            enable_gyro = self.enable_gyro,
            gyro_mode = self.gyro_output_mode.serialize(),
            gyro_min = MIN_GYRO_MOUSE_SENSITIVITY,
            gyro_max = MAX_GYRO_MOUSE_SENSITIVITY,
            gyro_default_x = DEFAULT_GYRO_MOUSE_SENSITIVITY_X,
            gyro_default_y = DEFAULT_GYRO_MOUSE_SENSITIVITY_Y,
            gyro_sensitivity_x = self.gyro_mouse_sensitivity_x,
            gyro_sensitivity_y = self.gyro_mouse_sensitivity_y,
            gyro_stick_sensitivity_x = self.gyro_stick_sensitivity_x,
            gyro_stick_sensitivity_y = self.gyro_stick_sensitivity_y,
            gyro_stick_reduction = self.gyro_stick_reduction,
            stick_deadzone_max = MAX_STICK_DEADZONE,
            stick_deadzone_left = self.stick_deadzone_left,
            stick_deadzone_right = self.stick_deadzone_right,
            output_deadzone_min = MIN_OUTPUT_DEADZONE,
            output_deadzone_max = MAX_OUTPUT_DEADZONE,
            output_deadzone_left = self.output_deadzone_left,
            output_deadzone_right = self.output_deadzone_right,
            stick_reduction_min = MIN_GYRO_STICK_REDUCTION,
            stick_reduction_max = MAX_GYRO_STICK_REDUCTION,
            stick_reduction_default = DEFAULT_GYRO_STICK_REDUCTION,
            use_filtered_imu = self.use_filtered_imu,
            beta_min = MIN_AHRS_BETA,
            beta_max = MAX_AHRS_BETA,
            beta_default = DEFAULT_AHRS_BETA,
            ahrs_beta = self.ahrs_beta,
            hide_physical_controller = self.hide_physical_controller,
            home_led_on = self.home_led_on,
            use_incremental_lights = self.use_incremental_lights,
            auto_power_off = self.auto_power_off,
            power_off_inactivity = self.power_off_inactivity,
            home_long_power_off = self.home_long_power_off,
            capture = self.capture.serialize(),
            home = self.home.serialize(),
            reset_mouse = self.reset_mouse.serialize(),
            active_gyro = self.active_gyro.serialize(),
            gyro_hold_toggle = self.gyro_hold_toggle,
        )
    }
}

impl FromStr for Config {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "dsu_listen_address={}", self.dsu_listen_address)?;
        writeln!(f, "enable_dsu={}", self.enable_dsu)?;
        writeln!(f, "enable_diagnostics={}", self.enable_diagnostics)?;
        writeln!(
            f,
            "enable_detailed_gyro_diagnostics={}",
            self.enable_detailed_gyro_diagnostics
        )?;
        writeln!(f, "show_log={}", self.show_log)?;
        writeln!(
            f,
            "diagnostics_interval_ms={}",
            self.diagnostics_interval_ms
        )?;
        writeln!(f, "enable_xbox_output={}", self.enable_xbox_output)?;
        writeln!(f, "enable_rumble={}", self.enable_rumble)?;
        writeln!(f, "low_freq_rumble={}", self.low_freq_rumble)?;
        writeln!(f, "high_freq_rumble={}", self.high_freq_rumble)?;
        writeln!(f, "swap_ab={}", self.swap_ab)?;
        writeln!(f, "swap_xy={}", self.swap_xy)?;
        writeln!(f, "passive_scan={}", self.passive_scan)?;
        writeln!(f, "start_in_tray={}", self.start_in_tray)?;
        writeln!(f, "enable_gyro={}", self.enable_gyro)?;
        writeln!(f, "gyro_output_mode={}", self.gyro_output_mode.serialize())?;
        writeln!(
            f,
            "gyro_mouse_sensitivity_x={}",
            self.gyro_mouse_sensitivity_x
        )?;
        writeln!(
            f,
            "gyro_mouse_sensitivity_y={}",
            self.gyro_mouse_sensitivity_y
        )?;
        writeln!(f, "gyro_stick_gain_x={}", self.gyro_stick_sensitivity_x)?;
        writeln!(f, "gyro_stick_gain_y={}", self.gyro_stick_sensitivity_y)?;
        writeln!(f, "gyro_stick_reduction={}", self.gyro_stick_reduction)?;
        writeln!(f, "stick_deadzone_left={}", self.stick_deadzone_left)?;
        writeln!(f, "stick_deadzone_right={}", self.stick_deadzone_right)?;
        writeln!(f, "output_deadzone_left={}", self.output_deadzone_left)?;
        writeln!(f, "output_deadzone_right={}", self.output_deadzone_right)?;
        writeln!(f, "use_filtered_imu={}", self.use_filtered_imu)?;
        writeln!(f, "ahrs_beta={}", self.ahrs_beta)?;
        writeln!(
            f,
            "hide_physical_controller={}",
            self.hide_physical_controller
        )?;
        writeln!(f, "home_led_on={}", self.home_led_on)?;
        writeln!(f, "use_incremental_lights={}", self.use_incremental_lights)?;
        writeln!(f, "auto_power_off={}", self.auto_power_off)?;
        writeln!(f, "power_off_inactivity={}", self.power_off_inactivity)?;
        writeln!(f, "home_long_power_off={}", self.home_long_power_off)?;
        writeln!(f, "capture={}", self.capture.serialize())?;
        writeln!(f, "home={}", self.home.serialize())?;
        writeln!(f, "reset_mouse={}", self.reset_mouse.serialize())?;
        writeln!(f, "active_gyro={}", self.active_gyro.serialize())?;
        writeln!(f, "gyro_hold_toggle={}", self.gyro_hold_toggle)
    }
}

fn parse_gyro_mouse_sensitivity_x(value: &str) -> Result<u16, ConfigError> {
    let sensitivity =
        value
            .parse::<u16>()
            .map_err(|_| ConfigError::InvalidGyroMouseSensitivity {
                value: value.to_owned(),
            })?;
    if !(MIN_GYRO_MOUSE_SENSITIVITY..=MAX_GYRO_MOUSE_SENSITIVITY).contains(&sensitivity) {
        return Err(ConfigError::GyroMouseSensitivityOutOfRange(sensitivity));
    }
    Ok(sensitivity)
}

fn parse_bool_option(key: &'static str, value: &str) -> Result<bool, ConfigError> {
    parse_bool(value).ok_or_else(|| ConfigError::InvalidBoolean {
        key,
        value: value.to_owned(),
    })
}

fn parse_power_off_inactivity(value: &str) -> Result<i32, ConfigError> {
    let minutes = value
        .parse::<i32>()
        .map_err(|_| ConfigError::InvalidPowerOffInactivity {
            value: value.to_owned(),
        })?;
    if !(MIN_POWER_OFF_INACTIVITY..=MAX_POWER_OFF_INACTIVITY).contains(&minutes) {
        return Err(ConfigError::PowerOffInactivityOutOfRange(minutes));
    }
    Ok(minutes)
}

fn parse_gyro_stick_sensitivity(
    key: &'static str,
    value: &str,
    legacy: bool,
) -> Result<f32, ConfigError> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| ConfigError::InvalidGyroStickSensitivity {
            key,
            value: value.to_owned(),
        })?;
    let parsed = if legacy { parsed / 200.0 } else { parsed };
    if !parsed.is_finite()
        || !(MIN_GYRO_STICK_SENSITIVITY..=MAX_GYRO_STICK_SENSITIVITY).contains(&parsed)
    {
        return Err(ConfigError::GyroStickSensitivityOutOfRange { key, value: parsed });
    }
    Ok(parsed)
}

fn parse_gyro_stick_reduction(value: &str) -> Result<f32, ConfigError> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| ConfigError::InvalidGyroStickReduction {
            value: value.to_owned(),
        })?;
    if !parsed.is_finite()
        || !(MIN_GYRO_STICK_REDUCTION..=MAX_GYRO_STICK_REDUCTION).contains(&parsed)
    {
        return Err(ConfigError::GyroStickReductionOutOfRange(parsed));
    }
    Ok(parsed)
}

fn parse_stick_deadzone(key: &'static str, value: &str) -> Result<u16, ConfigError> {
    let parsed = value
        .parse::<u16>()
        .map_err(|_| ConfigError::InvalidStickDeadzone {
            key,
            value: value.to_owned(),
        })?;
    if parsed > MAX_STICK_DEADZONE {
        return Err(ConfigError::StickDeadzoneOutOfRange { key, value: parsed });
    }
    Ok(parsed)
}

fn parse_output_deadzone(key: &'static str, value: &str) -> Result<f32, ConfigError> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| ConfigError::InvalidOutputDeadzone {
            key,
            value: value.to_owned(),
        })?;
    if !parsed.is_finite() || !(MIN_OUTPUT_DEADZONE..=MAX_OUTPUT_DEADZONE).contains(&parsed) {
        return Err(ConfigError::OutputDeadzoneOutOfRange { key, value: parsed });
    }
    Ok(parsed)
}

fn parse_rumble_frequency(key: &'static str, value: &str) -> Result<u16, ConfigError> {
    let frequency = value
        .parse::<u16>()
        .map_err(|_| ConfigError::InvalidRumbleFrequency {
            key,
            value: value.to_owned(),
        })?;
    if !(MIN_RUMBLE_FREQUENCY..=MAX_RUMBLE_FREQUENCY).contains(&frequency) {
        return Err(ConfigError::RumbleFrequencyOutOfRange {
            key,
            value: frequency,
        });
    }
    Ok(frequency)
}

fn parse_ahrs_beta(value: &str) -> Result<f32, ConfigError> {
    let beta = value
        .parse::<f32>()
        .map_err(|_| ConfigError::InvalidAhrsBeta {
            value: value.to_owned(),
        })?;
    if !beta.is_finite() || !(MIN_AHRS_BETA..=MAX_AHRS_BETA).contains(&beta) {
        return Err(ConfigError::AhrsBetaOutOfRange(beta));
    }
    Ok(beta)
}

fn parse_mapping_value(source: &'static str, value: &str) -> Result<MappingConfig, ConfigError> {
    MappingConfig::parse(value).map_err(|error| ConfigError::InvalidMapping { source, error })
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let config = Config::default();
        assert_eq!(config.dsu_listen_address, "127.0.0.1:26760");
        assert_eq!(config.diagnostics_interval_ms, 2_000);
        assert!(config.enable_xbox_output);
        assert_eq!(config.gyro_output_mode, GyroOutputMode::RightStick);
        assert_eq!(config.gyro_mouse_sensitivity_x, 1200);
        assert_eq!(
            config.gyro_mouse_sensitivity_x,
            DEFAULT_GYRO_MOUSE_SENSITIVITY_X
        );
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn parse_empty_or_noise_only_returns_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
        assert_eq!(
            Config::parse("\n# comment\nunknown_key=1\nno equals sign\n=orphan\n").unwrap(),
            Config::default()
        );
    }

    #[test]
    fn parse_full_config() {
        let text = "\
dsu_listen_address=0.0.0.0:12345
diagnostics_interval_ms=250
enable_xbox_output=false
gyro_output_mode=mouse
gyro_mouse_sensitivity_x=1200
";
        let config: Config = text.parse().unwrap();
        assert_eq!(config.dsu_listen_address, "0.0.0.0:12345");
        assert_eq!(config.diagnostics_interval_ms, 250);
        assert!(!config.enable_xbox_output);
        assert_eq!(config.gyro_output_mode, GyroOutputMode::Mouse);
        assert_eq!(config.gyro_mouse_sensitivity_x, 1200);
    }

    #[test]
    fn parse_tolerates_bom_crlf_whitespace_comments_and_unknown_keys() {
        let text = "\u{feff}# 配置\r\n\
\r\n\
  dsu_listen_address = 0.0.0.0:12345 # 监听所有网卡\r\n\
future_option = whatever\r\n\
diagnostics_interval_ms=1000\r\n\
diagnostics_interval_ms = 1500\r\n\
enable_xbox_output= YES \r\n\
gyro_output_mode = mouse\r\n\
gyro_mouse_sensitivity_x=1000\r\n\
gyro_mouse_sensitivity_x = 800 # 覆盖前值\r\n\
garbage line without separator\r\n";
        let config = Config::parse(text).unwrap();
        assert_eq!(config.dsu_listen_address, "0.0.0.0:12345");
        assert_eq!(config.diagnostics_interval_ms, 1_500);
        assert!(config.enable_xbox_output);
        assert_eq!(config.gyro_output_mode, GyroOutputMode::Mouse);
        assert_eq!(config.gyro_mouse_sensitivity_x, 800);
    }

    #[test]
    fn parse_accepts_boolean_spellings_case_insensitively() {
        for truthy in ["true", "TRUE", "True", "1", "yes", "YES", "on", "On"] {
            let config = Config::parse(&format!("enable_xbox_output={truthy}")).unwrap();
            assert!(config.enable_xbox_output, "{truthy}");
        }
        for falsy in ["false", "FALSE", "0", "no", "No", "off", "OFF"] {
            let config = Config::parse(&format!("enable_xbox_output={falsy}")).unwrap();
            assert!(!config.enable_xbox_output, "{falsy}");
        }
    }

    #[test]
    fn parse_rejects_invalid_boolean() {
        for bad in ["", "maybe", "2", "enabled"] {
            let error = Config::parse(&format!("enable_xbox_output={bad}")).unwrap_err();
            assert_eq!(error, ConfigError::InvalidEnableXboxOutput(bad.to_owned()));
        }
    }

    #[test]
    fn gyro_mouse_sensitivity_x_defaults_when_missing() {
        let config = Config::parse("enable_xbox_output=false\n").unwrap();
        assert_eq!(
            config.gyro_mouse_sensitivity_x,
            DEFAULT_GYRO_MOUSE_SENSITIVITY_X
        );
        assert_eq!(
            config.gyro_mouse_sensitivity_x, 1200,
            "默认灵敏度应为 1200 px/rad"
        );
        assert_eq!(
            config,
            Config {
                enable_xbox_output: false,
                ..Config::default()
            }
        );
    }

    #[test]
    fn parse_gyro_mouse_sensitivity_x_accepts_bounds_and_whitespace() {
        for (text, expected) in [
            ("gyro_mouse_sensitivity_x=50", 50),
            ("gyro_mouse_sensitivity_x = 500 ", 500),
            ("  gyro_mouse_sensitivity_x = 2000 # 上限", 2000),
            ("gyro_mouse_sensitivity_x = +750", 750),
        ] {
            let config = Config::parse(text).unwrap();
            assert_eq!(config.gyro_mouse_sensitivity_x, expected, "input {text:?}");
        }
        assert_eq!(MIN_GYRO_MOUSE_SENSITIVITY, 50);
        assert_eq!(MAX_GYRO_MOUSE_SENSITIVITY, 2000);
    }

    #[test]
    fn parse_rejects_non_numeric_gyro_mouse_sensitivity_x() {
        for bad in [
            "",
            "abc",
            "-5",
            "1.5",
            "500px",
            "65536",
            "99999999999999999999",
        ] {
            let error = Config::parse(&format!("gyro_mouse_sensitivity_x={bad}")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidGyroMouseSensitivity {
                    value: bad.to_owned()
                },
                "{bad:?}"
            );
            let message = error.to_string();
            assert!(message.contains("gyro_mouse_sensitivity_x"), "{message}");
            assert!(message.contains(&format!("{bad:?}")), "{message}");
            assert!(message.contains("50"), "{message}");
            assert!(message.contains("2000"), "{message}");
        }
    }

    #[test]
    fn gyro_mouse_sensitivity_x_bounds_are_enforced() {
        assert_eq!(
            Config::parse(&format!(
                "gyro_mouse_sensitivity_x={MIN_GYRO_MOUSE_SENSITIVITY}"
            ))
            .unwrap()
            .gyro_mouse_sensitivity_x,
            MIN_GYRO_MOUSE_SENSITIVITY
        );
        assert_eq!(
            Config::parse(&format!(
                "gyro_mouse_sensitivity_x={MAX_GYRO_MOUSE_SENSITIVITY}"
            ))
            .unwrap()
            .gyro_mouse_sensitivity_x,
            MAX_GYRO_MOUSE_SENSITIVITY
        );

        for bad in [
            0_u16,
            MIN_GYRO_MOUSE_SENSITIVITY - 1,
            MAX_GYRO_MOUSE_SENSITIVITY + 1,
            65535,
        ] {
            let error = Config::parse(&format!("gyro_mouse_sensitivity_x={bad}")).unwrap_err();
            assert_eq!(error, ConfigError::GyroMouseSensitivityOutOfRange(bad));
            let message = error.to_string();
            assert!(message.contains("gyro_mouse_sensitivity_x"), "{message}");
            assert!(message.contains(&bad.to_string()), "{message}");
            assert!(message.contains("50"), "{message}");
            assert!(message.contains("2000"), "{message}");
        }
    }

    #[test]
    fn gyro_mouse_sensitivity_x_serialize_is_canonical_and_round_trips() {
        let default = Config::default();
        assert!(default
            .serialize()
            .lines()
            .any(|line| line == "gyro_mouse_sensitivity_x=1200"));
        assert!(default
            .serialize_documented()
            .lines()
            .any(|line| line == "gyro_mouse_sensitivity_x=1200"));

        let mut tuned = default.clone();
        tuned.gyro_mouse_sensitivity_x = 1250;
        let serialized = tuned.serialize();
        assert!(serialized
            .lines()
            .any(|line| line == "gyro_mouse_sensitivity_x=1250"));
        assert_eq!(Config::parse(&serialized).unwrap(), tuned);
        let documented = tuned.serialize_documented();
        assert!(documented
            .lines()
            .any(|line| line == "gyro_mouse_sensitivity_x=1250"));
        assert_eq!(Config::parse(&documented).unwrap(), tuned);
    }

    #[test]
    fn gyro_output_mode_defaults_to_right_stick_when_missing() {
        let config = Config::parse("enable_xbox_output=false\n").unwrap();
        assert_eq!(config.gyro_output_mode, GyroOutputMode::RightStick);
        assert_eq!(
            config,
            Config {
                enable_xbox_output: false,
                ..Config::default()
            }
        );
    }

    #[test]
    fn parse_gyro_output_mode_accepts_all_modes_and_aliases() {
        for (text, expected) in [
            ("none", GyroOutputMode::None),
            ("false", GyroOutputMode::None),
            ("False", GyroOutputMode::None),
            ("mouse", GyroOutputMode::Mouse),
            ("true", GyroOutputMode::Mouse),
            ("on", GyroOutputMode::Mouse),
            ("joy_left", GyroOutputMode::LeftStick),
            ("left", GyroOutputMode::LeftStick),
            ("joy_right", GyroOutputMode::RightStick),
            ("right", GyroOutputMode::RightStick),
            (" joy_right ", GyroOutputMode::RightStick),
        ] {
            let config = Config::parse(&format!("gyro_output_mode={text}")).unwrap();
            assert_eq!(config.gyro_output_mode, expected, "input {text:?}");
            let legacy = Config::parse(&format!("gyro_to_joy_or_mouse={text}")).unwrap();
            assert_eq!(legacy.gyro_output_mode, expected, "alias {text:?}");
        }
        let legacy_bool = Config::parse("enable_gyro_mouse=true").unwrap();
        assert_eq!(legacy_bool.gyro_output_mode, GyroOutputMode::Mouse);
        let legacy_off = Config::parse("enable_gyro_mouse=false").unwrap();
        assert_eq!(legacy_off.gyro_output_mode, GyroOutputMode::None);
    }

    #[test]
    fn parse_rejects_invalid_gyro_output_mode_values() {
        for bad in ["", "maybe", "2", "enabled", "joy"] {
            let error = Config::parse(&format!("gyro_output_mode={bad}")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidEnableGyroMouse(bad.to_owned()),
                "{bad:?}"
            );
            let message = error.to_string();
            assert!(message.contains("gyro_output_mode"), "{message}");
            assert!(message.contains(&format!("{bad:?}")), "{message}");
            assert!(message.contains("joy_right"), "{message}");
        }
        let error = Config::parse("enable_gyro_mouse=maybe").unwrap_err();
        assert_eq!(
            error,
            ConfigError::InvalidEnableGyroMouse("maybe".to_owned())
        );
    }

    #[test]
    fn gyro_output_mode_serialize_and_round_trip() {
        let default = Config::default();
        assert!(default
            .serialize()
            .lines()
            .any(|line| line == "gyro_output_mode=joy_right"));
        assert!(default
            .serialize_documented()
            .lines()
            .any(|line| line == "gyro_output_mode=joy_right"));

        for mode in [
            GyroOutputMode::None,
            GyroOutputMode::Mouse,
            GyroOutputMode::LeftStick,
            GyroOutputMode::RightStick,
        ] {
            let mut tuned = default.clone();
            tuned.gyro_output_mode = mode;
            let expected = format!("gyro_output_mode={}", mode.serialize());
            let serialized = tuned.serialize();
            assert!(serialized.lines().any(|line| line == expected));
            assert_eq!(Config::parse(&serialized).unwrap(), tuned);
            assert_eq!(Config::parse(&tuned.serialize_documented()).unwrap(), tuned);
        }
    }

    #[test]
    fn parse_accepts_ipv4_and_ipv6_listen_addresses() {
        for address in ["127.0.0.1:26760", "0.0.0.0:26760", "[::1]:26760"] {
            let config = Config::parse(&format!("dsu_listen_address={address}")).unwrap();
            assert_eq!(config.dsu_listen_address, address);
        }
    }

    #[test]
    fn parse_rejects_invalid_addresses() {
        for bad in [
            "",
            "127.0.0.1",
            "127.0.0.1:0",
            "[::1]:0",
            "localhost:26760",
            "127.0.0.1:notaport",
        ] {
            let error = Config::parse(&format!("dsu_listen_address={bad}")).unwrap_err();
            assert!(
                matches!(error, ConfigError::InvalidDsuListenAddress(ref value) if value == bad.trim()),
                "unexpected error for {bad:?}: {error:?}"
            );
        }
    }

    #[test]
    fn parse_rejects_non_numeric_interval() {
        for bad in ["", "abc", "-5", "1.5", "12ms", "99999999999999999999999999"] {
            let error = Config::parse(&format!("diagnostics_interval_ms={bad}")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidDiagnosticsInterval {
                    value: bad.to_owned()
                }
            );
        }
    }

    #[test]
    fn interval_bounds_are_enforced() {
        assert_eq!(
            Config::parse(&format!(
                "diagnostics_interval_ms={MIN_DIAGNOSTICS_INTERVAL_MS}"
            ))
            .unwrap()
            .diagnostics_interval_ms,
            MIN_DIAGNOSTICS_INTERVAL_MS
        );
        assert_eq!(
            Config::parse(&format!(
                "diagnostics_interval_ms={MAX_DIAGNOSTICS_INTERVAL_MS}"
            ))
            .unwrap()
            .diagnostics_interval_ms,
            MAX_DIAGNOSTICS_INTERVAL_MS
        );

        for bad in [
            0,
            MIN_DIAGNOSTICS_INTERVAL_MS - 1,
            MAX_DIAGNOSTICS_INTERVAL_MS + 1,
        ] {
            let error = Config::parse(&format!("diagnostics_interval_ms={bad}")).unwrap_err();
            assert_eq!(error, ConfigError::DiagnosticsIntervalOutOfRange(bad));
        }
    }

    #[test]
    fn validate_checks_manually_constructed_config() {
        let valid = Config {
            dsu_listen_address: "0.0.0.0:26760".to_owned(),
            diagnostics_interval_ms: 500,
            enable_xbox_output: false,
            gyro_output_mode: GyroOutputMode::None,
            gyro_mouse_sensitivity_x: 500,
            ..Config::default()
        };
        assert_eq!(valid.validate(), Ok(()));

        let mut bad_address = valid.clone();
        bad_address.dsu_listen_address = "127.0.0.1:0".to_owned();
        assert_eq!(
            bad_address.validate(),
            Err(ConfigError::InvalidDsuListenAddress(
                "127.0.0.1:0".to_owned()
            ))
        );

        let mut bad_interval = valid.clone();
        bad_interval.diagnostics_interval_ms = 0;
        assert_eq!(
            bad_interval.validate(),
            Err(ConfigError::DiagnosticsIntervalOutOfRange(0))
        );

        for sensitivity in [
            0_u16,
            MIN_GYRO_MOUSE_SENSITIVITY - 1,
            MAX_GYRO_MOUSE_SENSITIVITY + 1,
        ] {
            let mut bad_sensitivity = valid.clone();
            bad_sensitivity.gyro_mouse_sensitivity_x = sensitivity;
            assert_eq!(
                bad_sensitivity.validate(),
                Err(ConfigError::GyroMouseSensitivityOutOfRange(sensitivity))
            );
        }
    }

    #[test]
    fn diagnostics_switch_defaults_off_and_parses() {
        assert!(!Config::default().enable_diagnostics);
        assert!(!Config::default().enable_detailed_gyro_diagnostics);
        assert!(
            Config::parse("enable_diagnostics=true")
                .unwrap()
                .enable_diagnostics
        );
        assert!(
            !Config::parse("enable_diagnostics=false")
                .unwrap()
                .enable_diagnostics
        );
        assert!(Config::parse("enable_diagnostics=maybe").is_err());
        assert!(
            Config::parse("enable_detailed_gyro_diagnostics=true")
                .unwrap()
                .enable_detailed_gyro_diagnostics
        );
        assert!(
            !Config::parse("enable_diagnostics=false\nenable_detailed_gyro_diagnostics=true")
                .unwrap()
                .enable_diagnostics
        );
        assert!(Config::parse("enable_detailed_gyro_diagnostics=maybe").is_err());
        assert!(Config::default().show_log);
        assert!(!Config::parse("show_log=false").unwrap().show_log);
        assert!(Config::parse("show_log=true").unwrap().show_log);
        assert!(Config::parse("show_log=maybe").is_err());
    }

    #[test]
    fn serialize_is_plain_key_value_and_round_trips() {
        let config = Config {
            dsu_listen_address: "192.168.1.20:26761".to_owned(),
            diagnostics_interval_ms: 750,
            enable_xbox_output: false,
            passive_scan: false,
            start_in_tray: true,
            gyro_output_mode: GyroOutputMode::Mouse,
            gyro_mouse_sensitivity_x: 900,
            capture: MappingConfig::Key(44),
            home: MappingConfig::Mouse(1),
            ..Config::default()
        };
        let text = config.serialize();
        assert_eq!(
            text,
            "dsu_listen_address=192.168.1.20:26761\n\
enable_dsu=true\n\
enable_diagnostics=false\n\
enable_detailed_gyro_diagnostics=false\n\
show_log=true\n\
diagnostics_interval_ms=750\n\
enable_xbox_output=false\n\
enable_rumble=true\n\
low_freq_rumble=40\n\
high_freq_rumble=120\n\
swap_ab=false\n\
swap_xy=false\n\
passive_scan=false\n\
start_in_tray=true\n\
enable_gyro=true\n\
gyro_output_mode=mouse\n\
gyro_mouse_sensitivity_x=900\n\
gyro_mouse_sensitivity_y=800\n\
gyro_stick_gain_x=0.2\n\
gyro_stick_gain_y=0.05\n\
gyro_stick_reduction=1.5\n\
stick_deadzone_left=0\n\
stick_deadzone_right=0\n\
output_deadzone_left=0\n\
output_deadzone_right=0\n\
use_filtered_imu=true\n\
ahrs_beta=0.05\n\
hide_physical_controller=false\n\
home_led_on=true\n\
use_incremental_lights=true\n\
auto_power_off=false\n\
power_off_inactivity=-1\n\
home_long_power_off=true\n\
capture=key_44\n\
home=mse_1\n\
reset_mouse=0\n\
active_gyro=0\n\
gyro_hold_toggle=true\n"
        );
        assert_eq!(Config::parse(&text).unwrap(), config);
        assert_eq!(text, config.to_string());
    }

    #[test]
    fn serialize_documented_contains_schema_comments_and_round_trips() {
        let config = Config {
            dsu_listen_address: "[::1]:26760".to_owned(),
            enable_diagnostics: true,
            diagnostics_interval_ms: 3_000,
            enable_xbox_output: true,
            gyro_output_mode: GyroOutputMode::RightStick,
            gyro_mouse_sensitivity_x: 1500,
            capture: MappingConfig::Key(91),
            home: MappingConfig::Mouse(2),
            ..Config::default()
        };
        let text = config.serialize_documented();
        for key in [
            "dsu_listen_address=",
            "enable_dsu=",
            "enable_diagnostics=",
            "enable_detailed_gyro_diagnostics=",
            "show_log=",
            "diagnostics_interval_ms=",
            "enable_xbox_output=",
            "enable_rumble=",
            "low_freq_rumble=",
            "high_freq_rumble=",
            "swap_ab=",
            "swap_xy=",
            "passive_scan=",
            "start_in_tray=",
            "enable_gyro=",
            "gyro_output_mode=",
            "gyro_mouse_sensitivity_x=",
            "stick_deadzone_left=",
            "stick_deadzone_right=",
            "output_deadzone_left=",
            "output_deadzone_right=",
            "gyro_hold_toggle=",
            "use_filtered_imu=",
            "ahrs_beta=",
            "capture=",
            "home=",
        ] {
            assert!(text.contains(key), "missing {key}");
        }
        assert!(text.lines().any(|line| line.starts_with('#')));
        assert!(text.contains("dsu_listen_address=[::1]:26760"));
        assert!(text.contains("enable_diagnostics=true"));
        assert!(text.contains("show_log=true"));
        assert!(text.contains("diagnostics_interval_ms=3000"));
        assert!(text.contains("enable_xbox_output=true"));
        assert!(text.contains("gyro_mouse_sensitivity_x=1500"));
        assert!(text.contains("像素/弧度"));
        assert!(text.contains("50..=2000"));
        assert!(text.contains("默认 1200"));
        assert!(text.contains("capture=key_91"));
        assert!(text.contains("home=mse_2"));
        assert_eq!(Config::parse(&text).unwrap(), config);
    }

    #[test]
    fn error_messages_mention_problem() {
        let error = Config::parse("dsu_listen_address=bad").unwrap_err();
        assert!(
            error.to_string().contains("dsu_listen_address") || error.to_string().contains("DSU")
        );
        let error = Config::parse("diagnostics_interval_ms=0").unwrap_err();
        assert!(error.to_string().contains("0"));
        let error = Config::parse("enable_xbox_output=maybe").unwrap_err();
        assert!(error.to_string().contains("maybe"));
        let error = Config::parse("gyro_mouse_sensitivity_x=abc").unwrap_err();
        assert!(error.to_string().contains("gyro_mouse_sensitivity_x"));
        assert!(error.to_string().contains("abc"));
        let error = Config::parse("gyro_mouse_sensitivity_x=2001").unwrap_err();
        assert!(error.to_string().contains("2001"));
        assert!(error.to_string().contains("2000"));
        let error = Config::parse("home=joy_32").unwrap_err();
        assert!(error.to_string().contains("home"));
        assert!(error.to_string().contains("32"));
        assert!(error.to_string().contains("31"));
    }

    #[test]
    fn mappings_default_to_disabled_when_missing() {
        let config = Config::default();
        for mapping in [config.capture, config.home] {
            assert_eq!(mapping, MappingConfig::Disabled);
        }
        let parsed = Config::parse("enable_gyro_mouse=true").unwrap();
        assert_eq!(parsed.capture, MappingConfig::Disabled);
        assert_eq!(parsed.home, MappingConfig::Disabled);
    }

    #[test]
    fn mapping_config_parse_and_serialize_all_kinds() {
        for (text, expected, canonical) in [
            ("0", MappingConfig::Disabled, "0"),
            (" 0 ", MappingConfig::Disabled, "0"),
            ("disabled", MappingConfig::Disabled, "0"),
            ("DISABLED", MappingConfig::Disabled, "0"),
            ("key_0", MappingConfig::Key(0), "key_0"),
            ("key_44", MappingConfig::Key(44), "key_44"),
            (" key_65535 ", MappingConfig::Key(65535), "key_65535"),
            ("mse_0", MappingConfig::Mouse(0), "mse_0"),
            ("mse_1", MappingConfig::Mouse(1), "mse_1"),
            ("mse_5", MappingConfig::Mouse(5), "mse_5"),
            ("joy_0", MappingConfig::TargetButton(0), "joy_0"),
            ("joy_5", MappingConfig::TargetButton(5), "joy_5"),
            ("joy_31", MappingConfig::TargetButton(31), "joy_31"),
        ] {
            let parsed = MappingConfig::parse(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
            assert_eq!(parsed, expected, "input {text:?}");
            assert_eq!(parsed.serialize(), canonical, "input {text:?}");
            assert_eq!(parsed.validate(), Ok(()), "input {text:?}");
            assert_eq!(parsed.to_string(), canonical, "input {text:?}");
            assert_eq!(canonical.parse::<MappingConfig>().unwrap(), expected);
        }
    }

    #[test]
    fn mapping_config_rejects_invalid_values() {
        for bad in [
            "",
            " ",
            "disabled_key",
            "1",
            "key",
            "key_",
            "key_abc",
            "key_-1",
            "key_65536",
            "key_0x2c",
            "mse",
            "mse_",
            "mse_abc",
            "mse_-1",
            "mse_65536",
            "joy",
            "joy_",
            "joy_abc",
            "joy_-1",
            "joy_256",
            "joy_65536",
            "unknown_1",
        ] {
            let error = MappingConfig::parse(bad).unwrap_err();
            assert!(
                matches!(error, MappingConfigError::Invalid { ref value } if value == bad.trim()),
                "{bad:?} -> {error:?}"
            );
            let message = error.to_string();
            assert!(message.contains("key_"), "{message}");
            assert!(message.contains("mse_"), "{message}");
            assert!(message.contains("joy_"), "{message}");
        }
    }

    #[test]
    fn mapping_config_validates_target_button_bounds() {
        assert_eq!(
            MappingConfig::parse("joy_0"),
            Ok(MappingConfig::TargetButton(0))
        );
        assert_eq!(
            MappingConfig::parse("joy_31"),
            Ok(MappingConfig::TargetButton(31))
        );
        for index in [32_u8, 33, 255] {
            let error = MappingConfig::parse(&format!("joy_{index}")).unwrap_err();
            assert_eq!(
                error,
                MappingConfigError::TargetButtonOutOfRange { index },
                "joy_{index}"
            );
            let message = error.to_string();
            assert!(message.contains(&index.to_string()), "{message}");
            assert!(message.contains("0..=31"), "{message}");
            assert_eq!(
                MappingConfig::TargetButton(index).validate(),
                Err(MappingConfigError::TargetButtonOutOfRange { index })
            );
        }
        assert_eq!(MappingConfig::Key(u16::MAX).validate(), Ok(()));
        assert_eq!(MappingConfig::Mouse(5).validate(), Ok(()));
        assert_eq!(
            MappingConfig::Mouse(6).validate(),
            Err(MappingConfigError::MouseButtonOutOfRange { button: 6 })
        );
        assert_eq!(MappingConfig::Disabled.validate(), Ok(()));
    }

    #[test]
    fn mapping_config_accepts_only_pressable_mouse_button_codes() {
        for button in 0..=5 {
            assert_eq!(
                MappingConfig::parse(&format!("mse_{button}")),
                Ok(MappingConfig::Mouse(button))
            );
        }
        for button in [6, 7, 255, u16::MAX] {
            assert_eq!(
                MappingConfig::parse(&format!("mse_{button}")),
                Err(MappingConfigError::MouseButtonOutOfRange { button })
            );
        }
    }

    #[test]
    fn parse_config_all_mapping_sources_and_round_trip() {
        let text = "\
capture=key_91
home=key_65535
";
        let config = Config::parse(text).unwrap();
        assert_eq!(config.capture, MappingConfig::Key(91));
        assert_eq!(config.home, MappingConfig::Key(65535));
        assert_eq!(config.validate(), Ok(()));

        let serialized = config.serialize();
        for line in ["capture=key_91", "home=key_65535"] {
            assert!(serialized.lines().any(|l| l == line), "missing {line}");
        }
        assert_eq!(Config::parse(&serialized).unwrap(), config);

        let documented = config.serialize_documented();
        assert_eq!(Config::parse(&documented).unwrap(), config);
    }

    #[test]
    fn parse_config_accepts_disabled_aliases_and_override() {
        let config = Config::parse(
            "capture=key_44\ncapture=disabled\nhome=0\ncapture=DISABLED\nhome=key_1\nhome=0\n",
        )
        .unwrap();
        assert_eq!(config.capture, MappingConfig::Disabled);
        assert_eq!(config.home, MappingConfig::Disabled);
        assert!(config.serialize().lines().any(|line| line == "home=0"));
    }

    #[test]
    fn parse_config_reports_mapping_source_and_rejects_bad_values() {
        for (source, bad) in [
            ("capture", "key_abc"),
            ("home", "key_65536"),
            ("capture", "mse_"),
            ("home", "mse_70000"),
            ("capture", "joy_"),
            ("home", "bogus"),
            ("capture", "joy_256"),
        ] {
            let error = Config::parse(&format!("{source}={bad}")).unwrap_err();
            assert!(
                matches!(
                    error,
                    ConfigError::InvalidMapping {
                        source: error_source,
                        error: MappingConfigError::Invalid { .. }
                    } if error_source == source
                ),
                "{source}={bad} -> {error:?}"
            );
            let message = error.to_string();
            assert!(message.contains(source), "{message}");
            assert!(message.contains(bad), "{message}");
        }
        for (source, index) in [
            ("capture", 32_u8),
            ("home", 33),
            ("capture", 64),
            ("home", 255),
        ] {
            let value = format!("joy_{index}");
            let error = Config::parse(&format!("{source}={value}")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidMapping {
                    source,
                    error: MappingConfigError::TargetButtonOutOfRange { index }
                },
                "{source}={value}"
            );
            let message = error.to_string();
            assert!(message.contains(source), "{message}");
            assert!(message.contains(&format!("joy_{index}")), "{message}");
            assert!(message.contains("31"), "{message}");
        }
    }

    #[test]
    fn validate_checks_manually_constructed_mappings() {
        let mut config = Config {
            capture: MappingConfig::TargetButton(32),
            ..Config::default()
        };
        assert_eq!(
            config.validate(),
            Err(ConfigError::InvalidMapping {
                source: "capture",
                error: MappingConfigError::TargetButtonOutOfRange { index: 32 }
            })
        );
        config.capture = MappingConfig::Disabled;
        config.home = MappingConfig::TargetButton(255);
        assert_eq!(
            config.validate(),
            Err(ConfigError::InvalidMapping {
                source: "home",
                error: MappingConfigError::TargetButtonOutOfRange { index: 255 }
            })
        );
        config.home = MappingConfig::TargetButton(31);
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn new_pro_options_default_when_missing() {
        let config = Config::parse("").unwrap();
        assert!(config.enable_dsu);
        assert!(config.enable_rumble);
        assert_eq!(config.low_freq_rumble, 40);
        assert_eq!(config.high_freq_rumble, 120);
        assert!(!config.swap_ab);
        assert!(!config.swap_xy);
        assert!(config.use_filtered_imu);
        assert_eq!(config.ahrs_beta, 0.05);
    }

    #[test]
    fn parse_new_pro_options_and_round_trip() {
        let text = "\
enable_dsu=false
enable_rumble=false
low_freq_rumble=160
high_freq_rumble=320
swap_ab=true
swap_xy=on
use_filtered_imu=false
ahrs_beta=0.25
";
        let config = Config::parse(text).unwrap();
        assert!(!config.enable_dsu);
        assert!(!config.enable_rumble);
        assert_eq!(config.low_freq_rumble, 160);
        assert_eq!(config.high_freq_rumble, 320);
        assert!(config.swap_ab);
        assert!(config.swap_xy);
        assert!(!config.use_filtered_imu);
        assert_eq!(config.ahrs_beta, 0.25);
        assert_eq!(Config::parse(&config.serialize()).unwrap(), config);
        assert_eq!(
            Config::parse(&config.serialize_documented()).unwrap(),
            config
        );
    }

    #[test]
    fn rumble_frequency_errors_and_bounds() {
        assert_eq!(
            Config::parse("low_freq_rumble=1").unwrap().low_freq_rumble,
            1
        );
        assert_eq!(
            Config::parse("high_freq_rumble=1252")
                .unwrap()
                .high_freq_rumble,
            1252
        );
        for (key, bad) in [
            ("low_freq_rumble", "0"),
            ("low_freq_rumble", "1253"),
            ("high_freq_rumble", "0"),
            ("high_freq_rumble", "1253"),
        ] {
            let error = Config::parse(&format!("{key}={bad}")).unwrap_err();
            assert!(
                matches!(
                    error,
                    ConfigError::RumbleFrequencyOutOfRange { key: k, .. } if k == key
                ),
                "{key}={bad} -> {error:?}"
            );
        }
        for (key, bad) in [
            ("low_freq_rumble", ""),
            ("low_freq_rumble", "abc"),
            ("high_freq_rumble", "-5"),
            ("high_freq_rumble", "1.5"),
            ("high_freq_rumble", "70000"),
        ] {
            let error = Config::parse(&format!("{key}={bad}")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidRumbleFrequency {
                    key,
                    value: bad.to_owned()
                }
            );
            assert!(error.to_string().contains(key));
        }
    }

    #[test]
    fn ahrs_beta_errors_and_bounds() {
        assert_eq!(
            Config::parse("ahrs_beta=0").unwrap().ahrs_beta,
            MIN_AHRS_BETA
        );
        assert_eq!(
            Config::parse("ahrs_beta=10").unwrap().ahrs_beta,
            MAX_AHRS_BETA
        );
        assert_eq!(Config::parse("ahrs_beta=0.5").unwrap().ahrs_beta, 0.5_f32);
        for bad in ["-0.1", "10.1", "NaN", "inf", "-inf"] {
            let error = Config::parse(&format!("ahrs_beta={bad}")).unwrap_err();
            assert!(
                matches!(error, ConfigError::AhrsBetaOutOfRange(_)),
                "{bad} -> {error:?}"
            );
        }
        for bad in ["", "abc", "0.1x"] {
            let error = Config::parse(&format!("ahrs_beta={bad}")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidAhrsBeta {
                    value: bad.to_owned()
                }
            );
        }
    }

    #[test]
    fn validate_checks_new_numeric_bounds() {
        let config = Config {
            low_freq_rumble: 0,
            ..Config::default()
        };
        assert_eq!(
            config.validate(),
            Err(ConfigError::RumbleFrequencyOutOfRange {
                key: "low_freq_rumble",
                value: 0
            })
        );
        let config = Config {
            high_freq_rumble: 1253,
            ..Config::default()
        };
        assert_eq!(
            config.validate(),
            Err(ConfigError::RumbleFrequencyOutOfRange {
                key: "high_freq_rumble",
                value: 1253
            })
        );
        let config = Config {
            ahrs_beta: 10.5,
            ..Config::default()
        };
        assert_eq!(
            config.validate(),
            Err(ConfigError::AhrsBetaOutOfRange(10.5))
        );
    }

    #[test]
    fn legacy_stick_values_convert_only_once() {
        let config =
            Config::parse("gyro_stick_sensitivity_x=230\ngyro_stick_sensitivity_y=-230").unwrap();
        assert_eq!(config.gyro_stick_sensitivity_x, 1.15);
        assert_eq!(config.gyro_stick_sensitivity_y, -1.15);
        let saved = config.serialize();
        assert!(saved.contains("gyro_stick_gain_x=1.15"));
        assert!(!saved.contains("gyro_stick_sensitivity_"));
        assert_eq!(Config::parse(&saved).unwrap(), config);
    }

    #[test]
    fn gyro_stick_options_parse_and_validate() {
        let config = Config::parse(
            "gyro_stick_gain_x=3.3\ngyro_stick_gain_y=-3.3\ngyro_stick_reduction=1.5\n",
        )
        .unwrap();
        assert_eq!(config.gyro_stick_sensitivity_x, 3.3);
        assert_eq!(config.gyro_stick_sensitivity_y, -3.3);
        assert_eq!(config.gyro_stick_reduction, 1.5);
        assert_eq!(Config::parse(&config.serialize()).unwrap(), config);
        for (key, bad) in [
            ("gyro_stick_sensitivity_x", "abc"),
            ("gyro_stick_sensitivity_y", ""),
            ("gyro_stick_reduction", "xyz"),
        ] {
            let error = Config::parse(&format!("{key}={bad}")).unwrap_err();
            assert!(matches!(
                error,
                ConfigError::InvalidGyroStickSensitivity { .. }
                    | ConfigError::InvalidGyroStickReduction { .. }
            ));
        }
        assert!(matches!(
            Config::parse("gyro_stick_sensitivity_x=1001").unwrap_err(),
            ConfigError::GyroStickSensitivityOutOfRange { .. }
        ));
        assert!(matches!(
            Config::parse("gyro_stick_sensitivity_y=NaN").unwrap_err(),
            ConfigError::GyroStickSensitivityOutOfRange { .. }
        ));
        assert!(matches!(
            Config::parse("gyro_stick_reduction=0").unwrap_err(),
            ConfigError::GyroStickReductionOutOfRange(_)
        ));
    }

    #[test]
    fn hide_physical_controller_defaults_false_and_accepts_aliases() {
        let config = Config::default();
        assert!(!config.hide_physical_controller);
        assert!(
            Config::parse("hide_physical_controller=true")
                .unwrap()
                .hide_physical_controller
        );
        assert!(
            !Config::parse("hide_physical_controller=false")
                .unwrap()
                .hide_physical_controller
        );
        assert!(
            !Config::parse("use_hidg=off")
                .unwrap()
                .hide_physical_controller
        );
        assert!(
            Config::parse("use_hidg=true")
                .unwrap()
                .hide_physical_controller
        );
        let error = Config::parse("hide_physical_controller=maybe").unwrap_err();
        assert!(matches!(error, ConfigError::InvalidBoolean { .. }));
    }

    #[test]
    fn led_and_power_options_default_and_parse() {
        let config = Config::default();
        assert!(config.home_led_on);
        assert!(config.use_incremental_lights);
        assert!(!config.auto_power_off);
        assert_eq!(config.power_off_inactivity, -1);
        assert!(config.home_long_power_off);

        let text = "\
home_led_on=false
use_incremental_lights=off
auto_power_off=yes
power_off_inactivity=30
home_long_power_off=0
";
        let parsed = Config::parse(text).unwrap();
        assert!(!parsed.home_led_on);
        assert!(!parsed.use_incremental_lights);
        assert!(parsed.auto_power_off);
        assert_eq!(parsed.power_off_inactivity, 30);
        assert!(!parsed.home_long_power_off);
        assert_eq!(Config::parse(&parsed.serialize()).unwrap(), parsed);
        assert_eq!(
            Config::parse(&parsed.serialize_documented()).unwrap(),
            parsed
        );
    }

    #[test]
    fn gyro_hold_toggle_defaults_and_validation() {
        let default = Config::default();
        assert!(default.gyro_hold_toggle);
        let parsed = Config::parse("gyro_hold_toggle=false\n").unwrap();
        assert!(!parsed.gyro_hold_toggle);
        assert!(matches!(
            Config::parse("gyro_hold_toggle=maybe").unwrap_err(),
            ConfigError::InvalidBoolean { .. }
        ));
    }

    #[test]
    fn stick_deadzone_overrides_default_zero_and_validate() {
        let default = Config::default();
        assert_eq!(default.stick_deadzone_left, 0);
        assert_eq!(default.stick_deadzone_right, 0);
        let parsed = Config::parse("stick_deadzone_left=0\nstick_deadzone_right=350\n").unwrap();
        assert_eq!(parsed.stick_deadzone_left, 0);
        assert_eq!(parsed.stick_deadzone_right, 350);
        assert_eq!(Config::parse(&parsed.serialize()).unwrap(), parsed);
        assert_eq!(
            Config::parse(&parsed.serialize_documented()).unwrap(),
            parsed
        );
        for key in ["stick_deadzone_left", "stick_deadzone_right"] {
            let error = Config::parse(&format!("{key}=abc")).unwrap_err();
            assert!(matches!(error, ConfigError::InvalidStickDeadzone { .. }));
            assert!(error.to_string().contains(key));
            let error = Config::parse(&format!("{key}=1001")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::StickDeadzoneOutOfRange { key, value: 1001 }
            );
        }
        let error = Config {
            stick_deadzone_left: 1001,
            ..Config::default()
        }
        .validate()
        .unwrap_err();
        assert!(matches!(error, ConfigError::StickDeadzoneOutOfRange { .. }));
    }

    #[test]
    fn output_deadzone_defaults_zero_and_validates() {
        let default = Config::default();
        assert_eq!(default.output_deadzone_left, 0.0);
        assert_eq!(default.output_deadzone_right, 0.0);
        let parsed =
            Config::parse("output_deadzone_left=0.15\noutput_deadzone_right = 0.2 # 游戏死区\n")
                .unwrap();
        assert_eq!(parsed.output_deadzone_left, 0.15);
        assert_eq!(parsed.output_deadzone_right, 0.2);
        assert_eq!(Config::parse(&parsed.serialize()).unwrap(), parsed);
        assert_eq!(
            Config::parse(&parsed.serialize_documented()).unwrap(),
            parsed
        );
        assert_eq!(
            Config::parse("output_deadzone_left=0.8")
                .unwrap()
                .output_deadzone_left,
            MAX_OUTPUT_DEADZONE
        );
        for key in ["output_deadzone_left", "output_deadzone_right"] {
            for bad in ["abc", "", "NaN", "inf", "-0.1", "0.81"] {
                let error = Config::parse(&format!("{key}={bad}")).unwrap_err();
                assert!(matches!(
                    error,
                    ConfigError::InvalidOutputDeadzone { .. }
                        | ConfigError::OutputDeadzoneOutOfRange { .. }
                ));
            }
            let error = Config::parse(&format!("{key}=0.81")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::OutputDeadzoneOutOfRange { key, value: 0.81 }
            );
        }
        let error = Config {
            output_deadzone_right: 0.81,
            ..Config::default()
        }
        .validate()
        .unwrap_err();
        assert!(matches!(
            error,
            ConfigError::OutputDeadzoneOutOfRange { .. }
        ));
        assert!(Config {
            output_deadzone_left: f32::NAN,
            ..Config::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn enable_gyro_defaults_true_and_parses_boolean() {
        assert!(Config::default().enable_gyro);
        assert!(!Config::parse("enable_gyro=false").unwrap().enable_gyro);
        assert!(Config::parse("enable_gyro=true").unwrap().enable_gyro);
        assert!(matches!(
            Config::parse("enable_gyro=maybe").unwrap_err(),
            ConfigError::InvalidBoolean { .. }
        ));
    }

    #[test]
    fn reset_mouse_and_active_gyro_defaults_and_parse() {
        let default = Config::default();
        assert_eq!(default.reset_mouse, MappingConfig::Disabled);
        assert_eq!(default.active_gyro, MappingConfig::Disabled);
        assert!(default.enable_gyro);
        let text = "reset_mouse=key_120\nactive_gyro=joy_13\n";
        let parsed = Config::parse(text).unwrap();
        assert_eq!(parsed.reset_mouse, MappingConfig::Key(120));
        assert_eq!(parsed.active_gyro, MappingConfig::TargetButton(13));
        assert_eq!(Config::parse(&parsed.serialize()).unwrap(), parsed);
        assert_eq!(
            Config::parse(&parsed.serialize_documented()).unwrap(),
            parsed
        );
    }

    #[test]
    fn reset_mouse_and_active_gyro_reject_invalid_mappings() {
        for key in ["reset_mouse", "active_gyro"] {
            let error = Config::parse(&format!("{key}=joy_32")).unwrap_err();
            assert_eq!(
                error,
                ConfigError::InvalidMapping {
                    source: key,
                    error: MappingConfigError::TargetButtonOutOfRange { index: 32 }
                }
            );
        }
        let mut config = Config {
            reset_mouse: MappingConfig::TargetButton(32),
            ..Config::default()
        };
        assert!(config.validate().is_err());
        config.reset_mouse = MappingConfig::Disabled;
        config.active_gyro = MappingConfig::Mouse(6);
        assert!(config.validate().is_err());
    }

    #[test]
    fn power_off_inactivity_errors_and_bounds() {
        assert_eq!(
            Config::parse("power_off_inactivity=-1")
                .unwrap()
                .power_off_inactivity,
            -1
        );
        assert_eq!(
            Config::parse("power_off_inactivity=1440")
                .unwrap()
                .power_off_inactivity,
            1440
        );
        for bad in ["-2", "1441"] {
            assert_eq!(
                Config::parse(&format!("power_off_inactivity={bad}")).unwrap_err(),
                ConfigError::PowerOffInactivityOutOfRange(bad.parse().unwrap())
            );
        }
        for bad in ["", "abc", "1.5", "999999999999"] {
            assert_eq!(
                Config::parse(&format!("power_off_inactivity={bad}")).unwrap_err(),
                ConfigError::InvalidPowerOffInactivity {
                    value: bad.to_owned()
                }
            );
        }
    }
}
