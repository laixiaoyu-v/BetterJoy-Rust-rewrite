use std::net::UdpSocket;
use std::thread;
use std::time::{Duration, Instant};

use betterjoy::dsu;
use betterjoy::hid::ControllerManager;

fn main() -> std::io::Result<()> {
    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:26760".to_owned());
    let socket = UdpSocket::bind(&address)?;
    socket.set_read_timeout(Some(Duration::from_millis(5)))?;
    let server_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    let mut manager = ControllerManager::new()
        .map_err(|error| std::io::Error::other(format!("HID 初始化失败：{error}")))?;
    println!("BetterJoy Rust x64 核心已启动，DSU 监听 {address}");
    for message in manager
        .refresh()
        .map_err(|error| std::io::Error::other(format!("HID 枚举失败：{error}")))?
    {
        println!("{message}");
    }

    let mut buffer = [0u8; 1024];
    let mut last_scan = Instant::now();
    loop {
        if last_scan.elapsed() >= Duration::from_secs(2) {
            match manager.refresh() {
                Ok(messages) => messages.iter().for_each(|message| println!("{message}")),
                Err(error) => eprintln!("HID 枚举失败：{error}"),
            }
            last_scan = Instant::now();
        }
        for message in manager.poll(Duration::from_millis(1)) {
            eprintln!("{message}");
        }

        match socket.recv_from(&mut buffer) {
            Ok((length, peer)) => {
                let request = match dsu::decode(&buffer[..length]) {
                    Ok(packet) => packet,
                    Err(_) => continue,
                };
                for bytes in dsu::respond(&request, server_id, &manager.controllers()) {
                    let _ = socket.send_to(&bytes, peer);
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue
            }
            Err(error) => return Err(error),
        }
        thread::yield_now();
    }
}
