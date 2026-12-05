//! Frame primitives and colour-space conversion for the capture pipeline.
//!
//! Capture surfaces are BGRA (Windows GDI/DXGI). Encoders consume YUV 4:2:0, so the
//! conversion here is the hot path between capture and encode. The math follows ITU-R
//! BT.601 limited range, matching what most hardware H.264 encoders expect.

/// A captured desktop frame in BGRA8888 with a top-down row stride.
#[derive(Clone, Debug)]
pub struct BgraFrame {
    pub width: u32,
    pub height: u32,
    /// Bytes per row. May exceed `width * 4` when the source is padded.
    pub stride: u32,
    pub data: Vec<u8>,
    pub timestamp_ms: u64,
    /// Which backend produced this frame (`gdi`, `dxgi`, or `unknown`).
    pub source: &'static str,
}

impl BgraFrame {
    pub fn new(width: u32, height: u32, stride: u32, data: Vec<u8>, timestamp_ms: u64) -> Self {
        debug_assert!(stride as usize >= width as usize * 4);
        debug_assert!(data.len() >= stride as usize * height as usize);
        Self {
            width,
            height,
            stride,
            data,
            timestamp_ms,
            source: "unknown",
        }
    }

    pub fn with_source(mut self, source: &'static str) -> Self {
        self.source = source;
        self
    }

    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = y as usize * self.stride as usize + x as usize * 4;
        [
            self.data[offset],
            self.data[offset + 1],
            self.data[offset + 2],
            self.data[offset + 3],
        ]
    }
}

/// Planar NV12: a full-size Y plane followed by interleaved UV pairs.
#[derive(Clone, Debug)]
pub struct Nv12Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub timestamp_ms: u64,
}

/// Planar I420: full-size Y, then quarter-size U, then quarter-size V.
#[derive(Clone, Debug)]
pub struct I420Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[inline]
fn clamp_u8(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

/// BT.601 limited-range conversion from an 8-bit RGB triple to (Y, U, V).
#[inline]
pub fn rgb_to_yuv(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let r = r as i32;
    let g = g as i32;
    let b = b as i32;
    let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
    let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
    let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
    (clamp_u8(y), clamp_u8(u), clamp_u8(v))
}

/// Convert BGRA to NV12. Odd dimensions are cropped down to the nearest even size,
/// because 4:2:0 chroma requires 2x2 blocks.
pub fn bgra_to_nv12(frame: &BgraFrame) -> Nv12Frame {
    let width = frame.width & !1;
    let height = frame.height & !1;
    let luma_len = (width * height) as usize;
    let mut data = vec![16u8; luma_len + luma_len / 2];

    for y in 0..height {
        for x in 0..width {
            let [b, g, r, _] = frame.pixel(x, y);
            let (luma, _, _) = rgb_to_yuv(r, g, b);
            data[(y * width + x) as usize] = luma;
        }
    }

    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let (mut r_sum, mut g_sum, mut b_sum) = (0u32, 0u32, 0u32);
            for dy in 0..2 {
                for dx in 0..2 {
                    let [b, g, r, _] = frame.pixel(x + dx, y + dy);
                    r_sum += r as u32;
                    g_sum += g as u32;
                    b_sum += b as u32;
                }
            }
            let (_, u, v) = rgb_to_yuv((r_sum / 4) as u8, (g_sum / 4) as u8, (b_sum / 4) as u8);
            let uv_offset = luma_len + ((y / 2) * width + x) as usize;
            data[uv_offset] = u;
            data[uv_offset + 1] = v;
        }
    }

    Nv12Frame {
        width,
        height,
        data,
        timestamp_ms: frame.timestamp_ms,
    }
}

/// Convert BGRA to planar I420. Odd dimensions are cropped to the nearest even size.
pub fn bgra_to_i420(frame: &BgraFrame) -> I420Frame {
    let width = frame.width & !1;
    let height = frame.height & !1;
    let luma_len = (width * height) as usize;
    let chroma_len = luma_len / 4;
    let mut data = vec![16u8; luma_len + chroma_len * 2];

    for y in 0..height {
        for x in 0..width {
            let [b, g, r, _] = frame.pixel(x, y);
            let (luma, _, _) = rgb_to_yuv(r, g, b);
            data[(y * width + x) as usize] = luma;
        }
    }

    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let (mut r_sum, mut g_sum, mut b_sum) = (0u32, 0u32, 0u32);
            for dy in 0..2 {
                for dx in 0..2 {
                    let [b, g, r, _] = frame.pixel(x + dx, y + dy);
                    r_sum += r as u32;
                    g_sum += g as u32;
                    b_sum += b as u32;
                }
            }
            let (_, u, v) = rgb_to_yuv((r_sum / 4) as u8, (g_sum / 4) as u8, (b_sum / 4) as u8);
            let index = ((y / 2) * (width / 2) + x / 2) as usize;
            data[luma_len + index] = u;
            data[luma_len + chroma_len + index] = v;
        }
    }

    I420Frame {
        width,
        height,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, bgra: [u8; 4]) -> BgraFrame {
        let stride = width * 4;
        let mut data = Vec::with_capacity((stride * height) as usize);
        for _ in 0..width * height {
            data.extend_from_slice(&bgra);
        }
        BgraFrame::new(width, height, stride, data, 0)
    }

    #[test]
    fn converts_white_to_limited_range() {
        let frame = solid(2, 2, [255, 255, 255, 255]);
        let nv12 = bgra_to_nv12(&frame);
        assert_eq!(nv12.width, 2);
        assert_eq!(nv12.height, 2);
        assert_eq!(nv12.data.len(), 6);
        assert!(nv12.data[..4].iter().all(|&y| y == 235));
        assert_eq!(&nv12.data[4..], &[128, 128]);
    }

    #[test]
    fn converts_black_to_limited_range() {
        let frame = solid(2, 2, [0, 0, 0, 255]);
        let nv12 = bgra_to_nv12(&frame);
        assert!(nv12.data[..4].iter().all(|&y| y == 16));
        assert_eq!(&nv12.data[4..], &[128, 128]);
    }

    #[test]
    fn converts_red_to_expected_luma() {
        let frame = solid(2, 2, [0, 0, 255, 255]);
        let nv12 = bgra_to_nv12(&frame);
        assert_eq!(nv12.data[0], 82);
    }

    #[test]
    fn respects_stride_padding() {
        let stride = 2 * 4 + 8;
        let mut data = vec![0u8; stride as usize * 2];
        for y in 0..2usize {
            for x in 0..2usize {
                let offset = y * stride as usize + x * 4;
                data[offset..offset + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let frame = BgraFrame::new(2, 2, stride, data, 0);
        let nv12 = bgra_to_nv12(&frame);
        assert!(nv12.data[..4].iter().all(|&y| y == 235));
    }

    #[test]
    fn crops_odd_dimensions() {
        let frame = solid(3, 3, [255, 255, 255, 255]);
        let nv12 = bgra_to_nv12(&frame);
        assert_eq!((nv12.width, nv12.height), (2, 2));
        let i420 = bgra_to_i420(&frame);
        assert_eq!((i420.width, i420.height), (2, 2));
    }

    #[test]
    fn i420_layout_is_planar() {
        let frame = solid(4, 2, [255, 255, 255, 255]);
        let i420 = bgra_to_i420(&frame);
        assert_eq!(i420.data.len(), 4 * 2 + 2 + 2);
        assert!(i420.data[..8].iter().all(|&y| y == 235));
        assert!(i420.data[8..12].iter().all(|&c| c == 128));
    }

    #[test]
    fn math_matches_neutral_grey() {
        let (y, u, v) = rgb_to_yuv(128, 128, 128);
        assert!((124..=128).contains(&y));
        assert_eq!((u, v), (128, 128));
    }
}
