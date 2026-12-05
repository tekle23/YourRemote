//! DXGI Desktop Duplication capture backend.
//!
//! Desktop Duplication returns GPU-resident frames. We copy each frame into a CPU-readable
//! staging texture and map it to obtain tightly packed top-down BGRA rows, matching the layout
//! produced by the GDI backend so the rest of the pipeline is backend agnostic.

use windows::core::Interface;
use windows::Win32::Foundation::{HMODULE, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_MOVE_RECT,
    DXGI_OUTDUPL_POINTER_SHAPE_INFO, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR,
    DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME,
};

use super::capture::{
    CaptureRect, CapturedMove, EngineError, FrameMetadata, GdiCapturer, ScreenCapture,
};
use super::frame::BgraFrame;

const ACQUIRE_TIMEOUT_MS: u32 = 250;

pub struct DxgiCapturer {
    state: Option<State>,
}

struct State {
    monitor_id: usize,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    staging_size: (u32, u32),
    pointer: Option<PointerShape>,
    pointer_visible: bool,
    pointer_position: POINT,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PointerKind {
    Monochrome,
    Color,
    MaskedColor,
}

struct PointerShape {
    kind: PointerKind,
    width: u32,
    height: u32,
    pitch: u32,
    hotspot: POINT,
    data: Vec<u8>,
}

impl DxgiCapturer {
    pub fn new() -> Self {
        Self { state: None }
    }

    fn resolve_target(&self, monitor_id: Option<usize>) -> Result<usize, EngineError> {
        if let Some(id) = monitor_id {
            return Ok(id);
        }
        let monitors = GdiCapturer::new().monitors()?;
        monitors
            .iter()
            .find(|monitor| monitor.primary)
            .or_else(|| monitors.first())
            .map(|monitor| monitor.id)
            .ok_or_else(|| EngineError::Platform("no monitors detected".to_string()))
    }

    fn ensure_state(&mut self, target: usize) -> Result<(), EngineError> {
        if self.state.as_ref().map(|state| state.monitor_id) == Some(target) {
            return Ok(());
        }
        self.state = Some(State::create(target)?);
        Ok(())
    }

    pub fn capture_detailed(
        &mut self,
        monitor_id: Option<usize>,
    ) -> Result<(BgraFrame, FrameMetadata), EngineError> {
        let target = self.resolve_target(monitor_id)?;
        self.ensure_state(target)?;

        match unsafe { self.grab() } {
            Ok(result) => Ok(result),
            Err(first) => {
                self.state = Some(State::create(target)?);
                unsafe { self.grab() }.map_err(|_| first)
            }
        }
    }

    unsafe fn grab(&mut self) -> Result<(BgraFrame, FrameMetadata), EngineError> {
        let state = self
            .state
            .as_mut()
            .ok_or_else(|| EngineError::Platform("duplication is not initialised".to_string()))?;

        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        unsafe {
            state
                .duplication
                .AcquireNextFrame(ACQUIRE_TIMEOUT_MS, &mut frame_info, &mut resource)
        }
        .map_err(|error| EngineError::Platform(format!("AcquireNextFrame: {error}")))?;

        let _guard = FrameGuard(state.duplication.clone());

        let mut metadata = FrameMetadata::default();
        unsafe { update_pointer(state, &frame_info) };
        let (dirty_rects, moves) = unsafe { read_frame_metadata(&state.duplication, &frame_info) };
        metadata.dirty_rects = dirty_rects;
        metadata.moves = moves;

        let resource = resource.ok_or_else(|| {
            EngineError::Platform("desktop duplication returned no frame".to_string())
        })?;
        let texture: ID3D11Texture2D = resource
            .cast()
            .map_err(|error| EngineError::Platform(format!("cast to texture: {error}")))?;

        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };

        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(EngineError::Platform(format!(
                "unsupported duplication format {:?}",
                desc.Format
            )));
        }
        if desc.Width == 0 || desc.Height == 0 {
            return Err(EngineError::Platform("empty duplication frame".to_string()));
        }

        if state.staging.is_none() || state.staging_size != (desc.Width, desc.Height) {
            state.staging = Some(create_staging(&state.device, &desc)?);
            state.staging_size = (desc.Width, desc.Height);
        }
        let staging = state
            .staging
            .as_ref()
            .ok_or_else(|| EngineError::Platform("staging texture missing".to_string()))?;

        unsafe { state.context.CopyResource(staging, &texture) };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            state
                .context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped as *mut _))
        }
        .map_err(|error| EngineError::Platform(format!("Map staging texture: {error}")))?;

        let stride = desc.Width * 4;
        let row_bytes = stride as usize;
        let mut data = vec![0u8; row_bytes * desc.Height as usize];

        if mapped.RowPitch < stride {
            unsafe { state.context.Unmap(staging, 0) };
            return Err(EngineError::Platform(format!(
                "staging row pitch {} is smaller than {stride}",
                mapped.RowPitch
            )));
        }

        for row in 0..desc.Height as usize {
            unsafe {
                let source = (mapped.pData as *const u8).add(row * mapped.RowPitch as usize);
                let destination = data.as_mut_ptr().add(row * row_bytes);
                std::ptr::copy_nonoverlapping(source, destination, row_bytes);
            }
        }

        unsafe { state.context.Unmap(staging, 0) };

        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);

        let mut frame =
            BgraFrame::new(desc.Width, desc.Height, stride, data, timestamp_ms).with_source("dxgi");

        metadata.pointer_visible = state.pointer_visible;
        if state.pointer_visible {
            if let Some(pointer) = state.pointer.as_ref() {
                metadata.cursor_composited =
                    composite_pointer(&mut frame, pointer, state.pointer_position);
            }
        }

        Ok((frame, metadata))
    }
}

impl State {
    fn create(monitor_id: usize) -> Result<Self, EngineError> {
        let (adapter, output) = find_output(monitor_id)?;

        let feature_levels = [
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];

        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE(std::ptr::null_mut()),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(|error| EngineError::Platform(format!("D3D11CreateDevice: {error}")))?;

        let device = device
            .ok_or_else(|| EngineError::Platform("D3D11 device was not created".to_string()))?;
        let context = context
            .ok_or_else(|| EngineError::Platform("D3D11 context was not created".to_string()))?;

        let duplication = unsafe { output.DuplicateOutput(&device) }
            .map_err(|error| EngineError::Platform(format!("DuplicateOutput: {error}")))?;

        Ok(Self {
            monitor_id,
            device,
            context,
            duplication,
            staging: None,
            staging_size: (0, 0),
            pointer: None,
            pointer_visible: false,
            pointer_position: POINT::default(),
        })
    }
}

unsafe fn update_pointer(state: &mut State, info: &DXGI_OUTDUPL_FRAME_INFO) {
    if info.PointerShapeBufferSize > 0 {
        let size = info.PointerShapeBufferSize as usize;
        let mut data = vec![0u8; size];
        let mut shape_info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        let mut required = 0u32;
        let result = unsafe {
            state.duplication.GetFramePointerShape(
                size as u32,
                data.as_mut_ptr() as *mut _,
                &mut required,
                &mut shape_info,
            )
        };

        if result.is_ok() {
            let kind = if shape_info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32 {
                Some(PointerKind::Monochrome)
            } else if shape_info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 as u32 {
                Some(PointerKind::Color)
            } else if shape_info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 as u32 {
                Some(PointerKind::MaskedColor)
            } else {
                None
            };

            if let Some(kind) = kind {
                let valid = required as usize <= size
                    && required as usize <= data.len()
                    && pointer_shape_layout_valid(
                        kind,
                        shape_info.Width,
                        shape_info.Height,
                        shape_info.Pitch,
                        required as usize,
                    );
                if !valid {
                    return;
                }
                data.truncate(required as usize);
                state.pointer = Some(PointerShape {
                    kind,
                    width: shape_info.Width,
                    height: shape_info.Height,
                    pitch: shape_info.Pitch,
                    hotspot: shape_info.HotSpot,
                    data,
                });
            }
        }
    }

    if info.LastMouseUpdateTime != 0 {
        state.pointer_visible = info.PointerPosition.Visible.as_bool();
        state.pointer_position = info.PointerPosition.Position;
    }
}

unsafe fn read_frame_metadata(
    duplication: &IDXGIOutputDuplication,
    info: &DXGI_OUTDUPL_FRAME_INFO,
) -> (Vec<CaptureRect>, Vec<CapturedMove>) {
    let bytes = info.TotalMetadataBufferSize as usize;
    if bytes == 0 {
        return (Vec::new(), Vec::new());
    }

    let mut dirty_rects = Vec::new();
    let mut required = 0u32;
    let dirty_count = bytes / std::mem::size_of::<RECT>() + 1;
    let dirty_bytes = dirty_count
        .checked_mul(std::mem::size_of::<RECT>())
        .and_then(|size| u32::try_from(size).ok());
    let dirty = dirty_bytes.map(|buffer_bytes| {
        let mut buffer = vec![RECT::default(); dirty_count];
        let result = unsafe {
            duplication.GetFrameDirtyRects(buffer_bytes, buffer.as_mut_ptr(), &mut required)
        };
        (result, buffer)
    });
    if let Some((Ok(()), buffer)) = dirty {
        let item_size = std::mem::size_of::<RECT>();
        if required as usize % item_size == 0 {
            let items = (required as usize / item_size).min(buffer.len());
            dirty_rects.extend(buffer.iter().take(items).map(capture_rect));
        }
    }

    let mut moves = Vec::new();
    let mut required = 0u32;
    let move_size = std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>();
    let move_count = bytes / move_size + 1;
    let move_bytes = move_count
        .checked_mul(move_size)
        .and_then(|size| u32::try_from(size).ok());
    if let Some(buffer_bytes) = move_bytes {
        let mut buffer = vec![DXGI_OUTDUPL_MOVE_RECT::default(); move_count];
        let result = unsafe {
            duplication.GetFrameMoveRects(buffer_bytes, buffer.as_mut_ptr(), &mut required)
        };
        if result.is_ok() && required as usize % move_size == 0 {
            let items = (required as usize / move_size).min(buffer.len());
            moves.extend(buffer.iter().take(items).map(|entry| {
                let destination = capture_rect(&entry.DestinationRect);
                CapturedMove {
                    source: CaptureRect {
                        x: entry.SourcePoint.x,
                        y: entry.SourcePoint.y,
                        width: destination.width,
                        height: destination.height,
                    },
                    destination,
                }
            }));
        }
    }

    (dirty_rects, moves)
}

fn pointer_shape_layout_valid(
    kind: PointerKind,
    width: u32,
    height: u32,
    pitch: u32,
    data_len: usize,
) -> bool {
    if width == 0 || height == 0 || pitch == 0 {
        return false;
    }
    let row_bytes = match kind {
        PointerKind::Monochrome => (width as usize).div_ceil(8),
        PointerKind::Color | PointerKind::MaskedColor => match (width as usize).checked_mul(4) {
            Some(bytes) => bytes,
            None => return false,
        },
    };
    if (pitch as usize) < row_bytes {
        return false;
    }
    let rows = if kind == PointerKind::Monochrome {
        match (height as usize).checked_mul(2) {
            Some(rows) => rows,
            None => return false,
        }
    } else {
        height as usize
    };
    (pitch as usize)
        .checked_mul(rows)
        .is_some_and(|required| required <= data_len)
}

fn capture_rect(rect: &RECT) -> CaptureRect {
    CaptureRect {
        x: rect.left,
        y: rect.top,
        width: (rect.right - rect.left).max(0) as u32,
        height: (rect.bottom - rect.top).max(0) as u32,
    }
}

fn composite_pointer(frame: &mut BgraFrame, pointer: &PointerShape, position: POINT) -> bool {
    let origin_x = position.x - pointer.hotspot.x;
    let origin_y = position.y - pointer.hotspot.y;
    let width = pointer.width;
    let height = pointer.height;

    if width == 0 || height == 0 {
        return false;
    }

    for row in 0..height {
        let target_y = origin_y + row as i32;
        if target_y < 0 || target_y >= frame.height as i32 {
            continue;
        }

        for column in 0..width {
            let target_x = origin_x + column as i32;
            if target_x < 0 || target_x >= frame.width as i32 {
                continue;
            }

            let destination = target_y as usize * frame.stride as usize + target_x as usize * 4;
            match pointer.kind {
                PointerKind::Monochrome => {
                    let and_row = row as usize * pointer.pitch as usize;
                    let xor_row = (height as usize + row as usize) * pointer.pitch as usize;
                    let bit = 0x80u8 >> (column % 8);
                    let and_bit = pointer
                        .data
                        .get(and_row + (column / 8) as usize)
                        .map(|value| value & bit != 0)
                        .unwrap_or(false);
                    let xor_bit = pointer
                        .data
                        .get(xor_row + (column / 8) as usize)
                        .map(|value| value & bit != 0)
                        .unwrap_or(false);

                    match (and_bit, xor_bit) {
                        (true, false) => {}
                        (true, true) => invert_pixel(frame, destination),
                        (false, true) => set_pixel(frame, destination, [255, 255, 255, 255]),
                        (false, false) => set_pixel(frame, destination, [0, 0, 0, 255]),
                    }
                }
                PointerKind::Color | PointerKind::MaskedColor => {
                    let offset = row as usize * pointer.pitch as usize + column as usize * 4;
                    let Some(source) = pointer.data.get(offset..offset + 4) else {
                        continue;
                    };

                    if pointer.kind == PointerKind::MaskedColor {
                        match source[3] {
                            0 => {
                                for index in 0..3 {
                                    frame.data[destination + index] ^= source[index];
                                }
                                frame.data[destination + 3] = 255;
                            }
                            0xff => set_pixel(
                                frame,
                                destination,
                                [source[0], source[1], source[2], 255],
                            ),
                            _ => {}
                        }
                    } else if source[3] != 0 {
                        let alpha = source[3] as u32;
                        let inverse = 255 - alpha;
                        for index in 0..3 {
                            let value = source[index] as u32
                                + (frame.data[destination + index] as u32 * inverse) / 255;
                            frame.data[destination + index] = value.min(255) as u8;
                        }
                        frame.data[destination + 3] = 255;
                    }
                }
            }
        }
    }

    true
}

fn set_pixel(frame: &mut BgraFrame, offset: usize, pixel: [u8; 4]) {
    frame.data[offset..offset + 4].copy_from_slice(&pixel);
}

fn invert_pixel(frame: &mut BgraFrame, offset: usize) {
    for index in 0..3 {
        frame.data[offset + index] = 255 - frame.data[offset + index];
    }
    frame.data[offset + 3] = 255;
}

fn find_output(monitor_id: usize) -> Result<(IDXGIAdapter1, IDXGIOutput1), EngineError> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }
        .map_err(|error| EngineError::Platform(format!("CreateDXGIFactory1: {error}")))?;

    let mut adapter_index = 0u32;
    loop {
        let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
            Ok(adapter) => adapter,
            Err(_) => break,
        };

        let mut output_index = 0u32;
        loop {
            let output = match unsafe { adapter.EnumOutputs(output_index) } {
                Ok(output) => output,
                Err(_) => break,
            };

            let desc = match unsafe { output.GetDesc() } {
                Ok(desc) => desc,
                Err(_) => {
                    output_index += 1;
                    continue;
                }
            };

            if desc.Monitor.0 as usize == monitor_id {
                let output1: IDXGIOutput1 = output
                    .cast()
                    .map_err(|error| EngineError::Platform(format!("cast output: {error}")))?;
                return Ok((adapter, output1));
            }

            output_index += 1;
        }

        adapter_index += 1;
    }

    Err(EngineError::MonitorNotFound(monitor_id))
}

fn create_staging(
    device: &ID3D11Device,
    source: &D3D11_TEXTURE2D_DESC,
) -> Result<ID3D11Texture2D, EngineError> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    desc.Width = source.Width;
    desc.Height = source.Height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = source.Format;
    desc.SampleDesc.Count = 1;
    desc.SampleDesc.Quality = 0;
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    desc.MiscFlags = 0;

    let mut staging: Option<ID3D11Texture2D> = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging as *mut _)) }
        .map_err(|error| EngineError::Platform(format!("CreateTexture2D: {error}")))?;

    staging.ok_or_else(|| EngineError::Platform("staging texture was not created".to_string()))
}

struct FrameGuard(IDXGIOutputDuplication);

impl Drop for FrameGuard {
    fn drop(&mut self) {
        let _ = unsafe { self.0.ReleaseFrame() };
    }
}

unsafe impl Send for State {}

#[cfg(test)]
mod tests {
    use super::super::capture::{GdiCapturer, ScreenCapture};
    use super::super::frame::BgraFrame;
    use super::{
        composite_pointer, pointer_shape_layout_valid, DxgiCapturer, PointerKind, PointerShape,
    };
    use windows::Win32::Foundation::POINT;

    fn black_frame(width: u32, height: u32) -> BgraFrame {
        BgraFrame::new(
            width,
            height,
            width * 4,
            vec![0u8; (width * height * 4) as usize],
            0,
        )
    }

    #[test]
    fn monochrome_pointer_draws_opaque_pixels() {
        let mut frame = black_frame(1, 1);
        let pointer = PointerShape {
            kind: PointerKind::Monochrome,
            width: 1,
            height: 1,
            pitch: 1,
            hotspot: POINT::default(),
            data: vec![0x80, 0x80],
        };

        assert!(composite_pointer(
            &mut frame,
            &pointer,
            POINT { x: 0, y: 0 }
        ));
        assert_eq!(&frame.data[0..4], &[255, 255, 255, 255]);
    }

    #[test]
    fn monochrome_pointer_skips_transparent_pixels() {
        let mut frame = black_frame(1, 1);
        let pointer = PointerShape {
            kind: PointerKind::Monochrome,
            width: 1,
            height: 1,
            pitch: 1,
            hotspot: POINT::default(),
            data: vec![0x80, 0x00],
        };

        composite_pointer(&mut frame, &pointer, POINT { x: 0, y: 0 });
        assert_eq!(&frame.data[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn color_pointer_alpha_blends() {
        let mut frame = black_frame(1, 1);
        let pointer = PointerShape {
            kind: PointerKind::Color,
            width: 1,
            height: 1,
            pitch: 4,
            hotspot: POINT::default(),
            data: vec![0, 0, 128, 128],
        };

        composite_pointer(&mut frame, &pointer, POINT { x: 0, y: 0 });
        assert_eq!(&frame.data[0..4], &[0, 0, 128, 255]);
    }

    #[test]
    fn masked_color_cursor_applies_xor_and_replace_modes() {
        let mut frame = black_frame(2, 1);
        frame.data[0..4].copy_from_slice(&[0x10, 0x20, 0x30, 255]);
        let pointer = PointerShape {
            kind: PointerKind::MaskedColor,
            width: 2,
            height: 1,
            pitch: 8,
            hotspot: POINT::default(),
            data: vec![0x01, 0x02, 0x04, 0, 0xaa, 0xbb, 0xcc, 0xff],
        };

        assert!(composite_pointer(
            &mut frame,
            &pointer,
            POINT { x: 0, y: 0 }
        ));
        assert_eq!(&frame.data[0..4], &[0x11, 0x22, 0x34, 255]);
        assert_eq!(&frame.data[4..8], &[0xaa, 0xbb, 0xcc, 255]);
    }

    #[test]
    fn pointer_shape_layout_rejects_short_pitch_and_truncated_data() {
        assert!(!pointer_shape_layout_valid(PointerKind::Color, 2, 1, 4, 8));
        assert!(!pointer_shape_layout_valid(
            PointerKind::Monochrome,
            8,
            2,
            1,
            3
        ));
        assert!(pointer_shape_layout_valid(
            PointerKind::Monochrome,
            8,
            2,
            1,
            4
        ));
    }

    #[test]
    fn pointer_is_clipped_at_frame_edges() {
        let mut frame = black_frame(1, 1);
        let pointer = PointerShape {
            kind: PointerKind::Color,
            width: 2,
            height: 2,
            pitch: 8,
            hotspot: POINT::default(),
            data: vec![0xff; 16],
        };

        assert!(composite_pointer(
            &mut frame,
            &pointer,
            POINT { x: -1, y: -1 }
        ));
        assert_eq!(frame.data.len(), 4);
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn captures_primary_monitor() {
        let monitors = GdiCapturer::new().monitors().expect("monitors");
        let primary = monitors
            .iter()
            .find(|monitor| monitor.primary)
            .or_else(|| monitors.first())
            .expect("primary monitor");

        let mut capturer = DxgiCapturer::new();
        let (frame, _metadata) = capturer
            .capture_detailed(Some(primary.id))
            .expect("dxgi capture");

        assert_eq!(frame.source, "dxgi");
        assert!(frame.width > 0 && frame.height > 0);
        assert_eq!(frame.stride, frame.width * 4);
        assert_eq!(frame.data.len(), (frame.stride * frame.height) as usize);
    }
}
