//! 原生 Win32 主窗口：复刻并汉化 BetterJoy 主界面及右侧可折叠配置面板。
//!
//! 左侧保留四个手柄槽位、Log 与被动扫描/托盘启动复选框；右侧配置面板由
//! 位于左侧面板右下角的齿轮「设置」按钮控制显隐，包含“配置”分组框、可滚动两列表格（布尔项为
//! 复选框，其余项为文本框）与“应用”按钮。图标与表格标签已汉化，值读写统一转换为
//! [`Config`] 字段；点击“应用”校验并写入 `betterjoy.toml` 后重启主程序。

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use crate::config::{Config, GyroOutputMode, MappingConfig};
use crate::controller::ControllerInfo;
use crate::keyinput;
use crate::skin::{Palette, LIGHT};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    AlphaBlend, BeginPaint, CreateCompatibleDC, CreateDIBSection, CreateRoundRectRgn,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawFocusRect, DrawTextW, Ellipse, EndPaint,
    FillRect, FrameRect, GetDC, GetDIBits, GetObjectW, GetStockObject, GetSysColorBrush,
    InvalidateRect, Polygon, RedrawWindow, ReleaseDC, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, SetWindowRgn, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, BLACK_BRUSH, BLENDFUNCTION, COLOR_BTNFACE, DEFAULT_GUI_FONT, DIB_RGB_COLORS, HBITMAP,
    HBRUSH, HDC, HGDIOBJ, HOLLOW_BRUSH, NULL_PEN, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE,
    RDW_INVALIDATE, RDW_UPDATENOW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_REPLACESEL, EM_SCROLLCARET, EM_SETSEL, MARGINS, ODS_DISABLED, ODS_FOCUS,
    ODS_SELECTED, ODT_BUTTON, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetDoubleClickTime, GetKeyNameTextW, MapVirtualKeyW, ReleaseCapture, SetCapture,
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, DrawIconEx, GetAncestor, GetClientRect, GetCursorPos,
    GetDlgCtrlID, GetDlgItem, GetMessageW, GetParent, GetPropW, GetWindowLongPtrW, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, LoadIconW, LoadImageW,
    MoveWindow, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterDeviceNotificationW, RemovePropW, SendMessageW, SetForegroundWindow, SetPropW,
    SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenuEx,
    TranslateMessage, UnregisterDeviceNotification, UpdateLayeredWindow, BS_AUTOCHECKBOX, BS_FLAT,
    BS_GROUPBOX, BS_OWNERDRAW, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, DBT_DEVICEARRIVAL,
    DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED, DBT_DEVTYP_DEVICEINTERFACE,
    DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W, DI_NORMAL, ES_AUTOHSCROLL,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GA_ROOT, GWLP_USERDATA, GWLP_WNDPROC, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, IDC_ARROW, IDI_APPLICATION, IMAGE_BITMAP, IMAGE_ICON, LR_DEFAULTSIZE, MF_STRING,
    MSG, PM_REMOVE, PRF_CLIENT, PRF_ERASEBKGND, SC_MAXIMIZE, SWP_NOZORDER, SW_HIDE, SW_MINIMIZE,
    SW_SHOW, TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA, WM_ACTIVATE, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_DESTROY, WM_DEVICECHANGE,
    WM_DRAWITEM, WM_ERASEBKGND, WM_GETFONT, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NULL, WM_PAINT, WM_PARENTNOTIFY,
    WM_PRINTCLIENT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFONT, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WNDCLASSEXW, WNDPROC, WS_BORDER, WS_CHILD, WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP, WS_TABSTOP,
    WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};

const TITLE: &str = "BetterJoyR";
const CLASS: &str = "BetterJoyMainWindow";
const TABLE_CLASS: &str = "BetterJoyConfigTable";
const PROFILE_MENU_CLASS: &str = "BetterJoyProfileMenu";
const ID_SLOT_BASE: usize = 100;
const ID_LOCATE_BASE: usize = 110;
const ID_ADD: usize = 121;
const ID_CALIBRATE: usize = 122;
const ID_PASSIVE_SCAN: usize = 124;
const ID_START_TRAY: usize = 125;
const ID_MINIMIZE_TRAY: usize = 128;
const ID_LOG: usize = 126;
const ID_FOLD: usize = 150;
const ID_APPLY: usize = 151;
const ID_PROFILE_ARROW: usize = 161;
const ID_PROFILE_ADD: usize = 162;
const ID_PROFILE_APPLY: usize = 163;
const ID_PROFILE_RENAME_START: usize = 164;
const ID_PROFILE_RENAME_COMMIT: usize = 165;
const ID_PROFILE_CLICK_TIMER: usize = 3;
const PROFILE_MENU_WIDTH: i32 = 96;
const PROFILE_MENU_ROW_HEIGHT: i32 = 25;
const PROFILE_MENU_BG_ALPHA: u32 = 179;
const DEFAULT_PROFILE_NAME: &str = "默认配置";
const ID_CONFIG_ROW_BASE: usize = 200;
const ID_TIMER: usize = 1;
const ID_CAPTURE_TIMER: usize = 2;
const ID_MAPPING_ARROW_BASE: usize = 500;
/// Log box limits: oldest lines are removed automatically once either limit
/// would be exceeded. The character cap stays below the EDIT control's
/// default 30000-character limit so new lines are never silently rejected.
const LOG_MAX_LINES: usize = 300;
const LOG_MAX_CHARS: usize = 24_000;
const WM_TRAY_CALLBACK: u32 = 0x8001;
const TRAY_ICON_ID: u32 = 1;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const SS_BITMAP: u32 = 0x000e;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMSBT_TRANSIENTWINDOW: i32 = 3; // Acrylic
const CHILD_PROP_OLD_PROC: &str = "BetterJoyChildOldProc";
const CHILD_PROP_KIND: &str = "BetterJoyChildKind";
const CHILD_KIND_OPAQUE: usize = 1;
const CHILD_KIND_TRANSPARENT: usize = 2;
const CHILD_KIND_GROUPBOX: usize = 4;
const CHILD_KIND_SLOT: usize = 5;
const CHILD_KIND_PROFILE_ARROW: usize = 7;
const CHILD_KIND_PROFILE_RENAME: usize = 8;
const STM_GETIMAGE: u32 = 0x0173;
const SLOT_CORNER_RADIUS: f64 = 6.0;
const TOGGLE_ON_COLOR: u32 = 0x007A_7A1E;
const TOGGLE_OFF_COLOR: u32 = 0x00AE_A49A;
const TOGGLE_PILL_WIDTH: i32 = 26;
const TOGGLE_PILL_HEIGHT: i32 = 14;
/// Opacity (0..=255) of the white card behind the classic X in an empty slot.
const EMPTY_SLOT_BG_ALPHA: u32 = 120;
/// Opacity (0..=255) of the three rounded action buttons in the main panel.
const ROUNDED_BUTTON_BG_ALPHA: u32 = 179;
const COLLAPSED_CLIENT_WIDTH: i32 = 289;
const EXPANDED_CLIENT_WIDTH: i32 = 615;
/// Height of the owner-drawn title bar that replaces the native caption so the
/// disabled maximize button Windows 11 insists on drawing is gone entirely.
const TITLEBAR_HEIGHT: i32 = 32;
const TITLEBAR_BUTTON_WIDTH: i32 = 46;
const TITLEBAR_BUTTON_MINIMIZE: u8 = 1;
const TITLEBAR_BUTTON_CLOSE: u8 = 2;
const TITLEBAR_ICON_SIZE: i32 = 16;
const TITLEBAR_CLOSE_HOVER_COLOR: u32 = 0x001C_2BC4;
const CLIENT_HEIGHT: i32 = 308;
/// Collapsed height when the log box is hidden (bottom row moves up by 94px).
const COMPACT_CLIENT_HEIGHT: i32 = 214;
const BOTTOM_ROW_Y: i32 = 250;
const COMPACT_BOTTOM_ROW_Y: i32 = 156;
const GEAR_X: i32 = 234;
const GEAR_SIZE: i32 = 40;
const PASSIVE_SCAN_X: i32 = 12;
const TRAY_TOGGLE_X: i32 = 124;
const BOTTOM_TOGGLE_WIDTH: i32 = 82;
const ROW_HEIGHT: i32 = 20;
const SECTION_HEIGHT: i32 = 20;
const TABLE_WIDTH: i32 = 300;
const TABLE_VIEWPORT_HEIGHT: i32 = 219;
const TABLE_BOTTOM_PADDING: i32 = 6;
/// Width of the custom-drawn scrollbar gutter reserved on the right side of
/// the configuration table.
const SCROLLBAR_WIDTH: i32 = 16;
/// Height of the clickable up/down arrow zone at each end of the scrollbar.
const SCROLLBAR_ARROW_HEIGHT: i32 = 16;
/// Minimum thumb height so the scrollbar stays grabbable even for long lists.
const SCROLLBAR_MIN_THUMB: i32 = 24;
const SCROLLBAR_TRACK_COLOR: u32 = 0x00F0_F0F0;
const SCROLLBAR_THUMB_COLOR: u32 = 0x008C_8C8C;
const SCROLLBAR_ARROW_COLOR: u32 = 0x0060_6060;
const GYRO_TABS_LABEL_WIDTH: i32 = 80;
const GYRO_TABS_LEFT: i32 = 84;
const GYRO_TABS_WIDTH: i32 = 196;
const GYRO_TABS: [GyroOutputMode; 4] = [
    GyroOutputMode::None,
    GyroOutputMode::Mouse,
    GyroOutputMode::LeftStick,
    GyroOutputMode::RightStick,
];

#[derive(Debug)]
pub enum UiUpdate {
    Log(String),
    Controllers(Vec<ControllerInfo>),
}

#[derive(Debug)]
pub enum UiCommand {
    Locate(u8),
    Refresh,
    CalibrateMotion,
    ApplyConfig(Config),
    SetMappings {
        capture: MappingConfig,
        home: MappingConfig,
        reset_mouse: MappingConfig,
        active_gyro: MappingConfig,
    },
    Shutdown,
}

/// 配置表中一行所对应的 [`Config`] 字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigField {
    DsuAddress,
    DsuPort,
    EnableDsu,
    LowFreqRumble,
    HighFreqRumble,
    EnableRumble,
    SwapAb,
    SwapXy,
    HomeLedOn,
    UseIncrementalLights,
    UseFilteredImu,
    AhrsBeta,
    GyroMouseSensitivityX,
    GyroMouseSensitivityY,
    GyroStickSensitivityX,
    GyroStickSensitivityY,
    GyroStickReduction,
    StickDeadzoneLeft,
    StickDeadzoneRight,
    OutputDeadzoneLeft,
    OutputDeadzoneRight,
    EnableGyro,
    GyroToJoyOrMouse,
    EnableXboxOutput,
    HidePhysicalController,
    AutoPowerOff,
    PowerOffInactivity,
    HomeLongPowerOff,
    EnableDiagnostics,
    EnableDetailedGyroDiagnostics,
    ShowLog,
    DiagnosticsIntervalMs,
    Capture,
    Home,
    ResetMouse,
    ActiveGyro,
    GyroHoldToggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowKind {
    CheckBox,
    Text,
    Mapping,
    Tabs,
}

#[derive(Debug, Clone, Copy)]
struct ConfigRow {
    /// 界面显示的中文标签。
    key: &'static str,
    field: ConfigField,
    kind: RowKind,
}

impl ConfigRow {
    const fn text(key: &'static str, field: ConfigField) -> Self {
        Self {
            key,
            field,
            kind: RowKind::Text,
        }
    }

    const fn boolean(key: &'static str, field: ConfigField) -> Self {
        Self {
            key,
            field,
            kind: RowKind::CheckBox,
        }
    }

    const fn mapping(key: &'static str, field: ConfigField) -> Self {
        Self {
            key,
            field,
            kind: RowKind::Mapping,
        }
    }

    const fn tabs(key: &'static str, field: ConfigField) -> Self {
        Self {
            key,
            field,
            kind: RowKind::Tabs,
        }
    }
}

/// 右侧 Config 面板的行定义；只列出已经接入运行时的 Pro 可用配置。
const CONFIG_ROWS: &[ConfigRow] = &[
    ConfigRow::text("IP 地址", ConfigField::DsuAddress),
    ConfigRow::text("端口", ConfigField::DsuPort),
    ConfigRow::boolean("DSU 手柄/体感数据", ConfigField::EnableDsu),
    ConfigRow::boolean("虚拟 Xbox 手柄", ConfigField::EnableXboxOutput),
    ConfigRow::boolean("屏蔽原手柄", ConfigField::HidePhysicalController),
    ConfigRow::boolean("启用震动", ConfigField::EnableRumble),
    ConfigRow::text("震动低频", ConfigField::LowFreqRumble),
    ConfigRow::text("震动高频", ConfigField::HighFreqRumble),
    ConfigRow::boolean("交换 A/B", ConfigField::SwapAb),
    ConfigRow::boolean("交换 X/Y", ConfigField::SwapXy),
    ConfigRow::boolean("HOME 灯常亮", ConfigField::HomeLedOn),
    ConfigRow::boolean("玩家灯累计显示", ConfigField::UseIncrementalLights),
    ConfigRow::boolean("启用体感", ConfigField::EnableGyro),
    ConfigRow::tabs("体感输出模式", ConfigField::GyroToJoyOrMouse),
    ConfigRow::boolean("体感融合姿态", ConfigField::UseFilteredImu),
    ConfigRow::text("鼠标灵敏度X(px/rad)", ConfigField::GyroMouseSensitivityX),
    ConfigRow::text("鼠标灵敏度Y(px/rad)", ConfigField::GyroMouseSensitivityY),
    ConfigRow::text("体感摇杆倍率 X", ConfigField::GyroStickSensitivityX),
    ConfigRow::text("体感摇杆倍率 Y", ConfigField::GyroStickSensitivityY),
    ConfigRow::text("摇杆缩减系数", ConfigField::GyroStickReduction),
    ConfigRow::text("左摇杆死区(0自动)", ConfigField::StickDeadzoneLeft),
    ConfigRow::text("右摇杆死区(0自动)", ConfigField::StickDeadzoneRight),
    ConfigRow::text("左摇杆输出死区补偿", ConfigField::OutputDeadzoneLeft),
    ConfigRow::text("右摇杆输出死区补偿", ConfigField::OutputDeadzoneRight),
    ConfigRow::text("AHRS beta", ConfigField::AhrsBeta),
    ConfigRow::mapping("Capture 键", ConfigField::Capture),
    ConfigRow::mapping("Home 键", ConfigField::Home),
    ConfigRow::mapping("重新居中", ConfigField::ResetMouse),
    ConfigRow::mapping("激活体感", ConfigField::ActiveGyro),
    ConfigRow::boolean("按住激活体感", ConfigField::GyroHoldToggle),
    ConfigRow::boolean("退出时关机", ConfigField::AutoPowerOff),
    ConfigRow::text("无操作关机(分)", ConfigField::PowerOffInactivity),
    ConfigRow::boolean("长按 HOME 关机", ConfigField::HomeLongPowerOff),
    ConfigRow::boolean("启用诊断", ConfigField::EnableDiagnostics),
    ConfigRow::boolean(
        "高详细度体感记录",
        ConfigField::EnableDetailedGyroDiagnostics,
    ),
    ConfigRow::boolean("显示日志", ConfigField::ShowLog),
    ConfigRow::text("诊断间隔(ms)", ConfigField::DiagnosticsIntervalMs),
];

/// Header insertion points are row indexes (before that setting row).
const CONFIG_SECTIONS: &[(usize, &str)] = &[
    (0, "DSU 数据服务"),
    (3, "虚拟手柄"),
    (5, "震动"),
    (10, "灯光"),
    (12, "体感输出"),
    (25, "特殊按键映射"),
    (30, "电源管理"),
    (33, "诊断"),
];

/// Returns the label/control geometry for a configuration row. Most rows use
/// the standard two-column split; the four gyro-output tabs span nearly the
/// whole row so every option label fits on one line.
fn row_geometry(field: ConfigField) -> (i32, i32, i32, i32) {
    if field == ConfigField::GyroToJoyOrMouse {
        (2, GYRO_TABS_LABEL_WIDTH, GYRO_TABS_LEFT, GYRO_TABS_WIDTH)
    } else {
        (2, 148, 152, 128)
    }
}

fn gyro_output_mode_label(mode: GyroOutputMode) -> &'static str {
    match mode {
        GyroOutputMode::None => "关闭",
        GyroOutputMode::Mouse => "鼠标",
        GyroOutputMode::LeftStick => "左摇杆",
        GyroOutputMode::RightStick => "右摇杆",
    }
}

fn gyro_tab_bounds(index: usize, width: i32) -> (i32, i32) {
    let count = GYRO_TABS.len() as i32;
    let left = width * index as i32 / count;
    let right = width * (index as i32 + 1) / count;
    (left, right)
}

fn gyro_output_mode_at(x: i32, width: i32) -> Option<GyroOutputMode> {
    if width <= 0 || x < 0 || x >= width {
        return None;
    }
    GYRO_TABS.iter().enumerate().find_map(|(index, mode)| {
        let (left, right) = gyro_tab_bounds(index, width);
        (x >= left && x < right).then_some(*mode)
    })
}

fn next_gyro_output_mode(current: GyroOutputMode, step: i32) -> GyroOutputMode {
    let index = GYRO_TABS
        .iter()
        .position(|mode| *mode == current)
        .unwrap_or(GYRO_TABS.len() - 1);
    let count = GYRO_TABS.len() as i32;
    GYRO_TABS[(index as i32 + step).rem_euclid(count) as usize]
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RowValue {
    Bool(bool),
    Text(String),
}

fn row_value(config: &Config, field: ConfigField) -> RowValue {
    match field {
        ConfigField::DsuAddress => RowValue::Text(
            config
                .dsu_listen_address
                .parse::<SocketAddr>()
                .map(|address| address.ip().to_string())
                .unwrap_or_default(),
        ),
        ConfigField::DsuPort => RowValue::Text(
            config
                .dsu_listen_address
                .parse::<SocketAddr>()
                .map(|address| address.port().to_string())
                .unwrap_or_default(),
        ),
        ConfigField::EnableDsu => RowValue::Bool(config.enable_dsu),
        ConfigField::LowFreqRumble => RowValue::Text(config.low_freq_rumble.to_string()),
        ConfigField::HighFreqRumble => RowValue::Text(config.high_freq_rumble.to_string()),
        ConfigField::EnableRumble => RowValue::Bool(config.enable_rumble),
        ConfigField::SwapAb => RowValue::Bool(config.swap_ab),
        ConfigField::SwapXy => RowValue::Bool(config.swap_xy),
        ConfigField::HomeLedOn => RowValue::Bool(config.home_led_on),
        ConfigField::UseIncrementalLights => RowValue::Bool(config.use_incremental_lights),
        ConfigField::UseFilteredImu => RowValue::Bool(config.use_filtered_imu),
        ConfigField::AhrsBeta => RowValue::Text(config.ahrs_beta.to_string()),
        ConfigField::GyroMouseSensitivityX => {
            RowValue::Text(config.gyro_mouse_sensitivity_x.to_string())
        }
        ConfigField::GyroMouseSensitivityY => {
            RowValue::Text(config.gyro_mouse_sensitivity_y.to_string())
        }
        ConfigField::GyroStickSensitivityX => {
            RowValue::Text(config.gyro_stick_sensitivity_x.to_string())
        }
        ConfigField::GyroStickSensitivityY => {
            RowValue::Text(config.gyro_stick_sensitivity_y.to_string())
        }
        ConfigField::GyroStickReduction => RowValue::Text(config.gyro_stick_reduction.to_string()),
        ConfigField::StickDeadzoneLeft => RowValue::Text(config.stick_deadzone_left.to_string()),
        ConfigField::StickDeadzoneRight => RowValue::Text(config.stick_deadzone_right.to_string()),
        ConfigField::OutputDeadzoneLeft => RowValue::Text(config.output_deadzone_left.to_string()),
        ConfigField::OutputDeadzoneRight => {
            RowValue::Text(config.output_deadzone_right.to_string())
        }
        ConfigField::EnableGyro => RowValue::Bool(config.enable_gyro),
        ConfigField::GyroToJoyOrMouse => {
            RowValue::Text(config.gyro_output_mode.serialize().to_owned())
        }
        ConfigField::EnableXboxOutput => RowValue::Bool(config.enable_xbox_output),
        ConfigField::HidePhysicalController => RowValue::Bool(config.hide_physical_controller),
        ConfigField::AutoPowerOff => RowValue::Bool(config.auto_power_off),
        ConfigField::PowerOffInactivity => RowValue::Text(config.power_off_inactivity.to_string()),
        ConfigField::HomeLongPowerOff => RowValue::Bool(config.home_long_power_off),
        ConfigField::EnableDiagnostics => RowValue::Bool(config.enable_diagnostics),
        ConfigField::EnableDetailedGyroDiagnostics => {
            RowValue::Bool(config.enable_detailed_gyro_diagnostics)
        }
        ConfigField::ShowLog => RowValue::Bool(config.show_log),
        ConfigField::DiagnosticsIntervalMs => {
            RowValue::Text(config.diagnostics_interval_ms.to_string())
        }
        ConfigField::Capture => RowValue::Text(config.capture.serialize()),
        ConfigField::Home => RowValue::Text(config.home.serialize()),
        ConfigField::ResetMouse => RowValue::Text(config.reset_mouse.serialize()),
        ConfigField::ActiveGyro => RowValue::Text(config.active_gyro.serialize()),
        ConfigField::GyroHoldToggle => RowValue::Bool(config.gyro_hold_toggle),
    }
}

fn mapping_index(field: ConfigField) -> Option<usize> {
    match field {
        ConfigField::Capture => Some(0),
        ConfigField::Home => Some(1),
        ConfigField::ResetMouse => Some(2),
        ConfigField::ActiveGyro => Some(3),
        _ => None,
    }
}

fn default_mapping(_field: ConfigField) -> MappingConfig {
    MappingConfig::Disabled
}

fn row_mapping(config: &Config, field: ConfigField) -> MappingConfig {
    match field {
        ConfigField::Capture => config.capture,
        ConfigField::Home => config.home,
        ConfigField::ResetMouse => config.reset_mouse,
        ConfigField::ActiveGyro => config.active_gyro,
        _ => MappingConfig::Disabled,
    }
}

fn mapping_label(mapping: MappingConfig, _field: ConfigField) -> String {
    match mapping {
        MappingConfig::Disabled => "未配置".to_owned(),
        MappingConfig::Key(vk) => unsafe {
            let scan = MapVirtualKeyW(u32::from(vk), 0);
            let lparam = if scan != 0 {
                (((scan & 0xff) << 16) as i32) | 1
            } else {
                (i32::from(vk) << 16) | 1
            };
            let mut buffer = [0u16; 64];
            let len = GetKeyNameTextW(lparam, buffer.as_mut_ptr(), buffer.len() as i32);
            if len > 0 {
                String::from_utf16_lossy(&buffer[..len as usize])
            } else {
                format!("VK 0x{vk:02X}")
            }
        },
        MappingConfig::Mouse(1) => "鼠标左键".to_owned(),
        MappingConfig::Mouse(2) => "鼠标右键".to_owned(),
        MappingConfig::Mouse(3) => "鼠标中键".to_owned(),
        MappingConfig::Mouse(4) => "鼠标侧键1".to_owned(),
        MappingConfig::Mouse(5) => "鼠标侧键2".to_owned(),
        MappingConfig::Mouse(button) => format!("鼠标按钮 {button}"),
        MappingConfig::TargetButton(index) => format!("joy_{index}"),
    }
}

fn mapping_button_text(mapping: MappingConfig, field: ConfigField) -> String {
    format!("{}  v", mapping_label(mapping, field))
}

/// 把 Config 面板所有行的值应用到一份配置副本，统一做解析与校验。
fn apply_row_values(base: &Config, values: &[(ConfigField, RowValue)]) -> Result<Config, String> {
    let mut config = base.clone();
    let mut ip = String::new();
    let mut port = String::new();
    let mut address_seen = false;
    for (field, value) in values {
        match (field, value) {
            (ConfigField::DsuAddress, RowValue::Text(text)) => {
                ip = text.trim().to_owned();
                address_seen = true;
            }
            (ConfigField::DsuPort, RowValue::Text(text)) => {
                port = text.trim().to_owned();
                address_seen = true;
            }
            (ConfigField::EnableDsu, RowValue::Bool(v)) => config.enable_dsu = *v,
            (ConfigField::LowFreqRumble, RowValue::Text(text)) => {
                config.low_freq_rumble = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("震动低频不是有效整数：{text:?}"))?;
            }
            (ConfigField::HighFreqRumble, RowValue::Text(text)) => {
                config.high_freq_rumble = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("震动高频不是有效整数：{text:?}"))?;
            }
            (ConfigField::EnableRumble, RowValue::Bool(v)) => config.enable_rumble = *v,
            (ConfigField::SwapAb, RowValue::Bool(v)) => config.swap_ab = *v,
            (ConfigField::SwapXy, RowValue::Bool(v)) => config.swap_xy = *v,
            (ConfigField::HomeLedOn, RowValue::Bool(v)) => config.home_led_on = *v,
            (ConfigField::UseIncrementalLights, RowValue::Bool(v)) => {
                config.use_incremental_lights = *v;
            }
            (ConfigField::UseFilteredImu, RowValue::Bool(v)) => config.use_filtered_imu = *v,
            (ConfigField::AhrsBeta, RowValue::Text(text)) => {
                config.ahrs_beta = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("AHRS beta 不是有效数值：{text:?}"))?;
            }
            (ConfigField::GyroMouseSensitivityX, RowValue::Text(text)) => {
                config.gyro_mouse_sensitivity_x = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("鼠标灵敏度 X 不是有效整数：{text:?}"))?;
            }
            (ConfigField::GyroMouseSensitivityY, RowValue::Text(text)) => {
                config.gyro_mouse_sensitivity_y = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("鼠标灵敏度 Y 不是有效整数：{text:?}"))?;
            }
            (ConfigField::GyroStickSensitivityX, RowValue::Text(text)) => {
                config.gyro_stick_sensitivity_x = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("摇杆灵敏度 X 不是有效数值：{text:?}"))?;
            }
            (ConfigField::GyroStickSensitivityY, RowValue::Text(text)) => {
                config.gyro_stick_sensitivity_y = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("摇杆灵敏度 Y 不是有效数值：{text:?}"))?;
            }
            (ConfigField::GyroStickReduction, RowValue::Text(text)) => {
                config.gyro_stick_reduction = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("摇杆缩减系数不是有效数值：{text:?}"))?;
            }
            (ConfigField::StickDeadzoneLeft, RowValue::Text(text)) => {
                config.stick_deadzone_left = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("左摇杆死区不是有效整数：{text:?}"))?;
            }
            (ConfigField::StickDeadzoneRight, RowValue::Text(text)) => {
                config.stick_deadzone_right = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("右摇杆死区不是有效整数：{text:?}"))?;
            }
            (ConfigField::OutputDeadzoneLeft, RowValue::Text(text)) => {
                config.output_deadzone_left = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("左摇杆输出死区补偿不是有效数值：{text:?}"))?;
            }
            (ConfigField::OutputDeadzoneRight, RowValue::Text(text)) => {
                config.output_deadzone_right = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("右摇杆输出死区补偿不是有效数值：{text:?}"))?;
            }
            (ConfigField::EnableGyro, RowValue::Bool(v)) => config.enable_gyro = *v,
            (ConfigField::GyroToJoyOrMouse, RowValue::Text(text)) => {
                config.gyro_output_mode = GyroOutputMode::parse(text).ok_or_else(|| {
                    "体感输出模式仅支持 none、mouse、joy_left、joy_right".to_owned()
                })?;
            }
            (ConfigField::EnableXboxOutput, RowValue::Bool(v)) => config.enable_xbox_output = *v,
            (ConfigField::HidePhysicalController, RowValue::Bool(v)) => {
                config.hide_physical_controller = *v;
            }
            (ConfigField::AutoPowerOff, RowValue::Bool(v)) => config.auto_power_off = *v,
            (ConfigField::PowerOffInactivity, RowValue::Text(text)) => {
                config.power_off_inactivity = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("无操作关机分钟数不是有效整数：{text:?}"))?;
            }
            (ConfigField::HomeLongPowerOff, RowValue::Bool(v)) => config.home_long_power_off = *v,
            (ConfigField::EnableDiagnostics, RowValue::Bool(v)) => config.enable_diagnostics = *v,
            (ConfigField::EnableDetailedGyroDiagnostics, RowValue::Bool(v)) => {
                config.enable_detailed_gyro_diagnostics = *v
            }
            (ConfigField::ShowLog, RowValue::Bool(v)) => config.show_log = *v,
            (ConfigField::DiagnosticsIntervalMs, RowValue::Text(text)) => {
                config.diagnostics_interval_ms = text
                    .trim()
                    .parse()
                    .map_err(|_| format!("诊断间隔不是有效整数：{text:?}"))?;
            }
            (ConfigField::Capture, RowValue::Text(text)) => {
                config.capture = text
                    .trim()
                    .parse()
                    .map_err(|error| format!("Capture 映射无效：{error}"))?;
            }
            (ConfigField::Home, RowValue::Text(text)) => {
                config.home = text
                    .trim()
                    .parse()
                    .map_err(|error| format!("Home 映射无效：{error}"))?;
            }
            (ConfigField::ResetMouse, RowValue::Text(text)) => {
                config.reset_mouse = text
                    .trim()
                    .parse()
                    .map_err(|error| format!("重新居中映射无效：{error}"))?;
            }
            (ConfigField::ActiveGyro, RowValue::Text(text)) => {
                config.active_gyro = text
                    .trim()
                    .parse()
                    .map_err(|error| format!("激活体感映射无效：{error}"))?;
            }
            (ConfigField::GyroHoldToggle, RowValue::Bool(v)) => config.gyro_hold_toggle = *v,
            _ => return Err("配置行控件类型不匹配".to_owned()),
        }
    }
    if address_seen {
        config.dsu_listen_address = if ip.contains(':') {
            format!("[{ip}]:{port}")
        } else {
            format!("{ip}:{port}")
        };
    }
    config.validate().map_err(|error| error.to_string())?;
    Ok(config)
}

struct SkinBrushes {
    background: HBRUSH,
    button: HBRUSH,
    button_pressed: HBRUSH,
    border: HBRUSH,
    log: HBRUSH,
}

impl SkinBrushes {
    unsafe fn new(palette: Palette) -> Self {
        Self {
            background: CreateSolidBrush(palette.background),
            button: CreateSolidBrush(palette.button_background),
            button_pressed: CreateSolidBrush(palette.pressed_button_background()),
            border: CreateSolidBrush(palette.border),
            log: CreateSolidBrush(palette.log_background),
        }
    }

    unsafe fn destroy(&self) {
        DeleteObject(self.background);
        DeleteObject(self.button);
        DeleteObject(self.button_pressed);
        DeleteObject(self.border);
        DeleteObject(self.log);
    }
}

struct AppState {
    config_path: PathBuf,
    config: Config,
    updates: Receiver<UiUpdate>,
    commands: Sender<UiCommand>,
    slots: [HWND; 4],
    connected_bitmaps: [isize; 5],
    empty_bitmap: isize,
    locate: [HWND; 4],
    log: HWND,
    passive_scan: HWND,
    start_tray: HWND,
    right_controls: Vec<HWND>,
    table: HWND,
    profile_arrow: HWND,
    profile_rename_edit: HWND,
    profile_add: HWND,
    profile_apply: HWND,
    profiles: Vec<ProfileEntry>,
    selected_profile: usize,
    active_profile: usize,
    profile_click_pending: bool,
    profile_rename_active: bool,
    profile_rename_busy: bool,
    title_icon: isize,
    titlebar_hover: u8,
    titlebar_pressed: u8,
    titlebar_tracking: bool,
    device_notify: *mut core::ffi::c_void,
    passive_scan_enabled: bool,
    expanded: bool,
    controllers: Vec<ControllerInfo>,
    slot_connected: [Option<bool>; 4],
    slot_battery: [Option<u8>; 4],
    palette: Option<Palette>,
    brushes: Option<SkinBrushes>,
    acrylic: bool,
}

#[derive(Clone, Debug)]
struct ProfileEntry {
    name: String,
    path: PathBuf,
}

struct TableState {
    scroll: i32,
    viewport_height: i32,
    /// Offset of the mouse cursor from the scrollbar thumb's top while the
    /// thumb is being dragged.
    scroll_drag_offset: Option<i32>,
    labels: Vec<HWND>,
    values: Vec<HWND>,
    headers: Vec<(usize, HWND, HWND)>,
    mappings: [MappingConfig; 4],
    capture_row: Option<usize>,
    capture_armed: bool,
}

/// Starts the dashboard and the controller/DSU loop on a worker thread.
pub fn run<F>(config_path: PathBuf, config: Config, worker: F) -> std::io::Result<()>
where
    F: FnOnce(Sender<UiUpdate>, Receiver<UiCommand>) + Send + 'static,
{
    let (update_tx, update_rx) = mpsc::channel();
    let (command_tx, command_rx) = mpsc::channel();
    let worker_thread = thread::spawn(move || worker(update_tx, command_rx));
    let result = unsafe { run_window(config_path, config, update_rx, command_tx.clone()) };
    let _ = command_tx.send(UiCommand::Shutdown);
    let _ = worker_thread.join();
    result
}

unsafe fn register_classes(instance: HINSTANCE) -> std::io::Result<()> {
    let icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON = LoadImageW(
        instance,
        std::ptr::without_provenance::<u16>(1),
        IMAGE_ICON,
        0,
        0,
        LR_DEFAULTSIZE,
    ) as _;
    let icon = if icon.is_null() {
        LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
    } else {
        icon
    };
    let cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
    let main_class_name = wide(CLASS);
    let table_class_name = wide(TABLE_CLASS);
    let profile_menu_class_name = wide(PROFILE_MENU_CLASS);
    let main_class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: icon,
        hCursor: cursor,
        // The main window paints its background in WM_ERASEBKGND (or leaves it
        // transparent for the DWM Acrylic backdrop), so it needs no class brush.
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: main_class_name.as_ptr(),
        hIconSm: icon,
    };
    let table_class = WNDCLASSEXW {
        lpfnWndProc: Some(table_proc),
        lpszClassName: table_class_name.as_ptr(),
        ..main_class
    };
    let profile_menu_class = WNDCLASSEXW {
        lpfnWndProc: Some(profile_menu_proc),
        lpszClassName: profile_menu_class_name.as_ptr(),
        ..main_class
    };
    if RegisterClassExW(&main_class) == 0
        || RegisterClassExW(&table_class) == 0
        || RegisterClassExW(&profile_menu_class) == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Turns on the Windows 11 Desktop Acrylic backdrop for the whole window.
///
/// The system backdrop only paints behind the DWM frame; extending the frame
/// over the entire client area (negative margins) lets the *black* client
/// painting in `WM_PAINT` act as transparent glass so the backdrop shows
/// through. Returns `false` on systems without the backdrop attribute so the
/// caller can fall back to the solid Light background.
unsafe fn enable_acrylic(hwnd: HWND) -> bool {
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let extended = DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0;
    let backdrop = DWMSBT_TRANSIENTWINDOW;
    let enabled = DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE,
        &backdrop as *const i32 as *const core::ffi::c_void,
        std::mem::size_of::<i32>() as u32,
    ) >= 0;
    if enabled {
        true
    } else {
        if extended {
            let none = MARGINS::default();
            DwmExtendFrameIntoClientArea(hwnd, &none);
        }
        false
    }
}

fn client_height_for(expanded: bool, show_log: bool) -> i32 {
    if expanded || show_log {
        CLIENT_HEIGHT
    } else {
        COMPACT_CLIENT_HEIGHT
    }
}

fn bottom_row_y_for(show_log: bool) -> i32 {
    if show_log {
        BOTTOM_ROW_Y
    } else {
        COMPACT_BOTTOM_ROW_Y
    }
}

/// The window is fully client-drawn (see `WM_NCCALCSIZE`), so its outer size is
/// exactly the content width by the content height plus our title bar.
fn window_size_for_client(client_width: i32, client_height: i32) -> (i32, i32) {
    (client_width, client_height + TITLEBAR_HEIGHT)
}

unsafe fn resize_main_window(hwnd: HWND, expanded: bool, show_log: bool) {
    let client_width = if expanded {
        EXPANDED_CLIENT_WIDTH
    } else {
        COLLAPSED_CLIENT_WIDTH
    };
    let (width, height) =
        window_size_for_client(client_width, client_height_for(expanded, show_log));
    let mut rect: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut rect);
    SetWindowPos(
        hwnd,
        std::ptr::null_mut(),
        rect.left,
        rect.top,
        width,
        height,
        SWP_NOZORDER,
    );
}

/// Shows/hides the log box, moves the bottom control row up into the freed
/// space (or back down) and resizes the window when possible.
unsafe fn layout_log_visibility(hwnd: HWND, state: &mut AppState) {
    let show_log = state.config.show_log;
    ShowWindow(state.log, if show_log { SW_SHOW } else { SW_HIDE });
    let bottom_y = bottom_row_y_for(show_log) + TITLEBAR_HEIGHT;
    MoveWindow(
        state.passive_scan,
        PASSIVE_SCAN_X,
        bottom_y,
        BOTTOM_TOGGLE_WIDTH,
        17,
        1,
    );
    MoveWindow(
        state.start_tray,
        TRAY_TOGGLE_X,
        bottom_y,
        BOTTOM_TOGGLE_WIDTH,
        17,
        1,
    );
    let gear = GetDlgItem(hwnd, ID_FOLD as i32);
    if !gear.is_null() {
        MoveWindow(gear, GEAR_X, bottom_y, GEAR_SIZE, GEAR_SIZE, 1);
    }
    let profile_y = bottom_y + 20;
    MoveWindow(state.profile_arrow, 12, profile_y, 96, 20, 1);
    // Keep the rounded selector card visible underneath so the edit field
    // blends into it instead of showing a square native EDIT frame. The inset
    // also aligns the native single-line text with the owner-drawn caption
    // (8px left, 4px from the card top).
    MoveWindow(state.profile_rename_edit, 20, profile_y + 4, 84, 14, 1);
    MoveWindow(state.profile_add, 112, profile_y, 24, 20, 1);
    MoveWindow(state.profile_apply, 142, profile_y, 64, 20, 1);
    resize_main_window(hwnd, state.expanded, show_log);
}

unsafe fn run_window(
    config_path: PathBuf,
    config: Config,
    updates: Receiver<UiUpdate>,
    commands: Sender<UiCommand>,
) -> std::io::Result<()> {
    let instance = GetModuleHandleW(std::ptr::null());
    if instance.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    register_classes(instance)?;
    // No WS_CAPTION / WS_SYSMENU: DWM would draw its own caption buttons
    // (including the disabled maximise box) over the custom title bar.
    // WS_THICKFRAME stays so DWM still provides the shadow, rounded corners
    // and the frame needed by the Acrylic backdrop; resize hit-testing is
    // suppressed in WM_NCHITTEST because the dashboard has a fixed size.
    let style: u32 = WS_OVERLAPPED | WS_THICKFRAME | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let (width, height) = window_size_for_client(
        COLLAPSED_CLIENT_WIDTH,
        client_height_for(false, config.show_log),
    );
    let hwnd = CreateWindowExW(
        WS_EX_APPWINDOW,
        wide(CLASS).as_ptr(),
        wide(TITLE).as_ptr(),
        style,
        0x80000000u32 as i32,
        0x80000000u32 as i32,
        width,
        height,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        instance,
        std::ptr::null(),
    );
    if hwnd.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let acrylic = enable_acrylic(hwnd);
    // The whole window is client-drawn; ask DWM for rounded corners so the
    // borderless frame matches the previous native caption look.
    let corner = DWMWCP_ROUND;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        &corner as *const i32 as *const core::ffi::c_void,
        std::mem::size_of::<i32>() as u32,
    );
    let icon = LoadImageW(
        instance,
        std::ptr::without_provenance::<u16>(1),
        IMAGE_ICON,
        0,
        0,
        LR_DEFAULTSIZE,
    );
    let title_icon = LoadImageW(
        instance,
        std::ptr::without_provenance::<u16>(1),
        IMAGE_ICON,
        TITLEBAR_ICON_SIZE,
        TITLEBAR_ICON_SIZE,
        0,
    );
    let title_icon = if title_icon.is_null() {
        icon as isize
    } else {
        title_icon as isize
    };
    if !icon.is_null() {
        SendMessageW(
            hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::WM_SETICON,
            0,
            icon as isize,
        );
        SendMessageW(
            hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::WM_SETICON,
            1,
            icon as isize,
        );
    }
    let palette = Some(LIGHT);
    let brushes = Some(SkinBrushes::new(LIGHT));
    let controls = match create_controls(hwnd, instance, &config, palette, acrylic) {
        Ok(controls) => controls,
        Err(error) => {
            DestroyWindow(hwnd);
            return Err(error);
        }
    };
    let connected_bitmap = load_bitmap(2);
    let empty_bitmap = load_bitmap(3);
    let passive_scan_enabled = config.passive_scan;
    let start_in_tray = config.start_in_tray;
    let config_msg = format!("配置文件：{}\r\n", config_path.display());
    let profiles = load_profiles(&config_path);
    let active_profile = load_active_profile_index(&config_path, &profiles);
    let profile_controls = controls.7;
    let state = Box::new(AppState {
        config_path,
        config,
        updates,
        commands,
        slots: controls.0,
        connected_bitmaps: [
            connected_bitmap,
            connected_bitmap,
            load_bitmap(4),
            load_bitmap(5),
            load_bitmap(6),
        ],
        empty_bitmap,
        locate: controls.1,
        log: controls.2,
        passive_scan: controls.3,
        start_tray: controls.4,
        right_controls: controls.5,
        table: controls.6,
        profile_arrow: profile_controls[0],
        profile_rename_edit: profile_controls[1],
        profile_add: profile_controls[2],
        profile_apply: profile_controls[3],
        profiles,
        selected_profile: active_profile,
        active_profile,
        profile_click_pending: false,
        profile_rename_active: false,
        profile_rename_busy: false,
        title_icon,
        titlebar_hover: 0,
        titlebar_pressed: 0,
        titlebar_tracking: false,
        device_notify: std::ptr::null_mut(),
        passive_scan_enabled,
        expanded: false,
        controllers: Vec::new(),
        slot_connected: [None; 4],
        slot_battery: [None; 4],
        palette,
        brushes,
        acrylic,
    });
    // 监听 HID 设备接口变化，避免通过周期性全量枚举 HID 设备来发现新手柄（会卡顿鼠标）。
    let hid_filter = DEV_BROADCAST_DEVICEINTERFACE_W {
        dbcc_size: std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
        dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE,
        dbcc_reserved: 0,
        dbcc_classguid: windows_sys::core::GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030),
        dbcc_name: [0],
    };
    let notify = RegisterDeviceNotificationW(
        hwnd,
        &hid_filter as *const _ as *const core::ffi::c_void,
        DEVICE_NOTIFY_WINDOW_HANDLE,
    );
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    let state = get_state(hwnd);
    if let Some(profile) = state.profiles.get(active_profile) {
        SetWindowTextW(
            state.profile_arrow,
            wide(&format!("{}  v", profile.name)).as_ptr(),
        );
    }
    state.device_notify = notify;
    update_slots(state);
    SetTimer(hwnd, ID_TIMER, 250, None);
    add_tray_icon(hwnd);
    if start_in_tray {
        ShowWindow(hwnd, windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
    }
    append_text(get_state(hwnd).log, &config_msg);
    let mut message: MSG = std::mem::zeroed();
    loop {
        let result = GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
        if result <= 0 {
            break;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    Ok(())
}

struct Controls(
    [HWND; 4],
    [HWND; 4],
    HWND,
    HWND,
    HWND,
    Vec<HWND>,
    HWND,
    [HWND; 4],
);

unsafe fn create_controls(
    parent: HWND,
    instance: HINSTANCE,
    config: &Config,
    palette: Option<Palette>,
    acrylic: bool,
) -> std::io::Result<Controls> {
    let font = GetStockObject(DEFAULT_GUI_FONT);
    let create =
        |class: &str, text: &str, x, y, width, height, id, ctl_style: u32, ex: u32| -> HWND {
            // Checkboxes are converted to owner-drawn toggle switches too;
            // keep only group boxes (type 0x7) as native BS_GROUPBOX controls.
            let plain_button = class == "BUTTON" && (ctl_style & 0x000f) != BS_GROUPBOX as u32;
            let style = if palette.is_some() && plain_button {
                (ctl_style & !0x000f) | BS_OWNERDRAW as u32
            } else {
                ctl_style
            };
            let hwnd = CreateWindowExW(
                ex,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y + TITLEBAR_HEIGHT,
                width,
                height,
                parent,
                id as *mut std::ffi::c_void,
                instance,
                std::ptr::null(),
            );
            if !hwnd.is_null() {
                SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
            }
            hwnd
        };

    // 左侧主面板（复刻原版 289x308 区域）
    let group = create(
        "BUTTON",
        "已连接手柄",
        12,
        12,
        262,
        112,
        0,
        windows_sys::Win32::UI::WindowsAndMessaging::BS_GROUPBOX as u32,
        0,
    );
    if group.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    subclass_acrylic_child(group, CHILD_KIND_GROUPBOX);
    let mut slots = [std::ptr::null_mut(); 4];
    let mut locate = [std::ptr::null_mut(); 4];
    for index in 0..4 {
        let x = 18 + index as i32 * 64;
        slots[index] = create(
            "STATIC",
            "",
            x,
            34,
            58,
            59,
            ID_SLOT_BASE + index,
            SS_BITMAP,
            0,
        );
        locate[index] = create(
            "BUTTON",
            "定位",
            x,
            97,
            58,
            20,
            ID_LOCATE_BASE + index,
            WS_TABSTOP | BS_PUSHBUTTON as u32,
            0,
        );
        subclass_acrylic_child(slots[index], CHILD_KIND_SLOT);
    }
    create(
        "BUTTON",
        "添加手柄",
        12,
        132,
        76,
        20,
        ID_ADD,
        WS_TABSTOP | BS_PUSHBUTTON as u32,
        0,
    );
    create(
        "BUTTON",
        "自动校准",
        94,
        132,
        76,
        20,
        ID_CALIBRATE,
        WS_TABSTOP | BS_PUSHBUTTON as u32,
        0,
    );
    let minimize = create(
        "BUTTON",
        "最小化到托盘",
        176,
        132,
        98,
        20,
        ID_MINIMIZE_TRAY,
        WS_TABSTOP | BS_PUSHBUTTON as u32,
        0,
    );
    let log = create(
        "EDIT",
        "",
        12,
        156,
        262,
        88,
        ID_LOG,
        WS_TABSTOP | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL,
        WS_EX_CLIENTEDGE,
    );
    let bottom_y = bottom_row_y_for(config.show_log);
    let passive = create(
        "BUTTON",
        "被动扫描",
        PASSIVE_SCAN_X,
        bottom_y,
        BOTTOM_TOGGLE_WIDTH,
        17,
        ID_PASSIVE_SCAN,
        WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        0,
    );
    let tray = create(
        "BUTTON",
        "托盘启动",
        TRAY_TOGGLE_X,
        bottom_y,
        BOTTOM_TOGGLE_WIDTH,
        17,
        ID_START_TRAY,
        WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        0,
    );
    // Settings gear button in the bottom-right corner of the main panel.
    let fold = create(
        "BUTTON",
        "设置",
        GEAR_X,
        bottom_y,
        GEAR_SIZE,
        GEAR_SIZE,
        ID_FOLD,
        WS_TABSTOP | BS_PUSHBUTTON as u32 | BS_FLAT as u32,
        0,
    );
    let profile_y = bottom_y + 20;
    let profile_arrow = create(
        "BUTTON",
        &format!("{DEFAULT_PROFILE_NAME}  v"),
        12,
        profile_y,
        96,
        20,
        ID_PROFILE_ARROW,
        WS_TABSTOP | BS_OWNERDRAW as u32,
        0,
    );
    let profile_rename_edit = create(
        "EDIT",
        "",
        20,
        profile_y + 4,
        84,
        14,
        ID_PROFILE_RENAME_COMMIT,
        WS_TABSTOP | ES_AUTOHSCROLL as u32,
        0,
    );
    let profile_add = create(
        "BUTTON",
        "+",
        112,
        profile_y,
        24,
        20,
        ID_PROFILE_ADD,
        WS_TABSTOP | BS_OWNERDRAW as u32,
        0,
    );
    let profile_apply = create(
        "BUTTON",
        "应用配置",
        142,
        profile_y,
        64,
        20,
        ID_PROFILE_APPLY,
        WS_TABSTOP | BS_OWNERDRAW as u32,
        0,
    );
    for handle in slots.iter().chain(locate.iter()).chain(
        [
            log,
            passive,
            tray,
            minimize,
            fold,
            profile_arrow,
            profile_rename_edit,
            profile_add,
            profile_apply,
        ]
        .iter(),
    ) {
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
    }
    subclass_acrylic_child(log, CHILD_KIND_OPAQUE);
    subclass_acrylic_child(profile_arrow, CHILD_KIND_PROFILE_ARROW);
    subclass_acrylic_child(profile_rename_edit, CHILD_KIND_PROFILE_RENAME);
    ShowWindow(profile_rename_edit, SW_HIDE);
    SendMessageW(profile_rename_edit, 0x00C5, 40, 0); // EM_SETLIMITTEXT
    if acrylic {
        // Clip the log box (including its native scrollbar) to a rounded
        // outline; the client area itself is painted translucent white.
        let region = CreateRoundRectRgn(0, 0, 263, 89, 12, 12);
        if !region.is_null() {
            SetWindowRgn(log, region, 1);
        }
    }
    if !config.show_log {
        ShowWindow(log, SW_HIDE);
    }
    set_toggle_checked(passive, config.passive_scan);
    set_toggle_checked(tray, config.start_in_tray);

    // 右侧 Config 面板（默认隐藏，点击折叠标签后展开）
    let mut right_controls = Vec::new();
    right_controls.push(create(
        "BUTTON",
        "配置",
        292,
        12,
        304,
        242,
        0,
        windows_sys::Win32::UI::WindowsAndMessaging::BS_GROUPBOX as u32,
        0,
    ));
    let table = create(
        TABLE_CLASS,
        "",
        296,
        29,
        TABLE_WIDTH,
        TABLE_VIEWPORT_HEIGHT,
        0,
        WS_TABSTOP | WS_CLIPCHILDREN,
        0,
    );
    right_controls.push(table);
    right_controls.push(create(
        "BUTTON",
        "应用",
        527,
        262,
        61,
        21,
        ID_APPLY,
        WS_TABSTOP | BS_PUSHBUTTON as u32,
        0,
    ));
    if right_controls.iter().any(|handle| handle.is_null()) {
        return Err(std::io::Error::last_os_error());
    }
    subclass_acrylic_child(right_controls[0], CHILD_KIND_GROUPBOX);
    for &handle in &right_controls {
        ShowWindow(handle, SW_HIDE);
    }
    init_table(table, parent, instance, config, palette);
    Ok(Controls(
        slots,
        locate,
        log,
        passive,
        tray,
        right_controls,
        table,
        [
            profile_arrow,
            profile_rename_edit,
            profile_add,
            profile_apply,
        ],
    ))
}

unsafe fn init_table(
    table: HWND,
    parent: HWND,
    instance: HINSTANCE,
    config: &Config,
    palette: Option<Palette>,
) {
    let font = GetStockObject(DEFAULT_GUI_FONT);
    let mut labels = Vec::with_capacity(CONFIG_ROWS.len());
    let mut values = Vec::with_capacity(CONFIG_ROWS.len());
    let mut headers = Vec::with_capacity(CONFIG_SECTIONS.len());
    for &(row_index, title) in CONFIG_SECTIONS {
        let y = section_y(row_index);
        let label = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE,
            3,
            y,
            105,
            18,
            table,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        let rule = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | 0x10, // SS_ETCHEDHORZ
            110,
            y + 8,
            168,
            2,
            table,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        SendMessageW(label, WM_SETFONT, font as usize, 1);
        if label.is_null() || rule.is_null() {
            return;
        }
        subclass_acrylic_child(label, CHILD_KIND_TRANSPARENT);
        subclass_acrylic_child(rule, CHILD_KIND_TRANSPARENT);
        headers.push((row_index, label, rule));
    }
    for (index, row) in CONFIG_ROWS.iter().enumerate() {
        let y = row_y(index) + 1;
        let (label_left, label_width, control_left, control_width) = row_geometry(row.field);
        let label = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide(row.key).as_ptr(),
            WS_CHILD | WS_VISIBLE,
            label_left,
            y,
            label_width,
            18,
            table,
            (ID_CONFIG_ROW_BASE + index * 2) as *mut std::ffi::c_void,
            instance,
            std::ptr::null(),
        );
        let (class, ctl_style, ex_style) = match row.kind {
            RowKind::CheckBox => ("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, 0),
            RowKind::Text => ("EDIT", WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32, 0),
            RowKind::Mapping | RowKind::Tabs => (
                "BUTTON",
                WS_TABSTOP
                    | if palette.is_some() {
                        BS_OWNERDRAW as u32
                    } else {
                        BS_PUSHBUTTON as u32
                    },
                0,
            ),
        };
        let mapping = row_mapping(config, row.field);
        let value_text = if row.kind == RowKind::Mapping {
            mapping_label(mapping, row.field)
        } else {
            String::new()
        };
        let display_text = if row.kind == RowKind::Mapping {
            mapping_button_text(mapping, row.field)
        } else {
            value_text
        };
        let value = CreateWindowExW(
            ex_style,
            wide(class).as_ptr(),
            wide(&display_text).as_ptr(),
            WS_CHILD | WS_VISIBLE | ctl_style,
            control_left,
            y,
            control_width,
            18,
            table,
            (ID_CONFIG_ROW_BASE + index * 2 + 1) as *mut std::ffi::c_void,
            instance,
            std::ptr::null(),
        );
        if row.kind == RowKind::Mapping && !value.is_null() {
            let original = SetWindowLongPtrW(
                value,
                windows_sys::Win32::UI::WindowsAndMessaging::GWLP_WNDPROC,
                mapping_value_proc as *const () as usize as isize,
            );
            SetWindowLongPtrW(value, GWLP_USERDATA, original);
        }
        if row.kind == RowKind::Tabs && !value.is_null() {
            let original = SetWindowLongPtrW(
                value,
                windows_sys::Win32::UI::WindowsAndMessaging::GWLP_WNDPROC,
                tabs_value_proc as *const () as usize as isize,
            );
            SetWindowLongPtrW(value, GWLP_USERDATA, original);
        }
        SendMessageW(label, WM_SETFONT, font as usize, 1);
        SendMessageW(value, WM_SETFONT, font as usize, 1);
        subclass_acrylic_child(label, CHILD_KIND_TRANSPARENT);
        match row.kind {
            RowKind::CheckBox => {}
            RowKind::Text => subclass_acrylic_child(value, CHILD_KIND_OPAQUE),
            RowKind::Mapping | RowKind::Tabs => {
                subclass_acrylic_child(value, CHILD_KIND_TRANSPARENT)
            }
        }
        match row_value(config, row.field) {
            RowValue::Bool(checked) => {
                set_toggle_checked(value, checked);
            }
            RowValue::Text(text) => {
                let text = if row.kind == RowKind::Mapping {
                    mapping_button_text(mapping, row.field)
                } else {
                    text
                };
                SetWindowTextW(value, wide(&text).as_ptr());
            }
        }
        labels.push(label);
        values.push(value);
    }
    let table_state = Box::new(TableState {
        scroll: 0,
        viewport_height: TABLE_VIEWPORT_HEIGHT,
        scroll_drag_offset: None,
        labels,
        values,
        headers,
        mappings: [
            config.capture,
            config.home,
            config.reset_mouse,
            config.active_gyro,
        ],
        capture_row: None,
        capture_armed: false,
    });
    SetWindowLongPtrW(table, GWLP_USERDATA, Box::into_raw(table_state) as isize);
    layout_table(table);
    // 确保表头焦点落回主窗口。
    let _ = parent;
}

unsafe fn table_state<'a>(table: HWND) -> Option<&'a mut TableState> {
    let ptr = GetWindowLongPtrW(table, GWLP_USERDATA) as *mut TableState;
    (!ptr.is_null()).then(|| &mut *ptr)
}

fn max_scroll() -> i32 {
    (table_content_height() + TABLE_BOTTOM_PADDING - TABLE_VIEWPORT_HEIGHT).max(0)
}

/// Returns `(track_top, thumb_travel, thumb_height)` for the custom scrollbar.
fn scrollbar_thumb_metrics(viewport_height: i32) -> (i32, i32, i32) {
    let track_top = SCROLLBAR_ARROW_HEIGHT;
    let track_length = (viewport_height - SCROLLBAR_ARROW_HEIGHT * 2).max(1);
    let thumb_height = (track_length * viewport_height / table_content_height().max(1))
        .max(SCROLLBAR_MIN_THUMB)
        .min(track_length);
    let travel = (track_length - thumb_height).max(0);
    (track_top, travel, thumb_height)
}

fn scrollbar_thumb_top(viewport_height: i32, scroll: i32) -> i32 {
    let (track_top, travel, _) = scrollbar_thumb_metrics(viewport_height);
    let max = max_scroll().max(1);
    track_top + travel * scroll.clamp(0, max_scroll()) / max
}

/// Result of hit-testing a mouse position against the custom scrollbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScrollBarHit {
    UpArrow,
    DownArrow,
    AboveThumb,
    BelowThumb,
    /// Cursor offset from the thumb's top edge, in pixels.
    Thumb(i32),
    None,
}

fn scrollbar_hit(x: i32, y: i32, width: i32, viewport_height: i32, scroll: i32) -> ScrollBarHit {
    if x < width - SCROLLBAR_WIDTH || y < 0 || y >= viewport_height {
        return ScrollBarHit::None;
    }
    if y < SCROLLBAR_ARROW_HEIGHT {
        return ScrollBarHit::UpArrow;
    }
    if y >= viewport_height - SCROLLBAR_ARROW_HEIGHT {
        return ScrollBarHit::DownArrow;
    }
    let thumb_top = scrollbar_thumb_top(viewport_height, scroll);
    let (_, _, thumb_height) = scrollbar_thumb_metrics(viewport_height);
    if y < thumb_top {
        ScrollBarHit::AboveThumb
    } else if y >= thumb_top + thumb_height {
        ScrollBarHit::BelowThumb
    } else {
        ScrollBarHit::Thumb(y - thumb_top)
    }
}

fn scroll_from_thumb_top(thumb_top: i32, viewport_height: i32) -> i32 {
    let (track_top, travel, _) = scrollbar_thumb_metrics(viewport_height);
    if travel <= 0 {
        return 0;
    }
    let clamped = (thumb_top - track_top).clamp(0, travel);
    let max = max_scroll();
    ((i64::from(clamped) * i64::from(max) + i64::from(travel) / 2) / i64::from(travel)) as i32
}

unsafe fn set_table_scroll(hwnd: HWND, next: i32) {
    let next = next.clamp(0, max_scroll());
    if let Some(state) = table_state(hwnd) {
        if state.scroll == next {
            return;
        }
        state.scroll = next;
    }
    layout_table(hwnd);
}

unsafe fn scroll_table_by(hwnd: HWND, delta: i32) {
    let current = table_state(hwnd).map(|state| state.scroll).unwrap_or(0);
    set_table_scroll(hwnd, current + delta);
}

fn section_y(row_index: usize) -> i32 {
    row_index as i32 * ROW_HEIGHT
        + CONFIG_SECTIONS
            .iter()
            .take_while(|(start, _)| *start < row_index)
            .count() as i32
            * SECTION_HEIGHT
}

fn row_y(row_index: usize) -> i32 {
    row_index as i32 * ROW_HEIGHT
        + CONFIG_SECTIONS
            .iter()
            .take_while(|(start, _)| *start <= row_index)
            .count() as i32
            * SECTION_HEIGHT
}

fn table_content_height() -> i32 {
    CONFIG_ROWS.len() as i32 * ROW_HEIGHT + CONFIG_SECTIONS.len() as i32 * SECTION_HEIGHT
}

unsafe fn layout_table(table: HWND) {
    let Some(state) = table_state(table) else {
        return;
    };
    let scroll = state.scroll.clamp(0, max_scroll());
    state.scroll = scroll;
    for &(row_index, label, rule) in &state.headers {
        let y = section_y(row_index) - scroll;
        let visible = y + SECTION_HEIGHT > 0 && y < state.viewport_height;
        ShowWindow(label, if visible { SW_SHOW } else { SW_HIDE });
        ShowWindow(rule, if visible { SW_SHOW } else { SW_HIDE });
        MoveWindow(label, 3, y, 105, 18, 0);
        MoveWindow(rule, 110, y + 8, 168, 2, 0);
    }
    for (index, (&label, &value)) in state.labels.iter().zip(state.values.iter()).enumerate() {
        let y = row_y(index) + 1 - scroll;
        let visible = y + 18 > 0 && y < state.viewport_height;
        ShowWindow(label, if visible { SW_SHOW } else { SW_HIDE });
        ShowWindow(value, if visible { SW_SHOW } else { SW_HIDE });
        let (label_left, label_width, control_left, control_width) =
            row_geometry(CONFIG_ROWS[index].field);
        MoveWindow(label, label_left, y, label_width, 18, 0);
        MoveWindow(value, control_left, y, control_width, 18, 0);
    }
    // Moving transparent child windows over the Acrylic surface can leave
    // stale pixels (old header rules/labels) behind; force a full repaint of
    // the table and all of its children after every scroll step.
    RedrawWindow(
        table,
        std::ptr::null(),
        std::ptr::null_mut(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}

const PRO_BUTTONS: &[(u8, &str)] = &[
    (0, "方向下"),
    (1, "方向右"),
    (2, "方向左"),
    (3, "方向上"),
    (6, "-"),
    (7, "HOME"),
    (8, "+"),
    (9, "Capture"),
    (10, "L3"),
    (11, "L"),
    (12, "ZL"),
    (13, "B"),
    (14, "A"),
    (15, "Y"),
    (16, "X"),
    (17, "R3"),
    (18, "R"),
    (19, "ZR"),
];

unsafe fn set_mapping_row(table: HWND, row: usize, mapping: MappingConfig) {
    if let Some(state) = table_state(table) {
        if let Some(index) = mapping_index(CONFIG_ROWS[row].field) {
            state.mappings[index] = mapping;
            SetWindowTextW(
                state.values[row],
                wide(&mapping_button_text(mapping, CONFIG_ROWS[row].field)).as_ptr(),
            );
            state.capture_row = None;
            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(table, ID_CAPTURE_TIMER);
        }
    }
}

unsafe extern "system" fn mapping_value_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let old_proc = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if message == windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN {
        let id = GetDlgCtrlID(hwnd) as usize;
        if id > ID_CONFIG_ROW_BASE {
            let row = (id - ID_CONFIG_ROW_BASE - 1) / 2;
            let x = (lparam & 0xffff) as u16 as i16;
            if row < CONFIG_ROWS.len() && mapping_index(CONFIG_ROWS[row].field).is_some() && x >= 96
            {
                show_mapping_menu(GetParent(hwnd), row, hwnd);
                return 0;
            }
        }
    }
    if message == WM_MBUTTONDOWN {
        let id = GetDlgCtrlID(hwnd) as usize;
        if id > ID_CONFIG_ROW_BASE {
            let row = (id - ID_CONFIG_ROW_BASE - 1) / 2;
            if row < CONFIG_ROWS.len() && mapping_index(CONFIG_ROWS[row].field).is_some() {
                let mapping = default_mapping(CONFIG_ROWS[row].field);
                set_mapping_row(GetParent(hwnd), row, mapping);
                return 0;
            }
        }
    }
    let old_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(old_proc);
    CallWindowProcW(Some(old_proc), hwnd, message, wparam, lparam)
}

unsafe fn current_gyro_output_mode(hwnd: HWND) -> GyroOutputMode {
    GyroOutputMode::parse(&get_window_text(hwnd)).unwrap_or_default()
}

unsafe fn set_gyro_output_mode_control(hwnd: HWND, mode: GyroOutputMode) {
    SetWindowTextW(hwnd, wide(mode.serialize()).as_ptr());
    RedrawWindow(
        hwnd,
        std::ptr::null(),
        std::ptr::null_mut(),
        RDW_INVALIDATE | RDW_UPDATENOW,
    );
}

unsafe extern "system" fn tabs_value_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let old_proc = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    let id = GetDlgCtrlID(hwnd) as usize;
    if is_tabs_control_id(id) {
        match message {
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xffff) as u16 as i16 as i32;
                let mut rect: RECT = std::mem::zeroed();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    let width = (rect.right - rect.left).max(1);
                    if let Some(mode) = gyro_output_mode_at(x, width) {
                        SetFocus(hwnd);
                        set_gyro_output_mode_control(hwnd, mode);
                    }
                }
                return 0;
            }
            WM_KEYDOWN => {
                let next = match wparam as u32 {
                    0x24 => Some(GYRO_TABS[0]),                   // VK_HOME
                    0x23 => Some(GYRO_TABS[GYRO_TABS.len() - 1]), // VK_END
                    0x25 => Some(next_gyro_output_mode(
                        // VK_LEFT
                        current_gyro_output_mode(hwnd),
                        -1,
                    )),
                    0x27 => Some(next_gyro_output_mode(
                        // VK_RIGHT
                        current_gyro_output_mode(hwnd),
                        1,
                    )),
                    _ => None,
                };
                if let Some(mode) = next {
                    set_gyro_output_mode_control(hwnd, mode);
                    return 0;
                }
            }
            _ => {}
        }
    }
    let old_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(old_proc);
    CallWindowProcW(Some(old_proc), hwnd, message, wparam, lparam)
}

unsafe fn show_mapping_menu(table: HWND, row: usize, button: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    AppendMenuW(menu, MF_STRING, 1, wide("未配置").as_ptr());
    for (index, (bit, name)) in PRO_BUTTONS.iter().enumerate() {
        AppendMenuW(
            menu,
            MF_STRING,
            index + 2,
            wide(&format!("{name}  (joy_{bit})")).as_ptr(),
        );
    }
    AppendMenuW(menu, MF_STRING, 100, wide("恢复默认").as_ptr());
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    GetWindowRect(button, &mut rect);
    let owner = GetParent(table);
    SetForegroundWindow(owner);
    let command = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        rect.left,
        rect.bottom,
        owner,
        std::ptr::null(),
    );
    PostMessageW(table, WM_NULL, 0, 0);
    DestroyMenu(menu);
    if command == 1 {
        set_mapping_row(table, row, MappingConfig::Disabled);
    } else if command == 100 {
        let mapping = default_mapping(CONFIG_ROWS[row].field);
        set_mapping_row(table, row, mapping);
    } else if command > 1 {
        if let Some((bit, _)) = PRO_BUTTONS.get(command as usize - 2) {
            set_mapping_row(table, row, MappingConfig::TargetButton(*bit));
        }
    }
}

unsafe extern "system" fn table_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_ERASEBKGND => {
            if parent_acrylic(hwnd) {
                // Leave the table background transparent so the Acrylic
                // backdrop shows between labels and fields.
                return 1;
            }
            if let Some((_, brushes)) = parent_skin(hwnd) {
                let mut rect: RECT = std::mem::zeroed();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    FillRect(wparam as HDC, &rect, brushes.background);
                }
                1
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.is_null() {
                let mut rect: RECT = std::mem::zeroed();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    let width = (rect.right - rect.left).max(1);
                    let height = (rect.bottom - rect.top).max(1);
                    if parent_acrylic(hwnd) {
                        FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
                    } else if let Some((_, brushes)) = parent_skin(hwnd) {
                        FillRect(dc, &rect, brushes.background);
                    }
                    let scroll = table_state(hwnd).map(|state| state.scroll).unwrap_or(0);
                    draw_table_scrollbar(dc, width, height, scroll);
                }
                EndPaint(hwnd, &paint);
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let dc = wparam as HDC;
            if let Some((palette, brushes)) = parent_skin(hwnd) {
                SetBkColor(dc, palette.background);
                SetTextColor(dc, palette.text);
                if parent_acrylic(hwnd) {
                    SetBkMode(dc, 1); // TRANSPARENT
                    return GetStockObject(HOLLOW_BRUSH) as LRESULT;
                }
                SetBkMode(dc, 2); // OPAQUE
                brushes.background as LRESULT
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_CTLCOLOREDIT => {
            let dc = wparam as HDC;
            if let Some((palette, brushes)) = parent_skin(hwnd) {
                SetBkColor(dc, palette.button_background);
                SetBkMode(dc, 2); // OPAQUE
                SetTextColor(dc, palette.button_text);
                brushes.button as LRESULT
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_CTLCOLORBTN => {
            let dc = wparam as HDC;
            if let Some((palette, brushes)) = parent_skin(hwnd) {
                SetBkColor(dc, palette.background);
                SetTextColor(dc, palette.text);
                if parent_acrylic(hwnd) {
                    SetBkMode(dc, 1); // TRANSPARENT
                    return GetStockObject(HOLLOW_BRUSH) as LRESULT;
                }
                brushes.background as LRESULT
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_DRAWITEM => {
            if lparam == 0 {
                return 0;
            }
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            if item.CtlType != ODT_BUTTON {
                return 0;
            }
            let Some((palette, brushes)) = parent_skin(hwnd) else {
                return 0;
            };
            draw_owner_button(item, palette, brushes);
            1
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xffff) as u16 as i16 as i32;
            let y = ((lparam >> 16) & 0xffff) as u16 as i16 as i32;
            let mut rect: RECT = std::mem::zeroed();
            if GetClientRect(hwnd, &mut rect) != 0 {
                let width = rect.right - rect.left;
                let height = (rect.bottom - rect.top).max(1);
                let scroll = table_state(hwnd).map(|state| state.scroll).unwrap_or(0);
                match scrollbar_hit(x, y, width, height, scroll) {
                    ScrollBarHit::UpArrow => {
                        scroll_table_by(hwnd, -ROW_HEIGHT);
                        return 0;
                    }
                    ScrollBarHit::DownArrow => {
                        scroll_table_by(hwnd, ROW_HEIGHT);
                        return 0;
                    }
                    ScrollBarHit::AboveThumb => {
                        scroll_table_by(hwnd, -TABLE_VIEWPORT_HEIGHT);
                        return 0;
                    }
                    ScrollBarHit::BelowThumb => {
                        scroll_table_by(hwnd, TABLE_VIEWPORT_HEIGHT);
                        return 0;
                    }
                    ScrollBarHit::Thumb(offset) => {
                        if let Some(state) = table_state(hwnd) {
                            state.scroll_drag_offset = Some(offset);
                        }
                        SetFocus(hwnd);
                        SetCapture(hwnd);
                        return 0;
                    }
                    ScrollBarHit::None => {}
                }
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let drag = table_state(hwnd).and_then(|state| state.scroll_drag_offset);
            if let Some(offset) = drag {
                let mut y = ((lparam >> 16) & 0xffff) as u16 as i16 as i32;
                // Coalesce any queued mouse moves so a fast drag stays
                // responsive instead of repainting once per stale position.
                let mut queued: MSG = std::mem::zeroed();
                while PeekMessageW(&mut queued, hwnd, WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE) != 0 {
                    y = ((queued.lParam >> 16) & 0xffff) as u16 as i16 as i32;
                }
                let mut rect: RECT = std::mem::zeroed();
                if GetClientRect(hwnd, &mut rect) != 0 {
                    let height = (rect.bottom - rect.top).max(1);
                    let scroll = scroll_from_thumb_top(y - offset, height);
                    set_table_scroll(hwnd, scroll);
                }
                return 0;
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_LBUTTONUP => {
            let dragging = table_state(hwnd)
                .map(|state| state.scroll_drag_offset.take().is_some())
                .unwrap_or(false);
            if dragging {
                ReleaseCapture();
                return 0;
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            if let Some(state) = table_state(hwnd) {
                state.scroll_drag_offset = None;
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xffff) as i16;
            let steps = i32::from(delta) / 120;
            scroll_table_by(hwnd, -steps * ROW_HEIGHT);
            0
        }
        WM_SIZE => {
            if let Some(state) = table_state(hwnd) {
                // WM_SIZE 的 LOWORD 是宽度，HIWORD 才是高度。
                state.viewport_height = (((lparam >> 16) & 0xffff) as i32).max(1);
            }
            layout_table(hwnd);
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xffff;
            let notification = ((wparam >> 16) & 0xffff) as u32;
            if notification == 0 {
                if let Some(index) = checkbox_row_index(id) {
                    if let Some(state) = table_state(hwnd) {
                        let handle = state.values[index];
                        let checked = !toggle_is_checked(handle);
                        set_toggle_checked(handle, checked);
                    }
                } else if let Some(row) = CONFIG_ROWS.iter().enumerate().position(|(index, row)| {
                    mapping_index(row.field).is_some() && ID_CONFIG_ROW_BASE + index * 2 + 1 == id
                }) {
                    if let Some(state) = table_state(hwnd) {
                        state.capture_row = Some(row);
                        state.capture_armed = false;
                        SetWindowTextW(state.values[row], wide("...").as_ptr());
                    }
                    SetTimer(hwnd, ID_CAPTURE_TIMER, 30, None);
                    return 0;
                }
            }
            if (ID_MAPPING_ARROW_BASE..ID_MAPPING_ARROW_BASE + 4).contains(&id) {
                let parent = GetParent(hwnd);
                if !parent.is_null() {
                    SendMessageW(parent, WM_COMMAND, wparam, lparam);
                }
                return 0;
            }
            let parent = GetParent(hwnd);
            if !parent.is_null() {
                SendMessageW(parent, WM_COMMAND, wparam, lparam);
            }
            0
        }
        WM_TIMER if wparam == ID_CAPTURE_TIMER => {
            if let Some(state) = table_state(hwnd) {
                if let Some(row) = state.capture_row {
                    if !state.capture_armed {
                        if !(1..=0xfe_u16).any(keyinput::is_key_down) {
                            state.capture_armed = true;
                        }
                    } else {
                        let mapping = [(1, 0x01), (2, 0x02), (3, 0x04), (4, 0x05), (5, 0x06)]
                            .into_iter()
                            .find(|(_, vk)| keyinput::is_key_down(*vk))
                            .map(|(button, _)| MappingConfig::Mouse(button))
                            .or_else(|| {
                                (0x07_u16..=0xfe)
                                    .find(|&vk| keyinput::is_key_down(vk))
                                    .map(MappingConfig::Key)
                            });
                        if let Some(mapping) = mapping {
                            set_mapping_row(hwnd, row, mapping);
                            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(
                                hwnd,
                                ID_CAPTURE_TIMER,
                            );
                        }
                    }
                }
            }
            0
        }
        WM_DESTROY => {
            if let Some(state) = table_state(hwnd) {
                drop(Box::from_raw(state as *mut TableState));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn collect_row_values(state: &TableState) -> Vec<(ConfigField, RowValue)> {
    CONFIG_ROWS
        .iter()
        .zip(state.values.iter())
        .map(|(row, &handle)| {
            let value = match row.kind {
                RowKind::CheckBox => RowValue::Bool(toggle_is_checked(handle)),
                RowKind::Text => RowValue::Text(get_window_text(handle)),
                RowKind::Mapping => {
                    RowValue::Text(state.mappings[mapping_index(row.field).unwrap()].serialize())
                }
                RowKind::Tabs => RowValue::Text(get_window_text(handle)),
            };
            (row.field, value)
        })
        .collect()
}

unsafe fn apply_config_panel(hwnd: HWND, state: &mut AppState) {
    let Some(table) = table_state(state.table) else {
        return;
    };
    if table.values.len() != CONFIG_ROWS.len() {
        append_text(state.log, "配置表格尚未初始化完成。\r\n");
        return;
    }
    let values = collect_row_values(table);
    let old_show_log = state.config.show_log;
    match apply_row_values(&state.config, &values) {
        Ok(config) => {
            let Some(profile_index) = resolve_selected_profile(state) else {
                show_error(
                    hwnd,
                    "请先从配置列表选择配置，或点击“+”新增配置。",
                    "保存失败",
                );
                return;
            };
            state.config = config.clone();
            state.selected_profile = profile_index;
            state.active_profile = profile_index;
            if let Err(error) = write_active_profile(state) {
                show_error(hwnd, &format!("无法保存配置文件：\n{error}"), "保存失败");
                return;
            }
            let new_show_log = config.show_log;
            if old_show_log != new_show_log {
                layout_log_visibility(hwnd, state);
            }
            let _ = state.commands.send(UiCommand::ApplyConfig(config));
            append_text(state.log, "配置已保存并应用，无需重启。\r\n");
        }
        Err(error) => show_error(hwnd, &format!("配置未保存：\n{error}"), "配置无效"),
    }
}

unsafe fn show_error(hwnd: HWND, text: &str, caption: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    MessageBoxW(
        hwnd,
        wide(text).as_ptr(),
        wide(caption).as_ptr(),
        MB_OK | MB_ICONERROR,
    );
}

/// Draws the owner-drawn title bar: app icon, title and the minimize / close
/// buttons. There is deliberately no maximize button, which is why the
/// native caption (which always shows a disabled maximize box on Windows 11)
/// is replaced by this strip.
unsafe fn draw_titlebar(hwnd: HWND, dc: HDC) {
    let Some(state) = state_mut(hwnd) else {
        return;
    };
    let mut rect: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut rect) == 0 {
        return;
    }
    let width = (rect.right - rect.left).max(1);
    let palette = state.palette.unwrap_or(LIGHT);
    let icon = state.title_icon;
    let hover = state.titlebar_hover;
    let pressed = state.titlebar_pressed;
    let active = if pressed != 0 && pressed == hover {
        pressed
    } else {
        0
    };
    let Some(mut dark) = alpha_surface(dc, width, TITLEBAR_HEIGHT) else {
        return;
    };
    let Some(light) = alpha_surface(dc, width, TITLEBAR_HEIGHT) else {
        return;
    };
    let bounds = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: TITLEBAR_HEIGHT,
    };
    let white = CreateSolidBrush(0x00FF_FFFF);
    if !white.is_null() {
        FillRect(light.dc, &bounds, white);
        DeleteObject(white);
    }
    let close_color = if hover == TITLEBAR_BUTTON_CLOSE || active == TITLEBAR_BUTTON_CLOSE {
        0x00FF_FFFF
    } else {
        palette.text
    };
    let minimize_center = f64::from(width) - f64::from(TITLEBAR_BUTTON_WIDTH * 3) / 2.0;
    let close_center = f64::from(width) - f64::from(TITLEBAR_BUTTON_WIDTH) / 2.0;
    let center_y = f64::from(TITLEBAR_HEIGHT) / 2.0;
    let font = GetStockObject(DEFAULT_GUI_FONT);
    for target in [dark.dc, light.dc] {
        let previous_font = if font.is_null() {
            None
        } else {
            Some(SelectObject(target, font))
        };
        if icon != 0 {
            DrawIconEx(
                target,
                12,
                (TITLEBAR_HEIGHT - TITLEBAR_ICON_SIZE) / 2,
                icon as _,
                TITLEBAR_ICON_SIZE,
                TITLEBAR_ICON_SIZE,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
        }
        SetBkMode(target, 1); // TRANSPARENT
        SetTextColor(target, palette.text);
        let label = wide(TITLE);
        let mut text_rect = RECT {
            left: 12 + TITLEBAR_ICON_SIZE + 8,
            top: 0,
            right: width - TITLEBAR_BUTTON_WIDTH * 2,
            bottom: TITLEBAR_HEIGHT,
        };
        DrawTextW(
            target,
            label.as_ptr(),
            label.len() as i32 - 1,
            &mut text_rect,
            0x0004 | 0x0020 | 0x0800, // DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
        );
        if let Some(previous_font) = previous_font {
            SelectObject(target, previous_font);
        }
    }
    for surface in [&dark, &light] {
        blend_strokes(
            surface,
            &[(
                minimize_center - 5.0,
                center_y,
                minimize_center + 5.0,
                center_y,
            )],
            0.7,
            palette.text,
        );
        blend_strokes(
            surface,
            &[
                (
                    close_center - 4.5,
                    center_y - 4.5,
                    close_center + 4.5,
                    center_y + 4.5,
                ),
                (
                    close_center + 4.5,
                    center_y - 4.5,
                    close_center - 4.5,
                    center_y + 4.5,
                ),
            ],
            0.7,
            close_color,
        );
    }
    dark.recover_opacity(&light);
    drop(light);
    let button_rect = |button: u8| {
        let right = if button == TITLEBAR_BUTTON_CLOSE {
            width
        } else {
            width - TITLEBAR_BUTTON_WIDTH
        };
        (
            f64::from(right - TITLEBAR_BUTTON_WIDTH) + 2.0,
            3.0,
            f64::from(right) - 2.0,
            f64::from(TITLEBAR_HEIGHT) - 3.0,
        )
    };
    if active == TITLEBAR_BUTTON_CLOSE {
        fill_overlay_rounded_rect(
            &dark,
            button_rect(TITLEBAR_BUTTON_CLOSE),
            5.0,
            TITLEBAR_CLOSE_HOVER_COLOR,
            255,
        );
    } else if hover == TITLEBAR_BUTTON_CLOSE {
        fill_overlay_rounded_rect(
            &dark,
            button_rect(TITLEBAR_BUTTON_CLOSE),
            5.0,
            TITLEBAR_CLOSE_HOVER_COLOR,
            220,
        );
    } else if active == TITLEBAR_BUTTON_MINIMIZE {
        fill_overlay_rounded_rect(
            &dark,
            button_rect(TITLEBAR_BUTTON_MINIMIZE),
            5.0,
            0x0000_0000,
            26,
        );
    } else if hover == TITLEBAR_BUTTON_MINIMIZE {
        fill_overlay_rounded_rect(
            &dark,
            button_rect(TITLEBAR_BUTTON_MINIMIZE),
            5.0,
            0x00FF_FFFF,
            96,
        );
    }
    dark.composite(0, 0);
}

fn titlebar_button_at(width: i32, x: i32, y: i32) -> u8 {
    if !(0..TITLEBAR_HEIGHT).contains(&y) || !(0..width).contains(&x) {
        return 0;
    }
    let close_left = width - TITLEBAR_BUTTON_WIDTH;
    if x >= close_left {
        TITLEBAR_BUTTON_CLOSE
    } else if x >= close_left - TITLEBAR_BUTTON_WIDTH {
        TITLEBAR_BUTTON_MINIMIZE
    } else {
        0
    }
}

fn mouse_point(lparam: LPARAM) -> POINT {
    POINT {
        x: i32::from((lparam & 0xffff) as u16 as i16),
        y: i32::from(((lparam >> 16) & 0xffff) as u16 as i16),
    }
}

unsafe fn invalidate_titlebar(hwnd: HWND) {
    let mut rect: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut rect) != 0 {
        rect.bottom = rect.bottom.min(TITLEBAR_HEIGHT);
        InvalidateRect(hwnd, &rect, 0);
    }
}

/// Adds a translucent rounded rectangle underneath already-painted glyphs on
/// a premultiplied RGBA surface (destination-over), so caption button hover
/// fills stay visible without covering their icon.
unsafe fn fill_overlay_rounded_rect(
    surface: &AlphaSurface,
    bounds: (f64, f64, f64, f64),
    radius: f64,
    color: u32,
    alpha: u32,
) {
    let (left, top, right, bottom) = bounds;
    if right <= left || bottom <= top || alpha == 0 {
        return;
    }
    let radius = radius.min((right - left) / 2.0).min((bottom - top) / 2.0);
    let color_red = f64::from(color & 0xFF);
    let color_green = f64::from((color >> 8) & 0xFF);
    let color_blue = f64::from((color >> 16) & 0xFF);
    const SAMPLES: i32 = 8;
    let total = f64::from(SAMPLES * SAMPLES);
    let start_x = (left.floor() as i32).max(0);
    let end_x = (right.ceil() as i32).min(surface.width);
    let start_y = (top.floor() as i32).max(0);
    let end_y = (bottom.ceil() as i32).min(surface.height);
    for py in start_y..end_y {
        for px in start_x..end_x {
            let mut inside = 0u32;
            for sub_y in 0..SAMPLES {
                let fy = f64::from(py) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES);
                if fy < top || fy > bottom {
                    continue;
                }
                let dy = if fy < top + radius {
                    top + radius - fy
                } else if fy > bottom - radius {
                    fy - (bottom - radius)
                } else {
                    0.0
                };
                for sub_x in 0..SAMPLES {
                    let fx = f64::from(px) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES);
                    if fx < left || fx > right {
                        continue;
                    }
                    let dx = if fx < left + radius {
                        left + radius - fx
                    } else if fx > right - radius {
                        fx - (right - radius)
                    } else {
                        0.0
                    };
                    if dx * dx + dy * dy <= radius * radius {
                        inside += 1;
                    }
                }
            }
            if inside == 0 {
                continue;
            }
            let coverage = f64::from(inside) / total;
            let overlay_alpha = f64::from(alpha) / 255.0 * coverage;
            let pixel = surface.bits.add(((py * surface.width + px) * 4) as usize);
            let destination_red = f64::from(*pixel.add(2));
            let destination_green = f64::from(*pixel.add(1));
            let destination_blue = f64::from(*pixel);
            let destination_alpha = f64::from(*pixel.add(3)) / 255.0;
            let contributed = overlay_alpha * (1.0 - destination_alpha);
            *pixel = (destination_blue + color_blue * contributed)
                .round()
                .min(255.0) as u8;
            *pixel.add(1) = (destination_green + color_green * contributed)
                .round()
                .min(255.0) as u8;
            *pixel.add(2) = (destination_red + color_red * contributed)
                .round()
                .min(255.0) as u8;
            *pixel.add(3) = ((destination_alpha + contributed) * 255.0)
                .round()
                .min(255.0) as u8;
        }
    }
}

unsafe fn toggle_config_panel(hwnd: HWND, state: &mut AppState) {
    state.expanded = !state.expanded;
    for &control in &state.right_controls {
        ShowWindow(control, if state.expanded { SW_SHOW } else { SW_HIDE });
    }
    resize_main_window(hwnd, state.expanded, state.config.show_log);
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCCALCSIZE => {
            // Let the client area cover the whole window; the caption is drawn
            // by `draw_titlebar` inside WM_PAINT.
            0
        }
        WM_NCACTIVATE => DefWindowProcW(hwnd, message, wparam, lparam),
        WM_NCHITTEST => {
            let point = mouse_point(lparam);
            let mut rect: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut rect) != 0 {
                let local_x = point.x - rect.left;
                let local_y = point.y - rect.top;
                if (0..TITLEBAR_HEIGHT).contains(&local_y) {
                    if titlebar_button_at(rect.right - rect.left, local_x, local_y) != 0 {
                        return HTCLIENT as LRESULT;
                    }
                    return HTCAPTION as LRESULT;
                }
            }
            let hit = DefWindowProcW(hwnd, message, wparam, lparam);
            // WS_THICKFRAME only exists for the DWM frame/backdrop; keep the
            // fixed-size dashboard from being resized at its edges.
            if matches!(
                hit as u32,
                HTBOTTOM
                    | HTBOTTOMLEFT
                    | HTBOTTOMRIGHT
                    | HTLEFT
                    | HTRIGHT
                    | HTTOP
                    | HTTOPLEFT
                    | HTTOPRIGHT
            ) {
                return HTCLIENT as LRESULT;
            }
            hit
        }
        WM_NCLBUTTONDBLCLK => {
            commit_pending_profile_rename(hwnd);
            DefWindowProcW(hwnd, WM_NCLBUTTONDOWN, wparam, lparam)
        }
        WM_SYSCOMMAND if (wparam & 0xfff0) == SC_MAXIMIZE as usize => 0,
        WM_ERASEBKGND => {
            if let Some(state) = state_mut(hwnd) {
                if state.acrylic {
                    return 1;
                }
                if let Some((_, brushes)) = state.palette.zip(state.brushes.as_ref()) {
                    let mut rect: RECT = std::mem::zeroed();
                    if GetClientRect(hwnd, &mut rect) != 0 {
                        FillRect(wparam as HDC, &rect, brushes.background);
                    }
                    return 1;
                }
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_PAINT => {
            // With the DWM Acrylic backdrop, black pixels in an extended frame
            // area are the transparent "glass" through which the backdrop is
            // visible. Without Acrylic the Light background is painted solid.
            let mut paint: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut rect: RECT = std::mem::zeroed();
            if GetClientRect(hwnd, &mut rect) != 0 {
                let acrylic = state_mut(hwnd).is_some_and(|state| state.acrylic);
                if acrylic {
                    FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
                } else if let Some(brushes) =
                    state_mut(hwnd).and_then(|state| state.brushes.as_ref())
                {
                    FillRect(dc, &rect, brushes.background);
                }
                draw_titlebar(hwnd, dc);
            }
            EndPaint(hwnd, &paint);
            0
        }
        WM_MOUSEMOVE => {
            let point = mouse_point(lparam);
            let mut rect: RECT = std::mem::zeroed();
            if GetClientRect(hwnd, &mut rect) != 0 {
                let hover = titlebar_button_at(rect.right - rect.left, point.x, point.y);
                if let Some(state) = state_mut(hwnd) {
                    if state.titlebar_hover != hover {
                        state.titlebar_hover = hover;
                        invalidate_titlebar(hwnd);
                    }
                    if !state.titlebar_tracking {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut track);
                        state.titlebar_tracking = true;
                    }
                }
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_MOUSELEAVE => {
            if let Some(state) = state_mut(hwnd) {
                state.titlebar_tracking = false;
                if state.titlebar_hover != 0 {
                    state.titlebar_hover = 0;
                    invalidate_titlebar(hwnd);
                }
            }
            0
        }
        WM_ACTIVATE if (wparam & 0xffff) == 0 => {
            // Switching to another application is "clicking outside" too.
            commit_pending_profile_rename(hwnd);
            if let Some(state) = state_mut(hwnd) {
                state.titlebar_hover = 0;
                state.titlebar_pressed = 0;
                state.titlebar_tracking = false;
                invalidate_titlebar(hwnd);
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_NCLBUTTONDOWN => {
            commit_pending_profile_rename(hwnd);
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            commit_pending_profile_rename(hwnd);
            let point = mouse_point(lparam);
            let mut rect: RECT = std::mem::zeroed();
            if GetClientRect(hwnd, &mut rect) != 0 {
                let button = titlebar_button_at(rect.right - rect.left, point.x, point.y);
                if button != 0 {
                    if let Some(state) = state_mut(hwnd) {
                        state.titlebar_pressed = button;
                        state.titlebar_hover = button;
                    }
                    SetCapture(hwnd);
                    invalidate_titlebar(hwnd);
                    return 0;
                }
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_LBUTTONUP => {
            let pressed = state_mut(hwnd).map_or(0, |state| state.titlebar_pressed);
            if pressed != 0 {
                let point = mouse_point(lparam);
                let mut rect: RECT = std::mem::zeroed();
                let hover = if GetClientRect(hwnd, &mut rect) != 0 {
                    titlebar_button_at(rect.right - rect.left, point.x, point.y)
                } else {
                    0
                };
                if let Some(state) = state_mut(hwnd) {
                    state.titlebar_pressed = 0;
                    state.titlebar_hover = hover;
                }
                ReleaseCapture();
                invalidate_titlebar(hwnd);
                if hover == pressed {
                    if pressed == TITLEBAR_BUTTON_CLOSE {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    } else if pressed == TITLEBAR_BUTTON_MINIMIZE {
                        ShowWindow(hwnd, SW_MINIMIZE);
                    }
                }
                return 0;
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            if let Some(state) = state_mut(hwnd) {
                if state.titlebar_pressed != 0 {
                    state.titlebar_pressed = 0;
                    invalidate_titlebar(hwnd);
                }
            }
            0
        }
        WM_RBUTTONDOWN => {
            commit_pending_profile_rename(hwnd);
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_PARENTNOTIFY => {
            let event = (wparam & 0xffff) as u32;
            let child = lparam as HWND;
            if event == WM_LBUTTONDOWN || event == WM_RBUTTONDOWN {
                if let Some(state) = state_mut(hwnd) {
                    if state.profile_rename_active
                        && !state.profile_rename_busy
                        && child != state.profile_rename_edit
                    {
                        commit_profile_rename(hwnd, state);
                    }
                }
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_CTLCOLORSTATIC => {
            let dc = wparam as HDC;
            let control = lparam as HWND;
            let id = GetDlgCtrlID(control) as usize;
            // Bitmap slots paint their own artwork.
            if (ID_SLOT_BASE..ID_SLOT_BASE + 4).contains(&id) {
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            if let Some(state) = state_mut(hwnd) {
                let acrylic = state.acrylic;
                if let Some((palette, brushes)) = state.palette.zip(state.brushes.as_ref()) {
                    SetBkColor(dc, palette.background);
                    SetTextColor(dc, palette.text);
                    if acrylic {
                        // Static labels are composited by the Acrylic child
                        // painter; keep their background transparent.
                        SetBkMode(dc, 1); // TRANSPARENT
                        return GetStockObject(HOLLOW_BRUSH) as LRESULT;
                    }
                    SetBkMode(dc, 2); // OPAQUE
                    return brushes.background as LRESULT;
                }
            }
            SetBkColor(dc, 0x00f0_f0f0);
            SetBkMode(dc, 2); // OPAQUE
            SetTextColor(dc, 0x0000_0000);
            GetSysColorBrush(COLOR_BTNFACE) as LRESULT
        }
        WM_CTLCOLOREDIT => {
            // EDIT requires a solid brush for invalidation/scroll repaint; a
            // hollow brush leaves stale glyph pixels behind while the log updates.
            let dc = wparam as HDC;
            if let Some((palette, brushes)) =
                state_mut(hwnd).and_then(|s| s.palette.zip(s.brushes.as_ref()))
            {
                SetBkColor(dc, palette.log_background);
                SetBkMode(dc, 2); // OPAQUE
                SetTextColor(dc, palette.log_text);
                brushes.log as LRESULT
            } else {
                SetBkColor(dc, 0x00f0_f0f0);
                SetBkMode(dc, 2); // OPAQUE
                SetTextColor(dc, 0x0000_0000);
                GetSysColorBrush(COLOR_BTNFACE) as LRESULT
            }
        }
        WM_CTLCOLORBTN => {
            let dc = wparam as HDC;
            let control = lparam as HWND;
            let style = GetWindowLongW(control, -16) as u32;
            if let Some(state) = state_mut(hwnd) {
                let acrylic = state.acrylic;
                if let Some((palette, brushes)) = state.palette.zip(state.brushes.as_ref()) {
                    SetBkColor(dc, palette.background);
                    SetTextColor(dc, palette.text);
                    if acrylic {
                        SetBkMode(dc, 1); // TRANSPARENT
                        return GetStockObject(HOLLOW_BRUSH) as LRESULT;
                    }
                    if style & BS_GROUPBOX as u32 != 0 {
                        SetBkMode(dc, 2);
                    }
                    return brushes.background as LRESULT;
                }
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_DRAWITEM => {
            if lparam == 0 {
                return 0;
            }
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            let Some(state) = state_mut(hwnd) else {
                return 0;
            };
            let Some((palette, brushes)) = state.palette.zip(state.brushes.as_ref()) else {
                return 0;
            };
            if item.CtlType == ODT_BUTTON {
                draw_owner_button(item, palette, brushes);
            }
            1
        }
        WM_SIZE => {
            if wparam == 1 {
                ShowWindow(hwnd, windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE);
                return 0;
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_TIMER if wparam == ID_PROFILE_CLICK_TIMER => {
            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, ID_PROFILE_CLICK_TIMER);
            if let Some(state) = state_mut(hwnd) {
                if state.profile_click_pending {
                    state.profile_click_pending = false;
                    show_profile_menu(hwnd, state);
                }
            }
            0
        }
        WM_TIMER if wparam == ID_TIMER => {
            if let Some(state) = state_mut(hwnd) {
                while let Ok(update) = state.updates.try_recv() {
                    match update {
                        UiUpdate::Log(line) => append_text(state.log, &format!("{line}\r\n")),
                        UiUpdate::Controllers(controllers) => {
                            state.controllers = controllers;
                            update_slots(state);
                        }
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xffff;
            let notification = ((wparam >> 16) & 0xffff) as u32;
            if let Some(state) = state_mut(hwnd) {
                if (ID_LOCATE_BASE..ID_LOCATE_BASE + 4).contains(&id) {
                    let slot = (id - ID_LOCATE_BASE) as u8;
                    let _ = state.commands.send(UiCommand::Locate(slot));
                } else if id == ID_ADD {
                    let _ = state.commands.send(UiCommand::Refresh);
                    append_text(state.log, "正在扫描手柄…\r\n");
                } else if id == ID_CALIBRATE {
                    let _ = state.commands.send(UiCommand::CalibrateMotion);
                } else if id == ID_FOLD {
                    toggle_config_panel(hwnd, state);
                } else if id == ID_APPLY {
                    apply_config_panel(hwnd, state);
                } else if id == ID_PROFILE_ARROW {
                    if notification == 5 {
                        state.profile_click_pending = false;
                        windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(
                            hwnd,
                            ID_PROFILE_CLICK_TIMER,
                        );
                        begin_profile_rename(hwnd, state);
                    } else if notification == 0 {
                        if state.profile_click_pending {
                            state.profile_click_pending = false;
                            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(
                                hwnd,
                                ID_PROFILE_CLICK_TIMER,
                            );
                            begin_profile_rename(hwnd, state);
                        } else {
                            state.profile_click_pending = true;
                            SetTimer(hwnd, ID_PROFILE_CLICK_TIMER, GetDoubleClickTime(), None);
                        }
                    }
                } else if id == ID_PROFILE_RENAME_START {
                    begin_profile_rename(hwnd, state);
                } else if id == ID_PROFILE_RENAME_COMMIT {
                    // BN_CLICKED (0) and EN_KILLFOCUS (0x0200). Other edit
                    // notifications such as EN_CHANGE must not commit.
                    if (notification == 0 || notification == 0x0200)
                        && state.profile_rename_active
                        && !state.profile_rename_busy
                    {
                        commit_profile_rename(hwnd, state);
                    }
                } else if id == ID_PROFILE_ADD {
                    if state.profile_rename_active && !state.profile_rename_busy {
                        commit_profile_rename(hwnd, state);
                    }
                    if !state.profile_rename_active {
                        add_profile(hwnd, state);
                    }
                } else if id == ID_PROFILE_APPLY {
                    if state.profile_rename_active && !state.profile_rename_busy {
                        commit_profile_rename(hwnd, state);
                    }
                    if !state.profile_rename_active {
                        apply_selected_profile(hwnd, state);
                    }
                } else if id == ID_MINIMIZE_TRAY {
                    ShowWindow(hwnd, SW_MINIMIZE);
                } else if (ID_MAPPING_ARROW_BASE..ID_MAPPING_ARROW_BASE + 4).contains(&id) {
                    if let Some(row) = CONFIG_ROWS.iter().position(|row| {
                        mapping_index(row.field) == Some(id - ID_MAPPING_ARROW_BASE)
                    }) {
                        show_mapping_menu(state.table, row, lparam as HWND);
                    }
                } else if id == ID_PASSIVE_SCAN {
                    let checked = !toggle_is_checked(state.passive_scan);
                    set_toggle_checked(state.passive_scan, checked);
                    state.passive_scan_enabled = checked;
                    state.config.passive_scan = checked;
                    state.selected_profile = state.active_profile;
                    SetWindowTextW(
                        state.profile_arrow,
                        wide(&format!("{}  v", state.profiles[state.active_profile].name)).as_ptr(),
                    );
                    if let Err(error) = write_active_profile(state) {
                        append_text(state.log, &format!("无法保存被动扫描设置：{error}\r\n"));
                        return 0;
                    }
                    append_text(
                        state.log,
                        if checked {
                            "被动扫描已启用。\r\n"
                        } else {
                            "被动扫描已关闭。\r\n"
                        },
                    );
                    if checked {
                        let _ = state.commands.send(UiCommand::Refresh);
                    }
                } else if id == ID_START_TRAY {
                    let checked = !toggle_is_checked(state.start_tray);
                    set_toggle_checked(state.start_tray, checked);
                    state.config.start_in_tray = checked;
                    state.selected_profile = state.active_profile;
                    SetWindowTextW(
                        state.profile_arrow,
                        wide(&format!("{}  v", state.profiles[state.active_profile].name)).as_ptr(),
                    );
                    if let Err(error) = write_active_profile(state) {
                        append_text(state.log, &format!("无法保存托盘启动设置：{error}\r\n"));
                        return 0;
                    }
                    append_text(
                        state.log,
                        if checked {
                            "已启用启动时最小化到托盘。\r\n"
                        } else {
                            "已取消启动时最小化到托盘。\r\n"
                        },
                    );
                }
            }
            0
        }
        WM_DEVICECHANGE
            if wparam == DBT_DEVICEARRIVAL as usize
                || wparam == DBT_DEVICEREMOVECOMPLETE as usize =>
        {
            // Controllers are discovered through device notifications instead
            // of polling HID enumeration, which would freeze the mouse
            // periodically while no controller is connected.
            if let Some(state) = state_mut(hwnd) {
                if state.passive_scan_enabled && nintendo_device_notification(lparam) {
                    let _ = state.commands.send(UiCommand::Refresh);
                }
            }
            0
        }
        WM_DEVICECHANGE if wparam == DBT_DEVNODES_CHANGED as usize => {
            // Bluetooth Pro Controller connections often only broadcast a
            // generic device-node change; refresh unconditionally (throttled
            // by the controller loop) so wireless controllers still connect.
            if let Some(state) = state_mut(hwnd) {
                if state.passive_scan_enabled {
                    let _ = state.commands.send(UiCommand::Refresh);
                }
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_TRAY_CALLBACK
            if lparam == windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK as isize =>
        {
            ShowWindow(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::SW_RESTORE,
            );
            0
        }
        WM_TRAY_CALLBACK
            if lparam == WM_RBUTTONUP as isize
                || lparam
                    == windows_sys::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU as isize =>
        {
            show_tray_menu(hwnd);
            0
        }
        WM_DESTROY => {
            delete_tray_icon(hwnd);
            if let Some(state) = state_mut(hwnd) {
                if !state.device_notify.is_null() {
                    UnregisterDeviceNotification(state.device_notify);
                    state.device_notify = std::ptr::null_mut();
                }
                let _ = state.commands.send(UiCommand::Shutdown);
                if let Some(brushes) = state.brushes.take() {
                    brushes.destroy();
                }
                drop(Box::from_raw(
                    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState
                ));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn get_state<'a>(hwnd: HWND) -> &'a mut AppState {
    &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState)
}

unsafe fn state_mut<'a>(hwnd: HWND) -> Option<&'a mut AppState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    (!ptr.is_null()).then(|| &mut *ptr)
}

unsafe fn add_tray_icon(hwnd: HWND) {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: {
            let loaded = LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance::<u16>(1),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE,
            );
            if loaded.is_null() {
                LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
            } else {
                loaded as _
            }
        },
        ..Default::default()
    };
    let tip = wide("BetterJoyR");
    let length = tip.len().min(data.szTip.len());
    data.szTip[..length].copy_from_slice(&tip[..length]);
    Shell_NotifyIconW(NIM_ADD, &data);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    AppendMenuW(menu, MF_STRING, 1, wide("显示 BetterJoyR").as_ptr());
    AppendMenuW(menu, MF_STRING, 2, wide("退出").as_ptr());
    let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        hwnd,
        std::ptr::null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    match command {
        1 => {
            ShowWindow(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::SW_RESTORE,
            );
            SetForegroundWindow(hwnd);
        }
        2 => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe fn delete_tray_icon(hwnd: HWND) {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    Shell_NotifyIconW(NIM_DELETE, &data);
}

unsafe fn parent_skin<'a>(child: HWND) -> Option<(Palette, &'a SkinBrushes)> {
    let parent = GetParent(child);
    state_mut(parent).and_then(|state| state.palette.zip(state.brushes.as_ref()))
}

unsafe fn parent_acrylic(child: HWND) -> bool {
    let root = GetAncestor(child, GA_ROOT);
    state_mut(root).is_some_and(|state| state.acrylic)
}

/// Sidecar recording which saved profile is currently applied. The default
/// profile remains the main config file; startup resolves this marker to the
/// matching profile file without overwriting the default.
fn active_profile_marker_path(config_path: &Path) -> PathBuf {
    profiles_dir_for(config_path).join("active-profile.txt")
}

fn load_active_profile_index(config_path: &Path, profiles: &[ProfileEntry]) -> usize {
    let Ok(name) = std::fs::read_to_string(active_profile_marker_path(config_path)) else {
        return 0;
    };
    let name = name.trim();
    if name.is_empty() {
        return 0;
    }
    let Some(index) = profiles.iter().position(|profile| profile.name == name) else {
        return 0;
    };
    if index > 0 && read_profile_config(&profiles[index], false).is_err() {
        return 0;
    }
    index
}

/// Resolves the profile selected before exit so the runtime starts with the
/// same settings the selector will show.
pub fn load_active_profile_config(config_path: &Path) -> Option<Config> {
    let name = std::fs::read_to_string(active_profile_marker_path(config_path)).ok()?;
    let name = name.trim();
    if name.is_empty() || name == DEFAULT_PROFILE_NAME {
        return None;
    }
    let path = profiles_dir_for(config_path)
        .join(format!("profile_{}.toml", encode_profile_filename(name)));
    let text = std::fs::read_to_string(path).ok()?;
    let config = Config::parse(&text).ok()?;
    config.validate().ok()?;
    Some(config)
}

fn save_active_profile_marker(config_path: &Path, name: &str) -> std::io::Result<()> {
    let path = active_profile_marker_path(config_path);
    if name == DEFAULT_PROFILE_NAME {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, name)
}

fn profiles_dir_for(config_path: &Path) -> PathBuf {
    let stem = config_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("betterjoy");
    config_path.with_file_name(format!("{stem}-profiles"))
}

fn encode_profile_filename(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() || matches!(ch, '_' | '-' | ' ') {
            out.push(ch);
        } else {
            let mut buffer = [0u8; 4];
            for byte in ch.encode_utf8(&mut buffer).as_bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_profile_filename(stem: &str) -> String {
    let bytes = stem.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
            {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn load_profiles(config_path: &Path) -> Vec<ProfileEntry> {
    let mut profiles = vec![ProfileEntry {
        name: DEFAULT_PROFILE_NAME.to_owned(),
        path: config_path.to_path_buf(),
    }];
    let dir = profiles_dir_for(config_path);
    let mut extra = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("toml") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|value| value.to_str()) else {
                continue;
            };
            let Some(encoded) = stem.strip_prefix("profile_") else {
                continue;
            };
            let name = decode_profile_filename(encoded);
            if name.is_empty() || name == DEFAULT_PROFILE_NAME {
                continue;
            }
            if profiles
                .iter()
                .chain(extra.iter())
                .any(|p: &ProfileEntry| p.name == name)
            {
                continue;
            }
            extra.push(ProfileEntry { name, path });
        }
    }
    extra.sort_by(|left, right| left.name.cmp(&right.name));
    profiles.extend(extra);
    profiles
}

fn read_profile_config(profile: &ProfileEntry, is_default: bool) -> std::io::Result<Config> {
    match std::fs::read_to_string(&profile.path) {
        Ok(text) => {
            let config =
                Config::parse(&text).map_err(|error| std::io::Error::other(error.to_string()))?;
            config
                .validate()
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            Ok(config)
        }
        Err(error) if is_default && error.kind() == std::io::ErrorKind::NotFound => {
            Ok(Config::default())
        }
        Err(error) => Err(error),
    }
}

unsafe fn refresh_config_table(table: HWND, config: &Config) {
    let Some(state) = table_state(table) else {
        return;
    };
    state.mappings = [
        config.capture,
        config.home,
        config.reset_mouse,
        config.active_gyro,
    ];
    let handles = state.values.clone();
    for (index, row) in CONFIG_ROWS.iter().enumerate() {
        let Some(&handle) = handles.get(index) else {
            continue;
        };
        match row.kind {
            RowKind::CheckBox => {
                if let RowValue::Bool(checked) = row_value(config, row.field) {
                    set_toggle_checked(handle, checked);
                }
            }
            RowKind::Text => {
                if let RowValue::Text(text) = row_value(config, row.field) {
                    SetWindowTextW(handle, wide(&text).as_ptr());
                }
            }
            RowKind::Mapping => {
                let mapping = row_mapping(config, row.field);
                SetWindowTextW(
                    handle,
                    wide(&mapping_button_text(mapping, row.field)).as_ptr(),
                );
            }
            RowKind::Tabs => {
                if let RowValue::Text(text) = row_value(config, row.field) {
                    SetWindowTextW(handle, wide(&text).as_ptr());
                    RedrawWindow(
                        handle,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        RDW_INVALIDATE | RDW_UPDATENOW,
                    );
                }
            }
        }
    }
}

unsafe fn write_active_profile(state: &AppState) -> std::io::Result<()> {
    let index = state
        .active_profile
        .min(state.profiles.len().saturating_sub(1));
    let profile = state
        .profiles
        .get(index)
        .ok_or_else(|| std::io::Error::other("没有可用的配置"))?;
    std::fs::write(&profile.path, state.config.serialize_documented())?;
    save_active_profile_marker(&state.config_path, &profile.name)
}

unsafe fn resolve_selected_profile(state: &AppState) -> Option<usize> {
    (state.selected_profile < state.profiles.len()).then_some(state.selected_profile)
}

unsafe fn select_profile_index(hwnd: HWND, state: &mut AppState, index: usize) {
    let Some(profile) = state.profiles.get(index).cloned() else {
        return;
    };
    match read_profile_config(&profile, index == 0) {
        Ok(config) => {
            state.selected_profile = index;
            SetWindowTextW(
                state.profile_arrow,
                wide(&format!("{}  v", profile.name)).as_ptr(),
            );
            refresh_config_table(state.table, &config);
            append_text(state.log, &format!("已选择配置“{}”。\r\n", profile.name));
        }
        Err(error) => {
            show_error(
                hwnd,
                &format!("无法读取配置“{}”：{error}", profile.name),
                "切换配置失败",
            );
        }
    }
}

struct ProfileMenuData {
    profiles: Vec<ProfileEntry>,
    selected: usize,
    hover: Option<usize>,
    palette: Palette,
}

fn profile_menu_mouse_xy(lparam: LPARAM) -> (i32, i32) {
    let value = lparam as u32;
    (
        (value & 0xffff) as u16 as i16 as i32,
        ((value >> 16) & 0xffff) as u16 as i16 as i32,
    )
}

fn profile_menu_row_at(x: i32, y: i32, count: usize) -> Option<usize> {
    if !(0..PROFILE_MENU_WIDTH).contains(&x) || y < 0 {
        return None;
    }
    let row = (y / PROFILE_MENU_ROW_HEIGHT) as usize;
    (row < count).then_some(row)
}

fn profile_menu_delete_hit(x: i32, row: usize) -> bool {
    row > 0 && x >= PROFILE_MENU_WIDTH - 32
}

unsafe fn show_profile_menu(hwnd: HWND, state: &mut AppState) {
    if state.profiles.is_empty() {
        return;
    }
    let instance = GetModuleHandleW(std::ptr::null());
    if instance.is_null() {
        return;
    }
    let mut anchor: RECT = std::mem::zeroed();
    GetWindowRect(state.profile_arrow, &mut anchor);
    let width = PROFILE_MENU_WIDTH;
    let height = state.profiles.len() as i32 * PROFILE_MENU_ROW_HEIGHT;
    let x = anchor.left;
    let mut y = anchor.bottom + 2;
    let screen_height = windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(1); // SM_CYSCREEN
    if y + height > screen_height {
        y = (anchor.top - height - 2).max(0);
    }
    let popup = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW,
        wide(PROFILE_MENU_CLASS).as_ptr(),
        wide("").as_ptr(),
        WS_POPUP,
        x,
        y,
        width,
        height,
        hwnd,
        std::ptr::null_mut(),
        instance,
        std::ptr::null(),
    );
    if popup.is_null() {
        return;
    }
    let mut data = Box::new(ProfileMenuData {
        profiles: state.profiles.clone(),
        selected: state.selected_profile.min(state.profiles.len() - 1),
        hover: None,
        palette: state.palette.unwrap_or(LIGHT),
    });
    SetWindowLongPtrW(
        popup,
        GWLP_USERDATA,
        (&mut *data) as *mut ProfileMenuData as isize,
    );
    repaint_profile_menu(popup, &data);
    ShowWindow(popup, SW_SHOW);
    SetForegroundWindow(popup);
    SetFocus(popup);
    SetCapture(popup);
    let mut message: MSG = std::mem::zeroed();
    let exit_code = loop {
        let result = GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
        if result <= 0 {
            break if result == 0 {
                message.wParam as i32
            } else {
                0
            };
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    };
    ReleaseCapture();
    SetWindowLongPtrW(popup, GWLP_USERDATA, 0);
    DestroyWindow(popup);
    drop(data);
    SetForegroundWindow(hwnd);
    SetFocus(state.profile_arrow);
    if exit_code > 0 {
        let index = exit_code as usize - 1;
        select_profile_index(hwnd, state, index);
    } else if exit_code < 0 {
        let index = (-exit_code) as usize - 1;
        delete_profile(hwnd, state, index);
    }
}

unsafe fn repaint_profile_menu(hwnd: HWND, data: &ProfileMenuData) {
    let mut rect: RECT = std::mem::zeroed();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return;
    }
    paint_profile_menu(hwnd, data, rect.left, rect.top);
}

unsafe fn paint_profile_menu(hwnd: HWND, data: &ProfileMenuData, x: i32, y: i32) {
    if data.profiles.is_empty() {
        return;
    }
    let width = PROFILE_MENU_WIDTH;
    let height = data.profiles.len() as i32 * PROFILE_MENU_ROW_HEIGHT;
    let screen_dc = GetDC(std::ptr::null_mut());
    if screen_dc.is_null() {
        return;
    }
    let Some(mut surface) = alpha_surface(screen_dc, width, height) else {
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        return;
    };
    for (index, profile) in data.profiles.iter().enumerate() {
        let top = index as i32 * PROFILE_MENU_ROW_HEIGHT;
        let fill_color = if Some(index) == data.hover {
            data.palette.button_background
        } else {
            data.palette.background
        };
        surface.fill_translucent_rect(
            0,
            top,
            width,
            top + PROFILE_MENU_ROW_HEIGHT,
            fill_color,
            PROFILE_MENU_BG_ALPHA,
        );
        draw_profile_menu_label(
            &surface,
            width,
            top,
            index,
            &profile.name,
            data.selected,
            data.palette,
        );
    }
    if width > 1 && height > 1 {
        let border = data.palette.border;
        blend_rounded_rect(&surface, 0.0, 0.0, f64::from(width), 1.0, 0.0, border);
        blend_rounded_rect(
            &surface,
            0.0,
            f64::from(height - 1),
            f64::from(width),
            f64::from(height),
            0.0,
            border,
        );
        blend_rounded_rect(&surface, 0.0, 1.0, 1.0, f64::from(height - 1), 0.0, border);
        blend_rounded_rect(
            &surface,
            f64::from(width - 1),
            1.0,
            f64::from(width),
            f64::from(height - 1),
            0.0,
            border,
        );
    }
    let position = POINT { x, y };
    let size = SIZE {
        cx: width,
        cy: height,
    };
    let source = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        hwnd, screen_dc, &position, &size, surface.dc, &source, 0, &blend, ULW_ALPHA,
    );
    ReleaseDC(std::ptr::null_mut(), screen_dc);
}

unsafe fn draw_profile_menu_label(
    surface: &AlphaSurface,
    width: i32,
    top: i32,
    index: usize,
    name: &str,
    selected: usize,
    palette: Palette,
) {
    let height = PROFILE_MENU_ROW_HEIGHT;
    let Some(mut dark) = alpha_surface(surface.dc, width, height) else {
        return;
    };
    let Some(light) = alpha_surface(surface.dc, width, height) else {
        return;
    };
    let white = CreateSolidBrush(0x00FF_FFFF);
    if !white.is_null() {
        let rect = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        FillRect(light.dc, &rect, white);
        DeleteObject(white);
    }
    for target in [dark.dc, light.dc] {
        let font = GetStockObject(DEFAULT_GUI_FONT);
        let previous_font = SelectObject(target, font);
        SetBkMode(target, 1); // TRANSPARENT
        SetTextColor(target, palette.text);
        if index == selected {
            let check = wide("✓");
            let mut check_rect = RECT {
                left: 7,
                top: 0,
                right: 26,
                bottom: height,
            };
            DrawTextW(
                target,
                check.as_ptr(),
                check.len() as i32 - 1,
                &mut check_rect,
                0x0001 | 0x0004 | 0x0020,
            );
        }
        let encoded = wide(name);
        let mut name_rect = RECT {
            left: 23,
            top: 0,
            right: width - if index > 0 { 28 } else { 6 },
            bottom: height,
        };
        DrawTextW(
            target,
            encoded.as_ptr(),
            encoded.len() as i32 - 1,
            &mut name_rect,
            0x0001 | 0x0004 | 0x0020 | 0x0800,
        );
        if index > 0 {
            let delete = wide("×");
            let mut delete_rect = RECT {
                left: width - 27,
                top: 0,
                right: width - 4,
                bottom: height,
            };
            SetTextColor(target, palette.button_text);
            DrawTextW(
                target,
                delete.as_ptr(),
                delete.len() as i32 - 1,
                &mut delete_rect,
                0x0001 | 0x0004 | 0x0020,
            );
        }
        if !previous_font.is_null() {
            SelectObject(target, previous_font);
        }
    }
    dark.recover_opacity(&light);
    drop(light);
    overlay_premultiplied_at(surface, &dark, 0, top);
}

unsafe extern "system" fn profile_menu_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ProfileMenuData;
    if data_ptr.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let data = &mut *data_ptr;
    match message {
        WM_MOUSEMOVE => {
            let (x, y) = profile_menu_mouse_xy(lparam);
            let hover = profile_menu_row_at(x, y, data.profiles.len());
            if hover != data.hover {
                data.hover = hover;
                repaint_profile_menu(hwnd, data);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = profile_menu_mouse_xy(lparam);
            if let Some(row) = profile_menu_row_at(x, y, data.profiles.len()) {
                if data.hover != Some(row) {
                    data.hover = Some(row);
                    repaint_profile_menu(hwnd, data);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = profile_menu_mouse_xy(lparam);
            let code = match profile_menu_row_at(x, y, data.profiles.len()) {
                Some(index) if profile_menu_delete_hit(x, index) => -(index as i32 + 1),
                Some(index) => index as i32 + 1,
                None => 0,
            };
            PostQuitMessage(code);
            0
        }
        WM_RBUTTONUP | WM_CANCELMODE => {
            PostQuitMessage(0);
            0
        }
        WM_KEYDOWN => {
            let count = data.profiles.len();
            match wparam as u32 {
                0x1B => PostQuitMessage(0),
                0x26 if count > 0 => {
                    let next = match data.hover {
                        Some(0) | None => count - 1,
                        Some(index) => index - 1,
                    };
                    data.hover = Some(next);
                    repaint_profile_menu(hwnd, data);
                }
                0x28 if count > 0 => {
                    let next = match data.hover {
                        Some(index) if index + 1 < count => index + 1,
                        _ => 0,
                    };
                    data.hover = Some(next);
                    repaint_profile_menu(hwnd, data);
                }
                0x0D => {
                    if let Some(index) = data.hover {
                        PostQuitMessage(index as i32 + 1);
                    }
                }
                _ => {}
            }
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn delete_profile(hwnd: HWND, state: &mut AppState, index: usize) {
    let Some(profile) = state.profiles.get(index).cloned() else {
        return;
    };
    if index == 0 {
        return;
    }
    let confirm = windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
        hwnd,
        wide(&format!("确定删除配置“{}”吗？", profile.name)).as_ptr(),
        wide("删除配置").as_ptr(),
        windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNO
            | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
    );
    if confirm != windows_sys::Win32::UI::WindowsAndMessaging::IDYES {
        return;
    }

    let removing_active = index == state.active_profile;
    if let Err(error) = std::fs::remove_file(&profile.path) {
        show_error(hwnd, &format!("无法删除配置文件：{error}"), "删除配置失败");
        return;
    }
    state.profiles.remove(index);
    if state.active_profile > index {
        state.active_profile -= 1;
    }
    if removing_active {
        state.selected_profile = 0;
        apply_selected_profile(hwnd, state);
    } else {
        let active = state
            .active_profile
            .min(state.profiles.len().saturating_sub(1));
        select_profile_index(hwnd, state, active);
    }
    append_text(state.log, &format!("已删除配置“{}”。\r\n", profile.name));
}

unsafe fn begin_profile_rename(hwnd: HWND, state: &mut AppState) {
    if state.selected_profile == 0 {
        show_error(hwnd, "默认配置不可重命名。", "重命名配置");
        return;
    }
    let Some(profile) = state.profiles.get(state.selected_profile) else {
        return;
    };
    append_text(
        state.log,
        &format!(
            "正在重命名配置“{}”，输入新名称后按 Enter 或点击其他地方保存。\r\n",
            profile.name
        ),
    );
    state.profile_rename_active = true;
    state.profile_rename_busy = false;
    SetWindowTextW(state.profile_rename_edit, wide(&profile.name).as_ptr());
    // The selector card stays visible behind the inset edit so the rounded
    // outline and fill do not change while renaming.
    ShowWindow(state.profile_rename_edit, SW_SHOW);
    SetFocus(state.profile_rename_edit);
    SendMessageW(state.profile_rename_edit, 0x00B1, 0, -1); // EM_SETSEL
}

unsafe fn fail_profile_rename(hwnd: HWND, state: &mut AppState, message: &str) {
    state.profile_rename_busy = true;
    show_error(hwnd, message, "重命名配置");
    state.profile_rename_busy = false;
    state.profile_rename_active = true;
    ShowWindow(state.profile_rename_edit, SW_SHOW);
    SetFocus(state.profile_rename_edit);
}

unsafe fn commit_profile_rename(hwnd: HWND, state: &mut AppState) {
    if !state.profile_rename_active {
        return;
    }
    let index = state.selected_profile;
    let Some(old_profile) = state.profiles.get(index).cloned() else {
        return;
    };
    let new_name = get_window_text(state.profile_rename_edit).trim().to_owned();
    if new_name.is_empty() {
        fail_profile_rename(hwnd, state, "配置名称不能为空。");
        return;
    }
    if new_name.chars().count() > 40 {
        fail_profile_rename(hwnd, state, "配置名称过长（最多 40 个字符）。");
        return;
    }
    if state
        .profiles
        .iter()
        .enumerate()
        .any(|(other, profile)| other != index && profile.name == new_name)
    {
        fail_profile_rename(hwnd, state, "已有同名配置，请使用其他名称。");
        return;
    }
    let new_path = profiles_dir_for(&state.config_path).join(format!(
        "profile_{}.toml",
        encode_profile_filename(&new_name)
    ));
    if new_path != old_profile.path {
        if let Err(error) = std::fs::rename(&old_profile.path, &new_path) {
            fail_profile_rename(hwnd, state, &format!("无法重命名配置文件：{error}"));
            return;
        }
    }
    // Suppress the EN_KILLFOCUS produced when the edit is hidden below.
    state.profile_rename_active = false;
    state.profile_rename_busy = false;
    let was_active = index == state.active_profile;
    state.profiles[index].name = new_name.clone();
    state.profiles[index].path = new_path;
    state.selected_profile = index;
    if was_active {
        if let Err(error) = save_active_profile_marker(&state.config_path, &new_name) {
            append_text(
                state.log,
                &format!("配置已重命名，但无法保存当前配置记录：{error}\r\n"),
            );
        }
    }
    SetWindowTextW(
        state.profile_arrow,
        wide(&format!("{new_name}  v")).as_ptr(),
    );
    ShowWindow(state.profile_rename_edit, SW_HIDE);
    SetFocus(state.profile_arrow);
    append_text(state.log, &format!("配置已重命名为“{new_name}”。\r\n"));
}

unsafe fn commit_pending_profile_rename(hwnd: HWND) {
    if let Some(state) = state_mut(hwnd) {
        if state.profile_rename_active && !state.profile_rename_busy {
            commit_profile_rename(hwnd, state);
        }
    }
}

unsafe fn add_profile(hwnd: HWND, state: &mut AppState) {
    let mut number = 1usize;
    let name = loop {
        let candidate = format!("配置{number}");
        if !state
            .profiles
            .iter()
            .any(|profile| profile.name == candidate)
        {
            break candidate;
        }
        number += 1;
    };
    let source_index = state
        .selected_profile
        .min(state.profiles.len().saturating_sub(1));
    let base_config = match state.profiles.get(source_index) {
        Some(profile) => {
            read_profile_config(profile, source_index == 0).unwrap_or_else(|_| state.config.clone())
        }
        None => state.config.clone(),
    };
    let dir = profiles_dir_for(&state.config_path);
    if let Err(error) = std::fs::create_dir_all(&dir) {
        show_error(hwnd, &format!("无法创建配置目录：{error}"), "新增配置失败");
        return;
    }
    let path = dir.join(format!("profile_{}.toml", encode_profile_filename(&name)));
    if let Err(error) = std::fs::write(&path, base_config.serialize_documented()) {
        show_error(hwnd, &format!("无法保存新配置：{error}"), "新增配置失败");
        return;
    }
    state.profiles.push(ProfileEntry {
        name: name.clone(),
        path,
    });
    state.selected_profile = state.profiles.len() - 1;
    SetWindowTextW(state.profile_arrow, wide(&format!("{name}  v")).as_ptr());
    refresh_config_table(state.table, &base_config);
    append_text(
        state.log,
        &format!("已新增配置“{name}”（点击“应用配置”后生效）。\r\n"),
    );
}

unsafe fn apply_selected_profile(hwnd: HWND, state: &mut AppState) {
    let Some(index) = resolve_selected_profile(state) else {
        show_error(
            hwnd,
            "请从配置下拉菜单选择一个已保存的配置。",
            "应用配置失败",
        );
        return;
    };
    let Some(profile) = state.profiles.get(index).cloned() else {
        return;
    };
    let config = match read_profile_config(&profile, index == 0) {
        Ok(config) => config,
        Err(error) => {
            show_error(
                hwnd,
                &format!("无法读取配置“{}”：{error}", profile.name),
                "应用配置失败",
            );
            return;
        }
    };
    let old_show_log = state.config.show_log;
    if let Err(error) = save_active_profile_marker(&state.config_path, &profile.name) {
        show_error(
            hwnd,
            &format!("无法保存当前配置“{}”：{error}", profile.name),
            "应用配置失败",
        );
        return;
    }
    state.selected_profile = index;
    state.active_profile = index;
    state.config = config.clone();
    state.passive_scan_enabled = config.passive_scan;
    set_toggle_checked(state.passive_scan, config.passive_scan);
    set_toggle_checked(state.start_tray, config.start_in_tray);
    SetWindowTextW(
        state.profile_arrow,
        wide(&format!("{}  v", profile.name)).as_ptr(),
    );
    refresh_config_table(state.table, &config);
    if old_show_log != config.show_log {
        layout_log_visibility(hwnd, state);
    }
    let name = profile.name.clone();
    let _ = state.commands.send(UiCommand::ApplyConfig(config));
    append_text(state.log, &format!("已应用配置“{name}”。\r\n"));
}

fn is_nintendo_hid_path(path: &str) -> bool {
    let path = path.to_ascii_uppercase();
    // USB HID paths use VID_057E&PID_2009; Bluetooth HID interface paths use
    // the Bluetooth SIG form VID&0002057E_PID&2009.
    let nintendo_vendor = path.contains("VID_057E") || path.contains("VID&0002057E");
    let pro_controller = path.contains("PID_2009") || path.contains("PID&2009");
    nintendo_vendor && pro_controller
}

/// Checks a `WM_DEVICECHANGE` device-interface broadcast for a supported
/// Nintendo Switch Pro Controller so unrelated HID arrivals (mice, keyboards,
/// headsets) do not trigger an expensive HID enumeration.
unsafe fn nintendo_device_notification(lparam: LPARAM) -> bool {
    if lparam == 0 {
        return false;
    }
    let header = lparam as *const DEV_BROADCAST_DEVICEINTERFACE_W;
    let device_type = std::ptr::addr_of!((*header).dbcc_devicetype).read_unaligned();
    if device_type != DBT_DEVTYP_DEVICEINTERFACE {
        return false;
    }
    let name = std::ptr::addr_of!((*header).dbcc_name) as *const u16;
    let mut units = Vec::new();
    for offset in 0..512 {
        let unit = name.add(offset).read_unaligned();
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    is_nintendo_hid_path(&String::from_utf16_lossy(&units))
}

/// Subclasses a standard control so its paint output is composited onto the
/// extended-frame glass client area with an explicit alpha channel.
unsafe fn subclass_acrylic_child(child: HWND, kind: usize) {
    if child.is_null() {
        return;
    }
    if !GetPropW(child, wide(CHILD_PROP_KIND).as_ptr()).is_null() {
        return;
    }
    let old = SetWindowLongPtrW(
        child,
        GWLP_WNDPROC,
        acrylic_child_proc as *const () as usize as isize,
    );
    if old == 0 {
        return;
    }
    SetPropW(
        child,
        wide(CHILD_PROP_OLD_PROC).as_ptr(),
        old as *mut core::ffi::c_void,
    );
    SetPropW(
        child,
        wide(CHILD_PROP_KIND).as_ptr(),
        kind as *mut core::ffi::c_void,
    );
}

unsafe extern "system" fn acrylic_child_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let old = GetPropW(hwnd, wide(CHILD_PROP_OLD_PROC).as_ptr()) as isize;
    let old_proc: WNDPROC = if old != 0 {
        let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(old);
        Some(proc)
    } else {
        None
    };
    if message == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, old);
        RemovePropW(hwnd, wide(CHILD_PROP_OLD_PROC).as_ptr());
        RemovePropW(hwnd, wide(CHILD_PROP_KIND).as_ptr());
        return CallWindowProcW(old_proc, hwnd, message, wparam, lparam);
    }
    let kind = GetPropW(hwnd, wide(CHILD_PROP_KIND).as_ptr()) as usize;
    let is_slot = kind == CHILD_KIND_SLOT;
    if kind == CHILD_KIND_PROFILE_ARROW
        && message == windows_sys::Win32::UI::WindowsAndMessaging::WM_SETCURSOR
    {
        let cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        if !cursor.is_null() {
            windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(cursor);
        }
        return 1;
    }
    if kind == CHILD_KIND_PROFILE_RENAME && message == WM_KEYDOWN {
        let parent = GetParent(hwnd);
        if wparam == 0x0D {
            if !parent.is_null() {
                SendMessageW(parent, WM_COMMAND, ID_PROFILE_RENAME_COMMIT, hwnd as LPARAM);
            }
            return 0;
        }
        if wparam == 0x1B {
            if let Some(state) = state_mut(parent) {
                if state.profile_rename_active {
                    state.profile_rename_active = false;
                    ShowWindow(state.profile_rename_edit, SW_HIDE);
                    SetFocus(state.profile_arrow);
                }
            }
            return 0;
        }
    }
    if message == WM_ERASEBKGND && (is_slot || parent_acrylic(hwnd)) {
        return 1;
    }
    if message == WM_PAINT && (is_slot || parent_acrylic(hwnd)) {
        if is_slot {
            paint_slot(hwnd);
        } else {
            paint_acrylic_child(hwnd, old_proc, kind);
        }
        return 0;
    }
    CallWindowProcW(old_proc, hwnd, message, wparam, lparam)
}

const TOGGLE_STATE_PROP: &str = "BetterJoyToggleChecked";

fn checkbox_row_index(id: usize) -> Option<usize> {
    CONFIG_ROWS.iter().enumerate().position(|(index, row)| {
        row.kind == RowKind::CheckBox && ID_CONFIG_ROW_BASE + index * 2 + 1 == id
    })
}

fn is_toggle_control_id(id: usize) -> bool {
    id == ID_PASSIVE_SCAN || id == ID_START_TRAY || checkbox_row_index(id).is_some()
}

unsafe fn toggle_is_checked(hwnd: HWND) -> bool {
    !GetPropW(hwnd, wide(TOGGLE_STATE_PROP).as_ptr()).is_null()
}

unsafe fn set_toggle_checked(hwnd: HWND, checked: bool) {
    let prop = wide(TOGGLE_STATE_PROP);
    if checked {
        SetPropW(
            hwnd,
            prop.as_ptr(),
            std::ptr::dangling_mut::<core::ffi::c_void>(),
        );
    } else {
        RemovePropW(hwnd, prop.as_ptr());
    }
    RedrawWindow(
        hwnd,
        std::ptr::null(),
        std::ptr::null_mut(),
        RDW_INVALIDATE | RDW_UPDATENOW,
    );
}

/// Paints a boolean option as a pill-shaped toggle switch inside an
/// owner-drawn button. Main-panel switches show their caption on the left;
/// config-table switches show the on/off state text followed by the switch.
unsafe fn draw_toggle_switch_button(
    item: &DRAWITEMSTRUCT,
    palette: Palette,
    width: i32,
    height: i32,
) {
    let rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    let root = GetAncestor(item.hwndItem, GA_ROOT);
    let acrylic = state_mut(root).is_some_and(|state| state.acrylic);
    let checked = toggle_is_checked(item.hwndItem);
    let label = get_window_text(item.hwndItem);
    let table_row = label.is_empty();
    let pill_x = width - TOGGLE_PILL_WIDTH - 2;
    let pill_y = (height - TOGGLE_PILL_HEIGHT) / 2;
    let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HGDIOBJ;
    let Some(mut dark) = alpha_surface(item.hDC, width, height) else {
        return;
    };
    let Some(light) = alpha_surface(item.hDC, width, height) else {
        return;
    };
    let white = CreateSolidBrush(0x00FF_FFFF);
    if !white.is_null() {
        FillRect(light.dc, &rect, white);
        DeleteObject(white);
    }
    for target in [dark.dc, light.dc] {
        let previous_font = if font.is_null() {
            None
        } else {
            Some(SelectObject(target, font))
        };
        SetBkMode(target, 1); // TRANSPARENT
        SetTextColor(target, palette.text);
        if table_row {
            let glyph = wide(if checked { "\u{5f00}" } else { "\u{5173}" });
            let mut text_rect = RECT {
                left: (pill_x - 34).max(0),
                top: 0,
                right: pill_x - 4,
                bottom: height,
            };
            DrawTextW(
                target,
                glyph.as_ptr(),
                glyph.len() as i32 - 1,
                &mut text_rect,
                0x0002 | 0x0004 | 0x0020, // DT_RIGHT | DT_VCENTER | DT_SINGLELINE
            );
        } else {
            let caption = wide(&label);
            let mut text_rect = RECT {
                left: 2,
                top: 0,
                right: (pill_x - 3).max(2),
                bottom: height,
            };
            DrawTextW(
                target,
                caption.as_ptr(),
                caption.len() as i32 - 1,
                &mut text_rect,
                0x0004 | 0x0020, // DT_VCENTER | DT_SINGLELINE, left aligned
            );
        }
        if let Some(previous_font) = previous_font {
            SelectObject(target, previous_font);
        }
    }
    dark.recover_opacity(&light);
    drop(light);
    draw_toggle_pill(
        &dark,
        pill_x,
        pill_y,
        TOGGLE_PILL_WIDTH,
        TOGGLE_PILL_HEIGHT,
        checked,
    );
    if acrylic {
        FillRect(item.hDC, &item.rcItem, GetStockObject(BLACK_BRUSH));
    } else {
        let brush = CreateSolidBrush(palette.background);
        if !brush.is_null() {
            FillRect(item.hDC, &item.rcItem, brush);
            DeleteObject(brush);
        }
    }
    dark.composite(item.rcItem.left, item.rcItem.top);
}

/// Draws an anti-aliased capsule toggle with a white circular knob into the
/// premultiplied RGBA surface (overwriting the given pill area).
unsafe fn draw_toggle_pill(
    surface: &AlphaSurface,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    on: bool,
) {
    let radius = f64::from(height) / 2.0;
    let center_y = f64::from(y) + radius;
    let left_center = f64::from(x) + radius;
    let right_center = f64::from(x) + f64::from(width) - radius;
    let knob_radius = radius - 2.0;
    let knob_center_x = if on {
        f64::from(x) + f64::from(width) - 2.0 - knob_radius
    } else {
        f64::from(x) + 2.0 + knob_radius
    };
    let pill_color = if on {
        TOGGLE_ON_COLOR
    } else {
        TOGGLE_OFF_COLOR
    };
    let pill_red = f64::from(pill_color & 0xFF);
    let pill_green = f64::from((pill_color >> 8) & 0xFF);
    let pill_blue = f64::from((pill_color >> 16) & 0xFF);
    const SAMPLES: i32 = 8;
    let total = f64::from(SAMPLES * SAMPLES);
    for py in y..(y + height) {
        for px in x..(x + width) {
            let mut pill_inside = 0u32;
            let mut knob_inside = 0u32;
            for sub_y in 0..SAMPLES {
                let fy = f64::from(py) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES);
                let dy = fy - center_y;
                for sub_x in 0..SAMPLES {
                    let fx = f64::from(px) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES);
                    let dx = if fx < left_center {
                        left_center - fx
                    } else if fx > right_center {
                        fx - right_center
                    } else {
                        0.0
                    };
                    if dx * dx + dy * dy <= radius * radius {
                        pill_inside += 1;
                        let knob_dx = fx - knob_center_x;
                        let knob_dy = fy - center_y;
                        if knob_dx * knob_dx + knob_dy * knob_dy <= knob_radius * knob_radius {
                            knob_inside += 1;
                        }
                    }
                }
            }
            if pill_inside == 0 {
                continue;
            }
            let pill_coverage = f64::from(pill_inside) / total;
            let knob_coverage = f64::from(knob_inside) / total;
            let pill_remainder = pill_coverage - knob_coverage;
            let pixel = surface.bits.add(((py * surface.width + px) * 4) as usize);
            *pixel = (pill_blue * pill_remainder + 255.0 * knob_coverage).round() as u8;
            *pixel.add(1) = (pill_green * pill_remainder + 255.0 * knob_coverage).round() as u8;
            *pixel.add(2) = (pill_red * pill_remainder + 255.0 * knob_coverage).round() as u8;
            *pixel.add(3) = (pill_coverage * 255.0).round() as u8;
        }
    }
}

/// Paints a controller slot as a rounded card. The background bitmap (the
/// classic X for an empty slot or a coloured controller artwork when
/// connected) is clipped to the rounded rectangle with an anti-aliased mask;
/// the corners stay transparent so the Acrylic backdrop shows through.
unsafe fn paint_slot(hwnd: HWND) {
    let mut paint: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut paint);
    if dc.is_null() {
        return;
    }
    EndPaint(hwnd, &paint);
    let dc = GetDC(hwnd);
    if dc.is_null() {
        return;
    }
    let mut rect: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut rect) != 0 {
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let root = GetAncestor(hwnd, GA_ROOT);
        let (palette, acrylic, empty_bitmap) = match state_mut(root) {
            Some(state) => (
                state.palette.unwrap_or(LIGHT),
                state.acrylic,
                state.empty_bitmap,
            ),
            None => (LIGHT, false, 0),
        };
        let bitmap = SendMessageW(hwnd, STM_GETIMAGE, IMAGE_BITMAP as usize, 0) as HBITMAP;
        let empty_slot = !bitmap.is_null() && bitmap as isize == empty_bitmap;
        let mut drawn = false;
        if !bitmap.is_null() {
            if let Some(surface) = alpha_surface(dc, width, height) {
                if fill_slot_surface(&surface, bitmap, width, height, empty_slot) {
                    drawn = true;
                    if acrylic {
                        // Reset the slot's area to transparent glass before
                        // compositing the rounded card over it.
                        FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
                    } else {
                        let brush = CreateSolidBrush(palette.background);
                        if !brush.is_null() {
                            FillRect(dc, &rect, brush);
                            DeleteObject(brush);
                        }
                    }
                    surface.composite(0, 0);
                }
            }
        }
        if !drawn {
            let brush = CreateSolidBrush(if acrylic {
                0x00FF_FFFF
            } else {
                palette.background
            });
            if !brush.is_null() {
                FillRect(dc, &rect, brush);
                DeleteObject(brush);
            }
        }
    }
    ReleaseDC(hwnd, dc);
}

unsafe fn fill_slot_surface(
    surface: &AlphaSurface,
    bitmap: HBITMAP,
    width: i32,
    height: i32,
    translucent_background: bool,
) -> bool {
    let mut info: BITMAP = std::mem::zeroed();
    if GetObjectW(
        bitmap as HGDIOBJ,
        std::mem::size_of::<BITMAP>() as i32,
        &mut info as *mut BITMAP as *mut core::ffi::c_void,
    ) == 0
    {
        return false;
    }
    let source_width = info.bmWidth;
    let source_height = info.bmHeight.abs();
    if source_width <= 0 || source_height <= 0 {
        return false;
    }
    let memory_dc = CreateCompatibleDC(surface.target);
    if memory_dc.is_null() {
        return false;
    }
    let previous = SelectObject(memory_dc, bitmap as HGDIOBJ);
    let mut dib: BITMAPINFO = std::mem::zeroed();
    dib.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: source_width,
        biHeight: -source_height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut pixels = vec![0u32; (source_width * source_height) as usize];
    let lines = GetDIBits(
        memory_dc,
        bitmap,
        0,
        source_height as u32,
        pixels.as_mut_ptr() as *mut core::ffi::c_void,
        &mut dib,
        DIB_RGB_COLORS,
    );
    SelectObject(memory_dc, previous);
    DeleteDC(memory_dc);
    if lines == 0 {
        return false;
    }
    let radius = SLOT_CORNER_RADIUS
        .min(f64::from(width) / 2.0)
        .min(f64::from(height) / 2.0);
    const SAMPLES: i32 = 8;
    let total = (SAMPLES * SAMPLES) as u32;
    for y in 0..height {
        let source_y = ((y * source_height) / height).clamp(0, source_height - 1);
        for x in 0..width {
            let mut inside = 0u32;
            for sub_y in 0..SAMPLES {
                let py = f64::from(y) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES);
                let dy = if py < radius {
                    radius - py
                } else if py > f64::from(height) - radius {
                    py - (f64::from(height) - radius)
                } else {
                    0.0
                };
                for sub_x in 0..SAMPLES {
                    let px = f64::from(x) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES);
                    let dx = if px < radius {
                        radius - px
                    } else if px > f64::from(width) - radius {
                        px - (f64::from(width) - radius)
                    } else {
                        0.0
                    };
                    if dx * dx + dy * dy <= radius * radius {
                        inside += 1;
                    }
                }
            }
            if inside == 0 {
                continue;
            }
            let mut alpha = (inside * 255 + total / 2) / total;
            let source_x = ((x * source_width) / width).clamp(0, source_width - 1);
            let source = pixels[(source_y * source_width + source_x) as usize];
            let blue = source & 0xFF;
            let green = (source >> 8) & 0xFF;
            let red = (source >> 16) & 0xFF;
            if translucent_background {
                // Empty slot: keep the classic X fully opaque but let the
                // white card be translucent so the Acrylic backdrop shows
                // faintly through it. The X edges blend smoothly between the
                // card opacity and full opacity.
                let luma = (red * 299 + green * 587 + blue * 114) / 1000;
                let glyph = 255 - luma;
                let pixel_alpha =
                    EMPTY_SLOT_BG_ALPHA + ((255 - EMPTY_SLOT_BG_ALPHA) * glyph + 127) / 255;
                alpha = (alpha * pixel_alpha + 127) / 255;
            }
            let target = surface.bits.add(((y * width + x) * 4) as usize);
            *target = ((blue * alpha) / 255) as u8;
            *target.add(1) = ((green * alpha) / 255) as u8;
            *target.add(2) = ((red * alpha) / 255) as u8;
            *target.add(3) = alpha as u8;
        }
    }
    true
}

unsafe fn paint_acrylic_child(hwnd: HWND, old_proc: WNDPROC, kind: usize) {
    // Validate the update region first; the plain window DC below is used so
    // the full control rectangle is always repainted (partial updates would
    // otherwise leave old glyphs behind on the transparent glass surface).
    let mut paint: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut paint);
    if dc.is_null() {
        return;
    }
    EndPaint(hwnd, &paint);
    let dc = GetDC(hwnd);
    if dc.is_null() {
        return;
    }
    let mut rect: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut rect) != 0 {
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let surface_rect = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        let root = GetAncestor(hwnd, GA_ROOT);
        let (palette, is_log, acrylic) = match state_mut(root) {
            Some(state) => (
                state.palette.unwrap_or(LIGHT),
                hwnd == state.log,
                state.acrylic,
            ),
            None => (LIGHT, false, false),
        };
        if kind == CHILD_KIND_OPAQUE {
            if let Some(mut surface) = alpha_surface(dc, width, height) {
                // EDIT controls print only their text on WM_PRINTCLIENT, so
                // seed the surface with the field's solid background first.
                let color = if is_log {
                    palette.log_background
                } else {
                    palette.button_background
                };
                let brush = CreateSolidBrush(color);
                if !brush.is_null() {
                    FillRect(surface.dc, &surface_rect, brush);
                    DeleteObject(brush);
                }
                CallWindowProcW(
                    old_proc,
                    hwnd,
                    WM_PRINTCLIENT,
                    surface.dc as WPARAM,
                    (PRF_CLIENT | PRF_ERASEBKGND) as LPARAM,
                );
                if is_log && acrylic {
                    surface.make_log_translucent(palette.log_text, ROUNDED_BUTTON_BG_ALPHA);
                    FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
                    surface.composite(0, 0);
                } else {
                    surface.make_opaque();
                    surface.composite(0, 0);
                }
            }
        } else if let Some(mut dark) = alpha_surface(dc, width, height) {
            let light = alpha_surface(dc, width, height);
            if let Some(light) = light {
                let brush = CreateSolidBrush(0x00FF_FFFF);
                if !brush.is_null() {
                    FillRect(light.dc, &surface_rect, brush);
                    DeleteObject(brush);
                }
                CallWindowProcW(
                    old_proc,
                    hwnd,
                    WM_PRINTCLIENT,
                    dark.dc as WPARAM,
                    (PRF_CLIENT | PRF_ERASEBKGND) as LPARAM,
                );
                CallWindowProcW(
                    old_proc,
                    hwnd,
                    WM_PRINTCLIENT,
                    light.dc as WPARAM,
                    (PRF_CLIENT | PRF_ERASEBKGND) as LPARAM,
                );
                if kind == CHILD_KIND_GROUPBOX {
                    redraw_groupbox_caption(hwnd, dark.dc, light.dc, palette.text);
                }
                dark.recover_opacity(&light);
                // Reset the child's area to transparent glass so older glyphs
                // vanish before the new frame is composited.
                FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
                dark.composite(0, 0);
            }
        }
    }
    ReleaseDC(hwnd, dc);
}

/// Classic (non-themed) group boxes erase the etched top border behind their
/// caption with the opaque parent brush. With a hollow/transparent parent
/// brush the border line cuts straight through the caption. Re-create the
/// proper look on both render surfaces: clear the caption area (removing the
/// border line and old glyphs) and draw the caption text again.
unsafe fn redraw_groupbox_caption(hwnd: HWND, dark_dc: HDC, light_dc: HDC, text_color: u32) {
    let label = get_window_text(hwnd);
    if label.is_empty() {
        return;
    }
    let encoded = wide(&label);
    let count = encoded.len().saturating_sub(1) as i32;
    let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HGDIOBJ;
    let previous_dark = if font.is_null() {
        None
    } else {
        Some(SelectObject(dark_dc, font))
    };
    let previous_light = if font.is_null() {
        None
    } else {
        Some(SelectObject(light_dc, font))
    };
    for dc in [dark_dc, light_dc] {
        SetBkMode(dc, 1); // TRANSPARENT
        SetTextColor(dc, text_color);
    }
    let mut measure = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    DrawTextW(
        dark_dc,
        encoded.as_ptr(),
        count,
        &mut measure,
        0x0000_0400 | 0x0020, // DT_CALCRECT | DT_SINGLELINE
    );
    let text_width = (measure.right - measure.left).max(0);
    let caption_left = 10;
    let clear = RECT {
        left: caption_left - 2,
        top: 0,
        right: caption_left + text_width + 2,
        bottom: 14,
    };
    FillRect(dark_dc, &clear, GetStockObject(BLACK_BRUSH));
    let white = CreateSolidBrush(0x00FF_FFFF);
    if !white.is_null() {
        FillRect(light_dc, &clear, white);
        DeleteObject(white);
    }
    let mut dark_text = RECT {
        left: caption_left,
        top: 0,
        right: caption_left + text_width + 2,
        bottom: 14,
    };
    let mut light_text = dark_text;
    DrawTextW(dark_dc, encoded.as_ptr(), count, &mut dark_text, 0x0020);
    DrawTextW(light_dc, encoded.as_ptr(), count, &mut light_text, 0x0020);
    if let Some(previous) = previous_light {
        SelectObject(light_dc, previous);
    }
    if let Some(previous) = previous_dark {
        SelectObject(dark_dc, previous);
    }
}

/// A 32-bit top-down DIB plus memory DC used to composite into a DWM glass
/// surface while keeping full control over the per-pixel alpha channel.
///
/// GDI text drawn straight into an extended-frame (glass) window writes
/// transparent pixels, which makes labels and button captions look washed
/// out. Painting into this surface, fixing up alpha and then `AlphaBlend`ing
/// it onto the window keeps text fully opaque.
struct AlphaSurface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
    target: HDC,
}

unsafe fn alpha_surface(target: HDC, width: i32, height: i32) -> Option<AlphaSurface> {
    let width = width.max(1);
    let height = height.max(1);
    let dc = CreateCompatibleDC(target);
    if dc.is_null() {
        return None;
    }
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bitmap = CreateDIBSection(
        dc,
        &info,
        DIB_RGB_COLORS,
        &mut bits,
        std::ptr::null_mut(),
        0,
    );
    if bitmap.is_null() || bits.is_null() {
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        return None;
    }
    let previous = SelectObject(dc, bitmap);
    let rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    // Black is the transparent key when compositing with `make_transparent`.
    FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
    Some(AlphaSurface {
        dc,
        bitmap,
        previous,
        bits: bits as *mut u8,
        width,
        height,
        target,
    })
}

impl AlphaSurface {
    /// Marks every pixel opaque; used for controls that render their own
    /// solid background (buttons, log, value fields).
    unsafe fn make_opaque(&mut self) {
        let pixels = (self.width as usize) * (self.height as usize);
        for index in 0..pixels {
            *self.bits.add(index * 4 + 3) = 0xFF;
        }
    }

    /// Recovers per-pixel opacity for a transparent control from two renders
    /// of the same frame, one over black (this surface) and one over white.
    ///
    /// For any pixel blended as `result = colour * coverage + background *
    /// (1 - coverage)`, the difference between the white and black renders is
    /// `255 * (1 - coverage)` on every channel, which yields the alpha byte.
    /// The black render already holds the premultiplied colour. This handles
    /// semi-transparent ClearType glyphs as well as opaque artwork such as the
    /// white checkbox face with its solid black check mark.
    unsafe fn recover_opacity(&mut self, on_white: &AlphaSurface) {
        let pixels = (self.width as usize) * (self.height as usize);
        for index in 0..pixels {
            let dark = self.bits.add(index * 4);
            let light = on_white.bits.add(index * 4);
            let db = *dark as i32;
            let dg = *dark.add(1) as i32;
            let dr = *dark.add(2) as i32;
            let wb = *light as i32;
            let wg = *light.add(1) as i32;
            let wr = *light.add(2) as i32;
            let ab = 255 - (wb - db).clamp(0, 255);
            let ag = 255 - (wg - dg).clamp(0, 255);
            let ar = 255 - (wr - dr).clamp(0, 255);
            let alpha = ab.max(ag).max(ar);
            *dark = db.min(alpha) as u8;
            *dark.add(1) = dg.min(alpha) as u8;
            *dark.add(2) = dr.min(alpha) as u8;
            *dark.add(3) = alpha as u8;
        }
    }

    unsafe fn composite(&self, x: i32, y: i32) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        AlphaBlend(
            self.target,
            x,
            y,
            self.width,
            self.height,
            self.dc,
            0,
            0,
            self.width,
            self.height,
            blend,
        );
    }

    /// Replaces a rectangle with a solid translucent premultiplied fill.
    unsafe fn fill_translucent_rect(
        &mut self,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        fill: u32,
        fill_alpha: u32,
    ) {
        let left = left.clamp(0, self.width);
        let right = right.clamp(0, self.width);
        let top = top.clamp(0, self.height);
        let bottom = bottom.clamp(0, self.height);
        if left >= right || top >= bottom {
            return;
        }
        let blue = fill & 0xFF;
        let green = (fill >> 8) & 0xFF;
        let red = (fill >> 16) & 0xFF;
        let premultiplied = |channel: u32| ((channel * fill_alpha + 127) / 255) as u8;
        let (fill_blue, fill_green, fill_red) = (
            premultiplied(blue),
            premultiplied(green),
            premultiplied(red),
        );
        for y in top..bottom {
            for x in left..right {
                let pixel = self.bits.add(((y * self.width + x) * 4) as usize);
                *pixel = fill_blue;
                *pixel.add(1) = fill_green;
                *pixel.add(2) = fill_red;
                *pixel.add(3) = fill_alpha as u8;
            }
        }
    }

    /// Composites the premultiplied foreground over a translucent solid
    /// card fill so the Acrylic backdrop stays faintly visible beneath it.
    unsafe fn blend_over_translucent_fill(&mut self, fill: u32, fill_alpha: u32) {
        let pixels = (self.width as usize) * (self.height as usize);
        let blue = fill & 0xFF;
        let green = (fill >> 8) & 0xFF;
        let red = (fill >> 16) & 0xFF;
        for index in 0..pixels {
            let pixel = self.bits.add(index * 4);
            let foreground_alpha = *pixel.add(3) as u32;
            let remainder = 255 - foreground_alpha;
            let scale = fill_alpha * remainder;
            *pixel = (*pixel as u32 + (blue * scale + 32_512) / 65_025).min(255) as u8;
            *pixel.add(1) =
                (*pixel.add(1) as u32 + (green * scale + 32_512) / 65_025).min(255) as u8;
            *pixel.add(2) = (*pixel.add(2) as u32 + (red * scale + 32_512) / 65_025).min(255) as u8;
            let background_alpha = (fill_alpha * remainder + 127) / 255;
            *pixel.add(3) = (foreground_alpha + background_alpha).min(255) as u8;
        }
    }
}

impl AlphaSurface {
    /// Clips the premultiplied pixel buffer to an anti-aliased rounded
    /// rectangle with the given corner radius.
    unsafe fn apply_rounded_mask(&mut self, radius: f64) {
        if radius <= 0.0 {
            return;
        }
        let width = self.width;
        let height = self.height;
        let radius = radius
            .min(f64::from(width) / 2.0)
            .min(f64::from(height) / 2.0);
        const SAMPLES: i32 = 8;
        let total = (SAMPLES * SAMPLES) as u32;
        for y in 0..height {
            for x in 0..width {
                let mut inside = 0u32;
                for sub_y in 0..SAMPLES {
                    let py = f64::from(y) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES);
                    let dy = if py < radius {
                        radius - py
                    } else if py > f64::from(height) - radius {
                        py - (f64::from(height) - radius)
                    } else {
                        0.0
                    };
                    for sub_x in 0..SAMPLES {
                        let px = f64::from(x) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES);
                        let dx = if px < radius {
                            radius - px
                        } else if px > f64::from(width) - radius {
                            px - (f64::from(width) - radius)
                        } else {
                            0.0
                        };
                        if dx * dx + dy * dy <= radius * radius {
                            inside += 1;
                        }
                    }
                }
                if inside == total {
                    continue;
                }
                let pixel = self.bits.add(((y * width + x) * 4) as usize);
                if inside == 0 {
                    *pixel = 0;
                    *pixel.add(1) = 0;
                    *pixel.add(2) = 0;
                    *pixel.add(3) = 0;
                } else {
                    for channel in 0..4 {
                        *pixel.add(channel) =
                            ((*pixel.add(channel) as u32 * inside + total / 2) / total) as u8;
                    }
                }
            }
        }
    }
}

impl AlphaSurface {
    /// Converts dark text rendered on a white EDIT background into a
    /// premultiplied RGBA card: the white background keeps `background_alpha`
    /// opacity while glyph pixels become fully opaque in `text_color`.
    unsafe fn make_log_translucent(&mut self, text_color: u32, background_alpha: u32) {
        let text_red = text_color & 0xFF;
        let text_green = (text_color >> 8) & 0xFF;
        let text_blue = (text_color >> 16) & 0xFF;
        let text_luma = (text_red * 299 + text_green * 587 + text_blue * 114) / 1000;
        let denominator = 255u32.saturating_sub(text_luma).max(1);
        let pixels = (self.width as usize) * (self.height as usize);
        for index in 0..pixels {
            let pixel = self.bits.add(index * 4);
            let blue = *pixel as u32;
            let green = *pixel.add(1) as u32;
            let red = *pixel.add(2) as u32;
            let luma = (red * 299 + green * 587 + blue * 114) / 1000;
            let coverage = (255u32.saturating_sub(luma) * 255 / denominator).min(255);
            let inverse = 255 - coverage;
            let alpha = coverage + (background_alpha * inverse + 127) / 255;
            *pixel = ((text_blue * coverage + background_alpha * inverse + 127) / 255) as u8;
            *pixel.add(1) =
                ((text_green * coverage + background_alpha * inverse + 127) / 255) as u8;
            *pixel.add(2) = ((text_red * coverage + background_alpha * inverse + 127) / 255) as u8;
            *pixel.add(3) = alpha.min(255) as u8;
        }
    }
}

impl Drop for AlphaSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Disabled owner-drawn captions (the four locate buttons without a
/// controller) use a darker grey so they stay clearly readable on the
/// translucent cards.
const DISABLED_BUTTON_TEXT: u32 = 0x0046_4646;

unsafe fn draw_button_label(
    item: &DRAWITEMSTRUCT,
    dc: HDC,
    rect: &RECT,
    font: HGDIOBJ,
    color: u32,
) {
    let previous_font = if font.is_null() {
        None
    } else {
        Some(SelectObject(dc, font))
    };
    SetBkMode(dc, 1); // TRANSPARENT
    SetTextColor(dc, color);
    let length = GetWindowTextLengthW(item.hwndItem).max(0) as usize;
    let mut label = vec![0u16; length + 1];
    let copied = GetWindowTextW(item.hwndItem, label.as_mut_ptr(), label.len() as i32);
    let mut text_rect = *rect;
    DrawTextW(
        dc,
        label.as_ptr(),
        copied,
        &mut text_rect,
        0x0001 | 0x0004 | 0x0020, // DT_CENTER | DT_VCENTER | DT_SINGLELINE
    );
    if let Some(previous) = previous_font {
        SelectObject(dc, previous);
    }
}

fn is_mapping_control_id(id: usize) -> bool {
    CONFIG_ROWS.iter().enumerate().any(|(index, row)| {
        row.kind == RowKind::Mapping && ID_CONFIG_ROW_BASE + index * 2 + 1 == id
    })
}

fn is_tabs_control_id(id: usize) -> bool {
    CONFIG_ROWS
        .iter()
        .enumerate()
        .any(|(index, row)| row.kind == RowKind::Tabs && ID_CONFIG_ROW_BASE + index * 2 + 1 == id)
}

/// Blends a supersampled rounded rectangle onto a premultiplied RGBA surface.
unsafe fn blend_rounded_rect(
    surface: &AlphaSurface,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    radius: f64,
    color: u32,
) {
    if right <= left || bottom <= top {
        return;
    }
    let radius = radius.min((right - left) / 2.0).min((bottom - top) / 2.0);
    let color_red = f64::from(color & 0xFF);
    let color_green = f64::from((color >> 8) & 0xFF);
    let color_blue = f64::from((color >> 16) & 0xFF);
    const SAMPLES: i32 = 8;
    let total = f64::from(SAMPLES * SAMPLES);
    let start_x = (left.floor() as i32).max(0);
    let end_x = (right.ceil() as i32).min(surface.width);
    let start_y = (top.floor() as i32).max(0);
    let end_y = (bottom.ceil() as i32).min(surface.height);
    for py in start_y..end_y {
        for px in start_x..end_x {
            let mut inside = 0u32;
            for sub_y in 0..SAMPLES {
                let fy = f64::from(py) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES);
                if fy < top || fy > bottom {
                    continue;
                }
                let dy = if fy < top + radius {
                    top + radius - fy
                } else if fy > bottom - radius {
                    fy - (bottom - radius)
                } else {
                    0.0
                };
                for sub_x in 0..SAMPLES {
                    let fx = f64::from(px) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES);
                    if fx < left || fx > right {
                        continue;
                    }
                    let dx = if fx < left + radius {
                        left + radius - fx
                    } else if fx > right - radius {
                        fx - (right - radius)
                    } else {
                        0.0
                    };
                    if dx * dx + dy * dy <= radius * radius {
                        inside += 1;
                    }
                }
            }
            if inside == 0 {
                continue;
            }
            let coverage = f64::from(inside) / total;
            if coverage <= 0.0 {
                continue;
            }
            let inverse = 1.0 - coverage;
            let pixel = surface.bits.add(((py * surface.width + px) * 4) as usize);
            *pixel = (color_blue * coverage + f64::from(*pixel) * inverse)
                .round()
                .min(255.0) as u8;
            *pixel.add(1) = (color_green * coverage + f64::from(*pixel.add(1)) * inverse)
                .round()
                .min(255.0) as u8;
            *pixel.add(2) = (color_red * coverage + f64::from(*pixel.add(2)) * inverse)
                .round()
                .min(255.0) as u8;
            let destination_alpha = f64::from(*pixel.add(3));
            *pixel.add(3) = (coverage * 255.0 + destination_alpha * inverse)
                .round()
                .min(255.0) as u8;
        }
    }
}

/// Composites a premultiplied RGBA surface over another one.
unsafe fn overlay_premultiplied(destination: &AlphaSurface, source: &AlphaSurface) {
    overlay_premultiplied_at(destination, source, 0, 0);
}

unsafe fn overlay_premultiplied_at(
    destination: &AlphaSurface,
    source: &AlphaSurface,
    offset_x: i32,
    offset_y: i32,
) {
    for y in 0..source.height {
        let destination_y = y + offset_y;
        if destination_y < 0 || destination_y >= destination.height {
            continue;
        }
        for x in 0..source.width {
            let destination_x = x + offset_x;
            if destination_x < 0 || destination_x >= destination.width {
                continue;
            }
            let source_pixel = source.bits.add(((y * source.width + x) * 4) as usize);
            let source_alpha = u32::from(*source_pixel.add(3));
            if source_alpha == 0 {
                continue;
            }
            let destination_pixel = destination
                .bits
                .add(((destination_y * destination.width + destination_x) * 4) as usize);
            let inverse = 255 - source_alpha;
            for channel in 0..3 {
                let value = u32::from(*source_pixel.add(channel))
                    + (u32::from(*destination_pixel.add(channel)) * inverse + 127) / 255;
                *destination_pixel.add(channel) = value.min(255) as u8;
            }
            let destination_alpha = u32::from(*destination_pixel.add(3));
            *destination_pixel.add(3) =
                (source_alpha + (destination_alpha * inverse + 127) / 255).min(255) as u8;
        }
    }
}

/// Paints the custom vertical scrollbar in the right-hand gutter of the
/// configuration table. The track forms a full-height rounded pill so it
/// reaches both the top and bottom ends of the table; the arrow chevrons sit
/// inside the track ends and the thumb travels the whole track.
unsafe fn draw_table_scrollbar(dc: HDC, width: i32, height: i32, scroll: i32) {
    let bar_width = SCROLLBAR_WIDTH.min(width).max(1);
    let left = width - bar_width;
    let Some(surface) = alpha_surface(dc, bar_width, height) else {
        return;
    };
    let radius = f64::from(bar_width) / 2.0;
    blend_rounded_rect(
        &surface,
        2.0,
        0.0,
        f64::from(bar_width) - 2.0,
        f64::from(height),
        radius,
        SCROLLBAR_TRACK_COLOR,
    );
    let center_x = f64::from(bar_width) / 2.0;
    let arrow_center = f64::from(SCROLLBAR_ARROW_HEIGHT) / 2.0;
    draw_oriented_chevron(
        &surface,
        center_x,
        arrow_center,
        SCROLLBAR_ARROW_COLOR,
        true,
    );
    draw_oriented_chevron(
        &surface,
        center_x,
        f64::from(height) - arrow_center,
        SCROLLBAR_ARROW_COLOR,
        false,
    );
    let (_, _, thumb_height) = scrollbar_thumb_metrics(height);
    let thumb_top = scrollbar_thumb_top(height, scroll);
    blend_rounded_rect(
        &surface,
        3.0,
        f64::from(thumb_top),
        f64::from(bar_width) - 3.0,
        f64::from(thumb_top + thumb_height),
        4.0,
        SCROLLBAR_THUMB_COLOR,
    );
    surface.composite(left, 0);
}

/// Draws a small anti-aliased downward chevron used by mapping dropdowns.
unsafe fn draw_chevron(surface: &AlphaSurface, center_x: f64, center_y: f64, color: u32) {
    draw_oriented_chevron(surface, center_x, center_y, color, false);
}

/// Draws a small anti-aliased chevron pointing down, or up when `up` is true.
unsafe fn draw_oriented_chevron(
    surface: &AlphaSurface,
    center_x: f64,
    center_y: f64,
    color: u32,
    up: bool,
) {
    let half_width = 4.0_f64;
    let half_height = 2.2_f64;
    let half_thickness = 0.7_f64;
    let direction = if up { -1.0 } else { 1.0 };
    let segments = [
        (
            center_x - half_width,
            center_y - direction * half_height,
            center_x,
            center_y + direction * half_height,
        ),
        (
            center_x,
            center_y + direction * half_height,
            center_x + half_width,
            center_y - direction * half_height,
        ),
    ];
    blend_strokes(surface, &segments, half_thickness, color);
}

/// Blends anti-aliased round-capped line segments onto a premultiplied RGBA
/// surface. Used for the scrollbar chevrons and the custom caption glyphs.
unsafe fn blend_strokes(
    surface: &AlphaSurface,
    segments: &[(f64, f64, f64, f64)],
    half_thickness: f64,
    color: u32,
) {
    if segments.is_empty() {
        return;
    }
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(ax, ay, bx, by) in segments {
        min_x = min_x.min(ax).min(bx);
        min_y = min_y.min(ay).min(by);
        max_x = max_x.max(ax).max(bx);
        max_y = max_y.max(ay).max(by);
    }
    let color_red = f64::from(color & 0xFF);
    let color_green = f64::from((color >> 8) & 0xFF);
    let color_blue = f64::from((color >> 16) & 0xFF);
    const SAMPLES: i32 = 8;
    let total = f64::from(SAMPLES * SAMPLES);
    let padding = half_thickness + 2.0;
    let start_x = (min_x - padding).floor().max(0.0) as i32;
    let end_x = (max_x + padding).ceil().min(f64::from(surface.width)) as i32;
    let start_y = (min_y - padding).floor().max(0.0) as i32;
    let end_y = (max_y + padding).ceil().min(f64::from(surface.height)) as i32;
    for py in start_y..end_y {
        for px in start_x..end_x {
            let mut inside = 0u32;
            for sub_y in 0..SAMPLES {
                let fy = f64::from(py) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES);
                for sub_x in 0..SAMPLES {
                    let fx = f64::from(px) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES);
                    for &(ax, ay, bx, by) in segments {
                        let vx = bx - ax;
                        let vy = by - ay;
                        let wx = fx - ax;
                        let wy = fy - ay;
                        let length_squared = vx * vx + vy * vy;
                        let t = ((wx * vx + wy * vy) / length_squared).clamp(0.0, 1.0);
                        let dx = fx - (ax + t * vx);
                        let dy = fy - (ay + t * vy);
                        if dx * dx + dy * dy <= half_thickness * half_thickness {
                            inside += 1;
                            break;
                        }
                    }
                }
            }
            if inside == 0 {
                continue;
            }
            let coverage = f64::from(inside) / total;
            let inverse = 1.0 - coverage;
            let pixel = surface.bits.add(((py * surface.width + px) * 4) as usize);
            *pixel = (color_blue * coverage + f64::from(*pixel) * inverse)
                .round()
                .min(255.0) as u8;
            *pixel.add(1) = (color_green * coverage + f64::from(*pixel.add(1)) * inverse)
                .round()
                .min(255.0) as u8;
            *pixel.add(2) = (color_red * coverage + f64::from(*pixel.add(2)) * inverse)
                .round()
                .min(255.0) as u8;
            let destination_alpha = f64::from(*pixel.add(3));
            *pixel.add(3) = (coverage * 255.0 + destination_alpha * inverse)
                .round()
                .min(255.0) as u8;
        }
    }
}

/// Paints the gyro output mode as a four-segment tab strip. The control text
/// stores the canonical mode (`none` / `mouse` / `joy_left` / `joy_right`),
/// while the visible labels stay localized.
unsafe fn draw_gyro_output_tabs(item: &DRAWITEMSTRUCT, palette: Palette, width: i32, height: i32) {
    let Some(surface) = alpha_surface(item.hDC, width, height) else {
        return;
    };
    let selected = current_gyro_output_mode(item.hwndItem);
    let radius = 5.0_f64.min(f64::from(height) / 2.0);
    blend_rounded_rect(
        &surface,
        0.0,
        0.0,
        f64::from(width),
        f64::from(height),
        radius,
        palette.border,
    );
    blend_rounded_rect(
        &surface,
        1.0,
        1.0,
        f64::from(width) - 1.0,
        f64::from(height) - 1.0,
        (radius - 1.0).max(0.5),
        0x00FF_FFFF,
    );
    for index in 1..GYRO_TABS.len() {
        if GYRO_TABS[index - 1] == selected || GYRO_TABS[index] == selected {
            continue;
        }
        let (boundary, _) = gyro_tab_bounds(index, width);
        blend_rounded_rect(
            &surface,
            f64::from(boundary) - 0.5,
            4.0,
            f64::from(boundary) + 0.5,
            f64::from(height) - 4.0,
            0.0,
            palette.border,
        );
    }
    for (index, mode) in GYRO_TABS.iter().enumerate() {
        if *mode != selected {
            continue;
        }
        let (left, right) = gyro_tab_bounds(index, width);
        let inset = 2.0;
        let fill_radius = 3.0_f64.min((f64::from(height) - 2.0 * inset) / 2.0);
        blend_rounded_rect(
            &surface,
            f64::from(left) + inset,
            inset,
            f64::from(right) - inset,
            f64::from(height) - inset,
            fill_radius,
            TOGGLE_ON_COLOR,
        );
    }
    let target_dc = surface.target;
    let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HGDIOBJ;
    if let (Some(mut dark), Some(light)) = (
        alpha_surface(target_dc, width, height),
        alpha_surface(target_dc, width, height),
    ) {
        let white = CreateSolidBrush(0x00FF_FFFF);
        if !white.is_null() {
            let fill = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            FillRect(light.dc, &fill, white);
            DeleteObject(white);
        }
        for (index, mode) in GYRO_TABS.iter().enumerate() {
            let (left, right) = gyro_tab_bounds(index, width);
            let label = wide(gyro_output_mode_label(*mode));
            let color = if *mode == selected {
                0x00FF_FFFF
            } else {
                palette.text
            };
            for target in [dark.dc, light.dc] {
                let previous_font = if font.is_null() {
                    None
                } else {
                    Some(SelectObject(target, font))
                };
                SetBkMode(target, 1); // TRANSPARENT
                SetTextColor(target, color);
                let mut text_rect = RECT {
                    left,
                    top: 0,
                    right,
                    bottom: height,
                };
                DrawTextW(
                    target,
                    label.as_ptr(),
                    label.len() as i32 - 1,
                    &mut text_rect,
                    0x0001 | 0x0004 | 0x0020, // DT_CENTER | DT_VCENTER | DT_SINGLELINE
                );
                if let Some(previous_font) = previous_font {
                    SelectObject(target, previous_font);
                }
            }
        }
        dark.recover_opacity(&light);
        drop(light);
        overlay_premultiplied(&surface, &dark);
    }
    let root = GetAncestor(item.hwndItem, GA_ROOT);
    let acrylic = state_mut(root).is_some_and(|state| state.acrylic);
    if !acrylic {
        let brush = CreateSolidBrush(palette.background);
        if !brush.is_null() {
            FillRect(item.hDC, &item.rcItem, brush);
            DeleteObject(brush);
        }
    }
    surface.composite(item.rcItem.left, item.rcItem.top);
}

/// Paints a special-button mapping control as a rounded dropdown select card:
/// left-aligned value text and a chevron on the right. Click handling (left
/// side records input, right side opens the menu, middle click resets) stays
/// in `mapping_value_proc` and the table command handler.
unsafe fn draw_mapping_dropdown(item: &DRAWITEMSTRUCT, palette: Palette, width: i32, height: i32) {
    let Some(surface) = alpha_surface(item.hDC, width, height) else {
        return;
    };
    let target_dc = surface.target;
    let radius = 5.0_f64.min(f64::from(height) / 2.0);
    blend_rounded_rect(
        &surface,
        0.0,
        0.0,
        f64::from(width),
        f64::from(height),
        radius,
        palette.border,
    );
    blend_rounded_rect(
        &surface,
        1.0,
        1.0,
        f64::from(width) - 1.0,
        f64::from(height) - 1.0,
        (radius - 1.0).max(0.5),
        0x00FF_FFFF,
    );
    let window_text = get_window_text(item.hwndItem);
    let label = window_text.strip_suffix("  v").unwrap_or(&window_text);
    let encoded = wide(label);
    let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HGDIOBJ;
    if let (Some(mut dark), Some(light)) = (
        alpha_surface(target_dc, width, height),
        alpha_surface(target_dc, width, height),
    ) {
        let white = CreateSolidBrush(0x00FF_FFFF);
        if !white.is_null() {
            let fill = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            FillRect(light.dc, &fill, white);
            DeleteObject(white);
        }
        for target in [dark.dc, light.dc] {
            let previous_font = if font.is_null() {
                None
            } else {
                Some(SelectObject(target, font))
            };
            SetBkMode(target, 1); // TRANSPARENT
            SetTextColor(target, palette.text);
            let mut text_rect = RECT {
                left: 8,
                top: 0,
                right: (width - 22).max(9),
                bottom: height,
            };
            DrawTextW(
                target,
                encoded.as_ptr(),
                encoded.len() as i32 - 1,
                &mut text_rect,
                0x0004 | 0x0020 | 0x8000 | 0x0800, // DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX
            );
            if let Some(previous_font) = previous_font {
                SelectObject(target, previous_font);
            }
        }
        dark.recover_opacity(&light);
        drop(light);
        overlay_premultiplied(&surface, &dark);
    }
    draw_chevron(
        &surface,
        f64::from(width) - 12.0,
        f64::from(height) / 2.0,
        palette.text,
    );
    let root = GetAncestor(item.hwndItem, GA_ROOT);
    let acrylic = state_mut(root).is_some_and(|state| state.acrylic);
    if !acrylic {
        // Without Acrylic the transparent corners need the solid window
        // background beneath them. With Acrylic, leave the destination
        // untouched: the subclassed selector calls this draw routine twice,
        // once on a black surface and once on a white one, to recover
        // per-pixel alpha. Erasing the white pass to black would make the
        // rounded corners recover as opaque black.
        let brush = CreateSolidBrush(palette.background);
        if !brush.is_null() {
            FillRect(item.hDC, &item.rcItem, brush);
            DeleteObject(brush);
        }
    }
    surface.composite(item.rcItem.left, item.rcItem.top);
}

unsafe fn draw_owner_button(item: &DRAWITEMSTRUCT, palette: Palette, brushes: &SkinBrushes) {
    let width = (item.rcItem.right - item.rcItem.left).max(1);
    let height = (item.rcItem.bottom - item.rcItem.top).max(1);
    if is_mapping_control_id(GetDlgCtrlID(item.hwndItem) as usize) {
        draw_mapping_dropdown(item, palette, width, height);
        return;
    }
    if is_tabs_control_id(GetDlgCtrlID(item.hwndItem) as usize) {
        draw_gyro_output_tabs(item, palette, width, height);
        return;
    }
    if is_toggle_control_id(GetDlgCtrlID(item.hwndItem) as usize) {
        draw_toggle_switch_button(item, palette, width, height);
        return;
    }
    if GetDlgCtrlID(item.hwndItem) as usize == ID_PROFILE_ARROW {
        draw_mapping_dropdown(item, palette, width, height);
        return;
    }
    let rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    let pressed = item.itemState & ODS_SELECTED != 0;
    let control_id = GetDlgCtrlID(item.hwndItem) as usize;
    let color = if item.itemState & ODS_DISABLED != 0 {
        DISABLED_BUTTON_TEXT
    } else {
        palette.button_text
    };
    // The off-screen surface starts with the system font; use the button's own
    // control font so owner-drawn captions match labels and group boxes.
    let control_font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HGDIOBJ;
    let is_locate = (ID_LOCATE_BASE..ID_LOCATE_BASE + 4).contains(&control_id);
    let rounded_card = matches!(
        control_id,
        ID_ADD | ID_CALIBRATE | ID_MINIMIZE_TRAY | ID_APPLY | ID_PROFILE_ADD | ID_PROFILE_APPLY
    );

    if control_id == ID_FOLD {
        // Gear-only transparent button: no card or border, just the icon.
        let Some(mut dark) = alpha_surface(item.hDC, width, height) else {
            return;
        };
        let Some(light) = alpha_surface(item.hDC, width, height) else {
            return;
        };
        let white = CreateSolidBrush(0x00FF_FFFF);
        if !white.is_null() {
            FillRect(light.dc, &rect, white);
            DeleteObject(white);
        }
        draw_gear_icon(dark.dc, &rect, color, 0x0000_0000);
        draw_gear_icon(light.dc, &rect, color, 0x00FF_FFFF);
        dark.recover_opacity(&light);
        drop(light);
        let root = GetAncestor(item.hwndItem, GA_ROOT);
        let acrylic = state_mut(root).is_some_and(|state| state.acrylic);
        if acrylic {
            FillRect(item.hDC, &item.rcItem, GetStockObject(BLACK_BRUSH));
        } else {
            let brush = CreateSolidBrush(palette.background);
            if !brush.is_null() {
                FillRect(item.hDC, &item.rcItem, brush);
                DeleteObject(brush);
            }
        }
        dark.composite(item.rcItem.left, item.rcItem.top);
        return;
    }

    if is_locate || rounded_card {
        let Some(mut surface) = alpha_surface(item.hDC, width, height) else {
            return;
        };
        let Some(other) = alpha_surface(item.hDC, width, height) else {
            return;
        };
        let white = CreateSolidBrush(0x00FF_FFFF);
        if !white.is_null() {
            FillRect(other.dc, &rect, white);
            DeleteObject(white);
        }
        for target in [surface.dc, other.dc] {
            draw_button_label(item, target, &rect, control_font, color);
        }
        surface.recover_opacity(&other);
        drop(other);
        let fill_color = if pressed {
            palette.pressed_button_background()
        } else {
            palette.button_background
        };
        surface.blend_over_translucent_fill(fill_color, ROUNDED_BUTTON_BG_ALPHA);
        surface.apply_rounded_mask(SLOT_CORNER_RADIUS);
        // Reset the button's area to transparent glass (or the solid Light
        // background when Acrylic is off) before compositing the card.
        let root = GetAncestor(item.hwndItem, GA_ROOT);
        let acrylic = state_mut(root).is_some_and(|state| state.acrylic);
        if acrylic {
            FillRect(item.hDC, &item.rcItem, GetStockObject(BLACK_BRUSH));
        } else {
            let brush = CreateSolidBrush(palette.background);
            if !brush.is_null() {
                FillRect(item.hDC, &item.rcItem, brush);
                DeleteObject(brush);
            }
        }
        surface.composite(item.rcItem.left, item.rcItem.top);
        return;
    }

    let Some(mut surface) = alpha_surface(item.hDC, width, height) else {
        return;
    };
    let dc = surface.dc;
    let fill = if pressed {
        brushes.button_pressed
    } else {
        brushes.button
    };
    FillRect(dc, &rect, fill);
    FrameRect(dc, &rect, brushes.border);
    draw_button_label(item, dc, &rect, control_font, color);
    if item.itemState & ODS_FOCUS != 0 {
        let focus = RECT {
            left: 3,
            top: 3,
            right: width - 3,
            bottom: height - 3,
        };
        DrawFocusRect(dc, &focus);
    }
    surface.make_opaque();
    surface.composite(item.rcItem.left, item.rcItem.top);
}

/// Settings icon bitmap (20x20, 32-bit BGRA with alpha) derived from the
/// desktop `1.webp` gear artwork. Kept as a standard BMP next to the other
/// icon assets so no extra image decoder is needed at runtime.
const SETTINGS_ICON_BMP: &[u8] = include_bytes!("../Icons/settings.bmp");

/// Draws the settings gear bitmap, centered in the button and composited
/// through an alpha-aware DIB so it sits cleanly on the white/pressed face.
unsafe fn draw_gear_bitmap(dc: HDC, rect: &RECT) -> bool {
    let bytes = SETTINGS_ICON_BMP;
    if bytes.len() < 54 {
        return false;
    }
    let word = |offset: usize| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
    let dword = |offset: usize| {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let data_offset = dword(10) as usize;
    let width = dword(18) as i32;
    let raw_height = dword(22) as i32;
    if width <= 0 || raw_height == 0 || word(28) != 32 {
        return false;
    }
    let width = width as usize;
    let height = raw_height.unsigned_abs() as usize;
    let bottom_up = raw_height > 0;
    if data_offset + width * height * 4 > bytes.len() {
        return false;
    }
    let Some(surface) = alpha_surface(dc, width as i32, height as i32) else {
        return false;
    };
    for row in 0..height {
        let source_row = if bottom_up { height - 1 - row } else { row };
        for column in 0..width {
            let source = data_offset + (source_row * width + column) * 4;
            let alpha = bytes[source + 3];
            let pixel = surface.bits.add((row * width + column) * 4);
            *pixel = (u16::from(bytes[source]) * u16::from(alpha) / 255) as u8;
            *pixel.add(1) = (u16::from(bytes[source + 1]) * u16::from(alpha) / 255) as u8;
            *pixel.add(2) = (u16::from(bytes[source + 2]) * u16::from(alpha) / 255) as u8;
            *pixel.add(3) = alpha;
        }
    }
    let x = (rect.left + rect.right - width as i32) / 2;
    let y = (rect.top + rect.bottom - height as i32) / 2;
    surface.composite(x, y);
    true
}

/// Draws the settings gear in the `ID_FOLD` button, falling back to a vector
/// gear if the embedded bitmap cannot be read.
unsafe fn draw_gear_icon(dc: HDC, rect: &RECT, color: u32, fill_color: u32) {
    if !draw_gear_bitmap(dc, rect) {
        draw_gear_fallback(dc, rect, color, fill_color);
    }
}

unsafe fn draw_gear_fallback(dc: HDC, rect: &RECT, color: u32, fill_color: u32) {
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    let teeth = 8usize;
    let height = f64::from((rect.bottom - rect.top).max(1));
    let outer = height * 0.38;
    let root = outer * 0.68;
    let mut points = Vec::with_capacity(teeth * 4);
    for index in 0..teeth {
        let base = index as f64 * std::f64::consts::TAU / teeth as f64;
        for (radius, offset) in [(root, 20.0_f64), (outer, 9.0), (outer, -9.0), (root, -20.0)] {
            let angle = base + offset.to_radians() - std::f64::consts::FRAC_PI_2;
            points.push(POINT {
                x: cx + (radius * angle.cos()).round() as i32,
                y: cy + (radius * angle.sin()).round() as i32,
            });
        }
    }
    let pen = GetStockObject(NULL_PEN);
    let brush = CreateSolidBrush(color);
    let hole_brush = CreateSolidBrush(fill_color);
    let old_pen = SelectObject(dc, pen);
    let old_brush = SelectObject(dc, brush);
    Polygon(dc, points.as_ptr(), points.len() as i32);
    let old_hole = SelectObject(dc, hole_brush);
    let hole = (outer * 0.36).round() as i32;
    Ellipse(dc, cx - hole, cy - hole, cx + hole, cy + hole);
    SelectObject(dc, old_hole);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    DeleteObject(hole_brush);
    DeleteObject(brush);
}

unsafe fn update_slots(state: &mut AppState) {
    for index in 0..4 {
        let controller = state
            .controllers
            .iter()
            .find(|pad| pad.slot as usize == index && pad.state.connected);
        let connected = controller.is_some();
        if state.slot_connected[index] != Some(connected) {
            SendMessageW(
                state.slots[index],
                0x0172, // STM_SETIMAGE
                IMAGE_BITMAP as usize,
                state.empty_bitmap,
            );
            EnableWindow(state.locate[index], i32::from(connected));
            SetWindowTextW(state.locate[index], wide("定位").as_ptr());
            state.slot_connected[index] = Some(connected);
            state.slot_battery[index] = None;
        }
        let battery = controller.map(|pad| pad.state.battery.min(4));
        if battery != state.slot_battery[index] {
            if let Some(battery) = battery {
                let bitmap = state.connected_bitmaps[match battery {
                    4 | 3 => 0,
                    2 => 2,
                    1 => 3,
                    _ => 4,
                }];
                SendMessageW(
                    state.slots[index],
                    0x0172, // STM_SETIMAGE
                    IMAGE_BITMAP as usize,
                    bitmap,
                );
            }
            state.slot_battery[index] = battery;
        }
    }
}

unsafe fn load_bitmap(resource_id: usize) -> isize {
    LoadImageW(
        GetModuleHandleW(std::ptr::null()),
        std::ptr::without_provenance::<u16>(resource_id),
        IMAGE_BITMAP,
        0,
        0,
        0,
    ) as isize
}

/// Removes the oldest whole lines when `text` exceeds the line or character
/// limits. Returns `None` when the text already fits. Widths are counted in
/// UTF-16 code units, matching the EDIT control's own character accounting.
fn trim_log(text: &str, max_lines: usize, max_chars: usize) -> Option<String> {
    let max_lines = max_lines.max(1);
    let max_chars = max_chars.max(1);
    let mut lines: Vec<&str> = Vec::new();
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            lines.push(&text[start..=index]);
            start = index + 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    let mut total: usize = lines.iter().map(|line| line.encode_utf16().count()).sum();
    let mut first = 0;
    // Always keep at least the newest line.
    while first + 1 < lines.len() && (lines.len() - first > max_lines || total > max_chars) {
        total -= lines[first].encode_utf16().count();
        first += 1;
    }
    if first == 0 {
        return None;
    }
    let mut trimmed: String = lines[first..].concat();
    if trimmed.encode_utf16().count() > max_chars {
        // A single trailing line longer than the character cap: keep only the
        // tail that fits on a character boundary.
        let mut units = 0usize;
        let mut cut = trimmed.len();
        for (index, ch) in trimmed.char_indices().rev() {
            let width = ch.len_utf16();
            if units + width > max_chars {
                break;
            }
            units += width;
            cut = index;
        }
        trimmed = trimmed[cut..].to_owned();
    }
    Some(trimmed)
}

unsafe fn append_text(edit: HWND, text: &str) {
    let current = get_window_text(edit);
    let mut combined = current;
    combined.push_str(text);
    if let Some(trimmed) = trim_log(&combined, LOG_MAX_LINES, LOG_MAX_CHARS) {
        SetWindowTextW(edit, wide(&trimmed).as_ptr());
        let length = trimmed.encode_utf16().count();
        SendMessageW(edit, EM_SETSEL, length, length as isize);
        SendMessageW(edit, EM_SCROLLCARET, 0, 0);
        return;
    }
    let length = GetWindowTextLengthW(edit).max(0) as usize;
    SendMessageW(edit, EM_SETSEL, length, length as isize);
    SendMessageW(edit, EM_REPLACESEL, 0, wide(text).as_ptr() as isize);
}

unsafe fn get_window_text(hwnd: HWND) -> String {
    let length = GetWindowTextLengthW(hwnd);
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..copied as usize])
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_mapping_defaults_are_all_unconfigured() {
        for field in [
            ConfigField::Capture,
            ConfigField::Home,
            ConfigField::ResetMouse,
            ConfigField::ActiveGyro,
        ] {
            assert_eq!(default_mapping(field), MappingConfig::Disabled);
            assert_eq!(mapping_label(MappingConfig::Disabled, field), "未配置");
        }
    }

    #[test]
    fn mapping_button_text_keeps_visible_dropdown_marker() {
        assert!(mapping_button_text(MappingConfig::Key(44), ConfigField::Capture).ends_with("  v"));
        assert!(
            mapping_button_text(MappingConfig::Disabled, ConfigField::Home).starts_with("未配置")
        );
    }

    fn panel_values(config: &Config) -> Vec<(ConfigField, RowValue)> {
        CONFIG_ROWS
            .iter()
            .map(|row| (row.field, row_value(config, row.field)))
            .collect()
    }

    #[test]
    fn config_section_headers_start_their_matching_categories() {
        let expected = [
            (0, ConfigField::DsuAddress),
            (3, ConfigField::EnableXboxOutput),
            (5, ConfigField::EnableRumble),
            (10, ConfigField::HomeLedOn),
            (12, ConfigField::EnableGyro),
            (25, ConfigField::Capture),
            (30, ConfigField::AutoPowerOff),
            (33, ConfigField::EnableDiagnostics),
        ];
        assert_eq!(CONFIG_SECTIONS.len(), expected.len());
        for ((section_index, _), (expected_index, expected_field)) in
            CONFIG_SECTIONS.iter().zip(expected)
        {
            assert_eq!(*section_index, expected_index);
            assert_eq!(CONFIG_ROWS[*section_index].field, expected_field);
        }
    }

    #[test]
    fn config_panel_rows_round_trip_default_config() {
        let default = Config::default();
        let values = panel_values(&default);
        assert_eq!(values.len(), CONFIG_ROWS.len());
        assert_eq!(apply_row_values(&default, &values).unwrap(), default);
    }

    #[test]
    fn config_panel_rows_round_trip_custom_config() {
        let mut config = Config::default();
        config.dsu_listen_address = "[::1]:26761".to_owned();
        config.enable_dsu = false;
        config.low_freq_rumble = 160;
        config.high_freq_rumble = 320;
        config.enable_rumble = false;
        config.swap_ab = true;
        config.swap_xy = true;
        config.home_led_on = false;
        config.use_incremental_lights = false;
        config.use_filtered_imu = false;
        config.ahrs_beta = 0.25;
        config.gyro_mouse_sensitivity_x = 900;
        config.gyro_mouse_sensitivity_y = 600;
        config.gyro_output_mode = GyroOutputMode::RightStick;
        config.gyro_mouse_sensitivity_y = 600;
        config.enable_gyro = false;
        config.stick_deadzone_left = 150;
        config.stick_deadzone_right = 250;
        config.output_deadzone_left = 0.12;
        config.output_deadzone_right = 0.22;
        config.gyro_hold_toggle = false;
        config.auto_power_off = true;
        config.power_off_inactivity = 30;
        config.home_long_power_off = false;
        config.diagnostics_interval_ms = 500;
        config.capture = crate::config::MappingConfig::Key(44);
        config.home = crate::config::MappingConfig::TargetButton(7);
        config.reset_mouse = crate::config::MappingConfig::Key(120);
        config.active_gyro = crate::config::MappingConfig::TargetButton(13);
        let values = panel_values(&config);
        assert_eq!(
            apply_row_values(&Config::default(), &values).unwrap(),
            config
        );
    }

    #[test]
    fn config_panel_rejects_invalid_values_without_changing_base() {
        let base = Config::default();
        let mut values = panel_values(&base);
        let idx = CONFIG_ROWS
            .iter()
            .position(|row| row.field == ConfigField::LowFreqRumble)
            .unwrap();
        values[idx].1 = RowValue::Text("0".to_owned());
        assert!(apply_row_values(&base, &values).is_err());

        let mut values = panel_values(&base);
        let idx = CONFIG_ROWS
            .iter()
            .position(|row| row.field == ConfigField::GyroToJoyOrMouse)
            .unwrap();
        values[idx].1 = RowValue::Text("joy_bad".to_owned());
        assert!(apply_row_values(&base, &values)
            .unwrap_err()
            .contains("joy_left"));

        let mut values = panel_values(&base);
        let idx = CONFIG_ROWS
            .iter()
            .position(|row| row.field == ConfigField::GyroToJoyOrMouse)
            .unwrap();
        values[idx].1 = RowValue::Text("joy_left".to_owned());
        assert_eq!(
            apply_row_values(&base, &values).unwrap().gyro_output_mode,
            GyroOutputMode::LeftStick
        );

        let mut values = panel_values(&base);
        let idx = CONFIG_ROWS
            .iter()
            .position(|row| row.field == ConfigField::DsuPort)
            .unwrap();
        values[idx].1 = RowValue::Text("0".to_owned());
        assert!(apply_row_values(&base, &values).is_err());
    }

    #[test]
    fn gyro_output_tabs_cover_and_round_trip_all_modes() {
        assert_eq!(GYRO_TABS.len(), 4);
        let base = Config::default();
        let mut seen = Vec::new();
        for mode in GYRO_TABS {
            assert!(!seen.contains(&mode));
            seen.push(mode);
            assert_eq!(GyroOutputMode::parse(mode.serialize()), Some(mode));
            assert!(!gyro_output_mode_label(mode).is_empty());
            let mut config = base.clone();
            config.gyro_output_mode = mode;
            let values = panel_values(&config);
            assert_eq!(
                apply_row_values(&base, &values).unwrap().gyro_output_mode,
                mode
            );
        }
    }

    #[test]
    fn gyro_output_tab_hit_test_matches_drawn_segments() {
        let width = GYRO_TABS_WIDTH;
        assert_eq!(gyro_output_mode_at(-1, width), None);
        assert_eq!(gyro_output_mode_at(width, width), None);
        for (index, mode) in GYRO_TABS.iter().enumerate() {
            let (left, right) = gyro_tab_bounds(index, width);
            assert_eq!(gyro_output_mode_at(left, width), Some(*mode));
            assert_eq!(gyro_output_mode_at((left + right) / 2, width), Some(*mode));
            assert_eq!(gyro_output_mode_at(right - 1, width), Some(*mode));
        }
        assert_eq!(
            next_gyro_output_mode(GyroOutputMode::None, -1),
            GyroOutputMode::RightStick
        );
        assert_eq!(
            next_gyro_output_mode(GyroOutputMode::RightStick, 1),
            GyroOutputMode::None
        );
    }

    #[test]
    fn gyro_tabs_row_uses_extended_control_width() {
        let (_, label_width, left, width) = row_geometry(ConfigField::GyroToJoyOrMouse);
        assert!(label_width < 148);
        assert!(width > 128);
        assert_eq!(left + width, 280);
        assert_eq!(row_geometry(ConfigField::DsuPort), (2, 148, 152, 128));
    }

    #[test]
    fn custom_scrollbar_thumb_reaches_both_ends() {
        let height = TABLE_VIEWPORT_HEIGHT;
        let width = TABLE_WIDTH;
        let max = max_scroll();
        assert!(max > 0);

        let (track_top, travel, thumb_height) = scrollbar_thumb_metrics(height);
        assert_eq!(track_top, SCROLLBAR_ARROW_HEIGHT);
        assert!(travel > 0);
        assert!(thumb_height >= SCROLLBAR_MIN_THUMB);

        // At the very top the thumb starts at the track top; at the very
        // bottom it ends exactly at the track bottom (reaching the end).
        assert_eq!(scrollbar_thumb_top(height, 0), track_top);
        let bottom_top = scrollbar_thumb_top(height, max);
        assert_eq!(bottom_top, track_top + travel);
        assert_eq!(bottom_top + thumb_height, height - SCROLLBAR_ARROW_HEIGHT);

        // Hit-testing each scrollbar zone.
        let x = width - SCROLLBAR_WIDTH / 2;
        assert_eq!(scrollbar_hit(x, 1, width, height, 0), ScrollBarHit::UpArrow);
        assert_eq!(
            scrollbar_hit(x, height - 1, width, height, max),
            ScrollBarHit::DownArrow
        );
        assert_eq!(
            scrollbar_hit(width - SCROLLBAR_WIDTH - 1, 100, width, height, 0),
            ScrollBarHit::None
        );
        assert_eq!(
            scrollbar_hit(x, track_top + thumb_height + 1, width, height, 0),
            ScrollBarHit::BelowThumb
        );
        assert_eq!(
            scrollbar_hit(x, track_top + 1, width, height, max),
            ScrollBarHit::AboveThumb
        );
        let grabbed = track_top + 4;
        assert_eq!(
            scrollbar_hit(x, grabbed, width, height, 0),
            ScrollBarHit::Thumb(4)
        );
        // Dragging the thumb to either end maps back to the same scroll stop.
        assert_eq!(scroll_from_thumb_top(track_top, height), 0);
        assert_eq!(scroll_from_thumb_top(track_top + travel, height), max);
        assert_eq!(scroll_from_thumb_top(track_top + travel + 50, height), max);
        assert_eq!(scroll_from_thumb_top(track_top - 50, height), 0);
    }

    #[test]
    fn nintendo_device_path_filter_matches_only_supported_controllers() {
        assert!(is_nintendo_hid_path(
            r"\\?\HID#VID_057E&PID_2009#7&1234&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
        ));
        assert!(is_nintendo_hid_path(
            r"\\?\hid#vid_057e&pid_2009&col01#7&1234&0&0000"
        ));
        assert!(is_nintendo_hid_path(
            r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002057e_pid&2009#9&2164ad20&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
        ));
        assert!(!is_nintendo_hid_path(
            r"\\?\HID#VID_046D&PID_C52B#7&1234&0&0000"
        ));
        assert!(!is_nintendo_hid_path(
            r"\\?\HID#VID_057E&PID_2006#7&1234&0&0000"
        ));
    }

    #[test]
    fn trim_log_keeps_text_within_limits() {
        assert_eq!(trim_log("a\r\nb\r\n", 3, 20), None);
        assert_eq!(
            trim_log("a\r\nb\r\nc\r\n", 2, 100),
            Some("b\r\nc\r\n".to_owned())
        );
        assert_eq!(
            trim_log("aaaa\r\nbbbb\r\ncccc\r\n", 10, 10),
            Some("cccc\r\n".to_owned())
        );
        // The newest oversized line is truncated from the front instead of dropped.
        assert_eq!(
            trim_log("old\r\n0123456789\r\n", 1, 4),
            Some("89\r\n".to_owned())
        );
        assert_eq!(trim_log("", 5, 5), None);
    }

    #[test]
    fn settings_icon_is_an_embedded_32_bit_bitmap() {
        let bytes = SETTINGS_ICON_BMP;
        assert!(bytes.len() > 54);
        assert_eq!(&bytes[0..2], b"BM");
        let width = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
        let height = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
        let bit_count = u16::from_le_bytes([bytes[28], bytes[29]]);
        assert_eq!((width, height, bit_count), (36, 36, 32));
    }

    #[test]
    fn profile_menu_uses_fixed_width_with_delete_only_on_non_default_rows() {
        assert_eq!(profile_menu_row_at(0, 0, 2), Some(0));
        assert_eq!(profile_menu_row_at(PROFILE_MENU_WIDTH - 1, 24, 2), Some(0));
        assert_eq!(profile_menu_row_at(10, 25, 2), Some(1));
        assert_eq!(profile_menu_row_at(PROFILE_MENU_WIDTH, 25, 2), None);
        assert_eq!(profile_menu_row_at(10, 50, 2), None);
        assert!(profile_menu_delete_hit(PROFILE_MENU_WIDTH - 32, 1));
        assert!(!profile_menu_delete_hit(PROFILE_MENU_WIDTH - 33, 1));
        assert!(!profile_menu_delete_hit(PROFILE_MENU_WIDTH - 2, 0));
    }
}
