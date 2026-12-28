# BetterJoyR（v0.3.1 · gyro-irori-test）
> 当前是 `gyro-irori-test` 试验分支：摇杆从固定报告步进切换为角速度满杆映射，供实机比较手感；与主分支行为不同。

这是 BetterJoy v7.1 中文个人修改版的 Rust 重写（软件名 `BetterJoyR`），目标平台为 Windows x64。程序使用原生 Win32 界面（不依赖外部 GUI 框架），整合手柄 HID 接入、虚拟 Xbox 360 手柄、DSU 体感服务、体感映射、配置文件与安装包。


项目主页与下载页面：<https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite>（主界面与配置面板截图见仓库根 [`README.md`](../README.md#运行界面)）。

## 已实现功能

- **手柄接入**：Nintendo Switch Pro Controller HID 枚举与初始化、标准输入报告读取、按键/摇杆/电量/IMU 解码、设备热插拔通知与被动扫描。
- **虚拟手柄**：ViGEmBus Xbox 360 虚拟手柄输出，按键与摇杆映射、A/B 与 X/Y 交换、HD 震动频率设置与震动回传。
- **DSU/Cemuhook 服务**：UDP 监听、查询、订阅与手柄/体感数据推送（`enable_dsu`、`dsu_listen_address`）。
- **融合姿态**：每份 `0x30` 报告解析并积分全部 3 组 5 ms IMU 样本；使用局部坐标系四元数增量计算 yaw/pitch，避免大倾角/侧握时的轴耦合；关闭融合姿态时跳过 AHRS 计算，直接使用 3 组样本平均角速度 × 实际报告间隔。
- **物理摇杆死区**：初始化时读取手柄 SPI 出厂径向死区（异常回退 200），使用缩放径向死区（死区内严格归零、死区外重新铺满 ±1、边缘无跳变），支持按左右摇杆配置覆盖值并热更新。
- **特殊按键映射**：Capture / Home / 重新居中 / 激活体感默认全部未配置，可映射为键盘按键、鼠标按钮（`mse_*`）或手柄按钮位（`joy_*`），界面支持按键捕获与下拉选择。
- **HidHide**：默认关闭（与原版 `UseHIDG` 一致），开启后通过 HidHide 官方 `\\.\HidHide` IOCTL 接口直接把实体手柄设备实例加入隐藏列表、把自身加入应用白名单，仅保留虚拟 Xbox 手柄；Inno Setup 安装包内置 HidHide 驱动（可选组件，仅安装时授权一次），运行时无需 UAC 提权，不依赖 HidHideCLI 或图形客户端。
- **电源与灯光**：HOME LED、递增玩家指示灯、无操作自动关机、长按 HOME/Capture 关机、退出时自动关机。
- **配置文件与方案**：`betterjoy.toml`（UTF-8 `key=value`）保存全部设置，支持多个配置方案（新增、重命名、删除、切换、应用），方案保存在配置文件旁的 `betterjoy-profiles/` 目录。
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
| `enable_diagnostics` | `false` | 是否按 `diagnostics_interval_ms` 周期输出诊断日志（配置面板「启用诊断」）。日志包含 slot、连接状态、报告计数、无效报告、report_id、按钮、摇杆、gyro_active、motion_us、当前陀螺仪读数与电量。 |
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
| `gyro_stick_sensitivity_x` | `40` | X 轴灵敏度，范围 `-1000..=1000`；按原有融合模式灵敏度换算，约 `63.66` 对应 irori 灵敏度 `1.0`，负值反转方向（配置面板「摇杆灵敏度X(63.7=1x)」）。 |
| `gyro_stick_sensitivity_y` | `10` | Y 轴灵敏度，范围 `-1000..=1000`；单位与 X 相同，负值反转方向（配置面板「摇杆灵敏度Y(63.7=1x)」）。 |
| `gyro_stick_reduction` | `1.5` | 体感摇杆激活时物理摇杆行程缩减系数（原版 `GyroStickReduction`，配置面板「摇杆缩减系数」），范围 `0.1..=10.0`；`1` 不缩减，数值越大物理摇杆在当前输出上的占比越小。 |
| `stick_deadzone_left` | `0` | 左摇杆物理径向死区覆盖值（原始 12 位坐标，配置面板「左摇杆死区(0自动)」），范围 `0..=1000`；`0` 表示自动使用手柄出厂死区（读取失败时回退 `200`）。死区只作用于物理摇杆，不削减体感偏移。 |
| `stick_deadzone_right` | `0` | 右摇杆物理径向死区覆盖值，格式与范围同 `stick_deadzone_left`（配置面板「右摇杆死区(0自动)」）。修改后对已连接手柄立即生效。 |
| `use_filtered_imu` | `true` | 是否使用 Madgwick 融合姿态（原版 `UseFilteredIMU`，配置面板「体感融合姿态」）。`true` 时逐样本积分 3 组 IMU 样本，由相邻局部姿态计算 yaw/pitch 角速度；`false` 时使用原始角速度。两者均按 180°/s 满杆速度映射，并共用按报告间隔调整的 80/20 基准 EMA。 |
| `ahrs_beta` | `0.05` | Madgwick AHRS 的 beta 参数（原版 `AHRS_beta`，配置面板「AHRS beta」），范围 `0..=10`；越大加速度计校正越强，姿态收敛更快但更容易受加速度噪声影响。 |

#### 体感灵敏度、死区与校准补充说明

- **摇杆映射（irori 风格测试分支）**：原始模式直接取陀螺仪角速度；融合模式用相邻四元数局部姿态差除以实际报告间隔得到角速度。两种来源统一换算成 °/s，按 `rate / 180°/s × 增益` 得到目标偏移。每份新 IMU 报告更新一次 EMA，系数为 `α = 1 - 0.8^(dt / 5 ms)`，即 5 ms 时保留旧角速度 80%、采用新采样 20%；报告间隔之间保持滤波结果，超过 30 ms 无新报告后归零。实体摇杆输入先除以缩减系数，再和体感偏移相加并限幅。
- **诊断日志**：启用 `enable_diagnostics` 后，除界面诊断信息外，还会在配置文件旁写入 `gyro-diagnostics.csv`，记录报告间隔（最近/最小/平均/最大）、无效报告数、模式、角速度、融合四元数及映射后的左右摇杆值，便于定位短时卡顿。
- **高详细度体感诊断**：独立开关 `enable_detailed_gyro_diagnostics`（默认关闭），与周期诊断 `enable_diagnostics` 相互独立。开启后在配置文件旁写入 `gyro-diagnostics-detailed.csv`，每次主循环观察到新的 IMU 时间戳时记录报告序号、手柄/主机间隔、陀螺仪和加速度、融合姿态、物理摇杆、体感输出摇杆及关键映射参数；关闭时不产生该文件的记录。此记录适合短时实测，文件增长速度较快。
- **物理摇杆死区**：连接时从 SPI 读取左右摇杆出厂径向死区（`0x6086`/`0x6098`，异常值或读取失败回退 `200`）。死区以校准中心为圆心、在原始 12 位坐标中判定；死区内输出严格中心 `0.5`，死区外将剩余行程重新铺满到 `±1`，边缘不会从 `0` 跳到非零。左右摇杆归属：`stick_deadzone_left` 对应左摇杆，`stick_deadzone_right` 对应右摇杆。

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
- 原项目采用 MIT 许可；请同时遵守仓库 `LICENSE` 和第三方依赖许可。
