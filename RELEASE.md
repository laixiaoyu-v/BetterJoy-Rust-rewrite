## BetterJoyR v0.4.0 · Windows x64

- **精细瞄准**：新增左右摇杆独立输出死区补偿。实体摇杆与体感合成后再补偿，默认关闭，可按游戏分别保存。
- **体感响应**：摇杆按角速度直接映射。原始模式取最新样本，融合模式使用全部三组样本。旧摇杆灵敏度读取时除以 200，保存时改用 `gyro_stick_gain_x` 和 `gyro_stick_gain_y`。
- **输入与反馈**：后台扫描设备，分离 HID 读写，保留单句柄回退。虚拟 Xbox、DSU 和诊断写盘各自运行。周期诊断增加分阶段延迟统计。
- **升级**：退出旧版后运行 `betterjoy-rust-windows-x64-setup.exe`，选择原目录以保留配置。便携版请下载 ZIP，解压时保留个人配置。已有驱动和配置的用户也可单独更新 `betterjoy.exe`。

虚拟 Xbox 输出需要另装 [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases/latest)。安装包提供可选 HidHide。详见[使用手册与 FPS 调参示例](https://github.com/laixiaoyu-v/BetterJoy-Rust-rewrite/blob/v0.4.0/rust/README.md)。
