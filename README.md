# BetterJoyR

> 基于 BetterJoy v7.1 中文个人修改版的个人 Rust 重写项目，当前版本 **v0.3.1**，目标平台为 Windows x64。

BetterJoyR 使用原生 Win32 界面（不依赖 .NET 或外部 GUI 框架），把手柄 HID 接入、Xbox 360 虚拟手柄、DSU 体感服务、体感映射、配置方案和安装包整合到单文件 `betterjoy.exe` 中。

[下载最新版本](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases/latest) · [详细文档](rust/README.md)

> 这是个人维护的非官方重写版，并非 Davidobot 官方 BetterJoy 发布版本。

## 更新日志

### v0.3.1（体感手柄兼容性与配置升级）

- **融合姿态作为推荐默认值**：新配置继续默认 `use_filtered_imu=true`，降低不同手柄及蓝牙上报节奏差异对体感连贯性的影响。
- **原始模式轻度平滑**：`gyro_stick_smoothing` 默认从 `0` 调整为 `30`，仅原始 IMU 体感摇杆模式生效；融合姿态模式不增加此项延迟，手动设为 `0` 仍可关闭。
- **旧配置自动兼容升级**：首次读取没有 `gyro_compatibility_version` 的旧配置时，如果正好是旧组合 `use_filtered_imu=false` 且 `gyro_stick_smoothing=0`，自动调整为融合姿态和 `30` 平滑；保存配置时写入版本标记。已带版本标记的配置保留用户主动选择的原始模式/平滑值。
- **使用说明补充**：说明不同手柄/蓝牙报告节奏对原始模式的影响及推荐配置，见 [`rust/README.md`](rust/README.md#体感灵敏度死区与校准补充说明)。

### v0.3.0（本次更新：体感与摇杆体验优化）

体感与物理摇杆：

- **体感鼠标修复**：修复原始 IMU 模式灵敏度少乘 `500` 导致移动过慢的问题；修正 X/Y 轴方向；原始与融合模式统一为「弧度 × 灵敏度」，单位明确为像素/弧度（`50..=2000`，默认 `1200/800`）；原始模式改为按实际报告间隔 `dt` 计算，角速度死区统一为 `0.04 rad/s`。
- **体感摇杆修复与单位统一**：修正 X 轴方向；原始与融合模式统一按「弧度 × 灵敏度」计算（单位摇杆偏移量/弧度，范围 `-1000..=1000`，默认 `40/10`）；界面标签补充单位。常用预设：柔和 `40/10`、标准 `80/20`、灵敏 `160/40`；旧版原始模式 `6/6` 约等于 `344/344`。
- **原始模式平滑**：新增 `gyro_stick_smoothing`（`0..=95`，v0.3.0 默认 `0`）及配置面板「原始模式平滑(%)」，仅在原始 IMU 模式下对体感摇杆做 EMA 平滑，融合模式不使用；v0.3.1 将默认值调整为 `30`，降低不同手柄报告节奏差异造成的不连贯。
- **体感总开关与激活方式**：新增 `enable_gyro` 总开关（配置面板「启用体感」，默认开启）与 `gyro_hold_toggle`（默认按住激活，`false` 为按一下切换开关）；`active_gyro` 未配置时始终激活（仍受总开关控制）。
- **特殊按键默认未配置**：Capture、Home、重新居中、激活体感四个特殊按键默认全部未配置（`0`），映射菜单和重新指定对话框新增「未配置」选项，Home 未配置时显示「未配置」。
- **融合姿态优化**：每份 `0x30` 报告解析并依次积分全部 3 组 5 ms IMU 样本；融合模式改用局部坐标系四元数旋转向量求 yaw/pitch，替代欧拉角差，修复大倾角、侧握时的轴耦合与奇异；关闭「体感融合姿态」时跳过 AHRS 计算，直接使用 3 组样本平均角速度 × 实际 dt；死区按角速度判定，与实际报告间隔无关。
- **状态重置**：应用配置、切换原始/融合模式或修改灵敏度/映射/激活方式时重置体感鼠标、体感摇杆与激活状态基线，避免切换瞬间跳变。

物理摇杆与偏置校准：

- **物理摇杆径向死区**：连接时读取手柄 SPI 出厂死区（`0x6086`/`0x6098`，异常回退 `200`）；新增 `stick_deadzone_left`、`stick_deadzone_right` 覆盖项（`0` 为自动，`1..=1000`）及配置面板「左/右摇杆死区(0自动)」。采用缩放径向死区：死区内严格归零到中心，死区外将剩余行程重新铺满到 ±1，边缘无跳变；死区只作用于物理摇杆，不削减体感偏移，并支持热更新已连接手柄。
- **静止 IMU 偏置自动补偿与慢漂移自校准**：新增 `auto_imu_bias`（默认 `true`）及配置面板「自动偏置补偿」「重置自动补偿 → 清除自动补偿」。有新的 IMU 报告、按键全部松开、双摇杆居中、角速度与加速度稳定（接近 1g）且持续静止时学习残差：连接后的首个静止窗口约 1.2 秒快速吸收初始偏置并重置姿态基准；之后仅在连续静止约 3 秒后以 10% EMA 慢速修正漂移，且不重置融合姿态，避免 DSU 姿态跳变。加速度计偏置只在手柄平放（重力沿 +Z）时学习，倾斜放置不会误学。
- **自动补偿持久化与手动校准共存**：自动补偿按手柄 MAC 独立保存到 `imu-auto-calibration.csv`，总偏置 = 手动校准（`imu-calibration.csv`）+ 自动补偿；「清除自动补偿」只清空自动补偿并保留手动校准；手动「自动校准」会重新建立手动基准并清空该手柄的自动补偿。诊断日志新增 `auto_bias=(陀螺|加速度)` 字段。

### v0.2.0

- **软件更名**：软件名改为 **BetterJoyR**，版本号升级至 `v0.2.0`；窗口标题、托盘提示与菜单、帮助信息、配置文件头注释、安装程序与快捷方式同步更新。
- **实体手柄屏蔽改用 HidHide**：不再使用 HidGuardian/HidCerberus，安装包内置 HidHide 1.5.230 驱动（可选组件，默认勾选，仅安装时一次管理员授权）；默认关闭，开启后需重新插拔手柄生效。
- **HidHide 完全集成进 Rust 应用**：直接通过 `\\.\HidHide` 控制设备的官方 IOCTL 读写应用白名单、隐藏设备列表与全局开关，不再依赖 `HidHideCLI.exe` 或图形配置客户端；运行时无 UAC、无外部进程，退出或关闭屏蔽时自动清理本次添加项。安装程序会自动移除 HidHide 的「Configuration Client」桌面快捷方式。
- **修复被动扫描自动连接**：识别蓝牙 Pro 手柄 HID 路径格式 `VID&0002057E_PID&2009`，处理 `DBT_DEVNODES_CHANGED` 设备通知，将节流期间的刷新请求改为合并补扫，并在开启「被动扫描」时立即扫描；先打开软件、再开启蓝牙手柄即可自动连接。
- **体感与摇杆体验优化**：体感鼠标/摇杆统一按弧度计算灵敏度，原始模式新增可选 EMA 平滑与按住/切换体感激活；物理摇杆接入出厂径向死区与可配置的缩放死区；新增静止 IMU 偏置自动补偿与慢漂移自校准（`auto_imu_bias`，按手柄 MAC 独立保存到 `imu-auto-calibration.csv`，配置面板可重置）。

## 运行界面

以下截图来自实际运行的 release 构建（Windows 11）：界面启用了 DWM Acrylic 毛玻璃背景、圆角与阴影，玻璃底色会随窗口后方的桌面壁纸变化。同一窗口在三种壁纸下的效果：

| 彩色壁纸 | 深色壁纸 | 浅色壁纸 |
| --- | --- | --- |
| ![主界面 - 彩色壁纸](docs/images/acrylic-color.png) | ![主界面 - 深色壁纸](docs/images/acrylic-dark.png) | ![主界面 - 浅色壁纸](docs/images/acrylic-light.png) |

展开配置面板后的 Acrylic 效果（彩色壁纸 / 深色壁纸）：

| 配置面板 · 彩色壁纸 | 配置面板 · 深色壁纸 |
| --- | --- |
| ![配置面板 - 彩色壁纸](docs/images/config-panel-color.png) | ![配置面板 - 深色壁纸](docs/images/config-panel-dark.png) |

展开配置面板并滚动到体感输出与特殊按键映射区域：

![体感输出与特殊按键映射](docs/images/config-mapping-color.png)

## 功能亮点

- **手柄接入**：Nintendo Switch Pro Controller HID 枚举、初始化、热插拔通知与被动扫描；解码按键、摇杆、电量与 IMU 数据。
- **虚拟 Xbox 360 手柄**：通过 ViGEmBus 输出 Xbox 360 手柄，支持按键/摇杆映射、A/B 与 X/Y 交换、HD 震动频率与实体手柄震动回传。
- **DSU/Cemuhook 体感服务**：支持 UDP 查询、订阅与手柄/体感数据推送，可配合 Cemu 等模拟器使用。
- **体感输出与校准**：关闭 / 鼠标 / 左摇杆 / 右摇杆四种模式，支持原始/融合姿态切换、灵敏度与原始模式平滑、物理摇杆死区、手动自动校准与静止偏置自动补偿、重新居中/激活触发映射以及体感总开关与按住/切换激活方式。
- **特殊按键映射**：Capture、Home 等按键可映射为键盘按键、鼠标按钮或手柄按钮位，界面支持按键捕获和下拉选择。
- **HidHide 支持**：连接后可通过 HidHide 自动屏蔽实体手柄，仅保留虚拟手柄（默认关闭，与原版 `UseHIDG` 一致；Inno Setup 安装包内置 HidHide 驱动，仅安装时需要一次管理员授权，运行程序不再弹 UAC）。
- **配置与方案管理**：使用 `betterjoy.toml` 保存全部设置，支持多个配置方案的新增、重命名、删除、切换与应用。
- **原生中文界面**：四个手柄槽位、日志框、可滚动配置表格、四选项卡体感模式选择；Windows 11 上使用 DWM Acrylic 毛玻璃背景、圆角与阴影，自绘标题栏仅保留最小化与关闭按钮。

## 下载与安装

前往 [Releases](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases) 页面下载最新版本：

| 文件 | 说明 |
| --- | --- |
| `betterjoy-rust-windows-x64-setup.exe` | Inno Setup 安装程序，推荐普通用户使用；安装/升级/卸载会保留已有配置 |
| `betterjoy-rust-windows-x64.zip` | 便携包，包含 `betterjoy.exe`、示例 `betterjoy.toml`、`README.md` 与 `LICENSE` |
| `betterjoy.exe` | 单文件可执行程序，可直接运行 |

运行前请确认：

- 系统为 Windows x64。
- 虚拟 Xbox 360 手柄需要安装 [ViGEmBus](https://github.com/nefarius/ViGEmBus) 驱动。
- 如需自动屏蔽实体手柄，可在安装程序中选择安装内置的 HidHide 驱动（仅安装时授权一次），然后在配置面板开启「屏蔽原手柄」并重新插拔手柄；默认关闭，与原版 `UseHIDG` 一致。
- Windows 11 的 Acrylic 透明效果需要系统开启透明效果；不支持时会自动回退为纯浅色背景。

### 实体手柄屏蔽（HidHide）

实体手柄屏蔽由 [nefarius/HidHide](https://github.com/nefarius/HidHide) 驱动实现，替代了旧版使用的 HidGuardian/HidCerberus：

- `hide_physical_controller` 默认 `false`（与原版 `UseHIDG` 一致），需手动开启。
- Inno Setup 安装包内置 HidHide 1.5.230 驱动（安装程序中默认勾选的「安装 HidHide 驱动」组件，MIT 许可见 `installer/vendor/HidHide-LICENSE.txt`）。**仅在首次安装时弹一次管理员授权**，之后启动程序、开启/关闭屏蔽、插拔手柄都不会再弹 UAC；静默安装（`/VERYSILENT`）时会跳过该驱动组件。
- 开启方式：在配置面板打开「屏蔽原手柄」，或在 `betterjoy.toml` 中设置 `hide_physical_controller=true` 并点击「应用配置」，然后**重新插拔手柄**让 HidHide 过滤驱动生效；游戏将只看到虚拟 Xbox 360 手柄。
- 程序退出或关闭屏蔽时会自动移除本次添加的设备隐藏项与自身白名单；卸载本程序不会卸载 HidHide 驱动（共享驱动，其他软件可能仍在使用）。
- 屏蔽逻辑已完全集成在 Rust 应用内：通过 HidHide 官方 `\\.\HidHide` 控制设备的 IOCTL 接口直接读写白名单与隐藏列表，无需调用 `HidHideCLI.exe`，也不依赖图形客户端；安装程序会自动移除 HidHide 的「Configuration Client」桌面快捷方式。

## 快速开始

1. 下载并安装/解压最新版本。
2. 将 Pro Controller 通过 USB 或蓝牙连接到电脑。
3. 运行 `betterjoy.exe`。程序默认读取同目录的 `betterjoy.toml`，文件不存在时使用默认配置。
4. 在右侧配置面板中调整设置，点击“应用配置”保存并生效。
5. 在游戏或模拟器中选择虚拟 Xbox 手柄，或连接 DSU/Cemuhook 服务。

也可以从命令行指定配置或监听地址：

```powershell
betterjoy.exe
betterjoy.exe '127.0.0.1:26760'
betterjoy.exe --config .\betterjoy.toml
betterjoy.exe --write-default-config .\betterjoy.toml
betterjoy.exe --help
```

## 配置文件

配置文件为 UTF-8 编码的 `key=value` 文本（每行一个键，不是分段 TOML 语法）。空行、`#` 注释、未知键以及不含 `=` 的行会被忽略；缺失键使用默认值；重复键以最后一个合法值为准。

常用配置项：

| 键 | 说明 |
| --- | --- |
| `dsu_listen_address` | DSU UDP 监听地址，例如 `127.0.0.1:26760` |
| `enable_dsu` | 启用 DSU/Cemuhook 服务（默认 `true`） |
| `enable_xbox_output` | 启用虚拟 Xbox 360 手柄输出（默认 `true`） |
| `enable_rumble`、`low_freq_rumble`、`high_freq_rumble` | 震动回传与 HD 震动频率 |
| `swap_ab`、`swap_xy` | 交换虚拟手柄 A/B、X/Y |
| `passive_scan`、`start_in_tray` | 自动发现手柄、启动时最小化到托盘 |
| `enable_gyro` | 体感总开关（默认 `true`；关闭后不输出体感鼠标或体感摇杆） |
| `gyro_output_mode` | 体感输出：`none` / `mouse` / `joy_left` / `joy_right`（默认 `joy_right`） |
| `gyro_mouse_sensitivity_x/y`、`gyro_stick_sensitivity_x/y`、`gyro_stick_reduction` | 体感鼠标灵敏度（像素/弧度）、体感摇杆灵敏度（摇杆偏移量/弧度，原始与融合模式统一）与摇杆缩减系数 |
| `gyro_stick_smoothing` | 仅原始 IMU 模式生效的摇杆轻度 EMA 平滑百分比（默认 `30`，`0` 关闭，最大 `95`） |
| `stick_deadzone_left`、`stick_deadzone_right` | 物理摇杆径向死区覆盖（原始 12 位坐标，`0` 自动使用手柄出厂值，缺省回退 `200`，最大 `1000`） |
| `use_filtered_imu`、`ahrs_beta` | 融合姿态与 AHRS 参数（关闭融合时跳过 AHRS 计算，直接使用三组 IMU 样本的平均角速度 × 实际 dt） |

| `auto_imu_bias` | 静止 IMU 偏置自动补偿与慢漂移自校准（默认 `true`）；配置面板提供「自动偏置补偿」开关与「重置自动补偿」按钮 |
| `hide_physical_controller` | 通过 HidHide 自动屏蔽实体手柄（默认 `false`；安装包内置 HidHide 驱动，运行时无需 UAC） |
| `home_led_on`、`use_incremental_lights` | Pro 手柄 LED 设置 |
| `auto_power_off`、`power_off_inactivity`、`home_long_power_off` | 自动关机策略 |
| `capture`、`home`、`reset_mouse`、`active_gyro` | 四个特殊按键映射，默认全部未配置（`0`）；取值：未配置、`key_<VK>`、`mse_<0..5>`、`joy_<0..31>` |
| `gyro_hold_toggle` | 激活体感方式：`true` 按住激活（默认，同原版 `GyroHoldToggle`），`false` 按一下切换开关 |
| `enable_diagnostics`、`show_log`、`diagnostics_interval_ms` | 周期诊断日志、主界面日志框与诊断间隔 |

> 使用建议：推荐保持 `use_filtered_imu=true`。关闭融合姿态后，不同手柄或蓝牙链路的报告间隔抖动可能表现为体感不连贯；如果必须使用原始模式，建议保留默认的 `gyro_stick_smoothing=30`，仅在追求最低延迟时改为 `0`。

体感灵敏度参考（原始与融合统一单位）：鼠标为像素/弧度，默认 `1200/800`、范围 `50..=2000`；摇杆为摇杆偏移量/弧度，默认 `40/10`、范围 `-1000..=1000`。摇杆常用预设：柔和 `40/10`、标准 `80/20`、灵敏 `160/40`；旧版原始模式 `6/6` 约等于 `344/344`。死区按角速度 `0.04 rad/s` 判定，与实际报告间隔无关。

物理摇杆死区：连接时从手柄 SPI 读取出厂径向死区（`0x6086`/`0x6098`，异常时回退 `200`）；`stick_deadzone_left/right` 可手动覆盖（`0` 为自动）。死区内严格归零到中心，死区外将剩余行程重新铺满到 ±1，边缘无跳变；死区只作用于物理摇杆，不削减体感偏移。

自动偏置补偿：`auto_imu_bias=true` 时程序在有新 IMU 报告、按键全部松开、双摇杆居中、角速度与加速度稳定（接近 1g）且持续一段时间后学习残差偏置：连接后的首个静止窗口约 1.2 秒，快速吸收初始残差；之后仅在连续静止约 3 秒后，以 10% EMA 慢速修正陀螺仪漂移。加速度计偏置只在手柄平放（重力沿 +Z）时学习，倾斜放置不会误学成偏置。自动补偿按 MAC 独立保存到 `imu-auto-calibration.csv`，总偏置 = 手动校准 + 自动补偿；点击「重置自动补偿」可只清除自动补偿并保留手动校准；点击「自动校准」会重新建立手动基准并清空该手柄的自动补偿。关闭自动补偿不会删除已保存文件。

配置方案保存在配置文件旁的 `betterjoy-profiles/` 目录；手动「自动校准」结果按手柄 MAC 保存到 `imu-calibration.csv`，自动偏置补偿保存到 `imu-auto-calibration.csv`。完整配置说明见 [`rust/README.md`](rust/README.md)。

## 构建

需要 Windows x64、稳定版 Rust 工具链（`x86_64-pc-windows-msvc`）、Visual Studio C++ 生成工具（MSVC 链接器）以及 Windows SDK（`build.rs` 使用 `rc.exe` 嵌入图标与位图资源）。

```powershell
cd rust
cargo fmt --all -- --check
cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --all-targets --target x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

生成的可执行文件位于 `rust/target/x86_64-pc-windows-msvc/release/betterjoy.exe`。

## 项目结构

```text
rust/            Rust 实现：HID、XInput 输出、DSU、体感、配置、Win32 主界面
  src/
  Icons/         应用图标与界面位图资源
  build.rs       嵌入图标与位图资源
  README.md      详细功能、配置与限制说明
installer/       Inno Setup 安装脚本与简体中文语言文件
docs/images/     README 使用的实际运行截图
.github/         GitHub Actions 工作流
```

仓库中原有的 C# 工程文件仅作为上游参考保留，当前维护的版本位于 `rust/`。

## CI 与发布

`.github/workflows/rust.yml` 在推送 `rust-rewrite` 分支、推送 `v*` 标签、Pull Request 或手动触发时运行：

- 执行 `cargo fmt --all -- --check`、Clippy（`-D warnings`）、全部测试与 release 构建；
- 打包 Windows x64 ZIP（`betterjoy.exe`、示例 `betterjoy.toml`、`README.md`、`LICENSE`）；
- 使用 Inno Setup 编译安装程序，并执行安装、升级、卸载冒烟测试；
- 上传单文件 EXE、ZIP 包与安装程序三个 artifact；
- 推送 `v*` 标签时，自动将上述构建成品发布到 GitHub Releases。

## 当前限制

- 手柄 HID 接入目前仅支持 Pro Controller；由于缺少 Joy-Con 实机，Joy-Con 左右合并功能已裁剪；SNES/N64 手柄虚拟输出暂不实现（个人暂无使用需求）；DualShock 4 虚拟输出尚未移植，后续补充。
- 虚拟 Xbox 手柄依赖 ViGEmBus；HidHide 自动屏蔽默认关闭，需安装 HidHide 驱动（安装包内置可选组件），开启后需重新插拔手柄生效。
- Acrylic 效果仅在支持的系统与开启透明效果时生效，否则回退为纯浅色背景。

## 致谢与许可

本项目基于 [Davidobot/BetterJoy](https://github.com/Davidobot/BetterJoy) 及其 v7.1 中文个人修改版进行 Rust 重写，沿用 MIT 许可，详见仓库 [`LICENSE`](LICENSE)。

感谢原项目作者与贡献者，以及以下项目/资料提供的帮助：

- [rajkosto/ScpToolkit](https://github.com/rajkosto/ScpToolkit)：DSU/UDP 服务参考
- [mfosse/JoyCon-Driver](https://github.com/mfosse/JoyCon-Driver)、[Looking-Glass/JoyconLib](https://github.com/Looking-Glass/JoyconLib)：Joy-Con 协议研究
- [nefarius/ViGEmBus](https://github.com/nefarius/ViGEmBus)：虚拟 Xbox 手柄驱动
- [nefarius/HidHide](https://github.com/nefarius/HidHide)：实体手柄屏蔽驱动（安装包内置，MIT 许可见 `installer/vendor/HidHide-LICENSE.txt`）
- [dekuNukem/Nintendo_Switch_Reverse_Engineering](https://github.com/dekuNukem/Nintendo_Switch_Reverse_Engineering)：Switch 手柄逆向资料
- 图标原作者 Chad Remsing、Mark Davis、Amy Alexander（来自 The Noun Project，已修改）
