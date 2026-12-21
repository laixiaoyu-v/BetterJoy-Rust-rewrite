use std::collections::HashMap;
use std::net::UdpSocket;
use std::thread;
use std::time::{Duration, Instant};

use betterjoy::dsu::{self, Subscription};
use betterjoy::hid::ControllerManager;
use betterjoy::xoutput::XboxOutput;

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
    let mut subscriptions: HashMap<std::net::SocketAddr, Subscription> = HashMap::new();
    let mut xbox_output = XboxOutput::default();
    let mut last_diagnostics = Instant::now();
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
        let controllers = manager.controllers();
        for message in xbox_output.update(&controllers) {
            println!("{message}");
        }
        if last_diagnostics.elapsed() >= Duration::from_secs(2) {
            for (controller, diagnostics) in controllers.iter().zip(manager.diagnostics()) {
                println!(
                    "诊断 slot={} connected={} reports={} invalid={} report_id={:?} buttons=0x{:05X} sticks={:?} battery={}/4",
                    controller.slot,
                    controller.state.connected,
                    diagnostics.reports_received,
                    diagnostics.invalid_reports,
                    diagnostics.last_report_id,
                    controller.state.buttons,
                    controller.state.sticks,
                    controller.state.battery,
                );
            }
            last_diagnostics = Instant::now();
        }

        match socket.recv_from(&mut buffer) {
            Ok((length, peer)) => {
                let request = match dsu::decode(&buffer[..length]) {
                    Ok(packet) => packet,
                    Err(_) => continue,
                };
                if request.message_type == dsu::PAD_DATA_REQUEST {
                    let subscription = subscriptions.entry(peer).or_default();
                    if !subscription.update(&request.payload) {
                        subscriptions.remove(&peer);
                    }
                }
                for bytes in dsu::respond(&request, server_id, &controllers) {
                    let _ = socket.send_to(&bytes, peer);
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                // Keep the loop moving so active DSU subscriptions receive
                // reports even when no new request arrives this tick.
            }
            Err(error) => return Err(error),
        }

        subscriptions
            .retain(|_, subscription| subscription.last_seen.elapsed() < Duration::from_secs(5));
        for (peer, subscription) in &subscriptions {
            for controller in controllers.iter().filter(|pad| subscription.wants(pad)) {
                let counter = (controller.state.motion_timestamp_us / 5_000) as u32;
                let request = dsu::Packet {
                    protocol_version: dsu::MAX_PROTOCOL_VERSION,
                    client_id: 0,
                    message_type: dsu::PAD_DATA_REQUEST,
                    payload: Vec::new(),
                };
                let bytes = dsu::pad_data_response(&request, server_id, controller, counter);
                let _ = socket.send_to(&bytes, peer);
            }
        }
        thread::yield_now();
    }
}
