# BetterJoy Rust 重写

这是 `laixiaoyu-v/BetterJoy-v7.1-zh-personal` 的 Rust 重写工作区。目标平台为 Windows，目标功能包括 Joy-Con / Pro / SNES 手柄 HID 接入、XInput / DS4 虚拟手柄、DSU 体感服务、陀螺仪映射和中文界面。

## 当前进度

当前目录是第一阶段的可移植核心，不是完整替代品：

- 规范化手柄与 IMU 状态类型。
- Madgwick IMU 姿态滤波器。
- DSU/Cemuhook UDP 包编解码、CRC-32 校验、版本协商和端口查询响应。
- 一个可运行的 UDP 版本协商服务；当前还没有硬件后端，因此不会报告真实手柄或推送体感数据。

后续实现顺序：Windows HID 枚举与 Joy-Con 报告解析 → XInput/DS4 虚拟输出 → DSU 实时数据订阅 → 配置/按键映射 → 中文 GUI。硬件部分需要选定并验证 Rust HID 与 ViGEm 接口，再将设备轮询和输出后端接到 `ControllerState`。

## 构建与运行

需要安装 Rust stable 工具链：

```powershell
cargo test
cargo run -- 127.0.0.1:26760
```

监听地址可以作为第一个参数传入。默认端口为 Cemuhook 常用端口 `26760`。

原项目为 BetterJoy v7.1 中文个人修改版，源代码采用 MIT 许可；请同时遵守原仓库的 `LICENSE` 和第三方依赖许可。
