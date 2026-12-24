# BetterJoyR（v0.2.0）

这是 BetterJoy v7.1 中文个人修改版的 Rust 重写（软件名 `BetterJoyR`，仓库名 `BetterJoy-Rust-rewrite`），目标平台为 Windows x64。程序使用原生 Win32 界面（不依赖外部 GUI 框架），整合手柄 HID 接入、虚拟 Xbox 360 手柄、DSU 体感服务、体感映射、配置文件与安装包。

> v0.2.0 更新摘要：软件更名为 BetterJoyR；实体手柄屏蔽改用 HidHide 并直接集成进 Rust 应用（安装包内置驱动，运行时无 UAC）；修复蓝牙 Pro 手柄在被动扫描下无法自动连接的问题。完整更新日志见仓库根 [`README.md`](../README.md#更新日志)。

项目主页与下载页面：<https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite>（主界面与配置面板截图见仓库根 [`README.md`](../README.md#运行界面)）。

## 已实现功能

- **手柄接入**：Nintendo Switch Pro Controller HID 枚举与初始化、标准输入报告读取、按键/摇杆/电量/IMU 解码、设备热插拔通知与被动扫描。
- **虚拟手柄**：ViGEmBus Xbox 360 虚拟手柄输出，按键与摇杆映射、A/B 与 X/Y 交换、HD 震动频率设置与震动回传。
- **DSU/Cemuhook 服务**：UDP 监听、查询、订阅与手柄/体感数据推送（`enable_dsu`、`dsu_listen_address`）。
- **体感输出**：关闭 / 鼠标 / 左摇杆 / 右摇杆四种模式，体感鼠标灵敏度、摇杆灵敏度与缩减系数、Madgwick AHRS、体感鼠标重新居中与激活触发映射。
- **体感自动校准**：只连接一只 Pro 手柄后点击“自动校准”，将手柄平放；4 秒倒计时后采样 3 秒，按手柄 MAC 保存到配置文件旁的 `imu-calibration.csv` 并立即生效。
- **特殊按键映射**：Capture / Home 可映射为键盘按键、鼠标按钮（`mse_*`）或手柄按钮位（`joy_*`），界面支持按键捕获与下拉选择。
- **HidHide**：默认关闭（与原版 `UseHIDG` 一致），开启后通过 HidHide 官方 `\\.\HidHide` IOCTL 接口直接把实体手柄设备实例加入隐藏列表、把自身加入应用白名单，仅保留虚拟 Xbox 手柄；Inno Setup 安装包内置 HidHide 驱动（可选组件，仅安装时授权一次），运行时无需 UAC 提权，不依赖 HidHideCLI 或图形客户端。
- **电源与灯光**：HOME LED、递增玩家指示灯、无操作自动关机、长按 HOME/Capture 关机。
- **配置文件与方案**：`betterjoy.toml`（UTF-8 `key=value`）保存全部设置，支持多个配置方案（新增、重命名、删除、切换、应用），方案保存在配置文件旁的 `betterjoy-profiles/` 目录。
- **主界面**：四个手柄槽位、日志框、被动扫描/托盘启动开关、可滚动配置表格（开关、输入框、体感模式选项卡、映射下拉框）、自动校准与最小化到托盘按钮、系统托盘图标。
- **外观**：固定浅色配色；Windows 11 上使用 DWM Acrylic 背景、圆角与阴影（系统不支持或关闭透明效果时回退为纯浅色背景）；自绘标题栏只保留最小化与关闭按钮，不提供最大化。

## 命令行与配置文件

默认读取程序同目录的 `betterjoy.toml`，也可以显式指定：

```powershell
betterjoy.exe
betterjoy.exe '127.0.0.1:26760'
betterjoy.exe --config .\betterjoy.toml
betterjoy.exe --write-default-config .\betterjoy.toml
betterjoy.exe --help
```

命令行中的 `IP:端口` 优先于配置文件中的 `dsu_listen_address`。配置文件采用 UTF-8 `key=value` 文本（不是分段 TOML 语法）：空行、`#` 注释、未知键以及不含 `=` 的行会被忽略；缺失的键使用默认值；重复键以最后一个合法值为准；已知键的值不合法时启动会报告错误。

主要配置键：

| 键 | 说明 |
| --- | --- |
| `dsu_listen_address` | DSU UDP 监听地址，例如 `127.0.0.1:26760` |
| `enable_dsu` | 启用 DSU/Cemuhook 服务（默认 `true`） |
| `enable_xbox_output` | 启用虚拟 Xbox 360 手柄输出（默认 `true`） |
| `enable_rumble`、`low_freq_rumble`、`high_freq_rumble` | 震动回传与 HD 震动频率 |
| `swap_ab`、`swap_xy` | 交换虚拟手柄 A/B、X/Y |
| `passive_scan`、`start_in_tray` | 自动发现手柄、启动时最小化到托盘 |
| `gyro_output_mode` | 体感输出：`none` / `mouse` / `joy_left` / `joy_right`（默认 `joy_right`） |
| `gyro_mouse_sensitivity_x/y`、`gyro_stick_sensitivity_x/y`、`gyro_stick_reduction` | 体感灵敏度与摇杆缩减系数 |
| `use_filtered_imu`、`ahrs_beta` | 融合姿态与 AHRS 参数 |
| `hide_physical_controller` | 通过 HidHide 自动屏蔽实体手柄（默认 `false`；安装包内置 HidHide 驱动，运行时无需 UAC） |
| `home_led_on`、`use_incremental_lights` | Pro 手柄 LED 设置 |
| `auto_power_off`、`power_off_inactivity`、`home_long_power_off` | 自动关机策略 |
| `capture`、`home`、`reset_mouse`、`active_gyro` | 特殊按键/体感触发映射：`0` 禁用、`key_<VK>`、`mse_<0..5>`、`joy_<0..31>` |
| `enable_diagnostics`、`show_log`、`diagnostics_interval_ms` | 周期诊断日志、主界面日志框与诊断间隔 |

## 实体手柄屏蔽（HidHide）

从本次版本起，实体手柄屏蔽改用 [nefarius/HidHide](https://github.com/nefarius/HidHide)，不再使用 HidGuardian/HidCerberus：

- Inno Setup 安装包内置 HidHide 1.5.230 驱动（可选组件，默认勾选，MIT 许可见 `installer/vendor/HidHide-LICENSE.txt`），只在安装时弹一次管理员授权；运行时直接通过 `\\.\HidHide` 控制设备调用 IOCTL，无需提权，不会弹 PowerShell UAC，也不启动外部 CLI 进程。
- 配置面板打开「屏蔽原手柄」或设置 `hide_physical_controller=true` 后，程序把自身加入 HidHide 应用白名单，并在手柄连接时把设备实例路径加入隐藏列表；需重新插拔手柄生效。
- 退出或关闭屏蔽时自动移除本次添加的设备隐藏项与自身白名单；卸载本程序不会卸载 HidHide 驱动。安装包会自动删除 HidHide 的「Configuration Client」桌面快捷方式，界面完全由本程序管理。

## 构建

需要 Windows x64、稳定版 Rust 工具链（`x86_64-pc-windows-msvc`）、Visual Studio C++ 生成工具（MSVC 链接器）以及 Windows SDK（`build.rs` 需要 `rc.exe` 嵌入图标）。

```powershell
cd rust
cargo fmt --all -- --check
cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --all-targets --target x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

生成的可执行文件位于 `rust/target/x86_64-pc-windows-msvc/release/betterjoy.exe`。

## CI 与安装包

`.github/workflows/rust.yml` 在推送到 `rust-rewrite` 分支、推送 `v*` 标签、针对该分支的 Pull Request 或手动触发（workflow_dispatch）时运行，包含：

- `cargo fmt --all -- --check`、Clippy（`-D warnings`）、全部测试、release 构建；
- 打包 Windows x64 ZIP（`betterjoy.exe`、示例 `betterjoy.toml`、`README.md`、`LICENSE`）；
- 使用 Inno Setup 编译安装程序，并静默执行安装、升级、卸载冒烟测试（验证用户配置在升级/卸载后保留）；
- 上传 `betterjoy-rust-windows-x64`（单文件 EXE）、`betterjoy-rust-windows-x64-zip`、`betterjoy-rust-windows-x64-installer` 三个 artifact（保留 14 天）；
- 推送 `v*` 标签时，将 `betterjoy.exe`、ZIP 包和安装程序发布到 GitHub Releases（例如 `v0.2.0`）。

## 当前限制

- 手柄 HID 接入目前仅支持 Pro Controller；由于缺少 Joy-Con 实机，Joy-Con 左右合并功能已裁剪；SNES/N64 手柄虚拟输出暂不实现（个人暂无使用需求）；DualShock 4 虚拟输出尚未移植，后续补充。
- 虚拟 Xbox 手柄需要安装 ViGEmBus；HidHide 自动屏蔽默认关闭，需安装 HidHide 驱动（安装包内置可选组件），开启后需重新插拔手柄生效；缺少对应组件时程序仍可启动并给出错误提示，不会主动弹出 UAC 提权窗口。
- 原项目采用 MIT 许可；请同时遵守仓库 `LICENSE` 和第三方依赖许可。
