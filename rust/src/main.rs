use std::net::UdpSocket;
use std::time::Duration;

use betterjoy::dsu;

fn main() -> std::io::Result<()> {
    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:26760".to_owned());
    let socket = UdpSocket::bind(&address)?;
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;
    println!("BetterJoy Rust core: DSU listener on {address} (no HID backend yet)");
    let server_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();

    let mut buffer = [0u8; 1024];
    loop {
        match socket.recv_from(&mut buffer) {
            Ok((length, peer)) => {
                let request = match dsu::decode(&buffer[..length]) {
                    Ok(packet) => packet,
                    Err(_) => continue,
                };
                for bytes in dsu::respond(&request, server_id, &[]) {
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
    }
}
