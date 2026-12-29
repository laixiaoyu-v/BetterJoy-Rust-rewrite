//! CSV formatting and file I/O for the diagnostics worker.
use betterjoy::controller::ControllerInfo;
use std::io::Write;

pub(super) fn append_gyro_diagnostic_row(
    path: &std::path::Path,
    timestamp_ms: u128,
    mode: &str,
    gyro_active: bool,
    controller: &ControllerInfo,
    diagnostics: &betterjoy::hid::ControllerDiagnostics,
    stats: &str,
) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if file.metadata()?.len() == 0 {
        writeln!(
            file,
            "unix_ms,slot,connected,mode,gyro_active,reports,invalid,report_id,motion_timestamp_us,report_dt_us,report_dt_min_us,report_dt_avg_us,report_dt_max_us,gyro_x,gyro_y,gyro_z,q_w,q_x,q_y,q_z,left_x,left_y,right_x,right_y,latency_us"
        )?;
    }
    let state = &controller.state;
    writeln!(
        file,
        "{timestamp_ms},{},{},{mode},{gyro_active},{},{},{},{},{},{},{},{},{:.6},{:.6},{:.6},{:.7},{:.7},{:.7},{:.7},{:.6},{:.6},{:.6},{:.6},{stats}",
        controller.slot,
        state.connected,
        diagnostics.reports_received,
        diagnostics.invalid_reports,
        diagnostics.last_report_id.map_or_else(|| "".to_owned(), |id| id.to_string()),
        state.motion_timestamp_us,
        diagnostics.last_report_interval_us.map_or_else(|| "".to_owned(), |value| value.to_string()),
        diagnostics.min_report_interval_us.map_or_else(|| "".to_owned(), |value| value.to_string()),
        diagnostics.average_report_interval_us.map_or_else(|| "".to_owned(), |value| value.to_string()),
        diagnostics.max_report_interval_us.map_or_else(|| "".to_owned(), |value| value.to_string()),
        state.gyro[0], state.gyro[1], state.gyro[2],
        state.orientation[0], state.orientation[1], state.orientation[2], state.orientation[3],
        state.sticks[0][0], state.sticks[0][1], state.sticks[1][0], state.sticks[1][1],
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_detailed_gyro_diagnostic_row(
    path: &std::path::Path,
    timestamp_ms: u128,
    mode: &str,
    gyro_active: bool,
    settings: [f32; 4],
    controller: &ControllerInfo,
    raw_sticks: [[f32; 2]; 2],
    diagnostics: &betterjoy::hid::ControllerDiagnostics,
) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if file.metadata()?.len() == 0 {
        writeln!(
            file,
            "unix_ms,slot,report_seq,connected,report_id,mode,gyro_active,motion_timestamp_us,controller_dt_us,host_dt_us,gyro_x,gyro_y,gyro_z,accel_x,accel_y,accel_z,q_w,q_x,q_y,q_z,physical_left_x,physical_left_y,physical_right_x,physical_right_y,output_left_x,output_left_y,output_right_x,output_right_y,sensitivity_x,sensitivity_y,reduction,ahrs_beta"
        )?;
    }
    let state = &controller.state;
    writeln!(
        file,
        "{timestamp_ms},{},{},{},{},{mode},{gyro_active},{},{},{},{:.6},{:.6},{:.6},{:.5},{:.5},{:.5},{:.7},{:.7},{:.7},{:.7},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.4},{:.4},{:.4},{:.5}",
        controller.slot,
        diagnostics.reports_received,
        state.connected,
        diagnostics.last_report_id.map_or_else(|| "".to_owned(), |id| id.to_string()),
        state.motion_timestamp_us,
        diagnostics.last_report_interval_us.map_or_else(|| "".to_owned(), |value| value.to_string()),
        diagnostics.last_host_interval_us.map_or_else(|| "".to_owned(), |value| value.to_string()),
        state.gyro[0], state.gyro[1], state.gyro[2],
        state.accel[0], state.accel[1], state.accel[2],
        state.orientation[0], state.orientation[1], state.orientation[2], state.orientation[3],
        raw_sticks[0][0], raw_sticks[0][1], raw_sticks[1][0], raw_sticks[1][1],
        state.sticks[0][0], state.sticks[0][1], state.sticks[1][0], state.sticks[1][1],
        settings[0], settings[1], settings[2], settings[3],
    )
}
