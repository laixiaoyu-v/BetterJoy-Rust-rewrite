# BetterJoyR（v0.3.1）

这是 BetterJoy v7.1 中文个人修改版的 Rust 重写（软件名 `BetterJoyR`），目标平台为 Windows x64。程序使用原生 Win32 界面（不依赖外部 GUI 框架），整合手柄 HID 接入、虚拟 Xbox 360 手柄、DSU 体感服务、体感映射、配置文件与安装包。

> v0.3.1 更新摘要：融合姿态作为默认推荐行为；原始 IMU 模式摇杆平滑默认提高到 30%；旧配置中 `use_filtered_imu=false` 且 `gyro_stick_smoothing=0` 的旧默认组合会在首次读取时自动升级，明确版本化的用户配置保留原值。v0.3.0 的体感、摇杆死区和 IMU 自动补偿功能说明见下文及仓库根 [`README.md`](../README.md#更新日志)。

项目主页与下载页面：<https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite>（主界面与配置面板截图见仓库根 [`README.md`](../README.md#运行界面)）。

## 已实现功能

- **手柄接入**：Nintendo Switch Pro Controller HID 枚举与初始化、标准输入报告读取、按键/摇杆/电量/IMU 解码、设备热插拔通知与被动扫描。
- **虚拟手柄**：ViGEmBus Xbox 360 虚拟手柄输出，按键与摇杆映射、A/B 与 X/Y 交换、HD 震动频率设置与震动回传。
- **DSU/Cemuhook 服务**：UDP 监听、查询、订阅与手柄/体感数据推送（`enable_dsu`、`dsu_listen_address`）。
- **体感输出**：关闭 / 鼠标 / 左摇杆 / 右摇杆四种模式，体感鼠标/摇杆灵敏度（统一弧度制）、原始与融合姿态切换、原始模式摇杆 EMA 平滑、体感鼠标重新居中与激活触发映射、体感总开关及按住/切换激活方式。
- **融合姿态**：每份 `0x30` 报告解析并积分全部 3 组 5 ms IMU 样本；使用局部坐标系四元数增量计算 yaw/pitch，避免大倾角/侧握时的轴耦合；关闭融合姿态时跳过 AHRS 计算，直接使用 3 组样本平均角速度 × 实际报告间隔。
- **物理摇杆死区**：初始化时读取手柄 SPI 出厂径向死区（异常回退 200），使用缩放径向死区（死区内严格归零、死区外重新铺满 ±1、边缘无跳变），支持按左右摇杆配置覆盖值并热更新。
- **体感校准与自动偏置补偿**：手动「自动校准」（平放后 4 秒倒计时、采样 3 秒）按手柄 MAC 保存到 `imu-calibration.csv`；静止 IMU 偏置自动补偿（`auto_imu_bias`）在首次静止约 1.2 秒快速吸收初始残差，之后连续静止约 3 秒以 10% EMA 慢速修正漂移，加速度计仅平放时学习，按 MAC 保存到 `imu-auto-calibration.csv`，可在配置面板单独清除。
- **特殊按键映射**：Capture / Home / 重新居中 / 激活体感默认全部未配置，可映射为键盘按键、鼠标按钮（`mse_*`）或手柄按钮位（`joy_*`），界面支持按键捕获与下拉选择。
- **HidHide**：默认关闭（与原版 `UseHIDG` 一致），开启后通过 HidHide 官方 `\\.\HidHide` IOCTL 接口直接把实体手柄设备实例加入隐藏列表、把自身加入应用白名单，仅保留虚拟 Xbox 手柄；Inno Setup 安装包内置 HidHide 驱动（可选组件，仅安装时授权一次），运行时无需 UAC 提权，不依赖 HidHideCLI 或图形客户端。
- **电源与灯光**：HOME LED、递增玩家指示灯、无操作自动关机、长按 HOME/Capture 关机、退出时自动关机。
- **配置文件与方案**：`betterjoy.toml`（UTF-8 `key=value`）保存全部设置，支持多个配置方案（新增、重命名、删除、切换、应用），方案保存在配置文件旁的 `betterjoy-profiles/` 目录。
- **主界面**：四个手柄槽位、日志框、被动扫描/托盘启动开关、可滚动配置表格（开关、输入框、体感模式选项卡、映射下拉框、清除自动补偿按钮）、自动校准与最小化到托盘按钮、系统托盘图标。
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

命令行中的 `IP:端口` 优先于配置文件中的 `dsu_listen_address`。配置文件采用 UTF-8 `key=value` 文本（不是分段 TOML 语法）：空行、`#` 注释、未知键以及不含 `=` 的行会被忽略；缺失的键使用默认值；重复键以最后一个合法值为准；已知键的值不合法时启动会报告错误。使用 `--write-default-config` 可生成带全部键说明与默认值的模板（文件已存在时不会覆盖）。

布尔配置项接受 `true`/`false`，也接受 `1`/`0`、`yes`/`no`、`on`/`off`（忽略大小写）。浮点配置项不接受 `NaN`/无穷大；越界值会被拒绝。各键说明如下。

### DSU 与诊断

| 键 | 默认值 | 说明 |
| --- | --- | --- |
| `dsu_listen_address` | `127.0.0.1:26760` | DSU/Cemuhook UDP 监听地址，格式 `IP:端口`（IPv6 写作 `[::1]:26760`），端口不能为 `0`。命令行 `IP:端口` 参数优先于此键。 |
| `enable_dsu` | `true` | 是否启动 DSU/Cemuhook UDP 服务；关闭后仅停止 DSU 服务，体感鼠标、体感摇杆、虚拟 Xbox 手柄等本地功能不受影响。修改地址或开关后点击「应用配置」立即重新绑定。 |
| `enable_diagnostics` | `false` | 是否按 `diagnostics_interval_ms` 周期输出诊断日志（配置面板「启用诊断」）。日志包含 slot、连接状态、报告计数、无效报告、report_id、按钮、摇杆、gyro_active、motion_us、当前陀螺仪读数、自动偏置 `auto_bias`（陀螺与加速度）与电量。 |
| `show_log` | `true` | 是否显示主界面日志框（配置面板「显示日志」）；关闭后隐藏日志框并收紧底部布局，日志输出仍写入标准输出/标准错误。 |
| `diagnostics_interval_ms` | `2000` | 诊断日志输出间隔（毫秒），范围 `10..=3600000`（配置面板「诊断间隔(ms)」）。 |

### 手柄输出与震动

| 键 | 默认值 | 说明 |
| --- | --- | --- |
| `enable_xbox_output` | `true` | 是否启用 ViGEmBus 虚拟 Xbox 360 手柄输出（配置面板「虚拟 Xbox 手柄」）。需要系统已安装 ViGEmBus 驱动。 |
| `enable_rumble` | `true` | 是否把虚拟 Xbox 手柄的震动反馈转交给实体 Pro 手柄（配置面板「启用震动」）。 |
| `low_freq_rumble` | `40` | HD 震动低频（Hz，原版 `LowFreqRumble`），范围 `1..=1252`（配置面板「震动低频」）。 |
| `high_freq_rumble` | `120` | HD 震动高频（Hz，原版 `HighFreqRumble`），范围 `1..=1252`（配置面板「震动高频」）。 |
| `swap_ab` | `false` | 是否交换虚拟 Xbox 手柄的 A/B（配置面板「交换 A/B」）。 |
| `swap_xy` | `false` | 是否交换虚拟 Xbox 手柄的 X/Y（配置面板「交换 X/Y」）。 |
| `passive_scan` | `true` | 是否通过系统设备通知和初次扫描被动发现新连接的手柄（主界面底部「被动扫描」开关）。不轮询 HID 枚举；关闭后设备通知不会触发刷新，可手动点击「添加手柄」。 |
| `start_in_tray` | `false` | 启动时是否最小化到系统托盘（主界面底部「托盘启动」开关）。 |

### 体感输出与 IMU

| 键 | 默认值 | 说明 |
| --- | --- | --- |
| `enable_gyro` | `true` | 体感总开关（配置面板「启用体感」）。关闭后不输出体感鼠标或体感摇杆，无论 `gyro_output_mode` 和 `active_gyro` 如何设置。 |
| `gyro_output_mode` | `joy_right` | 体感输出目标（原版 `GyroToJoyOrMouse`，配置面板「体感输出模式」选项卡）：`none` 关闭、`mouse` 系统鼠标、`joy_left` 左摇杆、`joy_right` 右摇杆。旧写法 `gyro_to_joy_or_mouse` 仍兼容；旧布尔键 `enable_gyro_mouse=true` 映射为 `mouse`，`false` 映射为 `none`。 |
| `gyro_mouse_sensitivity_x` | `1200` | 体感鼠标水平灵敏度（像素/弧度），范围 `50..=2000`（配置面板「鼠标灵敏度X(px/rad)」）。旧键 `gyro_mouse_sensitivity` 会同时设置 X/Y。 |
| `gyro_mouse_sensitivity_y` | `800` | 体感鼠标垂直灵敏度（像素/弧度），范围 `50..=2000`（配置面板「鼠标灵敏度Y(px/rad)」）。 |
| `gyro_stick_sensitivity_x` | `40` | 体感摇杆水平灵敏度（摇杆偏移量/弧度），范围 `-1000..=1000`；负值反转方向（配置面板「摇杆灵敏度X(/rad)」）。原始与融合模式统一按弧度计算。常用预设：柔和 `40`、标准 `80`、灵敏 `160`；旧版原始模式 `6` 约等于 `344`。 |
| `gyro_stick_sensitivity_y` | `10` | 体感摇杆垂直灵敏度（摇杆偏移量/弧度），范围 `-1000..=1000`，负值反转方向（配置面板「摇杆灵敏度Y(/rad)」）。常用预设：柔和 `10`、标准 `20`、灵敏 `40`；旧版原始模式 `6` 约等于 `344`。 |
| `gyro_stick_reduction` | `1.5` | 体感摇杆激活时物理摇杆行程缩减系数（原版 `GyroStickReduction`，配置面板「摇杆缩减系数」），范围 `0.1..=10.0`；`1` 不缩减，数值越大物理摇杆在当前输出上的占比越小。 |
| `gyro_stick_smoothing` | `30` | 仅原始 IMU 模式生效的体感摇杆 EMA 平滑百分比（配置面板「原始模式平滑(%)」），范围 `0..=95`（`0` 关闭，最大 `95`）；默认轻度平滑用于降低不同手柄报告节奏差异，数值越大越平滑但延迟越高，融合模式不使用。 |
| `gyro_compatibility_version` | `1` | 内部兼容标记，由程序自动读写。缺少此键的旧配置若同时使用 `use_filtered_imu=false` 与 `gyro_stick_smoothing=0`，首次读取时升级为融合姿态及平滑 `30`；带版本标记后保留用户明确配置的原始模式选项。无需手动编辑。 |
| `stick_deadzone_left` | `0` | 左摇杆物理径向死区覆盖值（原始 12 位坐标，配置面板「左摇杆死区(0自动)」），范围 `0..=1000`；`0` 表示自动使用手柄出厂死区（读取失败时回退 `200`）。死区只作用于物理摇杆，不削减体感偏移。 |
| `stick_deadzone_right` | `0` | 右摇杆物理径向死区覆盖值，格式与范围同 `stick_deadzone_left`（配置面板「右摇杆死区(0自动)」）。修改后对已连接手柄立即生效。 |
| `use_filtered_imu` | `true` | 是否使用 Madgwick 融合姿态（原版 `UseFilteredIMU`，配置面板「体感融合姿态」）。推荐开启：`true` 时每份报告逐样本积分 3 组 IMU 样本并用四元数局部增量输出；`false` 时跳过 AHRS 计算，直接使用 3 组样本的平均角速度 × 实际报告间隔 `dt`，不同手柄/蓝牙报告间隔抖动可能使体感不连贯。 |
| `auto_imu_bias` | `true` | 是否启用静止 IMU 偏置自动补偿与慢漂移自校准（配置面板「自动偏置补偿」）。仅在有新 IMU 报告、按键全部松开、双摇杆居中、角速度与加速度稳定（接近 1g）且持续静止时学习：连接后首个静止窗口约 1.2 秒快速吸收初始残差并重置姿态基准；之后连续静止约 3 秒才以 10% EMA 慢速修正漂移（不重置融合姿态）。加速度计偏置只在手柄平放（重力沿 +Z）时更新。自动补偿按 MAC 保存到 `imu-auto-calibration.csv`；「重置自动补偿 → 清除自动补偿」只清除自动补偿并保留手动校准；手动「自动校准」会重建手动基准并清空该手柄的自动补偿。 |
| `ahrs_beta` | `0.05` | Madgwick AHRS 的 beta 参数（原版 `AHRS_beta`，配置面板「AHRS beta」），范围 `0..=10`；越大加速度计校正越强，姿态收敛更快但更容易受加速度噪声影响。 |

#### 体感灵敏度、死区与校准补充说明

- **灵敏度单位**：鼠标为 `像素/弧度`，摇杆为 `摇杆偏移量/弧度`，原始与融合模式统一。旧版原始模式使用角度制，迁移参照：旧鼠标灵敏度不变（修复后手感与旧版一致），旧摇杆 `6/6` 约等于新 `344/344`；推荐新预设为柔和 `40/10`、标准 `80/20`、灵敏 `160/40`。
- **角速度死区**：体感输出的死区阈值为 `0.04 rad/s`，每帧按实际 `dt` 换算为弧度阈值，不再依赖固定 5 ms 周期；原始模式的 `gyro_stick_smoothing` 与该死区可叠加使用。
- **手柄兼容建议**：推荐保持 `use_filtered_imu=true`。关闭融合姿态后会直接使用手柄原始角速度，不同手柄或蓝牙链路的报告间隔抖动可能表现为体感不连贯；原始模式默认使用 `gyro_stick_smoothing=30` 进行轻度平滑，确需最低延迟时再手动改为 `0`。旧配置在首次升级读取时自动迁移旧默认组合；程序写入 `gyro_compatibility_version=1` 后，用户明确保存的原始模式设置不会被覆盖。
- **物理摇杆死区**：连接时从 SPI 读取左右摇杆出厂径向死区（`0x6086`/`0x6098`，异常值或读取失败回退 `200`）。死区以校准中心为圆心、在原始 12 位坐标中判定；死区内输出严格中心 `0.5`，死区外将剩余行程重新铺满到 `±1`，边缘不会从 `0` 跳到非零。左右摇杆归属：`stick_deadzone_left` 对应左摇杆，`stick_deadzone_right` 对应右摇杆。
- **手动自动校准**：只连接一只 Pro 手柄后点击「自动校准」，按提示将手柄**平放**；4 秒后开始采样 3 秒（有效样本不足会提示失败），取中位数写入 `imu-calibration.csv` 并立即生效。完成时会清空该手柄的自动补偿，作为新的手动基准。
- **自动偏置补偿文件**：`imu-auto-calibration.csv` 与配置文件同目录，格式为 `MAC,gx,gy,gz,ax,ay,az`；初始校准立即落盘，慢速更新节流保存，收敛后几乎不再写入。总应用偏置 = 手动校准 + 自动补偿（关闭 `auto_imu_bias` 时只使用手动校准，但不删除已保存文件）。

### 实体手柄屏蔽（HidHide）

| 键 | 默认值 | 说明 |
| --- | --- | --- |
| `hide_physical_controller` | `false` | 是否通过 HidHide 自动屏蔽实体手柄，只让游戏看到虚拟 Xbox 手柄（原版 `UseHIDG`，配置面板「屏蔽原手柄」）；旧键 `use_hidg` 仍兼容。开启后需要重新插拔手柄使过滤生效，程序退出或关闭屏蔽时会自动清理本次添加项。 |

从 v0.2.0 起，实体手柄屏蔽由 [nefarius/HidHide](https://github.com/nefarius/HidHide) 驱动实现，替代了旧版使用的 HidGuardian/HidCerberus：

- Inno Setup 安装包内置 HidHide 1.5.230 驱动（可选组件，默认勾选，MIT 许可见 `installer/vendor/HidHide-LICENSE.txt`），只在安装时弹一次管理员授权；静默安装（`/VERYSILENT`）时会跳过该驱动组件。
- 运行时直接通过 `\\.\HidHide` 控制设备的 IOCTL 接口读写白名单、隐藏列表与全局开关，无需提权、不弹 PowerShell UAC，也不启动外部 CLI 进程。
- 程序运行时会把自身加入 HidHide 应用白名单，并在手柄连接时把设备实例路径加入隐藏列表；卸载本程序不会卸载 HidHide 驱动。安装程序会自动删除 HidHide 的「Configuration Client」桌面快捷方式，界面完全由本程序管理。

### 灯光与电源

| 键 | 默认值 | 说明 |
| --- | --- | --- |
| `home_led_on` | `true` | 是否点亮 Pro 手柄 HOME LED（原版 `HomeLEDOn`，配置面板「HOME 灯常亮」）。 |
| `use_incremental_lights` | `true` | 是否累计显示已连接玩家指示灯（原版 `UseIncrementalLights`，配置面板「玩家灯累计显示」）。 |
| `auto_power_off` | `false` | 主程序退出时是否自动关闭实体手柄（原版 `AutoPowerOff`，配置面板「退出时关机」）。 |
| `power_off_inactivity` | `-1` | 无操作自动关机超时（分钟，原版 `PowerOffInactivity`，配置面板「无操作关机(分)」），范围 `-1..=1440`；`-1`（或 `0`）表示不启用计时，正数表示超过该时间无按键变化后关机。 |
| `home_long_power_off` | `true` | 是否允许长按 HOME 或 Capture 两秒关闭手柄（原版 `HomeLongPowerOff`，配置面板「长按 HOME 关机」）。 |

### 特殊按键映射

| 键 | 默认值 | 说明 |
| --- | --- | --- |
| `capture` | `0` | Pro 手柄 Capture 键映射，默认未配置（配置面板「Capture 键」下拉/捕获）。 |
| `home` | `0` | Pro 手柄 HOME 键映射，默认未配置（配置面板「Home 键」下拉/捕获）；未配置时界面显示「未配置」。 |
| `reset_mouse` | `0` | 体感鼠标重新居中触发，默认未配置（配置面板「重新居中」）；未配置表示关闭；仅在 `gyro_output_mode=mouse` 时触发系统鼠标居中。 |
| `active_gyro` | `0` | 体感激活触发，默认未配置（配置面板「激活体感」）；未配置表示始终激活（仍受 `enable_gyro` 总开关控制）。 |
| `gyro_hold_toggle` | `true` | 体感激活方式（配置面板「按住激活体感」）：`true` 为按住 `active_gyro` 触发时激活（默认，同原版 `GyroHoldToggle` 语义）；`false` 为按一下切换开/关。`active_gyro` 未配置时始终激活，此键不影响。 |

映射值格式（`capture`、`home`、`reset_mouse`、`active_gyro` 通用）：

- `0` 或 `disabled`：未配置/禁用（界面显示「未配置」）。
- `key_<u16 十进制虚拟键码>`：键盘按键，例如 `key_120` 为 F9；键码按原始数值保存，不做旧版 KeyCode 到 Win32 VK 的转换。
- `mse_<0..=5>`：WindowsInput 鼠标按钮码：`0` 无操作、`1` 左键、`2` 右键、`3` 中键、`4` 侧键 1、`5` 侧键 2。
- `joy_<0..=31>`：虚拟手柄按钮位索引；界面下拉菜单列出了 Pro 手柄常用按钮（方向键、`-`/`+`、HOME、Capture、L3/R3、L/R/ZL/ZR、A/B/X/Y 等），配置文件也接受 `0..=31` 的任意目标位。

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
- 推送 `v*` 标签时，将 `betterjoy.exe`、ZIP 包和安装程序发布到 GitHub Releases（当前示例 `v0.3.1`）。

## 当前限制

- 手柄 HID 接入目前仅支持 Pro Controller；由于缺少 Joy-Con 实机，Joy-Con 左右合并功能已裁剪；SNES/N64 手柄虚拟输出暂不实现（个人暂无使用需求）；DualShock 4 虚拟输出尚未移植，后续补充。
- 虚拟 Xbox 手柄需要安装 ViGEmBus；HidHide 自动屏蔽默认关闭，需安装 HidHide 驱动（安装包内置可选组件），开启后需重新插拔手柄生效；缺少对应组件时程序仍可启动并给出错误提示，不会主动弹出 UAC 提权窗口。
- 自动偏置补偿为保守估计：静止检测要求按键松开、双摇杆居中且角速度/加速度稳定，加速度计偏置仅在平放时学习；初始残差超过 `0.10 rad/s` 或慢速漂移超过 `0.06 rad/s` 时不会自动纠正，需先手动「自动校准」；极大或异常的加速度计零偏仍建议手动校准。
- 原项目采用 MIT 许可；请同时遵守仓库 `LICENSE` 和第三方依赖许可。
