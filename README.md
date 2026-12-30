# BetterJoyR

> 基于 BetterJoy v7.1 中文个人修改版的个人 Rust 重写项目，当前版本 **v0.4.0**，目标平台为 Windows x64。

BetterJoyR 使用原生 Win32 界面（不依赖 .NET 或外部 GUI 框架），把手柄 HID 接入、Xbox 360 虚拟手柄、DSU 体感服务、体感映射、配置方案和安装包整合到单文件 `betterjoy.exe` 中。

[下载最新版本](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases/latest) · [详细文档](rust/README.md) · [更新说明](RELEASE.md)

> 这是个人维护的非官方重写版，并非 Davidobot 官方 BetterJoy 发布版本。

## 更新日志

### v0.4.0（本次更新：体感摇杆响应、输出死区补偿与并发架构优化）

体感与输出补偿：

- **体感摇杆直接倍率映射**：移除旧版额外平滑、角速度死区与自动偏置补偿，改为每份新报告直接按 `角速度（rad/s）× 对应轴倍率` 计算偏移（`gyro_stick_gain_x/y`，默认 `0.2 / 0.05`，范围 `-5..=5`，负值反转方向），30 ms 无新报告则归零；旧键 `gyro_stick_sensitivity_x/y` 读取时自动除以 `200` 兼容，保存时写入新键。
- **原始与融合模式优化**：原始模式体感摇杆直接使用当前报告中已扣除校准偏置的最新一组 IMU 角速度，进一步降低滞后；体感鼠标、DSU 与校准仍使用三组均值。融合模式继续逐样本积分全部 3 组 5 ms IMU 样本，以局部四元数姿态差除以报告间隔得到角速度。
- **最终输出径向死区补偿**：新增 `output_deadzone_left`、`output_deadzone_right`（默认 `0` 关闭，范围 `0..=0.8`，按配置方案保存）及配置面板「左/右摇杆输出死区补偿」。补偿在物理摇杆死区与体感偏移合成之后、仅作用于虚拟 Xbox 输出副本（不影响 DSU、界面及内部状态）：合成向量模长 `m <= 0.01` 归零，`0.01 < m < 1` 映射为 `d + (1 - d) × m` 并保持方向，`m >= 1` 保持满幅，用于抵消 FPS 等游戏自带摇杆死区对微调动作的吞噬。

输入输出架构与诊断：

- **低延迟 HID 与独立工作线程**：改为每只手柄使用原生 `OVERLAPPED` HID 读取、32 帧无锁环形队列和独立读写句柄（试写失败时自动回退单句柄），设备发现与初始化移至后台执行；虚拟 Xbox 输出、DSU 服务与诊断日志拆分为独立后台线程，提升输入响应稳定性。
- **分阶段延迟与高详细度诊断**：周期诊断 `gyro-diagnostics.csv` 新增 `latency_us` 分阶段延迟统计（输入排队、解析映射、输出排队、Xbox 提交及 HID→Xbox 合计的均值/P95/P99）；新增独立开关 `enable_detailed_gyro_diagnostics`（默认关闭），按报告写入 `gyro-diagnostics-detailed.csv` 供短时实测排查。
- **仓库与构建清理**：移除已不再维护的旧版 C# 工程目录（可从 `v0.3.1` 历史标签查阅）；CI 打包改由 `betterjoy.exe --write-default-config` 直接生成默认配置，确保发布样例与程序默认值完全一致。

### v0.3.1（体感手柄兼容性与配置升级）

- **融合姿态作为推荐默认值**：新配置继续默认 `use_filtered_imu=true`，降低不同手柄及蓝牙上报节奏差异对体感连贯性的影响。
- **使用说明补充**：说明不同手柄/蓝牙报告节奏对原始模式的影响及推荐配置，见 [`rust/README.md`](rust/README.md#体感灵敏度死区与校准补充说明)。

### v0.3.0（体感与摇杆体验优化）

体感与物理摇杆：

- **体感鼠标修复**：修复原始 IMU 模式灵敏度少乘 `500` 导致移动过慢的问题；修正 X/Y 轴方向；原始与融合模式统一为「弧度 × 灵敏度」，单位明确为像素/弧度（`50..=2000`，默认 `1200/800`）；原始模式改为按实际报告间隔 `dt` 计算，角速度死区统一为 `0.04 rad/s`。
- **体感摇杆修复与单位统一**：修正 X 轴方向；原始与融合模式统一按弧度映射（后续在 v0.4.0 简化为直接角速度倍率 `gyro_stick_gain_x/y`）。
- **体感总开关与激活方式**：新增 `enable_gyro` 总开关（配置面板「启用体感」，默认开启）与 `gyro_hold_toggle`（默认按住激活，`false` 为按一下切换开关）；`active_gyro` 未配置时始终激活（仍受总开关控制）。
- **特殊按键默认未配置**：Capture、Home、重新居中、激活体感四个特殊按键默认全部未配置（`0`），映射菜单和重新指定对话框新增「未配置」选项，Home 未配置时显示「未配置」。
- **融合姿态优化**：每份 `0x30` 报告解析并依次积分全部 3 组 5 ms IMU 样本；融合模式改用局部坐标系四元数旋转向量求 yaw/pitch，替代欧拉角差，修复大倾角、侧握时的轴耦合与奇异；关闭「体感融合姿态」时跳过 AHRS 计算。
- **状态重置**：应用配置、切换原始/融合模式或修改灵敏度/映射/激活方式时重置体感鼠标、体感摇杆与激活状态基线，避免切换瞬间跳变。

物理摇杆与校准：

- **物理摇杆径向死区**：连接时读取手柄 SPI 出厂死区（`0x6086`/`0x6098`，异常回退 `200`）；新增 `stick_deadzone_left`、`stick_deadzone_right` 覆盖项（`0` 为自动，`1..=1000`）及配置面板「左/右摇杆死区(0自动)」。采用缩放径向死区：死区内严格归零到中心，死区外将剩余行程重新铺满到 ±1，边缘无跳变；死区只作用于物理摇杆，不削减体感偏移，并支持热更新已连接手柄。

### v0.2.0

- **软件更名**：软件名改为 **BetterJoyR**，版本号升级至 `v0.2.0`；窗口标题、托盘提示与菜单、帮助信息、配置文件头注释、安装程序与快捷方式同步更新。
- **实体手柄屏蔽改用 HidHide**：不再使用 HidGuardian/HidCerberus，安装包内置 HidHide 1.5.230 驱动（可选组件，默认勾选，仅安装时一次管理员授权）；默认关闭，开启后需重新插拔手柄生效。
- **HidHide 完全集成进 Rust 应用**：直接通过 `\\.\HidHide` 控制设备的官方 IOCTL 读写应用白名单、隐藏设备列表与全局开关，不再依赖 `HidHideCLI.exe` 或图形配置客户端；运行时无 UAC、无外部进程，退出或关闭屏蔽时自动清理本次添加项。
- **修复被动扫描自动连接**：识别蓝牙 Pro 手柄 HID 路径格式 `VID&0002057E_PID&2009`，处理 `DBT_DEVNODES_CHANGED` 设备通知，将节流期间的刷新请求改为合并补扫，并在开启「被动扫描」时立即扫描；先打开软件、再开启蓝牙手柄即可自动连接。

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

- **手柄接入**：Nintendo Switch Pro Controller 原生 HID 读写（独立读写句柄、无锁环形队列、后台扫描与热插拔通知）；解码按键、摇杆、电量与 IMU 数据。
- **虚拟 Xbox 360 手柄**：独立后台输出线程驱动 ViGEmBus Xbox 360 虚拟手柄，支持按键/摇杆映射、A/B 与 X/Y 交换、HD 震动频率与实体手柄震动回传。
- **DSU/Cemuhook 体感服务**：独立线程处理 UDP 查询、订阅与手柄/体感数据推送，可配合 Cemu 等模拟器使用。
- **体感输出与校准**：关闭 / 鼠标 / 左摇杆 / 右摇杆四种模式，支持原始/融合姿态切换、体感摇杆直接倍率映射、物理摇杆死区、虚拟 Xbox 最终输出死区补偿、手动 IMU 校准、重新居中/激活触发映射以及体感总开关与按住/切换激活方式。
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
- 开启方式：在配置面板打开「屏蔽原手柄」，或在 `betterjoy.toml` 中设置 `hide_physical_controller=true` 并点击「应用」，然后**重新插拔手柄**让 HidHide 过滤驱动生效；游戏将只看到虚拟 Xbox 360 手柄。
- 程序退出或关闭屏蔽时会自动移除本次添加的设备隐藏项与自身白名单；卸载本程序不会卸载 HidHide 驱动（共享驱动，其他软件可能仍在使用）。
- 屏蔽逻辑已完全集成在 Rust 应用内：通过 HidHide 官方 `\\.\HidHide` 控制设备的 IOCTL 接口直接读写白名单与隐藏列表，无需调用 `HidHideCLI.exe`，也不依赖图形客户端。

## 快速开始

1. 下载并安装/解压最新版本。
2. 将 Pro Controller 通过 USB 或蓝牙连接到电脑。
3. 运行 `betterjoy.exe`。程序默认读取同目录的 `betterjoy.toml`，文件不存在时使用默认配置。
4. 在右侧配置面板中调整设置，点击「应用」保存并生效。
5. 在游戏或模拟器中选择虚拟 Xbox 手柄，或连接 DSU/Cemuhook 服务。

也可以从命令行指定配置或监听地址：

```powershell
.\betterjoy.exe
.\betterjoy.exe '127.0.0.1:26760'
.\betterjoy.exe --config .\betterjoy.toml
.\betterjoy.exe --write-default-config .\betterjoy.toml
.\betterjoy.exe --help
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
| `gyro_mouse_sensitivity_x/y` | 体感鼠标灵敏度（像素/弧度，默认 `1200/800`，范围 `50..=2000`） |
| `gyro_stick_gain_x/y`、`gyro_stick_reduction` | 体感摇杆角速度倍率（默认 `0.2/0.05`，范围 `-5..=5`，负值反转）与实体摇杆缩减系数（默认 `1.5`，范围 `0.1..=10`） |
| `stick_deadzone_left`、`stick_deadzone_right` | 物理摇杆径向死区覆盖（原始 12 位坐标，`0` 自动使用手柄出厂值，缺省回退 `200`，最大 `1000`） |
| `output_deadzone_left`、`output_deadzone_right` | 虚拟 Xbox 最终输出径向死区补偿半径（默认 `0` 关闭，范围 `0..=0.8`，按游戏配置方案保存） |
| `use_filtered_imu`、`ahrs_beta` | 融合姿态开关（默认 `true`）与 AHRS 参数（默认 `0.05`）；关闭时原始摇杆取最新一组已校准角速度，原始鼠标与 DSU 取三组均值 |
| `hide_physical_controller` | 通过 HidHide 自动屏蔽实体手柄（默认 `false`；安装包内置 HidHide 驱动，运行时无需 UAC） |
| `home_led_on`、`use_incremental_lights` | Pro 手柄 LED 设置 |
| `auto_power_off`、`power_off_inactivity`、`home_long_power_off` | 自动关机策略 |
| `capture`、`home`、`reset_mouse`、`active_gyro` | 四个特殊按键映射，默认全部未配置（`0`）；取值：未配置、`key_<VK>`、`mse_<0..5>`、`joy_<0..31>` |
| `gyro_hold_toggle` | 激活体感方式：`true` 按住激活（默认，同原版 `GyroHoldToggle`），`false` 按一下切换开关 |
| `enable_diagnostics`、`enable_detailed_gyro_diagnostics`、`show_log`、`diagnostics_interval_ms` | 周期诊断日志（含分阶段延迟统计）、高详细度体感 CSV、主界面日志框与诊断间隔 |

体感与死区说明：

- **体感摇杆映射**：每份新报告按 `角速度（rad/s）× 对应轴倍率` 计算偏移，报告之间保持偏移，30 ms 无新报告则归零；实体摇杆输入先除以缩减系数再与体感偏移相加并限幅。旧键 `gyro_stick_sensitivity_x/y` 读取时除以 `200`，保存时写入新键 `gyro_stick_gain_x/y`。
- **物理摇杆死区**：连接时从手柄 SPI 读取出厂径向死区（`0x6086`/`0x6098`，异常时回退 `200`）；`stick_deadzone_left/right` 可手动覆盖（`0` 为自动）。死区内严格归零到中心，死区外将剩余行程重新铺满到 ±1，边缘无跳变；死区只作用于物理摇杆，不削减体感偏移。
- **最终输出死区补偿**：如果 FPS 等游戏大幅转动正常、轻微转动却没有反应，可按游戏摇杆径向死区半径设置 `output_deadzone_left/right`（例如 `0.20`）。补偿发生在物理摇杆与体感合成之后，仅作用于虚拟 Xbox 输出副本：`m <= 0.01` 归零，`0.01 < m < 1` 映射为 `d + (1 - d) × m` 并保持方向，`m >= 1` 保持不变。FPS 调参示例见 [`rust/README.md`](rust/README.md#fps-微调示例)。

配置方案保存在配置文件旁的 `betterjoy-profiles/` 目录；手动校准结果按手柄 MAC 保存到 `imu-calibration.csv`。完整配置说明与故障排查见 [`rust/README.md`](rust/README.md)。

## 构建

需要 Windows x64、稳定版 Rust 工具链（`x86_64-pc-windows-msvc`）、Visual Studio C++ 生成工具（MSVC 链接器）以及 Windows SDK（`build.rs` 使用 `rc.exe` 嵌入图标与位图资源）。

```powershell
cd rust
cargo fmt --all -- --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --all-targets --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

生成的可执行文件位于 `rust/target/x86_64-pc-windows-msvc/release/betterjoy.exe`。

## 项目结构

```text
rust/            Rust 实现：HID、XInput 输出、DSU、体感、并发后台线程、配置、Win32 主界面
  src/
  Icons/         应用图标与界面位图资源
  build.rs       嵌入图标与位图资源
  README.md      详细功能、配置与调参手册
installer/       Inno Setup 安装脚本、简体中文语言文件与可选 HidHide 驱动
docs/images/     README 使用的实际运行截图
.github/         GitHub Actions 工作流
```

旧版 C# 工程目录已在 v0.4.0 清理，如需查阅上游参考请切换至 [`v0.3.1` 历史树](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/tree/v0.3.1/BetterJoyForCemu)。

## CI 与发布

`.github/workflows/rust.yml` 在推送 `rust-rewrite` 分支、推送 `v*` 标签、Pull Request 或手动触发时运行：

- 执行 `cargo fmt --all -- --check`、Clippy（`-D warnings`）、全部测试与 release 构建；
- 调用 `betterjoy.exe --write-default-config` 生成默认配置，并打包 Windows x64 ZIP（`betterjoy.exe`、`betterjoy.toml`、`README.md`、`LICENSE`）；
- 使用 Inno Setup 编译安装程序，并执行安装、升级保留配置、卸载冒烟测试；
- 上传单文件 EXE、ZIP 包与安装程序三个 artifact；
- 推送 `v*` 标签时，自动使用 `RELEASE.md` 将上述构建成品发布到 GitHub Releases。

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
