//! Desktop capture abstraction and the Windows GDI implementation.
//!
//! The trait is platform-neutral so a DXGI Desktop Duplication backend can be added
//! alongside GDI without touching callers. GDI is intentionally the first backend: it is
//! widely compatible and gives the encoder pipeline a correct frame source immediately.

use serde::Serialize;

use super::frame::BgraFrame;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[allow(dead_code)]
    #[error("capture is not supported on this platform")]
    Unsupported,
    #[error("monitor {0} was not found")]
    MonitorNotFound(usize),
    #[error("capture failed: {0}")]
    Platform(String),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
    pub scale_factor: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapturedMove {
    pub source: CaptureRect,
    pub destination: CaptureRect,
}

#[derive(Clone, Debug, Default)]
pub struct FrameMetadata {
    pub dirty_rects: Vec<CaptureRect>,
    pub moves: Vec<CapturedMove>,
    pub pointer_visible: bool,
    pub cursor_composited: bool,
}

pub trait ScreenCapture {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, EngineError>;
    fn capture(&mut self, monitor_id: Option<usize>) -> Result<BgraFrame, EngineError>;
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR, SRCCOPY,
    };

    use super::{BgraFrame, EngineError, MonitorInfo, ScreenCapture};

    pub struct GdiCapturer;

    impl GdiCapturer {
        pub fn new() -> Self {
            Self
        }
    }

    impl Default for GdiCapturer {
        fn default() -> Self {
            Self::new()
        }
    }

    fn enumerate_monitors() -> Result<Vec<MonitorInfo>, EngineError> {
        let mut monitors: Vec<MonitorInfo> = Vec::new();
        let ok = unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_monitor),
                &mut monitors as *mut Vec<MonitorInfo> as LPARAM,
            )
        };
        if ok == 0 {
            return Err(EngineError::Platform(
                "EnumDisplayMonitors returned no monitors".to_string(),
            ));
        }
        if monitors.is_empty() {
            return Err(EngineError::Platform("no monitors detected".to_string()));
        }
        Ok(monitors)
    }

    unsafe extern "system" fn enum_monitor(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _clip: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        let monitors = &mut *(data as *mut Vec<MonitorInfo>);
        let mut info: windows_sys::Win32::Graphics::Gdi::MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize =
            size_of::<windows_sys::Win32::Graphics::Gdi::MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmonitor, &mut info.monitorInfo) != 0 {
            let name_len = info
                .szDevice
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(info.szDevice.len());
            let rect = info.monitorInfo.rcMonitor;
            monitors.push(MonitorInfo {
                id: hmonitor as usize,
                name: String::from_utf16_lossy(&info.szDevice[..name_len]),
                x: rect.left,
                y: rect.top,
                width: (rect.right - rect.left).max(0) as u32,
                height: (rect.bottom - rect.top).max(0) as u32,
                primary: info.monitorInfo.dwFlags & 1 != 0,
                scale_factor: 1.0,
            });
        }
        TRUE
    }

    fn capture_rect(x: i32, y: i32, width: u32, height: u32) -> Result<BgraFrame, EngineError> {
        if width == 0 || height == 0 {
            return Err(EngineError::Platform("monitor has no area".to_string()));
        }

        let screen_dc = unsafe { GetDC(std::ptr::null_mut()) };
        if screen_dc.is_null() {
            return Err(EngineError::Platform("GetDC failed".to_string()));
        }

        let memory_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if memory_dc.is_null() {
            unsafe { ReleaseDC(std::ptr::null_mut(), screen_dc) };
            return Err(EngineError::Platform(
                "CreateCompatibleDC failed".to_string(),
            ));
        }

        let bitmap = unsafe { CreateCompatibleBitmap(screen_dc, width as i32, height as i32) };
        if bitmap.is_null() {
            unsafe {
                DeleteDC(memory_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
            }
            return Err(EngineError::Platform(
                "CreateCompatibleBitmap failed".to_string(),
            ));
        }

        let previous = unsafe { SelectObject(memory_dc, bitmap) };
        let copied = unsafe {
            BitBlt(
                memory_dc,
                0,
                0,
                width as i32,
                height as i32,
                screen_dc,
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            )
        };

        if copied == 0 {
            unsafe {
                SelectObject(memory_dc, previous);
                DeleteObject(bitmap);
                DeleteDC(memory_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
            }
            return Err(EngineError::Platform("BitBlt failed".to_string()));
        }

        let stride = width * 4;
        let mut data = vec![0u8; stride as usize * height as usize];
        let mut bitmap_info: BITMAPINFO = unsafe { std::mem::zeroed() };
        bitmap_info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            ..unsafe { std::mem::zeroed() }
        };

        let scanned = unsafe {
            GetDIBits(
                memory_dc,
                bitmap,
                0,
                height,
                data.as_mut_ptr() as *mut c_void,
                &mut bitmap_info,
                DIB_RGB_COLORS,
            )
        };

        unsafe {
            SelectObject(memory_dc, previous);
            DeleteObject(bitmap);
            DeleteDC(memory_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
        }

        if scanned == 0 {
            return Err(EngineError::Platform("GetDIBits failed".to_string()));
        }

        Ok(BgraFrame::new(
            width,
            height,
            stride,
            data,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as u64)
                .unwrap_or(0),
        )
        .with_source("gdi"))
    }

    impl ScreenCapture for GdiCapturer {
        fn monitors(&self) -> Result<Vec<MonitorInfo>, EngineError> {
            enumerate_monitors()
        }

        fn capture(&mut self, monitor_id: Option<usize>) -> Result<BgraFrame, EngineError> {
            let monitors = enumerate_monitors()?;
            let selected = match monitor_id {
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
            capture_rect(selected.x, selected.y, selected.width, selected.height)
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{BgraFrame, EngineError, MonitorInfo, ScreenCapture};

    pub struct GdiCapturer;

    impl GdiCapturer {
        pub fn new() -> Self {
            Self
        }
    }

    impl Default for GdiCapturer {
        fn default() -> Self {
            Self::new()
        }
    }

    impl ScreenCapture for GdiCapturer {
        fn monitors(&self) -> Result<Vec<MonitorInfo>, EngineError> {
            Err(EngineError::Unsupported)
        }

        fn capture(&mut self, _monitor_id: Option<usize>) -> Result<BgraFrame, EngineError> {
            Err(EngineError::Unsupported)
        }
    }
}

pub use platform::GdiCapturer;

#[cfg(all(test, windows))]
mod tests {
    use super::super::frame::bgra_to_nv12;
    use super::*;

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn captures_primary_monitor() {
        let mut capturer = GdiCapturer::new();
        let monitors = capturer.monitors().expect("monitors");
        assert!(!monitors.is_empty());

        let frame = capturer.capture(None).expect("capture");
        assert!(frame.width > 0 && frame.height > 0);
        assert_eq!(
            frame.data.len(),
            frame.stride as usize * frame.height as usize
        );

        let nv12 = bgra_to_nv12(&frame);
        assert_eq!(nv12.data.len(), (nv12.width * nv12.height * 3 / 2) as usize);
    }
}
