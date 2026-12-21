# BetterJoy Rust 重写

这是 BetterJoy v7.1 中文个人修改版的 Rust 重写工作区，目标平台为 Windows x64。目标功能包括 Joy-Con / Pro / SNES 手柄 HID 接入、XInput / DS4 虚拟手柄、DSU 体感服务、陀螺仪映射和中文界面。

## 当前进度

Rust 核心原型已包含：

- Nintendo Switch 手柄 HID 枚举、基础初始化和标准输入报告读取。
- Joy-Con / Pro 按键、摇杆、电量和 IMU 基础解码。
- DSU/Cemuhook UDP 包编解码、查询、订阅和数据推送。
- ViGEmBus Xbox 360 虚拟手柄输出与基础按键/摇杆映射。
- 运行时诊断日志和 Windows x64 CI 构建。

目前仍未完成真实手柄与游戏端验收；摇杆/IMU 校准、左右 Joy-Con 合并、震动、DS4、设置迁移和 GUI 仍在后续计划中。原项目采用 MIT 许可；请同时遵守仓库 `LICENSE` 和第三方依赖许可。

## Windows x64 硬件试用

需要 Windows x64。Xbox 虚拟手柄输出需要安装 ViGEmBus；DSU 服务可在没有 ViGEmBus 时启动，但 Xbox 输出会报错并定时重试。通过最新成功的 **Rust CI** 运行下载 `betterjoy-rust-windows-x64` artifact，其中包含 `betterjoy.exe`。

在 PowerShell 中切换到解压目录后启动：

```powershell
$exe = Join-Path (Get-Location) 'betterjoy.exe'
& $exe
```

可用第一个参数覆盖 DSU 监听地址，默认是 `127.0.0.1:26760`：

```powershell
& $exe '127.0.0.1:26760'
```

连接一个 Pro Controller 或单个 Joy-Con 后，控制台每两秒输出诊断信息，包括 HID 报告 ID、有效/无效报告数、按键位图、归一化摇杆值和电量。`report_id=Some(48)` 表示标准 `0x30` 报告。

### 首轮检查

1. 确认控制台报告检测到手柄，并出现创建虚拟 Xbox 360 手柄的消息。
2. 打开 Windows“设置 USB 游戏控制器”，检查虚拟手柄按键和摇杆是否随实体手柄变化。
3. 确认有效报告计数持续增加，按键、摇杆和电量读数会响应操作。
4. 如使用 DSU 客户端，订阅 `127.0.0.1:26760`，检查按键、摇杆和体感数据。
5. 拔下并重新连接手柄，记录虚拟设备是否正常移除和重建。

反馈问题时请提供手柄型号、USB/蓝牙连接方式、相关控制台诊断行和通过/失败的检查项；不要附带与问题无关的个人网络信息。
