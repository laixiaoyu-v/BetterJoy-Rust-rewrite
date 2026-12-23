//! 原版 “Map Special Buttons” 对话框的 Rust 复刻（Pro-only，中文界面）。
//!
//! - Capture / Home：Pro 手柄特殊按键映射。
//! - 重新居中 / 激活体感：体感鼠标重新居中与体感激活触发（原版动态设置
//!   `reset_mouse` / `active_gyro`）。
//! - 原版的 SL/SR（Joy-Con 专用）与 Shake Input（DS4 专用）行不在此 Pro-only 版本中。
//!
//! 每个映射按钮左侧主区域左键点击后进入“检测输入”状态：先等待鼠标/键盘全部松开，
//! 再把下一个按下的键盘键保存为 `key_<VK>`，或鼠标按钮保存为 `mse_<ButtonCode>`；
//! 右键点击或点击右侧 ▼ 弹出虚拟手柄按钮菜单并保存为 `joy_<位索引>`；中键恢复默认。
//! “应用”保存 `betterjoy.toml` 并通过 [`UiCommand::SetMappings`] 立即通知工作线程，
//! “确定”保存后关闭对话框。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use crate::config::{Config, MappingConfig};
use crate::keyinput;
use crate::main_window::UiCommand;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::GetSysColorBrush;
use windows_sys::Win32::Graphics::Gdi::{GetStockObject, COLOR_BTNFACE, DEFAULT_GUI_FONT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyNameTextW, MapVirtualKeyW, SetFocus,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, IsDialogMessageW, KillTimer, LoadCursorW, LoadIconW,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowTextW, ShowWindow, TrackPopupMenuEx,
    TranslateMessage, BN_CLICKED, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA,
    GWLP_WNDPROC, IDC_ARROW, IDI_APPLICATION, MB_ICONERROR, MB_OK, MF_STRING, MSG, SW_SHOW,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_NULL, WM_RBUTTONDOWN, WM_SETFONT, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
    WS_CHILD, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const CLASS: &str = "BetterJoyReassignWindow";
const TITLE: &str = "特殊按键映射";
const ROW_COUNT: usize = 4;
const ID_MAIN_BASE: usize = 300;
const ID_ARROW_BASE: usize = 310;
const ID_APPLY: usize = 320;
const ID_OK: usize = 321;
const ID_POLL_TIMER: usize = 1;
const CLIENT_WIDTH: i32 = 230;
const CLIENT_HEIGHT: i32 = 338;

/// 原版 `Joycon.Button` 中 Pro 手柄实际可用的按钮（跳过 Joy-Con 专用 SL/SR）。
const BUTTON_NAMES: &[(u8, &str)] = &[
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MapRow {
    Capture,
    Home,
    ResetMouse,
    ActiveGyro,
}

const ROWS: [MapRow; ROW_COUNT] = [
    MapRow::Capture,
    MapRow::Home,
    MapRow::ResetMouse,
    MapRow::ActiveGyro,
];

impl MapRow {
    fn label(self) -> &'static str {
        match self {
            Self::Capture => "Capture 键",
            Self::Home => "Home 键",
            Self::ResetMouse => "重新居中",
            Self::ActiveGyro => "激活体感",
        }
    }

    fn get(self, config: &Config) -> MappingConfig {
        match self {
            Self::Capture => config.capture,
            Self::Home => config.home,
            Self::ResetMouse => config.reset_mouse,
            Self::ActiveGyro => config.active_gyro,
        }
    }

    fn set(self, config: &mut Config, mapping: MappingConfig) {
        match self {
            Self::Capture => config.capture = mapping,
            Self::Home => config.home = mapping,
            Self::ResetMouse => config.reset_mouse = mapping,
            Self::ActiveGyro => config.active_gyro = mapping,
        }
    }

    fn default_value(self) -> MappingConfig {
        match self {
            Self::ResetMouse => MappingConfig::TargetButton(10),
            Self::Capture | Self::Home | Self::ActiveGyro => MappingConfig::Disabled,
        }
    }
}

struct ButtonInfo {
    old_proc: isize,
    dialog: HWND,
    row_index: usize,
}

struct DialogState {
    dialog: HWND,
    config_path: PathBuf,
    working: Config,
    commands: Sender<UiCommand>,
    main_buttons: [HWND; ROW_COUNT],
    arrow_buttons: [HWND; ROW_COUNT],
    button_infos: [Option<Box<ButtonInfo>>; ROW_COUNT],
    listening: Option<usize>,
    armed: bool,
    status: HWND,
    result: *mut Option<Config>,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn mouse_button_name(button: u16) -> String {
    match button {
        0 => "无操作".to_owned(),
        1 => "鼠标左键".to_owned(),
        2 => "鼠标右键".to_owned(),
        3 => "鼠标中键".to_owned(),
        4 => "鼠标侧键1".to_owned(),
        5 => "鼠标侧键2".to_owned(),
        other => format!("鼠标按钮 {other}"),
    }
}

fn key_name(vk: u16) -> String {
    unsafe {
        let scan = MapVirtualKeyW(u32::from(vk), 0);
        let lparam = if scan != 0 {
            (((scan & 0xff) << 16) as i32) | 1
        } else {
            (i32::from(vk) << 16) | 1
        };
        let mut buf = [0u16; 64];
        let len = GetKeyNameTextW(lparam, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            return String::from_utf16_lossy(&buf[..len as usize]);
        }
    }
    format!("VK 0x{vk:02X}")
}

fn button_name(index: u8) -> Option<&'static str> {
    BUTTON_NAMES
        .iter()
        .find(|(bit, _)| *bit == index)
        .map(|(_, name)| *name)
}

fn pretty_name(row: MapRow, mapping: MappingConfig) -> String {
    match mapping {
        MappingConfig::Disabled => {
            if row == MapRow::Home {
                "Guide".to_owned()
            } else {
                "未设置".to_owned()
            }
        }
        MappingConfig::Key(vk) => key_name(vk),
        MappingConfig::Mouse(button) => mouse_button_name(button),
        MappingConfig::TargetButton(index) => button_name(index)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("joy_{index}")),
    }
}

fn any_input_down() -> bool {
    (1..=0xfe_u16).any(keyinput::is_key_down)
}

fn captured_input() -> Option<MappingConfig> {
    // WindowsInput ButtonCode: 1 左 / 2 右 / 3 中 / 4 侧键1 / 5 侧键2。
    for (code, vk) in [(1, 0x01), (2, 0x02), (3, 0x04), (4, 0x05), (5, 0x06)] {
        if keyinput::is_key_down(vk) {
            return Some(MappingConfig::Mouse(code));
        }
    }
    (0x07_u16..=0xfe)
        .find(|&vk| keyinput::is_key_down(vk))
        .map(MappingConfig::Key)
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    SetWindowTextW(hwnd, wide(text).as_ptr());
}

unsafe fn dialog_state<'a>(dialog: HWND) -> Option<&'a mut DialogState> {
    let ptr = GetWindowLongPtrW(dialog, GWLP_USERDATA) as *mut DialogState;
    (!ptr.is_null()).then(|| &mut *ptr)
}

unsafe fn update_button_text(state: &DialogState, row_index: usize) {
    let row = ROWS[row_index];
    let text = pretty_name(row, row.get(&state.working));
    set_text(state.main_buttons[row_index], &text);
}

unsafe fn reset_row(state: &mut DialogState, row_index: usize) {
    let row = ROWS[row_index];
    row.set(&mut state.working, row.default_value());
    update_button_text(state, row_index);
    if state.listening == Some(row_index) {
        state.listening = None;
    }
    set_text(state.status, "已恢复默认值（尚未保存）");
}

unsafe fn set_row_mapping(state: &mut DialogState, row_index: usize, mapping: MappingConfig) {
    let row = ROWS[row_index];
    row.set(&mut state.working, mapping);
    update_button_text(state, row_index);
    set_text(state.status, "已修改（点击“应用”或“确定”保存）");
}

unsafe fn start_capture(state: &mut DialogState, row_index: usize) {
    state.listening = Some(row_index);
    state.armed = false;
    set_text(state.main_buttons[row_index], "...");
    set_text(state.status, "请按下要映射的键盘按键或鼠标按钮…");
    SetFocus(state.dialog);
}

unsafe fn show_mapping_menu(button: HWND, state: &mut DialogState, row_index: usize) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    for (index, (bit, name)) in BUTTON_NAMES.iter().enumerate() {
        let text = wide(&format!("{name}  (joy_{bit})"));
        AppendMenuW(menu, MF_STRING, index + 1, text.as_ptr());
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    GetWindowRect(button, &mut rect);
    SetForegroundWindow(state.dialog);
    let command = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        rect.left,
        rect.bottom,
        state.dialog,
        std::ptr::null(),
    );
    PostMessageW(state.dialog, WM_NULL, 0, 0);
    DestroyMenu(menu);
    if command > 0 {
        if let Some(&(bit, _)) = BUTTON_NAMES.get(command as usize - 1) {
            set_row_mapping(state, row_index, MappingConfig::TargetButton(bit));
        }
    }
}

unsafe fn poll_capture(state: &mut DialogState) {
    let Some(row_index) = state.listening else {
        return;
    };
    if !state.armed {
        if !any_input_down() {
            state.armed = true;
        }
        return;
    }
    if let Some(mapping) = captured_input() {
        state.listening = None;
        state.armed = false;
        set_row_mapping(state, row_index, mapping);
    }
}

unsafe fn save_dialog(state: &mut DialogState, close: bool) -> bool {
    if let Err(error) = fs::write(
        &state.config_path,
        state.working.serialize_documented().as_bytes(),
    ) {
        MessageBoxW(
            state.dialog,
            wide(&format!("无法保存配置文件：\n{error}")).as_ptr(),
            wide("保存失败").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
        return false;
    }
    let _ = state.commands.send(UiCommand::SetMappings {
        capture: state.working.capture,
        home: state.working.home,
        reset_mouse: state.working.reset_mouse,
        active_gyro: state.working.active_gyro,
    });
    *state.result = Some(state.working.clone());
    set_text(state.status, "已保存并立即生效");
    if close {
        DestroyWindow(state.dialog);
    }
    true
}

unsafe extern "system" fn button_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let info_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ButtonInfo;
    if !info_ptr.is_null() {
        let info = &*info_ptr;
        match msg {
            WM_LBUTTONDOWN => {
                if let Some(state) = dialog_state(info.dialog) {
                    let mut rect = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    GetClientRect(hwnd, &mut rect);
                    let x = (lparam & 0xffff) as i16 as i32;
                    if x >= rect.right - 20 {
                        show_mapping_menu(hwnd, state, info.row_index);
                    } else {
                        start_capture(state, info.row_index);
                    }
                }
                return 0;
            }
            WM_RBUTTONDOWN => {
                if let Some(state) = dialog_state(info.dialog) {
                    show_mapping_menu(hwnd, state, info.row_index);
                }
                return 0;
            }
            WM_MBUTTONDOWN => {
                if let Some(state) = dialog_state(info.dialog) {
                    reset_row(state, info.row_index);
                }
                return 0;
            }
            _ => {
                let old_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                    std::mem::transmute(info.old_proc);
                return CallWindowProcW(Some(old_proc), hwnd, msg, wparam, lparam);
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = wparam & 0xffff;
            let notification = ((wparam >> 16) & 0xffff) as u32;
            if let Some(state) = dialog_state(hwnd) {
                if notification == BN_CLICKED {
                    if (ID_MAIN_BASE..ID_MAIN_BASE + ROW_COUNT).contains(&id) {
                        let row_index = id - ID_MAIN_BASE;
                        if state.listening.is_none() {
                            start_capture(state, row_index);
                        }
                    } else if (ID_ARROW_BASE..ID_ARROW_BASE + ROW_COUNT).contains(&id) {
                        let row_index = id - ID_ARROW_BASE;
                        show_mapping_menu(state.arrow_buttons[row_index], state, row_index);
                    } else if id == ID_APPLY {
                        save_dialog(state, false);
                    } else if id == ID_OK {
                        save_dialog(state, true);
                    }
                }
            }
            0
        }
        WM_TIMER if wparam == ID_POLL_TIMER => {
            if let Some(state) = dialog_state(hwnd) {
                poll_capture(state);
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, ID_POLL_TIMER);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_class(instance: HINSTANCE) -> bool {
    unsafe {
        let icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        let class_name = wide(CLASS);
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(dialog_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: icon,
        };
        if RegisterClassExW(&class) != 0 {
            return true;
        }
        // ERROR_CLASS_ALREADY_EXISTS：首次点击后再次打开时复用已注册类。
        std::io::Error::last_os_error().raw_os_error() == Some(1410)
    }
}

/// 打开模态“特殊按键映射”对话框；保存后返回最新配置，未保存关闭返回 `None`。
///
/// # Safety
/// `parent` 必须是当前线程创建的有效顶层窗口句柄。
pub unsafe fn show(
    parent: HWND,
    config_path: &Path,
    initial: &Config,
    commands: &Sender<UiCommand>,
) -> Option<Config> {
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        if instance.is_null() || !register_class(instance) {
            return None;
        }
        let style: WINDOW_STYLE = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: CLIENT_WIDTH,
            bottom: CLIENT_HEIGHT,
        };
        AdjustWindowRectEx(&mut rect, style, 0, 0);
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let mut parent_rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetWindowRect(parent, &mut parent_rect);
        let x = parent_rect.left + ((parent_rect.right - parent_rect.left) - width) / 2;
        let y = parent_rect.top + ((parent_rect.bottom - parent_rect.top) - height) / 2;
        let mut result: Option<Config> = None;
        let dialog = CreateWindowExW(
            0,
            wide(CLASS).as_ptr(),
            wide(TITLE).as_ptr(),
            style,
            x,
            y,
            width,
            height,
            parent,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if dialog.is_null() {
            return None;
        }
        let font = GetStockObject(DEFAULT_GUI_FONT);
        let create = |class: &str, text: &str, cx, cy, cw, ch, id, ctl_style: u32| -> HWND {
            let control = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | ctl_style,
                cx,
                cy,
                cw,
                ch,
                dialog,
                id as *mut std::ffi::c_void,
                instance,
                std::ptr::null(),
            );
            if !control.is_null() {
                SendMessageW(control, WM_SETFONT, font as usize, 1);
            }
            control
        };

        let mut main_buttons = [std::ptr::null_mut(); ROW_COUNT];
        let mut arrow_buttons = [std::ptr::null_mut(); ROW_COUNT];
        let button_y = [12, 41, 70, 99];
        for index in 0..ROW_COUNT {
            let row = ROWS[index];
            create("STATIC", row.label(), 15, button_y[index] + 5, 98, 18, 0, 0);
            main_buttons[index] = create(
                "BUTTON",
                &pretty_name(row, row.get(initial)),
                118,
                button_y[index],
                72,
                23,
                ID_MAIN_BASE + index,
                WS_TABSTOP | BS_PUSHBUTTON as u32,
            );
            arrow_buttons[index] = create(
                "BUTTON",
                "▼",
                190,
                button_y[index],
                20,
                23,
                ID_ARROW_BASE + index,
                WS_TABSTOP | BS_PUSHBUTTON as u32,
            );
        }
        create(
            "STATIC",
            "左键：检测按键/鼠标\r\n右键或 ▼：选择手柄按键\r\n中键：恢复默认",
            15,
            136,
            200,
            54,
            0,
            0,
        );
        let status = create("STATIC", "", 15, 318, 200, 16, 0, 0);
        create(
            "BUTTON",
            "确定",
            15,
            289,
            75,
            23,
            ID_OK,
            WS_TABSTOP | BS_PUSHBUTTON as u32,
        );
        create(
            "BUTTON",
            "应用",
            105,
            289,
            75,
            23,
            ID_APPLY,
            WS_TABSTOP | BS_PUSHBUTTON as u32,
        );
        if main_buttons.iter().any(|h| h.is_null())
            || arrow_buttons.iter().any(|h| h.is_null())
            || status.is_null()
        {
            DestroyWindow(dialog);
            return None;
        }
        let mut state = Box::new(DialogState {
            dialog,
            config_path: config_path.to_path_buf(),
            working: initial.clone(),
            commands: commands.clone(),
            main_buttons,
            arrow_buttons,
            button_infos: std::array::from_fn(|_| None),
            listening: None,
            armed: false,
            status,
            result: &mut result,
        });
        for (index, &button) in main_buttons.iter().enumerate() {
            let info = Box::new(ButtonInfo {
                old_proc: GetWindowLongPtrW(button, GWLP_WNDPROC),
                dialog,
                row_index: index,
            });
            let info_ptr: *const ButtonInfo = &*info;
            SetWindowLongPtrW(button, GWLP_USERDATA, info_ptr as isize);
            SetWindowLongPtrW(
                button,
                GWLP_WNDPROC,
                button_subclass_proc as *const () as usize as isize,
            );
            state.button_infos[index] = Some(info);
        }
        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(dialog, GWLP_USERDATA, state_ptr as isize);
        SetTimer(dialog, ID_POLL_TIMER, 10, None);

        EnableWindow(parent, 0);
        ShowWindow(dialog, SW_SHOW);
        SetForegroundWindow(dialog);
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(dialog, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        EnableWindow(parent, 1);
        SetForegroundWindow(parent);
        result
    }
}
