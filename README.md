# BetterJoyR

> 基于 BetterJoy v7.1 中文个人修改版的非官方 Rust 重写项目（Windows x64 · 当前版本 **v0.4.0**）。

BetterJoyR 采用原生 Win32 中文界面（无需 .NET 或额外运行库），将 Switch Pro 手柄 HID 接入、Xbox 360 虚拟手柄、DSU 体感服务、体感映射与配置方案管理整合为单文件 `betterjoy.exe`。

[下载最新版本](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases/latest) · [完整使用手册](rust/README.md) · [FPS 调参示例](rust/README.md#fps-微调示例) · [更新说明](RELEASE.md)

## 功能亮点

- **低延迟手柄接入**：支持 Switch Pro Controller（USB / 蓝牙）热插拔与被动扫描，采用独立 HID 读写句柄、无锁环形队列与后台设备发现，稳定解码按键、摇杆、电量与 IMU。
- **虚拟 Xbox 360 手柄**：由独立输出线程驱动 ViGEmBus，支持 A/B 与 X/Y 键位交换、自定义 HD 震动频率及实体手柄震动回传。
- **体感输出与精准微调**：支持关闭 / 鼠标 / 左摇杆 / 右摇杆四种模式，提供原始/融合姿态切换、体感摇杆直接角速度倍率映射、物理摇杆出厂死区缩放，以及针对 FPS 游戏死区的**最终输出径向死区补偿**。
- **DSU / Cemuhook 体感服务**：独立 UDP 线程提供查询、订阅与手柄/体感数据推送，适配 Cemu 等模拟器。
- **特殊按键映射**：支持将 Capture / Home 映射为键盘、鼠标或手柄按键，并可自定义重新居中与体感激活触发键（支持按键捕获及按住/切换激活）。
- **原生 HidHide 屏蔽**：直接通过官方 IOCTL 集成实体手柄隐藏能力，避免游戏重复识别手柄，运行时无需 UAC 提权或外部客户端。
- **多方案管理与原生界面**：使用 `betterjoy.toml` 与多配置方案（按游戏快速切换），界面支持 Windows 11 DWM Acrylic 毛玻璃、圆角与阴影效果。

## 运行界面

以下截图来自 Windows 11 实机运行的 release 构建，启用了 DWM Acrylic 毛玻璃效果（系统不支持或关闭透明效果时自动回退为纯浅色背景）。

主界面在不同壁纸下的效果：

| 彩色壁纸 | 深色壁纸 | 浅色壁纸 |
| --- | --- | --- |
| ![主界面 - 彩色壁纸](docs/images/acrylic-color.png) | ![主界面 - 深色壁纸](docs/images/acrylic-dark.png) | ![主界面 - 浅色壁纸](docs/images/acrylic-light.png) |

展开配置面板（彩色 / 深色壁纸）：

| 配置面板 · 彩色壁纸 | 配置面板 · 深色壁纸 |
| --- | --- |
| ![配置面板 - 彩色壁纸](docs/images/config-panel-color.png) | ![配置面板 - 深色壁纸](docs/images/config-panel-dark.png) |

体感输出与特殊按键映射区域：

![体感输出与特殊按键映射](docs/images/config-mapping-color.png)

## 下载与安装

前往 [Releases](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases) 下载最新版本：

| 文件 | 说明 |
| --- | --- |
| `betterjoy-rust-windows-x64-setup.exe` | Inno Setup 安装程序（推荐），安装/升级/卸载自动保留已有配置 |
| `betterjoy-rust-windows-x64.zip` | 便携包，含 `betterjoy.exe`、默认 `betterjoy.toml`、`README.md` 与 `LICENSE` |
| `betterjoy.exe` | 单文件可执行程序，可直接覆盖更新 |

### 运行前提

- **系统环境**：Windows x64。
- **虚拟手柄驱动**：使用虚拟 Xbox 360 手柄需先安装 [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)（仅使用 DSU 时可关闭虚拟手柄输出）。
- **实体手柄屏蔽（可选）**：如游戏同时识别实体和虚拟手柄，可在安装程序中勾选内置的 **HidHide** 驱动（MIT 许可，仅安装时授权一次，静默安装会跳过）。安装后在配置面板开启「屏蔽原手柄」→ 点击「应用」→ **重新插拔手柄**生效；程序退出或关闭屏蔽时会自动恢复可见状态，卸载本程序不会移除共享的 HidHide 驱动。

## 快速开始

1. 安装或解压到可写目录，通过 USB 或蓝牙将 Switch Pro 手柄连接到电脑。
2. 运行 `betterjoy.exe`（默认读取同目录 `betterjoy.toml`，不存在时使用默认配置）。
3. 将手柄平放，点击校准并按提示保持静止；校准结果按手柄 MAC 保存在 `imu-calibration.csv`。
4. 展开右侧配置面板调整参数，点击「应用」立即生效；可在左下角新建或切换不同游戏方案。

命令行用法：

```powershell
.\betterjoy.exe                                 # 默认读取同目录 betterjoy.toml
.\betterjoy.exe '127.0.0.1:26760'               # 临时指定 DSU 监听地址
.\betterjoy.exe --config .\betterjoy.toml       # 指定配置文件路径
.\betterjoy.exe --write-default-config .\a.toml # 生成完整默认配置模板
.\betterjoy.exe --help
```

## 核心配置

配置文件为 UTF-8 `key=value` 文本（非分段 TOML），方案保存在 `betterjoy-profiles/` 目录。完整配置项、范围及常见问题见 [`rust/README.md`](rust/README.md#命令行与配置文件)。

| 配置项 | 默认值 | 说明 |
| --- | --- | --- |
| `enable_xbox_output` / `enable_dsu` | `true` / `true` | 虚拟 Xbox 360 手柄与 DSU UDP 服务开关（默认地址 `127.0.0.1:26760`） |
| `enable_rumble` / `low_freq_rumble` / `high_freq_rumble` | `true` / `40` / `120` | 震动回传及 HD 震动低/高频（Hz） |
| `swap_ab` / `swap_xy` | `false` / `false` | 交换虚拟手柄 A/B 或 X/Y 按键 |
| `enable_gyro` / `gyro_output_mode` | `true` / `joy_right` | 体感总开关与输出目标：`none` / `mouse` / `joy_left` / `joy_right` |
| `gyro_mouse_sensitivity_x/y` | `1200` / `800` | 体感鼠标灵敏度（像素/弧度，范围 `50..=2000`） |
| `gyro_stick_gain_x/y` / `gyro_stick_reduction` | `0.2` / `0.05` / `1.5` | 体感摇杆角速度倍率（`-5..=5`，负值反转）与物理摇杆缩减系数（`0.1..=10`） |
| `stick_deadzone_left/right` | `0` / `0` | 物理摇杆径向死区覆盖（`0` 自动使用出厂值，最大 `1000`） |
| `output_deadzone_left/right` | `0` / `0` | 虚拟 Xbox 最终输出径向死区补偿半径（`0..=0.8`，按方案保存） |
| `use_filtered_imu` / `ahrs_beta` | `true` / `0.05` | Madgwick 融合姿态开关与校正系数 |
| `hide_physical_controller` | `false` | 通过 HidHide 自动屏蔽实体手柄（开启后重连手柄生效） |
| `capture` / `home` / `reset_mouse` / `active_gyro` | `0`（未配置） | 特殊按键与体感触发映射：`0`、`key_<VK>`、`mse_<0..5>`、`joy_<0..31>` |
| `gyro_hold_toggle` | `true` | `active_gyro` 激活方式：`true` 按住激活、`false` 按一下切换 |
| `home_led_on` / `use_incremental_lights` | `true` / `true` | HOME 灯常亮与玩家指示灯累计显示 |
| `auto_power_off` / `power_off_inactivity` / `home_long_power_off` | `false` / `-1` / `true` | 退出关机、无操作定时关机（分钟）与长按关机 |
| `enable_diagnostics` / `enable_detailed_gyro_diagnostics` | `false` / `false` | 周期诊断日志（含分阶段延迟统计）与逐报告详细体感 CSV |

### 体感与死区要点

- **体感摇杆倍率映射**：每份新报告直接按 `角速度 (rad/s) × 倍率` 计算摇杆偏移，报告间保持输出，30 ms 无新报告自动归零；旧键 `gyro_stick_sensitivity_x/y` 读取时除以 `200` 自动兼容。原始模式取最新一组已校准角速度以降低滞后，融合模式使用全部 3 组样本估计姿态。
- **物理摇杆死区**：自动读取手柄 SPI 出厂径向死区（异常回退 `200`），死区内严格归零、死区外平滑铺满 `±1`；仅作用于实体摇杆，不削减体感偏移。
- **最终输出死区补偿**：在实体摇杆与体感合成后、仅对虚拟 Xbox 输出生效，用于抵消 FPS 等游戏自带死区对微调动作的吞噬（合成模长 `m <= 0.01` 归零，`0.01 < m < 1` 按 `d + (1 - d) × m` 保持方向映射，`m >= 1` 保持满幅）。推荐参数与调法见 [FPS 微调示例](rust/README.md#fps-微调示例)。

## 更新日志

### v0.4.0

- **体感摇杆直接倍率映射**：改用 `gyro_stick_gain_x/y` 按角速度直接映射（兼容旧键），移除旧版额外平滑、角速度死区与自动偏置补偿；原始模式改用最新单组 IMU 样本进一步降低滞后。
- **最终输出径向死区补偿**：新增左右摇杆独立的 `output_deadzone_left/right`（`0..=0.8`，默认关闭，按方案保存），有效改善游戏摇杆死区吃掉微小体感动作的问题。
- **并发与低延迟重构**：HID 采用原生 `OVERLAPPED` 独立读写句柄与无锁队列，设备扫描移至后台；虚拟 Xbox、DSU 与诊断日志拆分为独立线程，周期诊断新增分阶段延迟统计，另增高详细度体感 CSV 开关。
- **仓库与构建整理**：移除旧版 C# 工程（可从 `v0.3.1` 历史标签查阅）；CI 打包改由程序直接生成默认配置，确保发布模板与默认值一致。

<details>
<summary>历史版本更新日志（v0.2.0 ~ v0.3.1）</summary>

### v0.3.1

- 推荐默认开启融合姿态 `use_filtered_imu=true`，降低不同手柄及蓝牙上报节奏差异对体感连贯性的影响，并补充相关说明。

### v0.3.0

- 修复体感鼠标与体感摇杆方向及单位问题，统一体感鼠标灵敏度为像素/弧度（`50..=2000`，默认 `1200/800`）。
- 新增体感总开关 `enable_gyro` 与按住/切换方式 `gyro_hold_toggle`；四个特殊按键默认改为未配置。
- 融合模式升级为逐样本积分全部 3 组 5 ms IMU 数据，并采用局部四元数增量修复大倾角串轴问题；修改配置时自动重置体感状态基线。
- 接入物理摇杆出厂径向死区与 `stick_deadzone_left/right` 手动覆盖（缩放死区，无边缘跳变）。

### v0.2.0

- 软件正式更名为 **BetterJoyR**。
- 实体手柄屏蔽由 HidGuardian 全面切换为 **HidHide**，并通过官方 IOCTL 原生集成进 Rust 应用（安装包内置驱动，运行时无 UAC、无外部进程）。
- 修复蓝牙 Pro 手柄被动扫描自动连接问题。

</details>

## 构建与项目结构

构建环境：Windows x64、Rust stable（`x86_64-pc-windows-msvc`）、Visual Studio C++ 生成工具与 Windows SDK（用于 `rc.exe` 嵌入图标资源）。

```powershell
cd rust
cargo fmt --all -- --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --all-targets --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

编译产物位于 `rust/target/x86_64-pc-windows-msvc/release/betterjoy.exe`。

```text
rust/            Rust 核心实现（HID、虚拟 Xbox、DSU、体感映射、后台线程、配置、Win32 界面）
  src/
  Icons/         应用图标与界面位图资源
  README.md      详细使用手册与调参指南
installer/       Inno Setup 安装脚本、简体中文语言文件与可选 HidHide 驱动
docs/images/     README 运行截图
.github/         GitHub Actions（自动测试、生成配置、打包 ZIP/安装包、验证安装生命周期及发布 Release）
```

> 旧版 C# 工程已在 v0.4.0 清理，如需参考上游代码请查看 [`v0.3.1` 历史树](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/tree/v0.3.1/BetterJoyForCemu)。

## 当前限制

- 仅支持 Switch Pro Controller；不包含 Joy-Con 左右合并、SNES/N64 映射及 DualShock 4 虚拟输出。
- 虚拟 Xbox 手柄依赖 ViGEmBus；HidHide 驱动默认关闭，按需在安装与配置中启用。
- Acrylic 毛玻璃效果仅在支持且开启透明效果的 Windows 11 系统上生效，否则回退为纯浅色背景。

## 致谢与许可

本项目基于 [Davidobot/BetterJoy](https://github.com/Davidobot/BetterJoy) 及其 v7.1 中文个人修改版进行 Rust 重写，遵循 [MIT 许可证](LICENSE)。

感谢原项目作者与贡献者，以及以下开源项目与资料：

- [rajkosto/ScpToolkit](https://github.com/rajkosto/ScpToolkit)：DSU/UDP 服务参考
- [mfosse/JoyCon-Driver](https://github.com/mfosse/JoyCon-Driver)、[Looking-Glass/JoyconLib](https://github.com/Looking-Glass/JoyconLib)：Joy-Con 协议研究
- [nefarius/ViGEmBus](https://github.com/nefarius/ViGEmBus)：虚拟 Xbox 手柄驱动
- [nefarius/HidHide](https://github.com/nefarius/HidHide)：实体手柄屏蔽驱动（安装包内置，MIT 许可见 `installer/vendor/HidHide-LICENSE.txt`）
- [dekuNukem/Nintendo_Switch_Reverse_Engineering](https://github.com/dekuNukem/Nintendo_Switch_Reverse_Engineering)：Switch 手柄逆向资料
- 图标原作者 Chad Remsing、Mark Davis、Amy Alexander（来自 The Noun Project，已修改）
