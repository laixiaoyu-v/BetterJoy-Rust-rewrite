# BetterJoyR 0.4.0 使用手册

[项目主页](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite) · [下载](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases/latest)

## 首次连接

1. 在 Windows x64 上安装 [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)，通过系统蓝牙配对 Switch Pro。仅使用 DSU 时可关闭虚拟 Xbox 输出。
2. 安装到可写目录，或将 ZIP 完整解压。运行 `betterjoy.exe`，等待出现「已连接 Switch Pro 手柄」和创建虚拟 Xbox 360 手柄的日志。未发现时点击「添加手柄」。
3. 平放手柄，点击校准，按提示保持静止直到完成。校准结果按设备保存在 `imu-calibration.csv`。更换手柄后单独校准。
4. 展开配置面板，修改后点击「应用」。需要按游戏切换时，新建并命名方案。`betterjoy-profiles/active-profile.txt` 记录活动方案，`profile_*.toml` 存放方案值。迁移时退出程序并一起复制配置、方案目录和校准文件。升级安装保留已有配置；解压 ZIP 时请跳过已有的 `betterjoy.toml`。

## FPS 微调示例

选「右摇杆」并将「激活体感」绑定到 ZL，开启「按住激活体感」。以下为一组试用参数，适合从游戏右摇杆径向死区为 20% 的情况开始调整：

```ini
enable_gyro=true
gyro_output_mode=joy_right
active_gyro=joy_12
gyro_hold_toggle=true
use_filtered_imu=false
gyro_stick_gain_x=1.2
gyro_stick_gain_y=1.2
gyro_stick_reduction=1
output_deadzone_right=0.2
```

先将补偿设为 0，在训练场缓慢转动手柄。若小动作没有响应，按游戏死区设置提高补偿，每次可微调 0.01。起步突然跳动时降低补偿；静止也会移动时先检查校准与实体摇杆漂移。最后调 X/Y 倍率控制转向速度。游戏采用轴向死区、加速度或另有输入转换时，数值未必与游戏设置一一对应。

原始模式用最新一组已校准角速度直接驱动摇杆，无额外角速度死区或平滑。默认融合模式用每份报告的三组 IMU 样本更新姿态，再将局部四元数增量除以报告间隔。原始体感鼠标使用三组均值和实际时间间隔；鼠标灵敏度与摇杆倍率独立。

## 常见问题

- **游戏识别两只手柄**：检查 Steam Input 等重复映射。需要隐藏实体设备时安装 HidHide，开启「屏蔽原手柄」并重新连接。
- **模拟器收不到体感**：开启 DSU，确认客户端和服务端地址一致、UDP 端口未被占用。同机默认使用 `127.0.0.1:26760`。
- **设置无法保存**：确认所在目录可写，检查当前选择的方案。可用 `--config` 指向用户有写入权限的位置。
- **支持范围**：以 Switch Pro 标准报告为目标。第三方兼容手柄的 IMU、震动和灯光可能有差异；不提供 Joy-Con 合并或虚拟 DS4 输出。

## 命令行与配置文件

默认读取程序同目录的 `betterjoy.toml`，也可以显式指定：

```powershell
.\betterjoy.exe
.\betterjoy.exe '127.0.0.1:26760'
.\betterjoy.exe --config .\betterjoy.toml
.\betterjoy.exe --write-default-config .\betterjoy.toml
.\betterjoy.exe --help
```

命令行中的 `IP:端口` 优先于配置文件中的 `dsu_listen_address`。配置文件采用 UTF-8 `key=value` 文本（不是分段 TOML 语法）：空行、`#` 注释、未知键以及不含 `=` 的行会被忽略；缺失的键使用默认值；重复键以最后一个合法值为准；已知键的值不合法时启动会报告错误。使用 `--write-default-config` 可生成带全部键说明与默认值的模板（文件已存在时不会覆盖）。

布尔配置项接受 `true`/`false`，也接受 `1`/`0`、`yes`/`no`、`on`/`off`（忽略大小写）。浮点配置项不接受 `NaN`/无穷大；越界值会被拒绝。各键说明如下。

### DSU 与诊断

设备发现和初始化在后台按需执行。每只手柄用 `hidapi` 的 Windows 原生 `OVERLAPPED` 读取和 32 帧无锁环形队列；独立写句柄试写失败时回退到单句柄。输入线程收到报告立即唤醒，空闲时延长等待。Xbox 输出线程只合并按键和连接状态相同的连续帧，队列饱和时等待空位。DSU 使用独立线程和最新状态快照，诊断写盘使用有界队列，过载时跳过诊断记录并提示。

开启周期诊断后，`gyro-diagnostics.csv` 的 `latency_us` 列按槽位列出输入排队、解析映射、输出排队、Xbox 提交和 HID→Xbox 合计耗时（微秒）的平均值、P95 和 P99。每周期最多统计前 16384 个有新输入且成功提交的样本，合并帧以最后一份报告计。计时从主机读取返回到 ViGEm 提交成功，包含输出线程调度和同批前序槽位处理时间；不包含无线传输、游戏轮询和显示耗时。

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
| `gyro_stick_gain_x` | `0.2` | 体感摇杆水平倍率，范围 `-5..=5`，负值反转方向。 |
| `gyro_stick_gain_y` | `0.05` | 体感摇杆垂直倍率，范围 `-5..=5`，负值反转方向。 |
| `gyro_stick_reduction` | `1.5` | 体感摇杆激活时物理摇杆行程缩减系数（原版 `GyroStickReduction`，配置面板「摇杆缩减系数」），范围 `0.1..=10.0`；`1` 不缩减，数值越大物理摇杆在当前输出上的占比越小。 |
| `stick_deadzone_left` | `0` | 左摇杆物理径向死区覆盖值（原始 12 位坐标，配置面板「左摇杆死区(0自动)」），范围 `0..=1000`；`0` 表示自动使用手柄出厂死区（读取失败时回退 `200`）。死区只作用于物理摇杆，不削减体感偏移。 |
| `stick_deadzone_right` | `0` | 右摇杆物理径向死区覆盖值，格式与范围同 `stick_deadzone_left`（配置面板「右摇杆死区(0自动)」）。修改后对已连接手柄立即生效。 |
| `output_deadzone_left` | `0` | 虚拟 Xbox 左摇杆最终输出径向死区补偿半径，范围 `0..=0.8`，`0` 关闭（配置面板「左摇杆输出死区补偿」）。 |
| `output_deadzone_right` | `0` | 虚拟 Xbox 右摇杆最终输出径向死区补偿半径，范围 `0..=0.8`，`0` 关闭（配置面板「右摇杆输出死区补偿」）。按游戏右摇杆死区半径填写，例如 `0.20`；按配置方案保存，便于为不同游戏分别设置。 |
| `use_filtered_imu` | `true` | 是否使用 Madgwick 融合姿态。`true` 时逐样本积分 3 组 IMU 样本，由相邻局部姿态计算 yaw/pitch 角速度；`false` 时使用原始角速度。 |
| `ahrs_beta` | `0.05` | Madgwick AHRS 的 beta 参数（原版 `AHRS_beta`，配置面板「AHRS beta」），范围 `0..=10`；越大加速度计校正越强，姿态收敛更快但更容易受加速度噪声影响。 |

#### 体感灵敏度、死区与校准补充说明

- **摇杆映射**：每份新报告按 `角速度（rad/s）× 对应轴倍率` 计算偏移。报告之间保持偏移，30 ms 无新报告则将偏移归零。实体摇杆输入先除以缩减系数，再和体感偏移相加并限幅。旧键 `gyro_stick_sensitivity_x/y` 读取时除以 200，保存时写入新键。
- **最终输出死区补偿**：`output_deadzone_left/right` 只作用于虚拟 Xbox 手柄的最终摇杆值，在物理摇杆死区和体感偏移合成之后执行，不改变 DSU、界面显示或内部状态。值为对应游戏摇杆的径向死区半径；补偿开启时，合成向量的模长 `m` 在 `0.01 < m < 1` 时映射为 `d + (1 - d) × m`，方向不变，`m >= 1` 保持不变，`m <= 0.01` 视为中心，避免静止噪声被推出死区。`d=0` 完全保持原输出。该补偿仅按当前配置方案生效，可按游戏分别设置。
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
- 程序运行时会把自身加入 HidHide 应用白名单，并在手柄连接时把设备实例路径加入隐藏列表；卸载本程序不会卸载 HidHide 驱动。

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
