//! Windows capture facade with automatic backend selection.

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::capture::{EngineError, FrameMetadata, GdiCapturer, MonitorInfo, ScreenCapture};
#[cfg(windows)]
use super::dxgi::DxgiCapturer;
use super::frame::{bgra_to_i420, bgra_to_nv12, BgraFrame};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureProbe {
    pub monitor: MonitorInfo,
    pub backend: &'static str,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub bytes: usize,
    pub checksum: String,
    pub capture_ms: u64,
    pub convert_ms: u64,
    pub timestamp_ms: u64,
    pub nv12_bytes: usize,
    pub i420_bytes: usize,
    pub luma_mean: f32,
    pub chroma_mean: f32,
    pub non_black_ratio: f32,
    pub dirty_rects: usize,
    pub moves: usize,
    pub pointer_visible: bool,
    pub cursor_composited: bool,
}

pub struct WindowsCapturer {
    gdi: GdiCapturer,
    #[cfg(windows)]
    dxgi: DxgiCapturer,
}

impl WindowsCapturer {
    pub fn new() -> Self {
        Self {
            gdi: GdiCapturer::new(),
            #[cfg(windows)]
            dxgi: DxgiCapturer::new(),
        }
    }

    pub fn capture_detailed(
        &mut self,
        monitor_id: Option<usize>,
    ) -> Result<(BgraFrame, FrameMetadata), EngineError> {
        #[cfg(windows)]
        {
            if let Ok(result) = self.dxgi.capture_detailed(monitor_id) {
                return Ok(result);
            }
        }
        let frame = self.gdi.capture(monitor_id)?;
        Ok((frame, FrameMetadata::default()))
    }
}

impl ScreenCapture for WindowsCapturer {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, EngineError> {
        self.gdi.monitors()
    }

    fn capture(&mut self, monitor_id: Option<usize>) -> Result<BgraFrame, EngineError> {
        self.capture_detailed(monitor_id).map(|(frame, _)| frame)
    }
}

pub fn probe(monitor_id: Option<usize>) -> Result<CaptureProbe, EngineError> {
    let mut capturer = WindowsCapturer::new();
    let monitors = capturer.monitors()?;
    let monitor = match monitor_id {
        Some(id) => monitors
            .iter()
            .find(|monitor| monitor.id == id)
            .cloned()
            .ok_or(EngineError::MonitorNotFound(id))?,
        None => monitors
            .iter()
            .find(|monitor| monitor.primary)
            .or_else(|| monitors.first())
            .cloned()
            .ok_or_else(|| EngineError::Platform("no monitors detected".to_string()))?,
    };

    let started = std::time::Instant::now();
    let (frame, metadata) = capturer.capture_detailed(Some(monitor.id))?;
    let capture_ms = started.elapsed().as_millis() as u64;

    let convert_started = std::time::Instant::now();
    let nv12 = bgra_to_nv12(&frame);
    let i420 = bgra_to_i420(&frame);
    let convert_ms = convert_started.elapsed().as_millis() as u64;

    let luma_len = (nv12.width * nv12.height) as usize;
    let luma_mean = if luma_len == 0 {
        0.0
    } else {
        nv12.data[..luma_len].iter().map(|&v| v as u32).sum::<u32>() as f32 / luma_len as f32
    };
    let chroma_len = (i420.width / 2 * i420.height / 2) as usize;
    let chroma_start = (i420.width * i420.height) as usize;
    let chroma_mean = if chroma_len == 0 {
        0.0
    } else {
        i420.data[chroma_start..chroma_start + chroma_len]
            .iter()
            .map(|&v| v as u32)
            .sum::<u32>() as f32
            / chroma_len as f32
    };

    let mut hasher = Sha256::new();
    hasher.update(&frame.data);
    let checksum = hex::encode(hasher.finalize());

    let sample_step = 4096usize;
    let mut sampled = 0usize;
    let mut non_black = 0usize;
    for byte in frame.data.iter().step_by(sample_step) {
        sampled += 1;
        if *byte != 0 {
            non_black += 1;
        }
    }
    let non_black_ratio = if sampled == 0 {
        0.0
    } else {
        non_black as f32 / sampled as f32
    };

    Ok(CaptureProbe {
        monitor,
        backend: frame.source,
        width: frame.width,
        height: frame.height,
        stride: frame.stride,
        bytes: frame.data.len(),
        checksum,
        capture_ms,
        convert_ms,
        timestamp_ms: frame.timestamp_ms,
        nv12_bytes: nv12.data.len(),
        i420_bytes: i420.data.len(),
        luma_mean,
        chroma_mean,
        non_black_ratio,
        dirty_rects: metadata.dirty_rects.len(),
        moves: metadata.moves.len(),
        pointer_visible: metadata.pointer_visible,
        cursor_composited: metadata.cursor_composited,
    })
}

#[tauri::command]
pub fn engine_monitors() -> Result<Vec<MonitorInfo>, String> {
    WindowsCapturer::new()
        .monitors()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn capture_probe(monitor_id: Option<usize>) -> Result<CaptureProbe, String> {
    probe(monitor_id).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn encoder_probe(monitor_id: Option<usize>) -> Result<super::encoder::EncoderProbe, String> {
    super::encoder::probe(monitor_id).map_err(|error| error.to_string())
}
