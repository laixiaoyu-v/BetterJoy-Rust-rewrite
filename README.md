# BetterJoyR · v0.4.0

在 Windows x64 上使用 Nintendo Switch Pro 手柄，把体感转换成右摇杆、左摇杆或鼠标移动。游戏可以通过虚拟 Xbox 360 手柄接收按键和摇杆输入，模拟器也可以通过 DSU/Cemuhook 读取体感。

[下载最新版](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/releases/latest) · [使用手册与完整配置](rust/README.md) · [更新说明](RELEASE.md) · [构建记录](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/actions/workflows/rust.yml)

## 快速开始

1. 虚拟 Xbox 输出需要 [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)。安装 `betterjoy-rust-windows-x64-setup.exe` 或解压便携 ZIP 到可写目录。已有配置时，升级安装请选择原目录。
2. 在 Windows 中连接 Switch Pro，启动 `betterjoy.exe`。看到虚拟 Xbox 手柄创建成功后，将手柄平放，按提示完成体感校准。
3. 展开「体感输出」，选择目标和激活键，点击「应用」。如游戏同时识别实体和虚拟手柄，可安装可选组件 HidHide，开启「屏蔽原手柄」后重新连接。

![BetterJoyR 主窗口](docs/images/acrylic-light.png)

## 用体感微调准星

如果大幅转动正常、轻微转动却没有反应，先检查游戏的摇杆死区。以游戏右摇杆径向死区 20% 为例，可将「右摇杆输出死区补偿」设为 `0.20`。实体摇杆与体感合成后，程序把幅度 `0.05` 映射到 `0.24`，方向不变。游戏若按同一半径线性重映射，就会得到原来的 `0.05`。

- 左右补偿独立，默认均为 `0`。只影响虚拟 Xbox 输出，物理摇杆死区仍可保持自动。
- 原始模式直接使用最新角速度；默认融合模式结合三组采样估计姿态。X/Y 倍率控制转向速度，可用负值反转方向。
- 支持按住或切换激活。不同游戏可保存不同方案。详见[调参与故障排查](rust/README.md#fps-微调示例)。

## 开发与构建

使用 Rust stable、Visual Studio C++ 构建工具和 Windows SDK。在仓库根目录运行：

```powershell
cd rust
rustup target add x86_64-pc-windows-msvc
cargo fmt --all -- --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --all-targets --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

输出在 `rust/target/x86_64-pc-windows-msvc/release/betterjoy.exe`。`hid.rs` 负责设备读写和报告解析，`mouse.rs` 负责体感映射，`workers.rs` 分离 Xbox、DSU 和日志任务，`xoutput.rs` 负责最终补偿与 Xbox 转换。`config.rs` 定义配置及默认模板，`main_window.rs` 提供中文 Win32 界面。

[GitHub Actions](.github/workflows/rust.yml) 生成默认配置、ZIP 和 Inno Setup 安装程序，验证安装、升级保留配置和卸载。版本标签触发 Release 发布。旧版 C# 工程可从 [v0.3.1 历史树](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/tree/v0.3.1/BetterJoyForCemu) 查阅。

基于 [Davidobot/BetterJoy](https://github.com/Davidobot/BetterJoy) v7.1 中文个人修改版的独立 Rust 重写，非官方发行。遵循 [MIT 许可证](LICENSE)。[HidHide 许可](installer/vendor/HidHide-LICENSE.txt)。
