//! Video encoding abstraction and the Windows Media Foundation H.264 backend.
//!
//! Capture and colour conversion are platform neutral, so the encoder is exposed through
//! a small trait. The Windows implementation probes for a hardware H.264 MFT first,
//! then the Microsoft software MFT, and finally the bundled OpenH264 encoder when
//! Media Foundation is unavailable.

use serde::Serialize;

use super::capture::EngineError;
use super::frame::Nv12Frame;

pub const DEFAULT_FPS: u32 = 30;
pub const DEFAULT_BITRATE_BPS: u32 = 6_000_000;
pub const DEFAULT_KEYFRAME_INTERVAL: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub keyframe_interval: u32,
}

impl EncoderConfig {
    pub fn new(width: u32, height: u32) -> Result<Self, EngineError> {
        if width == 0 || height == 0 {
            return Err(EngineError::Platform(
                "encoder dimensions must be non-zero".to_string(),
            ));
        }
        if width & 1 != 0 || height & 1 != 0 {
            return Err(EngineError::Platform(
                "H.264 4:2:0 encoding requires even dimensions".to_string(),
            ));
        }
        Ok(Self {
            width,
            height,
            fps: DEFAULT_FPS,
            bitrate_bps: DEFAULT_BITRATE_BPS,
            keyframe_interval: DEFAULT_KEYFRAME_INTERVAL,
        })
    }

    fn frame_duration_ms(&self) -> u64 {
        (1000 / self.fps.max(1)) as u64
    }

    fn frame_duration_hns(&self) -> i64 {
        (10_000_000 / self.fps.max(1)) as i64
    }
}

#[derive(Clone, Debug)]
pub struct EncodedFrame {
    pub data: Vec<u8>,
    pub keyframe: bool,
    pub timestamp_ms: u64,
}

pub trait VideoEncoder {
    fn backend(&self) -> &'static str;
    fn encode(
        &mut self,
        frame: &Nv12Frame,
        force_keyframe: bool,
    ) -> Result<Vec<EncodedFrame>, EngineError>;
    fn flush(&mut self) -> Result<Vec<EncodedFrame>, EngineError> {
        Ok(Vec::new())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncoderProbe {
    pub backend: &'static str,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub input_bytes: usize,
    pub frames_submitted: u32,
    pub frames_emitted: usize,
    pub encoded_bytes: usize,
    pub keyframes: usize,
    pub keyframe_ratio: f32,
    pub encode_ms: u64,
    pub first_timestamp_ms: Option<u64>,
    pub last_timestamp_ms: Option<u64>,
    pub checksum: String,
}

/// True when the byte stream contains an H.264 IDR slice or SPS NAL unit.
///
/// Media Foundation encoders may emit either Annex B start codes or 4-byte length-prefixed
/// NAL units, so both layouts are inspected.
pub fn contains_keyframe(data: &[u8]) -> bool {
    if data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1]) {
        return annex_b_contains_keyframe(data);
    }
    avcc_contains_keyframe(data)
}

fn annex_b_contains_keyframe(data: &[u8]) -> bool {
    let mut index = 0usize;
    while index + 3 < data.len() {
        let start = if data[index..].starts_with(&[0, 0, 0, 1]) {
            Some(index + 4)
        } else if data[index..].starts_with(&[0, 0, 1]) {
            Some(index + 3)
        } else {
            None
        };
        if let Some(header) = start {
            if let Some(byte) = data.get(header) {
                let nal_type = byte & 0x1f;
                if nal_type == 5 || nal_type == 7 {
                    return true;
                }
            }
            index = header;
        } else {
            index += 1;
        }
    }
    false
}

fn avcc_contains_keyframe(data: &[u8]) -> bool {
    let mut index = 0usize;
    while index + 4 <= data.len() {
        let length = u32::from_be_bytes([
            data[index],
            data[index + 1],
            data[index + 2],
            data[index + 3],
        ]) as usize;
        index += 4;
        if length == 0 || index + length > data.len() {
            return false;
        }
        let nal_type = data[index] & 0x1f;
        if nal_type == 5 || nal_type == 7 {
            return true;
        }
        index += length;
    }
    false
}

#[cfg(windows)]
pub use platform::H264Encoder;

#[cfg(windows)]
pub fn probe(monitor_id: Option<usize>) -> Result<EncoderProbe, EngineError> {
    use std::time::Instant;

    use sha2::{Digest, Sha256};

    use super::capture::ScreenCapture;
    use super::frame::bgra_to_nv12;
    use super::windows::WindowsCapturer;

    const PROBE_FRAMES: u32 = 30;

    let mut capturer = WindowsCapturer::new();
    let captured = capturer.capture(monitor_id)?;
    let mut nv12 = bgra_to_nv12(&captured);
    if nv12.width == 0 || nv12.height == 0 {
        return Err(EngineError::Platform(
            "captured frame is too small to encode".to_string(),
        ));
    }

    let config = EncoderConfig::new(nv12.width, nv12.height)?;
    let mut encoder = H264Encoder::new(config)?;
    let started = Instant::now();
    let mut encoded = Vec::new();

    for frame_index in 0..PROBE_FRAMES {
        nv12.timestamp_ms =
            captured.timestamp_ms + u64::from(frame_index) * config.frame_duration_ms();
        encoded.extend(encoder.encode(&nv12, frame_index == 0)?);
    }
    encoded.extend(encoder.flush()?);
    let encode_ms = started.elapsed().as_millis() as u64;

    let mut hasher = Sha256::new();
    let mut encoded_bytes = 0usize;
    let mut keyframes = 0usize;
    for frame in &encoded {
        hasher.update(&frame.data);
        encoded_bytes += frame.data.len();
        if frame.keyframe {
            keyframes += 1;
        }
    }

    Ok(EncoderProbe {
        backend: encoder.backend(),
        width: config.width,
        height: config.height,
        fps: config.fps,
        bitrate_bps: config.bitrate_bps,
        input_bytes: nv12.data.len(),
        frames_submitted: PROBE_FRAMES,
        frames_emitted: encoded.len(),
        encoded_bytes,
        keyframes,
        keyframe_ratio: if encoded.is_empty() {
            0.0
        } else {
            keyframes as f32 / encoded.len() as f32
        },
        encode_ms,
        first_timestamp_ms: encoded.first().map(|frame| frame.timestamp_ms),
        last_timestamp_ms: encoded.last().map(|frame| frame.timestamp_ms),
        checksum: if encoded.is_empty() {
            String::new()
        } else {
            hex::encode(hasher.finalize())
        },
    })
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::ptr;

    use openh264::encoder::{
        Encoder as OpenH264, EncoderConfig as OpenH264Config, FrameType, RateControlMode,
    };
    use openh264::formats::YUVBuffer;
    use openh264::{OpenH264API, Timestamp};
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::Media::MediaFoundation::{
        eAVEncH264VProfile_Main, CMSH264EncoderMFT, IMFActivate, IMFMediaBuffer, IMFMediaType,
        IMFSample, IMFTransform, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFMediaType_Video, MFSampleExtension_CleanPoint, MFShutdown, MFStartup, MFTEnumEx,
        MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
        MFVideoTransferMatrix_BT601, MFSTARTUP_LITE, MFT_CATEGORY_VIDEO_ENCODER,
        MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
        MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MF_E_NOTACCEPTING,
        MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE,
        MF_MT_ALL_SAMPLES_INDEPENDENT, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MAX_KEYFRAME_SPACING, MF_MT_MPEG2_PROFILE,
        MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_YUV_MATRIX, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };

    use super::{EncodedFrame, EncoderConfig, VideoEncoder};
    use crate::engine::capture::EngineError;
    use crate::engine::frame::Nv12Frame;

    struct ComGuard {
        uninitialize: bool,
    }

    impl ComGuard {
        fn new() -> Result<Self, EngineError> {
            let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if result == RPC_E_CHANGED_MODE {
                return Ok(Self {
                    uninitialize: false,
                });
            }
            if result.is_err() {
                return Err(EngineError::Platform(format!(
                    "CoInitializeEx failed: {result:?}"
                )));
            }
            Ok(Self { uninitialize: true })
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.uninitialize {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct MfGuard;

    impl MfGuard {
        fn new() -> Result<Self, EngineError> {
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }
                .map_err(|error| EngineError::Platform(format!("MFStartup failed: {error}")))?;
            Ok(Self)
        }
    }

    impl Drop for MfGuard {
        fn drop(&mut self) {
            unsafe { MFShutdown() }.ok();
        }
    }

    pub struct OpenH264Encoder {
        encoder: OpenH264,
        config: EncoderConfig,
        frames_encoded: u64,
    }

    impl OpenH264Encoder {
        pub fn new(config: EncoderConfig) -> Result<Self, EngineError> {
            let settings = OpenH264Config::new()
                .set_bitrate_bps(config.bitrate_bps)
                .max_frame_rate(config.fps as f32)
                .rate_control_mode(RateControlMode::Bitrate);
            let encoder = OpenH264::with_api_config(OpenH264API::from_source(), settings).map_err(
                |error| EngineError::Platform(format!("create OpenH264 encoder: {error}")),
            )?;
            Ok(Self {
                encoder,
                config,
                frames_encoded: 0,
            })
        }
    }

    impl VideoEncoder for OpenH264Encoder {
        fn backend(&self) -> &'static str {
            "openh264-software"
        }

        fn encode(
            &mut self,
            frame: &Nv12Frame,
            force_keyframe: bool,
        ) -> Result<Vec<EncodedFrame>, EngineError> {
            validate_frame(frame, self.config)?;

            let periodic_keyframe = self.config.keyframe_interval > 0
                && self.frames_encoded > 0
                && self.frames_encoded % u64::from(self.config.keyframe_interval) == 0;
            if (force_keyframe || periodic_keyframe) && self.frames_encoded > 0 {
                self.encoder.force_intra_frame();
            }

            let i420 = nv12_to_i420(frame);
            let yuv = YUVBuffer::from_vec(i420, frame.width as usize, frame.height as usize);
            let bitstream = self
                .encoder
                .encode_at(&yuv, Timestamp::from_millis(frame.timestamp_ms))
                .map_err(|error| {
                    EngineError::Platform(format!("OpenH264 encode failed: {error}"))
                })?;
            let keyframe = matches!(bitstream.frame_type(), FrameType::IDR | FrameType::I);
            let data = bitstream.to_vec();
            self.frames_encoded += 1;

            if data.is_empty() {
                return Ok(Vec::new());
            }
            Ok(vec![EncodedFrame {
                data,
                keyframe,
                timestamp_ms: frame.timestamp_ms,
            }])
        }
    }

    pub enum H264Encoder {
        MediaFoundation(MediaFoundationEncoder),
        OpenH264(OpenH264Encoder),
    }

    impl H264Encoder {
        pub fn new(config: EncoderConfig) -> Result<Self, EngineError> {
            match MediaFoundationEncoder::new(config) {
                Ok(encoder) => Ok(Self::MediaFoundation(encoder)),
                Err(mf_error) => {
                    OpenH264Encoder::new(config)
                        .map(Self::OpenH264)
                        .map_err(|openh264_error| {
                            EngineError::Platform(format!(
                                "Media Foundation encoder unavailable ({mf_error}); \
                             OpenH264 fallback failed: {openh264_error}"
                            ))
                        })
                }
            }
        }
    }

    impl VideoEncoder for H264Encoder {
        fn backend(&self) -> &'static str {
            match self {
                Self::MediaFoundation(encoder) => encoder.backend(),
                Self::OpenH264(encoder) => encoder.backend(),
            }
        }

        fn encode(
            &mut self,
            frame: &Nv12Frame,
            force_keyframe: bool,
        ) -> Result<Vec<EncodedFrame>, EngineError> {
            match self {
                Self::MediaFoundation(encoder) => encoder.encode(frame, force_keyframe),
                Self::OpenH264(encoder) => encoder.encode(frame, force_keyframe),
            }
        }

        fn flush(&mut self) -> Result<Vec<EncodedFrame>, EngineError> {
            match self {
                Self::MediaFoundation(encoder) => encoder.flush(),
                Self::OpenH264(encoder) => encoder.flush(),
            }
        }
    }

    pub struct MediaFoundationEncoder {
        transform: IMFTransform,
        config: EncoderConfig,
        output_info: windows::Win32::Media::MediaFoundation::MFT_OUTPUT_STREAM_INFO,
        backend: &'static str,
        last_timestamp_ms: u64,
        _mf: MfGuard,
        _com: ComGuard,
    }

    impl MediaFoundationEncoder {
        pub fn new(config: EncoderConfig) -> Result<Self, EngineError> {
            Self::create(config, true)
        }

        #[cfg(test)]
        pub(crate) fn new_software(config: EncoderConfig) -> Result<Self, EngineError> {
            Self::create(config, false)
        }

        fn create(config: EncoderConfig, allow_hardware: bool) -> Result<Self, EngineError> {
            let com = ComGuard::new()?;
            let mf = MfGuard::new()?;
            let input_info = encoder_input_info();
            let output_info = encoder_output_info();
            let mut failures = Vec::new();
            let mut configured = None;

            let activations = if allow_hardware {
                unsafe { hardware_activations(&input_info, &output_info) }
            } else {
                Vec::new()
            };
            for activation in activations {
                let transform: IMFTransform = match unsafe { activation.ActivateObject() } {
                    Ok(transform) => transform,
                    Err(error) => {
                        failures.push(format!("activate hardware MFT: {error}"));
                        continue;
                    }
                };
                match Self::configure(&transform, config) {
                    Ok(output_info) => {
                        configured = Some((transform, output_info, "mf-hardware"));
                        break;
                    }
                    Err(error) => failures.push(format!("configure hardware MFT: {error}")),
                }
            }

            if configured.is_none() {
                let transform: IMFTransform =
                    unsafe { CoCreateInstance(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER) }
                        .map_err(|error| {
                            EngineError::Platform(format!("create software H.264 MFT: {error}"))
                        })?;
                match Self::configure(&transform, config) {
                    Ok(output_info) => {
                        configured = Some((transform, output_info, "mf-software"));
                    }
                    Err(error) => failures.push(format!("configure software MFT: {error}")),
                }
            }

            let (transform, output_info, backend) = configured.ok_or_else(|| {
                EngineError::Platform(format!(
                    "no usable Media Foundation H.264 encoder: {}",
                    failures.join("; ")
                ))
            })?;

            Ok(Self {
                transform,
                config,
                output_info,
                backend,
                last_timestamp_ms: config.frame_duration_ms(),
                _mf: mf,
                _com: com,
            })
        }

        fn configure(
            transform: &IMFTransform,
            config: EncoderConfig,
        ) -> Result<windows::Win32::Media::MediaFoundation::MFT_OUTPUT_STREAM_INFO, EngineError>
        {
            let input_type = unsafe { create_input_type(config) }?;
            let output_type = unsafe { create_output_type(config) }?;
            unsafe {
                transform
                    .SetOutputType(0, &output_type, 0)
                    .map_err(|error| {
                        EngineError::Platform(format!("SetOutputType failed: {error}"))
                    })?;
                transform.SetInputType(0, &input_type, 0).map_err(|error| {
                    EngineError::Platform(format!("SetInputType failed: {error}"))
                })?;
            }

            let output_info = unsafe { transform.GetOutputStreamInfo(0) }
                .map_err(|error| EngineError::Platform(format!("GetOutputStreamInfo: {error}")))?;

            unsafe {
                transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                    .map_err(|error| {
                        EngineError::Platform(format!("begin streaming failed: {error}"))
                    })?;
                transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                    .map_err(|error| {
                        EngineError::Platform(format!("start stream failed: {error}"))
                    })?;
            }

            Ok(output_info)
        }

        fn pull_outputs(&mut self) -> Result<Vec<EncodedFrame>, EngineError> {
            let mut frames = Vec::new();
            loop {
                let provides_samples =
                    self.output_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
                let mut output = MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(None),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                };

                if !provides_samples {
                    let size = self
                        .output_info
                        .cbSize
                        .max(self.config.width * self.config.height);
                    let sample = unsafe { MFCreateSample() }.map_err(mf_error("MFCreateSample"))?;
                    let buffer = unsafe { MFCreateMemoryBuffer(size) }
                        .map_err(mf_error("MFCreateMemoryBuffer"))?;
                    unsafe { sample.AddBuffer(&buffer) }.map_err(mf_error("AddBuffer"))?;
                    output.pSample = ManuallyDrop::new(Some(sample));
                }

                let mut status = 0u32;
                let result = unsafe {
                    self.transform
                        .ProcessOutput(0, std::slice::from_mut(&mut output), &mut status)
                };
                let sample = unsafe { ManuallyDrop::take(&mut output.pSample) };
                let events = unsafe { ManuallyDrop::take(&mut output.pEvents) };
                drop(events);

                match result {
                    Ok(()) => match sample {
                        Some(sample) => frames.push(self.copy_sample(&sample)?),
                        None => break,
                    },
                    Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        drop(sample);
                        self.renegotiate_output()?;
                    }
                    Err(error) => {
                        drop(sample);
                        return Err(EngineError::Platform(format!(
                            "ProcessOutput failed: {error}"
                        )));
                    }
                }
            }
            Ok(frames)
        }

        fn renegotiate_output(&mut self) -> Result<(), EngineError> {
            let output_type = unsafe { self.transform.GetOutputAvailableType(0, 0) }
                .map_err(mf_error("GetOutputAvailableType"))?;
            unsafe { self.transform.SetOutputType(0, &output_type, 0) }
                .map_err(mf_error("SetOutputType stream change"))?;
            self.output_info = unsafe { self.transform.GetOutputStreamInfo(0) }
                .map_err(mf_error("GetOutputStreamInfo stream change"))?;
            Ok(())
        }

        fn copy_sample(&mut self, sample: &IMFSample) -> Result<EncodedFrame, EngineError> {
            let buffer = unsafe { sample.ConvertToContiguousBuffer() }
                .map_err(mf_error("ConvertToContiguousBuffer"))?;
            let data = unsafe { copy_buffer(&buffer) }?;
            let timestamp_hns = unsafe { sample.GetSampleTime() }
                .unwrap_or((self.last_timestamp_ms * 10_000) as i64);
            let timestamp_ms = (timestamp_hns.max(0) as u64) / 10_000;
            self.last_timestamp_ms = timestamp_ms;
            Ok(EncodedFrame {
                keyframe: super::contains_keyframe(&data),
                data,
                timestamp_ms,
            })
        }
    }

    impl VideoEncoder for MediaFoundationEncoder {
        fn backend(&self) -> &'static str {
            self.backend
        }

        fn encode(
            &mut self,
            frame: &Nv12Frame,
            force_keyframe: bool,
        ) -> Result<Vec<EncodedFrame>, EngineError> {
            validate_frame(frame, self.config)?;

            let sample = unsafe { create_sample(frame, force_keyframe, self.config) }?;
            let mut frames = Vec::new();
            let mut attempts = 0;
            loop {
                match unsafe { self.transform.ProcessInput(0, &sample, 0) } {
                    Ok(()) => break,
                    Err(error) if error.code() == MF_E_NOTACCEPTING && attempts < 16 => {
                        frames.extend(self.pull_outputs()?);
                        attempts += 1;
                    }
                    Err(error) => {
                        return Err(EngineError::Platform(format!(
                            "ProcessInput failed: {error}"
                        )));
                    }
                }
            }
            frames.extend(self.pull_outputs()?);
            Ok(frames)
        }

        fn flush(&mut self) -> Result<Vec<EncodedFrame>, EngineError> {
            unsafe {
                self.transform
                    .ProcessMessage(
                        windows::Win32::Media::MediaFoundation::MFT_MESSAGE_NOTIFY_END_OF_STREAM,
                        0,
                    )
                    .map_err(mf_error("end stream"))?;
            }
            self.pull_outputs()
        }
    }

    fn mf_error(context: &'static str) -> impl FnOnce(windows::core::Error) -> EngineError {
        move |error| EngineError::Platform(format!("{context}: {error}"))
    }

    fn validate_frame(frame: &Nv12Frame, config: EncoderConfig) -> Result<(), EngineError> {
        if frame.width != config.width || frame.height != config.height {
            return Err(EngineError::Platform(format!(
                "encoder expects {}x{}, got {}x{}",
                config.width, config.height, frame.width, frame.height
            )));
        }
        if frame.data.len() != (frame.width * frame.height * 3 / 2) as usize {
            return Err(EngineError::Platform(
                "NV12 frame buffer has an unexpected size".to_string(),
            ));
        }
        Ok(())
    }

    fn nv12_to_i420(frame: &Nv12Frame) -> Vec<u8> {
        let luma_len = (frame.width * frame.height) as usize;
        let chroma_len = luma_len / 4;
        let mut data = Vec::with_capacity(luma_len + chroma_len * 2);
        data.extend_from_slice(&frame.data[..luma_len]);

        let mut u = Vec::with_capacity(chroma_len);
        let mut v = Vec::with_capacity(chroma_len);
        for pair in frame.data[luma_len..].chunks_exact(2) {
            u.push(pair[0]);
            v.push(pair[1]);
        }
        data.extend_from_slice(&u);
        data.extend_from_slice(&v);
        data
    }

    fn encoder_input_info() -> windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO {
        windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_NV12,
        }
    }

    fn encoder_output_info() -> windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO {
        windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        }
    }

    unsafe fn hardware_activations(
        input: &windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO,
        output: &windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO,
    ) -> Vec<IMFActivate> {
        let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
        let mut activations: *mut Option<IMFActivate> = ptr::null_mut();
        let mut count = 0u32;
        let result = unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                Some(input),
                Some(output),
                &mut activations,
                &mut count,
            )
        };
        if result.is_err() || activations.is_null() || count == 0 {
            if !activations.is_null() {
                unsafe { CoTaskMemFree(Some(activations as *const c_void)) };
            }
            return Vec::new();
        }

        let slots = unsafe { std::slice::from_raw_parts(activations, count as usize) };
        let owned: Vec<Option<IMFActivate>> = slots
            .iter()
            .map(|slot| unsafe { ptr::read(slot) })
            .collect();
        unsafe { CoTaskMemFree(Some(activations as *const c_void)) };
        owned.into_iter().flatten().collect()
    }

    unsafe fn create_input_type(config: EncoderConfig) -> Result<IMFMediaType, EngineError> {
        let media_type = unsafe { MFCreateMediaType() }.map_err(mf_error("MFCreateMediaType"))?;
        unsafe {
            media_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(mf_error("input major type"))?;
            media_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(mf_error("input subtype"))?;
            media_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack(config.width, config.height))
                .map_err(mf_error("input frame size"))?;
            media_type
                .SetUINT64(&MF_MT_FRAME_RATE, pack(config.fps, 1))
                .map_err(mf_error("input frame rate"))?;
            media_type
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))
                .map_err(mf_error("input aspect ratio"))?;
            media_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(mf_error("input interlace mode"))?;
            media_type
                .SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)
                .map_err(mf_error("input YUV matrix"))?;
        }
        Ok(media_type)
    }

    unsafe fn create_output_type(config: EncoderConfig) -> Result<IMFMediaType, EngineError> {
        let media_type = unsafe { MFCreateMediaType() }.map_err(mf_error("MFCreateMediaType"))?;
        unsafe {
            media_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(mf_error("output major type"))?;
            media_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(mf_error("output subtype"))?;
            media_type
                .SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate_bps)
                .map_err(mf_error("output bitrate"))?;
            media_type
                .SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, config.keyframe_interval)
                .map_err(mf_error("output keyframe spacing"))?;
            media_type
                .SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)
                .map_err(mf_error("output profile"))?;
            media_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack(config.width, config.height))
                .map_err(mf_error("output frame size"))?;
            media_type
                .SetUINT64(&MF_MT_FRAME_RATE, pack(config.fps, 1))
                .map_err(mf_error("output frame rate"))?;
            media_type
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))
                .map_err(mf_error("output aspect ratio"))?;
            media_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(mf_error("output interlace mode"))?;
            media_type.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 0).ok();
        }
        Ok(media_type)
    }

    unsafe fn create_sample(
        frame: &Nv12Frame,
        force_keyframe: bool,
        config: EncoderConfig,
    ) -> Result<IMFSample, EngineError> {
        let sample = unsafe { MFCreateSample() }.map_err(mf_error("MFCreateSample"))?;
        let buffer = unsafe { MFCreateMemoryBuffer(frame.data.len() as u32) }
            .map_err(mf_error("MFCreateMemoryBuffer"))?;
        unsafe {
            let mut pointer: *mut u8 = ptr::null_mut();
            buffer
                .Lock(&mut pointer, None, None)
                .map_err(mf_error("Lock input buffer"))?;
            ptr::copy_nonoverlapping(frame.data.as_ptr(), pointer, frame.data.len());
            buffer.Unlock().map_err(mf_error("Unlock input buffer"))?;
            buffer
                .SetCurrentLength(frame.data.len() as u32)
                .map_err(mf_error("set input length"))?;
            sample
                .AddBuffer(&buffer)
                .map_err(mf_error("AddBuffer input"))?;
            sample
                .SetSampleTime((frame.timestamp_ms * 10_000) as i64)
                .map_err(mf_error("SetSampleTime"))?;
            sample
                .SetSampleDuration(config.frame_duration_hns())
                .map_err(mf_error("SetSampleDuration"))?;
            if force_keyframe {
                sample.SetUINT32(&MFSampleExtension_CleanPoint, 1).ok();
            }
        }
        Ok(sample)
    }

    unsafe fn copy_buffer(buffer: &IMFMediaBuffer) -> Result<Vec<u8>, EngineError> {
        let mut pointer: *mut u8 = ptr::null_mut();
        let mut length = 0u32;
        unsafe {
            buffer
                .Lock(&mut pointer, None, Some(&mut length))
                .map_err(mf_error("Lock output buffer"))?;
            let data = std::slice::from_raw_parts(pointer, length as usize).to_vec();
            buffer.Unlock().map_err(mf_error("Unlock output buffer"))?;
            Ok(data)
        }
    }

    fn pack(high: u32, low: u32) -> u64 {
        ((high as u64) << 32) | low as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_rejects_odd_dimensions() {
        assert!(EncoderConfig::new(1920, 1080).is_ok());
        assert!(EncoderConfig::new(1919, 1080).is_err());
        assert!(EncoderConfig::new(0, 1080).is_err());
    }

    #[test]
    fn detects_annex_b_idr() {
        let data = [0, 0, 0, 1, 0x65, 0, 0, 1, 0x41];
        assert!(contains_keyframe(&data));
    }

    #[test]
    fn detects_annex_b_sps() {
        let data = [0, 0, 1, 0x67, 0, 0, 1, 0x68, 0, 0, 1, 0x65];
        assert!(contains_keyframe(&data));
    }

    #[test]
    fn rejects_non_keyframe_annex_b() {
        let data = [0, 0, 0, 1, 0x41, 0x9a, 0x02];
        assert!(!contains_keyframe(&data));
    }

    #[test]
    fn detects_avcc_idr() {
        let data = [0, 0, 0, 1, 0x65, 0, 0, 0, 1, 0x41];
        assert!(contains_keyframe(&data));
    }

    #[test]
    fn rejects_truncated_avcc() {
        let data = [0, 0, 0, 5, 0x41];
        assert!(!contains_keyframe(&data));
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn encodes_synthetic_frame() {
        use super::platform::MediaFoundationEncoder;

        let config = EncoderConfig::new(320, 240).expect("config");
        let mut encoder = MediaFoundationEncoder::new(config).expect("create encoder");
        let mut frame = Nv12Frame {
            width: 320,
            height: 240,
            data: vec![16; 320 * 240 * 3 / 2],
            timestamp_ms: 0,
        };
        for offset in (320 * 240)..frame.data.len() {
            frame.data[offset] = 128;
        }

        let mut frames = Vec::new();
        for index in 0..20 {
            frame.timestamp_ms = index * 33;
            frames.extend(encoder.encode(&frame, index == 0).expect("encode frame"));
        }
        frames.extend(encoder.flush().expect("flush"));

        assert!(!frames.is_empty());
        assert!(frames.iter().any(|frame| frame.keyframe));
        assert!(frames.iter().all(|frame| !frame.data.is_empty()));
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn probes_primary_monitor_through_encoder() {
        let probe = super::probe(None).expect("encoder probe");
        assert!(probe.width > 0 && probe.height > 0);
        assert!(probe.frames_emitted > 0);
        assert!(probe.encoded_bytes > 0);
        assert!(probe.keyframes > 0);
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn encodes_synthetic_frame_with_software_fallback() {
        use super::platform::MediaFoundationEncoder;

        let config = EncoderConfig::new(320, 240).expect("config");
        let mut encoder =
            MediaFoundationEncoder::new_software(config).expect("create software encoder");
        let mut frame = Nv12Frame {
            width: 320,
            height: 240,
            data: vec![16; 320 * 240 * 3 / 2],
            timestamp_ms: 0,
        };
        for offset in (320 * 240)..frame.data.len() {
            frame.data[offset] = 128;
        }

        let mut frames = Vec::new();
        for index in 0..20 {
            frame.timestamp_ms = index * 33;
            frames.extend(encoder.encode(&frame, index == 0).expect("encode frame"));
        }
        frames.extend(encoder.flush().expect("flush"));

        assert!(!frames.is_empty());
        assert!(frames.iter().any(|frame| frame.keyframe));
    }

    #[cfg(windows)]
    #[test]
    fn encodes_synthetic_frame_with_openh264() {
        use super::platform::OpenH264Encoder;

        let mut config = EncoderConfig::new(320, 240).expect("config");
        config.keyframe_interval = 5;
        let mut encoder = OpenH264Encoder::new(config).expect("create OpenH264 encoder");
        let mut frame = Nv12Frame {
            width: 320,
            height: 240,
            data: vec![16; 320 * 240 * 3 / 2],
            timestamp_ms: 0,
        };
        for offset in (320 * 240)..frame.data.len() {
            frame.data[offset] = 128;
        }

        let mut frames = Vec::new();
        for index in 0..12 {
            frame.timestamp_ms = index * 33;
            frames.extend(encoder.encode(&frame, index == 0).expect("encode frame"));
        }

        assert!(!frames.is_empty());
        assert!(frames.iter().filter(|frame| frame.keyframe).count() >= 3);
        assert!(frames.iter().all(|frame| !frame.data.is_empty()));
    }
}
