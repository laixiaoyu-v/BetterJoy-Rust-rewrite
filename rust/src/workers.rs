//! Background services used by the input runtime. No HID or ViGEm handle is
//! accessed from more than one thread.
use crate::workers_csv::{append_detailed_gyro_diagnostic_row, append_gyro_diagnostic_row};
use arrayvec::ArrayVec;
use betterjoy::hid::ControllerDiagnostics;
use betterjoy::xoutput::apply_output_deadzone;
use betterjoy::{
    config::Config,
    controller::ControllerInfo,
    dsu::{self, Subscription},
    hid::ControllerManager,
    main_window::UiUpdate,
    xoutput::XboxOutput,
};
use crossbeam_queue::ArrayQueue;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, SyncSender},
    Arc,
};
use std::{
    collections::HashMap,
    net::UdpSocket,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

type Pads = ArrayVec<ControllerInfo, 4>;

fn log(ui: &Option<Sender<UiUpdate>>, message: String) {
    if let Some(ui) = ui {
        let _ = ui.send(UiUpdate::Log(message));
    } else {
        eprintln!("{message}");
    }
}

pub struct DsuWorker {
    latest: Arc<ArrayQueue<Pads>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl DsuWorker {
    pub fn start(address: &str, ui: Option<Sender<UiUpdate>>) -> std::io::Result<Self> {
        let socket = UdpSocket::bind(address)?;
        Self::from_socket(socket, ui)
    }

    fn from_socket(socket: UdpSocket, ui: Option<Sender<UiUpdate>>) -> std::io::Result<Self> {
        socket.set_nonblocking(true)?;
        let latest = Arc::new(ArrayQueue::<Pads>::new(1));
        let stop = Arc::new(AtomicBool::new(false));
        let incoming = latest.clone();
        let stopping = stop.clone();
        let worker = thread::Builder::new()
            .name("betterjoy-dsu".into())
            .spawn(move || {
                let server_id = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_nanos();
                let mut subscriptions = HashMap::<std::net::SocketAddr, Subscription>::new();
                let mut pads = Pads::new();
                let mut buffer = [0u8; 1024];
                let mut last_push = Instant::now();
                while !stopping.load(Ordering::Acquire) {
                    if let Some(snapshot) = incoming.pop() {
                        pads = snapshot;
                    }
                    for _ in 0..32 {
                        match socket.recv_from(&mut buffer) {
                            Ok((len, peer)) => {
                                let Ok(request) = dsu::decode(&buffer[..len]) else {
                                    continue;
                                };
                                if request.message_type == dsu::PAD_DATA_REQUEST
                                    && !subscriptions
                                        .entry(peer)
                                        .or_default()
                                        .update(&request.payload)
                                {
                                    subscriptions.remove(&peer);
                                }
                                for bytes in dsu::respond(&request, server_id, &pads) {
                                    let _ = socket.send_to(&bytes, peer);
                                }
                            }
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                ) =>
                            {
                                break
                            }
                            Err(e) => {
                                log(&ui, format!("DSU 接收失败：{e}"));
                                break;
                            }
                        }
                    }
                    if last_push.elapsed() >= Duration::from_millis(5) {
                        subscriptions
                            .retain(|_, sub| sub.last_seen.elapsed() < Duration::from_secs(5));
                        let request = dsu::Packet {
                            protocol_version: dsu::MAX_PROTOCOL_VERSION,
                            client_id: 0,
                            message_type: dsu::PAD_DATA_REQUEST,
                            payload: Vec::new(),
                        };
                        for (peer, sub) in &subscriptions {
                            for pad in pads.iter().filter(|p| sub.wants(p)) {
                                let counter = (pad.state.motion_timestamp_us / 5_000) as u32;
                                let bytes =
                                    dsu::pad_data_response(&request, server_id, pad, counter);
                                let _ = socket.send_to(&bytes, peer);
                            }
                        }
                        last_push = Instant::now();
                    }
                    thread::park_timeout(Duration::from_millis(if subscriptions.is_empty() {
                        4
                    } else {
                        1
                    }));
                }
            })?;
        Ok(Self {
            latest,
            stop,
            worker: Some(worker),
        })
    }

    pub fn publish(&self, pads: &[ControllerInfo]) {
        self.latest.force_push(pads.iter().cloned().collect());
    }
}

impl Drop for DsuWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

struct OutputFrame {
    pads: Pads,
    swaps: (bool, bool),
    times: [Option<(Instant, Instant)>; 4],
    mapped: Instant,
}

impl OutputFrame {
    fn same_buttons(&self, newer: &Self) -> bool {
        self.swaps == newer.swaps
            && self.pads.len() == newer.pads.len()
            && self.pads.iter().zip(&newer.pads).all(|(a, b)| {
                a.slot == b.slot
                    && a.mac == b.mac
                    && a.state.connected == b.state.connected
                    && a.state.buttons == b.state.buttons
            })
    }
}

type Feedback = (u8, [u8; 6], u8);
pub struct OutputWorker {
    input: Option<SyncSender<OutputFrame>>,
    worker: Option<thread::JoinHandle<()>>,
    feedback: Receiver<Feedback>,
    previous: Pads,
    swaps: (bool, bool),
}

fn drain_latest(
    mut frame: OutputFrame,
    rx: &Receiver<OutputFrame>,
) -> (OutputFrame, Option<OutputFrame>) {
    // A button transition, disconnect or mapping change is a submission boundary.
    for _ in 0..31 {
        let Ok(next) = rx.try_recv() else { break };
        if !frame.same_buttons(&next) {
            return (frame, Some(next));
        }
        frame = next;
    }
    (frame, None)
}

impl OutputWorker {
    pub fn start(
        wake: SyncSender<()>,
        diagnostics: LogSender,
        ui: Option<Sender<UiUpdate>>,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<OutputFrame>(32);
        let (rumble, feedback) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("betterjoy-xbox".into())
            .spawn(move || {
                let mut output = XboxOutput::default();
                let mut current = Pads::new();
                let mut pending = None;
                loop {
                    let wait = if current.is_empty() { 100 } else { 2 };
                    let frame = match pending
                        .take()
                        .map_or_else(|| rx.recv_timeout(Duration::from_millis(wait)), Ok)
                    {
                        Ok(frame) => {
                            let (mut frame, next) = drain_latest(frame, &rx);
                            pending = next;
                            output.set_button_swaps(frame.swaps.0, frame.swaps.1);
                            current = std::mem::take(&mut frame.pads);
                            Some(frame)
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    let started = Instant::now();
                    for message in output.update(&current) {
                        log(&ui, message);
                    }
                    if let Some(frame) = frame {
                        for (slot, submitted) in output.submissions() {
                            if let Some((received, dequeued)) = frame.times[slot as usize] {
                                let us =
                                    |a: Instant, b: Instant| b.duration_since(a).as_micros() as u64;
                                diagnostics.send(Record::Latency(
                                    slot,
                                    [
                                        us(received, dequeued),
                                        us(dequeued, frame.mapped),
                                        us(frame.mapped, started),
                                        us(started, submitted),
                                        us(received, submitted),
                                    ],
                                ));
                            }
                        }
                    }
                    for (slot, level) in output.take_rumble() {
                        if let Some(pad) = current.iter().find(|p| p.slot == slot) {
                            let _ = rumble.send((slot, pad.mac, level));
                            let _ = wake.try_send(());
                        }
                    }
                }
            })?;
        Ok(Self {
            input: Some(tx),
            worker: Some(worker),
            feedback,
            previous: Pads::new(),
            swaps: (false, false),
        })
    }

    pub fn update(
        &mut self,
        pads: &[ControllerInfo],
        config: &Config,
        manager: &mut ControllerManager,
    ) -> std::io::Result<()> {
        let visible = if config.enable_xbox_output { pads } else { &[] };
        let swaps = (config.swap_ab, config.swap_xy);
        let deadzones = [config.output_deadzone_left, config.output_deadzone_right];
        let mut current: Pads = visible.iter().cloned().collect();
        for pad in &mut current {
            apply_output_deadzone(&mut pad.state.sticks, deadzones);
        }
        if self.previous.as_slice() != current.as_slice() || self.swaps != swaps {
            let mut times = [None; 4];
            if config.enable_diagnostics {
                for pad in visible {
                    times[pad.slot as usize] = manager.input_times(pad.slot);
                }
            }
            // Backpressure only at saturation; never overwrite a press or release.
            self.input
                .as_ref()
                .unwrap()
                .send(OutputFrame {
                    pads: current.clone(),
                    swaps,
                    times,
                    mapped: Instant::now(),
                })
                .map_err(|_| std::io::Error::other("Xbox 输出线程已退出"))?;
            self.previous = current;
            self.swaps = swaps;
        }
        for (slot, mac, level) in self.feedback.try_iter() {
            if config.enable_rumble && visible.iter().any(|pad| pad.slot == slot && pad.mac == mac)
            {
                manager.set_rumble(slot, level);
            }
        }
        Ok(())
    }
}

impl Drop for OutputWorker {
    fn drop(&mut self) {
        self.input.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub enum Record {
    Reset(bool),
    Latency(u8, [u64; 5]),
    Summary(
        u128,
        &'static str,
        bool,
        ControllerInfo,
        ControllerDiagnostics,
        String,
    ),
    Detail(
        u128,
        &'static str,
        bool,
        ControllerInfo,
        ControllerDiagnostics,
        [[f32; 2]; 2],
        [f32; 4],
    ),
}

#[derive(Clone)]
pub struct LogSender {
    tx: SyncSender<Record>,
    dropped: Arc<AtomicU64>,
}
impl LogSender {
    pub fn send(&self, event: Record) {
        if self.tx.try_send(event).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub struct LogWorker {
    pub sender: Option<LogSender>,
    worker: Option<thread::JoinHandle<()>>,
}

fn summary(samples: &mut [[u64; 5]]) -> String {
    let n = samples.len();
    if n == 0 {
        return String::new();
    }
    let mut text = format!(" μs n={n}");
    for (i, name) in ["输入排队", "解析映射", "输出排队", "Xbox提交", "HID→Xbox"]
        .iter()
        .enumerate()
    {
        samples.sort_unstable_by_key(|s| s[i]);
        let avg = samples.iter().map(|s| s[i]).sum::<u64>() / n as u64;
        let p95 = samples[(95 * n).div_ceil(100) - 1][i];
        let p99 = samples[(99 * n).div_ceil(100) - 1][i];
        text.push_str(&format!(" {name} avg={avg} p95={p95} p99={p99}"));
    }
    text
}

impl LogWorker {
    pub fn start(
        path: PathBuf,
        detail: PathBuf,
        ui: Option<Sender<UiUpdate>>,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(2048);
        let dropped = Arc::new(AtomicU64::new(0));
        let lost = dropped.clone();
        let worker = thread::Builder::new()
            .name("betterjoy-log".into())
            .spawn(move || {
                let mut latency: [Vec<[u64; 5]>; 4] = std::array::from_fn(|_| Vec::new());
                let mut errors = false;
                for event in rx {
                    let result = match event {
                        Record::Reset(detailed) => {
                            if !detailed {
                                for samples in &mut latency {
                                    samples.clear();
                                }
                            }
                            std::fs::write(if detailed { &detail } else { &path }, [])
                        }
                        Record::Latency(slot, sample) => {
                            let samples = &mut latency[slot as usize];
                            if samples.len() < 16384 {
                                samples.push(sample);
                            }
                            continue;
                        }
                        Record::Summary(time, mode, active, pad, diag, mut line) => {
                            let samples = &mut latency[pad.slot as usize];
                            let stats = summary(samples);
                            samples.clear();
                            line.push_str(&stats);
                            log(&ui, line);
                            append_gyro_diagnostic_row(
                                &path, time, mode, active, &pad, &diag, &stats,
                            )
                        }
                        Record::Detail(time, mode, active, pad, diag, sticks, settings) => {
                            append_detailed_gyro_diagnostic_row(
                                &detail, time, mode, active, settings, &pad, sticks, &diag,
                            )
                        }
                    };
                    if let Err(err) = result {
                        if !errors {
                            log(&ui, format!("诊断写入失败：{err}"));
                        }
                        errors = true;
                    } else {
                        errors = false;
                    }
                    let count = lost.swap(0, Ordering::Relaxed);
                    if count > 0 {
                        log(&ui, format!("诊断队列已满，跳过 {count} 条记录。"));
                    }
                }
            })?;
        Ok(Self {
            sender: Some(LogSender { tx, dropped }),
            worker: Some(worker),
        })
    }
}

impl Drop for LogWorker {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use betterjoy::controller::ControllerState;

    fn frame(buttons: u32, timestamp: u64) -> OutputFrame {
        let pad = ControllerInfo {
            slot: 0,
            mac: [7; 6],
            state: ControllerState {
                connected: true,
                buttons,
                motion_timestamp_us: timestamp,
                ..Default::default()
            },
        };
        OutputFrame {
            pads: std::iter::once(pad).collect(),
            swaps: (false, false),
            times: [None; 4],
            mapped: Instant::now(),
        }
    }

    #[test]
    fn xbox_batch_preserves_pressed_released_and_disconnect() {
        let (tx, rx) = mpsc::sync_channel(32);
        for (buttons, time) in [(0, 2), (1, 3), (1, 4), (0, 5)] {
            tx.send(frame(buttons, time)).unwrap();
        }
        let mut disconnected = frame(0, 6);
        disconnected.pads.clear();
        tx.send(disconnected).unwrap();
        let (neutral, press) = drain_latest(frame(0, 1), &rx);
        assert_eq!(neutral.pads[0].state.motion_timestamp_us, 2);
        let (press, release) = drain_latest(press.unwrap(), &rx);
        assert_eq!(press.pads[0].state.buttons, 1);
        assert_eq!(press.pads[0].state.motion_timestamp_us, 4);
        let (release, disconnect) = drain_latest(release.unwrap(), &rx);
        assert_eq!(release.pads[0].state.buttons, 0);
        assert!(disconnect.unwrap().pads.is_empty());
    }

    #[test]
    fn output_does_not_merge_slots_or_swap_changes() {
        let a = frame(1, 1);
        let mut b = frame(1, 2);
        b.pads[0].mac[0] = 42;
        assert!(!a.same_buttons(&b));
        let mut c = frame(1, 3);
        c.swaps.0 = true;
        assert!(!a.same_buttons(&c));
    }

    #[test]
    fn dsu_worker_streams_latest_pad_and_releases_socket() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let service = DsuWorker::from_socket(socket, None).unwrap();
        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        service.publish(&frame(1, 5000).pads);
        let request = dsu::Packet {
            protocol_version: dsu::MAX_PROTOCOL_VERSION,
            client_id: 7,
            message_type: dsu::PAD_DATA_REQUEST,
            payload: vec![0; 8],
        };
        client
            .send_to(&dsu::encode(&request).unwrap(), addr)
            .unwrap();
        let mut buffer = [0; 1024];
        for _ in 0..2 {
            let (len, peer) = client.recv_from(&mut buffer).unwrap();
            assert_eq!(peer, addr);
            let packet = dsu::decode(&buffer[..len]).unwrap();
            assert_eq!(packet.message_type, dsu::PAD_DATA_RESPONSE);
            assert_eq!(&packet.payload[4..10], &[7; 6]);
        }
        drop(service);
        assert!(UdpSocket::bind(addr).is_ok());
    }

    #[test]
    fn stage_stats_are_independent_and_use_nearest_rank() {
        let mut data: Vec<_> = (1..=100).map(|i| [i, 101 - i, 3, 4, 108]).collect();
        let line = summary(&mut data);
        assert!(line.contains("输入排队 avg=50 p95=95 p99=99"));
        assert!(line.contains("解析映射 avg=50 p95=95 p99=99"));
        assert!(line.contains("HID→Xbox avg=108 p95=108 p99=108"));
        assert!(summary(&mut []).is_empty());
    }

    #[test]
    fn logs_flush_on_exit_and_reset_in_order() {
        let path = std::env::temp_dir().join(format!("betterjoy-{}-stats.csv", std::process::id()));
        let detail = path.with_extension("details.csv");
        let logs = LogWorker::start(path.clone(), detail.clone(), None).unwrap();
        let tx = logs.sender.as_ref().unwrap();
        let diag = ControllerDiagnostics {
            slot: 0,
            reports_received: 1,
            invalid_reports: 0,
            last_report_id: Some(48),
            last_report_interval_us: None,
            min_report_interval_us: None,
            max_report_interval_us: None,
            average_report_interval_us: None,
            last_host_interval_us: None,
        };
        let pad = frame(0, 5000).pads.pop().unwrap();
        tx.send(Record::Latency(0, [5; 5]));
        tx.send(Record::Reset(false));
        tx.send(Record::Reset(true));
        tx.send(Record::Latency(0, [1, 2, 3, 4, 10]));
        tx.send(Record::Summary(
            1,
            "raw",
            true,
            pad.clone(),
            diag.clone(),
            String::new(),
        ));
        tx.send(Record::Detail(
            1,
            "raw",
            true,
            pad,
            diag,
            [[0.5; 2]; 2],
            [1.0; 4],
        ));
        drop(logs);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("HID→Xbox avg=10 p95=10 p99=10"));
        assert_eq!(text.lines().count(), 2);
        assert_eq!(std::fs::read_to_string(&detail).unwrap().lines().count(), 2);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(detail).unwrap();
    }
}
