//! WebRTC host transport for the Windows capture pipeline.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rtc::interceptor::Registry;
use rtc::media::Sample;
use rtc::media_stream::MediaStreamTrack;
use rtc::peer_connection::configuration::interceptor_registry::register_default_interceptors;
use rtc::peer_connection::configuration::media_engine::{MediaEngine, MIME_TYPE_H264};
use rtc::peer_connection::configuration::RTCConfigurationBuilder;
use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::transport::RTCIceServer;
use rtc::rtp_transceiver::rtp_sender::{
    RTCRtpCodec, RTCRtpCodecParameters, RTCRtpCodingParameters, RTCRtpEncodingParameters,
    RtpCodecKind,
};
use rtc::rtp_transceiver::PayloadType;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use webrtc::media_stream::track_local::static_sample::TrackLocalStaticSample;
use webrtc::media_stream::track_local::TrackLocal;
use webrtc::media_stream::Track;
use webrtc::peer_connection::{
    PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceCandidateInit,
    RTCIceGatheringState, RTCPeerConnectionIceEvent, RTCPeerConnectionState,
};
use webrtc::rtp_transceiver::RtpSender;
use webrtc::runtime::{channel, Receiver, Sender};

use super::capture::ScreenCapture;
use super::encoder::{EncodedFrame, EncoderConfig, H264Encoder, VideoEncoder};
use super::frame::bgra_to_nv12;
use super::input::{self, InputBounds, RemoteInput};
use super::windows::WindowsCapturer;

const H264_PAYLOAD_TYPE: PayloadType = 102;
const FRAME_DURATION: Duration = Duration::from_millis(33);
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(30);
const ICE_GATHERING_TIMEOUT: Duration = Duration::from_secs(15);
const MIN_BITRATE_BPS: u32 = 500_000;
const MAX_BITRATE_BPS: u32 = 6_000_000;
const BITRATE_SAMPLE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IceServerConfig {
    pub urls: Vec<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub credential: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("WebRTC runtime is unavailable")]
    RuntimeUnavailable,
    #[error("ICE gathering timed out")]
    IceGatheringTimeout,
    #[error("peer connection stopped before ICE gathering completed")]
    IceGatheringStopped,
    #[error("peer connection did not produce a local description")]
    MissingLocalDescription,
    #[error(transparent)]
    WebRtc(#[from] webrtc::error::Error),
}

struct HostHandler {
    app: Option<AppHandle>,
    session_id: String,
    gather_complete_tx: Option<Sender<()>>,
    connected_tx: Sender<()>,
    force_keyframe: Arc<AtomicBool>,
}

#[async_trait]
impl PeerConnectionEventHandler for HostHandler {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            if let Some(sender) = &self.gather_complete_tx {
                let _ = sender.try_send(());
            }
        }
    }

    async fn on_ice_candidate(&self, event: RTCPeerConnectionIceEvent) {
        if let (Some(app), Ok(candidate)) = (&self.app, event.candidate.to_json()) {
            let _ = app.emit(
                "webrtc-ice",
                HostIceEvent {
                    session_id: self.session_id.clone(),
                    candidate,
                },
            );
        }
    }

    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        if state == RTCPeerConnectionState::Connected {
            self.force_keyframe.store(true, Ordering::Release);
            let _ = self.connected_tx.try_send(());
        }
    }
}

pub struct HostTransport {
    pub peer_connection: Arc<dyn PeerConnection>,
    pub video_track: Arc<TrackLocalStaticSample>,
    pub video_sender: Arc<dyn RtpSender>,
    pub answer_sdp: String,
    connected: Receiver<()>,
    force_keyframe: Arc<AtomicBool>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HostIceEvent {
    session_id: String,
    candidate: RTCIceCandidateInit,
}

pub async fn accept_offer(
    app: Option<AppHandle>,
    session_id: String,
    offer_sdp: String,
    ice_servers: Vec<IceServerConfig>,
) -> Result<HostTransport, TransportError> {
    let runtime = webrtc::runtime::default_runtime().ok_or(TransportError::RuntimeUnavailable)?;

    let mut media_engine = MediaEngine::default();
    media_engine.register_default_codecs()?;
    let video_codec = h264_codec();

    let registry = register_default_interceptors(Registry::new(), &mut media_engine)?;
    let configuration = RTCConfigurationBuilder::new()
        .with_ice_servers(
            ice_servers
                .into_iter()
                .map(|server| RTCIceServer {
                    urls: server.urls,
                    username: server.username.unwrap_or_default(),
                    credential: server.credential.unwrap_or_default(),
                })
                .collect(),
        )
        .build();

    let (gather_complete_tx, mut gather_complete_rx) = channel::<()>(1);
    let (connected_tx, connected_rx) = channel::<()>(1);
    let force_keyframe = Arc::new(AtomicBool::new(true));
    let wait_for_gathering = app.is_none();
    let handler = Arc::new(HostHandler {
        gather_complete_tx: wait_for_gathering.then_some(gather_complete_tx),
        app,
        session_id,
        connected_tx,
        force_keyframe: Arc::clone(&force_keyframe),
    });

    let peer_connection = PeerConnectionBuilder::new()
        .with_configuration(configuration)
        .with_media_engine(media_engine)
        .with_interceptor_registry(registry)
        .with_handler(handler)
        .with_runtime(Arc::clone(&runtime))
        .with_udp_addrs(vec!["0.0.0.0:0".to_string()])
        .build()
        .await?;

    let video_track = Arc::new(TrackLocalStaticSample::new(
        Instant::now(),
        MediaStreamTrack::new(
            "yourremote-video-stream".to_string(),
            "yourremote-video-track".to_string(),
            "yourremote-video-label".to_string(),
            RtpCodecKind::Video,
            vec![RTCRtpEncodingParameters {
                rtp_coding_parameters: RTCRtpCodingParameters {
                    ssrc: Some(rand::random::<u32>()),
                    ..Default::default()
                },
                codec: video_codec.rtp_codec,
                ..Default::default()
            }],
        ),
    )?);
    let video_sender = peer_connection
        .add_track(Arc::clone(&video_track) as Arc<dyn TrackLocal>)
        .await?;

    let offer = RTCSessionDescription::offer(offer_sdp)?;
    peer_connection.set_remote_description(offer).await?;
    let answer = peer_connection.create_answer(None).await?;
    peer_connection.set_local_description(answer).await?;

    if wait_for_gathering {
        webrtc::runtime::timeout(
            runtime.as_ref(),
            ICE_GATHERING_TIMEOUT,
            gather_complete_rx.recv(),
        )
        .await
        .map_err(|_| TransportError::IceGatheringTimeout)?
        .ok_or(TransportError::IceGatheringStopped)?;
    }

    let local_description = peer_connection
        .local_description()
        .await
        .ok_or(TransportError::MissingLocalDescription)?;

    Ok(HostTransport {
        peer_connection: Arc::new(peer_connection),
        video_track,
        video_sender,
        answer_sdp: local_description.sdp,
        connected: connected_rx,
        force_keyframe,
    })
}

fn h264_codec() -> RTCRtpCodecParameters {
    RTCRtpCodecParameters {
        rtp_codec: RTCRtpCodec {
            mime_type: MIME_TYPE_H264.to_string(),
            clock_rate: 90_000,
            channels: 0,
            sdp_fmtp_line: "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
                .to_string(),
            rtcp_feedback: vec![],
        },
        payload_type: H264_PAYLOAD_TYPE,
        ..Default::default()
    }
}

#[derive(Default)]
pub struct HostSessions {
    sessions: Mutex<HashMap<String, HostSession>>,
}

struct HostSession {
    peer_connection: Arc<dyn PeerConnection>,
    stop: Arc<AtomicBool>,
    input_allowed: bool,
    input_enabled: bool,
    input_bounds: InputBounds,
    monitor_id: Arc<AtomicUsize>,
}

impl HostSessions {
    pub async fn start(
        &self,
        app: AppHandle,
        session_id: String,
        offer_sdp: String,
        ice_servers: Vec<IceServerConfig>,
        monitor_id: Option<usize>,
        input_allowed: bool,
    ) -> Result<String, String> {
        let runtime = webrtc::runtime::default_runtime()
            .ok_or_else(|| "WebRTC runtime is unavailable".to_string())?;
        let capturer = WindowsCapturer::new();
        let monitors = capturer.monitors().map_err(|error| error.to_string())?;
        let monitor = monitor_id
            .and_then(|id| monitors.iter().find(|monitor| monitor.id == id))
            .or_else(|| monitors.iter().find(|monitor| monitor.primary))
            .or_else(|| monitors.first())
            .ok_or_else(|| "no input target monitor was found".to_string())?;
        let input_bounds = InputBounds {
            x: monitor.x,
            y: monitor.y,
            width: monitor.width,
            height: monitor.height,
        };
        let monitor_id = Arc::new(AtomicUsize::new(monitor.id));
        let transport = accept_offer(Some(app), session_id.clone(), offer_sdp, ice_servers)
            .await
            .map_err(|error| error.to_string())?;
        let answer_sdp = transport.answer_sdp.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let (frames_tx, frames_rx) = channel::<EncodedFrame>(120);
        let target_bitrate = Arc::new(std::sync::atomic::AtomicU32::new(MAX_BITRATE_BPS));

        let peer_connection = Arc::clone(&transport.peer_connection);
        let force_keyframe = Arc::clone(&transport.force_keyframe);
        let capture_monitor = Arc::clone(&monitor_id);
        let monitor_sender = Arc::clone(&transport.video_sender);
        let monitor_stop = Arc::clone(&stop);
        let monitor_bitrate = Arc::clone(&target_bitrate);
        let monitor_runtime = Arc::clone(&runtime);
        runtime.spawn(Box::pin(adapt_bitrate(
            monitor_sender,
            monitor_bitrate,
            monitor_stop,
            monitor_runtime,
        )));
        runtime.spawn(Box::pin(stream_video(
            transport,
            frames_tx,
            frames_rx,
            Arc::clone(&stop),
            target_bitrate,
            force_keyframe,
            capture_monitor,
            Arc::clone(&runtime),
        )));

        let previous = self.sessions.lock().unwrap().insert(
            session_id,
            HostSession {
                peer_connection,
                stop,
                input_allowed,
                input_enabled: false,
                input_bounds,
                monitor_id,
            },
        );
        if let Some(previous) = previous {
            previous.stop.store(true, Ordering::Release);
            let _ = previous.peer_connection.close().await;
        }

        Ok(answer_sdp)
    }

    pub async fn close(&self, session_id: &str) -> Result<(), String> {
        let session = self.sessions.lock().unwrap().remove(session_id);
        if let Some(session) = session {
            session.stop.store(true, Ordering::Release);
            session
                .peer_connection
                .close()
                .await
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub async fn add_ice_candidate(
        &self,
        session_id: &str,
        candidate: RTCIceCandidateInit,
    ) -> Result<(), String> {
        let peer_connection = self
            .sessions
            .lock()
            .unwrap()
            .get(session_id)
            .map(|session| Arc::clone(&session.peer_connection))
            .ok_or_else(|| "WebRTC host session is not ready".to_string())?;
        peer_connection
            .add_ice_candidate(candidate)
            .await
            .map_err(|error| error.to_string())
    }

    pub async fn restart(&self, session_id: &str, offer_sdp: String) -> Result<String, String> {
        let peer_connection = self
            .sessions
            .lock()
            .unwrap()
            .get(session_id)
            .map(|session| Arc::clone(&session.peer_connection))
            .ok_or_else(|| "WebRTC host session is not ready".to_string())?;
        let offer = RTCSessionDescription::offer(offer_sdp).map_err(|error| error.to_string())?;
        peer_connection
            .set_remote_description(offer)
            .await
            .map_err(|error| error.to_string())?;
        let answer = peer_connection
            .create_answer(None)
            .await
            .map_err(|error| error.to_string())?;
        peer_connection
            .set_local_description(answer)
            .await
            .map_err(|error| error.to_string())?;
        peer_connection
            .local_description()
            .await
            .map(|description| description.sdp)
            .ok_or_else(|| "WebRTC host did not create a restart answer".to_string())
    }

    pub fn set_input_enabled(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        let mut sessions = self.sessions.lock().unwrap();
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "WebRTC host session is not ready".to_string())?;
        if enabled && !session.input_allowed {
            return Err("this session does not have host input permission".to_string());
        }
        session.input_enabled = enabled;
        Ok(())
    }

    pub fn inject_input(&self, session_id: &str, event: RemoteInput) -> Result<(), String> {
        let (allowed, enabled, bounds) = {
            let sessions = self.sessions.lock().unwrap();
            let session = sessions
                .get(session_id)
                .ok_or_else(|| "WebRTC host session is not ready".to_string())?;
            (
                session.input_allowed,
                session.input_enabled,
                session.input_bounds,
            )
        };
        if !allowed || !enabled {
            return Err("host input control is disabled".to_string());
        }
        input::inject(event, bounds)
    }

    pub fn set_monitor(&self, session_id: &str, monitor_id: usize) -> Result<(), String> {
        let monitors = WindowsCapturer::new()
            .monitors()
            .map_err(|error| error.to_string())?;
        let monitor = monitors
            .iter()
            .find(|monitor| monitor.id == monitor_id)
            .ok_or_else(|| "selected display is no longer available".to_string())?;
        let mut sessions = self.sessions.lock().unwrap();
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "WebRTC host session is not ready".to_string())?;
        session.monitor_id.store(monitor_id, Ordering::Release);
        session.input_bounds = InputBounds {
            x: monitor.x,
            y: monitor.y,
            width: monitor.width,
            height: monitor.height,
        };
        Ok(())
    }
}

#[tauri::command]
pub async fn webrtc_start_host(
    app: AppHandle,
    state: State<'_, HostSessions>,
    session_id: String,
    offer_sdp: String,
    ice_servers: Vec<IceServerConfig>,
    monitor_id: Option<usize>,
    input_allowed: bool,
) -> Result<String, String> {
    state
        .start(
            app,
            session_id,
            offer_sdp,
            ice_servers,
            monitor_id,
            input_allowed,
        )
        .await
}

#[tauri::command]
pub async fn webrtc_add_host_candidate(
    state: State<'_, HostSessions>,
    session_id: String,
    candidate: RTCIceCandidateInit,
) -> Result<(), String> {
    state.add_ice_candidate(&session_id, candidate).await
}

#[tauri::command]
pub async fn webrtc_restart_host(
    state: State<'_, HostSessions>,
    session_id: String,
    offer_sdp: String,
) -> Result<String, String> {
    state.restart(&session_id, offer_sdp).await
}

#[tauri::command]
pub async fn webrtc_close_host(
    state: State<'_, HostSessions>,
    session_id: String,
) -> Result<(), String> {
    state.close(&session_id).await
}

#[tauri::command]
pub fn webrtc_set_host_input(
    state: State<'_, HostSessions>,
    session_id: String,
    enabled: bool,
) -> Result<(), String> {
    state.set_input_enabled(&session_id, enabled)
}

#[tauri::command]
pub fn inject_remote_input(
    state: State<'_, HostSessions>,
    session_id: String,
    event: RemoteInput,
) -> Result<(), String> {
    state.inject_input(&session_id, event)
}

#[tauri::command]
pub fn webrtc_set_host_monitor(
    state: State<'_, HostSessions>,
    session_id: String,
    monitor_id: usize,
) -> Result<(), String> {
    state.set_monitor(&session_id, monitor_id)
}

fn start_capture_thread(
    monitor_id: Arc<AtomicUsize>,
    frames_tx: Sender<EncodedFrame>,
    stop: Arc<AtomicBool>,
    target_bitrate: Arc<std::sync::atomic::AtomicU32>,
    force_keyframe_requested: Arc<AtomicBool>,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("yourremote-capture".to_string())
        .spawn(move || {
            if let Err(error) = capture_loop(
                monitor_id,
                frames_tx,
                stop,
                target_bitrate,
                force_keyframe_requested,
            ) {
                eprintln!("capture pipeline stopped: {error}");
            }
        })
        .map(|_| ())
        .map_err(|error| format!("failed to start capture thread: {error}"))
}

fn capture_loop(
    monitor_id: Arc<AtomicUsize>,
    frames_tx: Sender<EncodedFrame>,
    stop: Arc<AtomicBool>,
    target_bitrate: Arc<std::sync::atomic::AtomicU32>,
    force_keyframe_requested: Arc<AtomicBool>,
) -> Result<(), String> {
    let mut capturer = WindowsCapturer::new();
    let mut active_monitor = monitor_id.load(Ordering::Acquire);
    let captured = capturer
        .capture(Some(active_monitor))
        .map_err(|error| error.to_string())?;
    let mut nv12 = bgra_to_nv12(&captured);
    let mut config =
        EncoderConfig::new(nv12.width, nv12.height).map_err(|error| error.to_string())?;
    let mut encoder = H264Encoder::new(config).map_err(|error| error.to_string())?;
    let mut active_bitrate = config.bitrate_bps;
    let mut force_keyframe = true;
    let mut next_frame = Instant::now();

    while !stop.load(Ordering::Acquire) {
        let requested_monitor = monitor_id.load(Ordering::Acquire);
        if requested_monitor != active_monitor {
            match capturer.capture(Some(requested_monitor)) {
                Ok(captured) => {
                    let new_frame = bgra_to_nv12(&captured);
                    match EncoderConfig::new(new_frame.width, new_frame.height).and_then(
                        |new_config| {
                            H264Encoder::new(new_config)
                                .map(|new_encoder| (new_config, new_encoder))
                        },
                    ) {
                        Ok((new_config, new_encoder)) => {
                            config = new_config;
                            active_bitrate = config.bitrate_bps;
                            encoder = new_encoder;
                            active_monitor = requested_monitor;
                            nv12 = new_frame;
                            force_keyframe = true;
                        }
                        Err(error) => {
                            eprintln!("could not switch capture display: {error}");
                            monitor_id.store(active_monitor, Ordering::Release);
                        }
                    }
                }
                Err(error) => {
                    eprintln!("could not capture selected display: {error}");
                    monitor_id.store(active_monitor, Ordering::Release);
                }
            }
        }
        if force_keyframe_requested.swap(false, Ordering::AcqRel) {
            force_keyframe = true;
        }
        let requested_bitrate = target_bitrate.load(Ordering::Relaxed);
        if requested_bitrate != active_bitrate {
            config.bitrate_bps = requested_bitrate.clamp(MIN_BITRATE_BPS, MAX_BITRATE_BPS);
            match H264Encoder::new(config) {
                Ok(reconfigured) => {
                    encoder = reconfigured;
                    active_bitrate = config.bitrate_bps;
                    force_keyframe = true;
                }
                Err(error) => {
                    eprintln!("could not apply adaptive encoder bitrate: {error}");
                    target_bitrate.store(active_bitrate, Ordering::Relaxed);
                }
            }
        }
        let encoded = encoder
            .encode(&nv12, force_keyframe)
            .map_err(|error| error.to_string())?;
        force_keyframe = false;

        for frame in encoded {
            let EncodedFrame {
                data,
                keyframe,
                timestamp_ms,
            } = frame;
            let frame = EncodedFrame {
                data: normalize_annex_b(data),
                keyframe,
                timestamp_ms,
            };
            let _ = frames_tx.try_send(frame);
        }

        next_frame += FRAME_DURATION;
        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep(next_frame - now);
        } else {
            next_frame = now;
        }

        if stop.load(Ordering::Acquire) {
            break;
        }

        let captured = capturer
            .capture(Some(active_monitor))
            .map_err(|error| error.to_string())?;
        nv12 = bgra_to_nv12(&captured);
    }

    if let Ok(frames) = encoder.flush() {
        for frame in frames {
            let _ = frames_tx.try_send(frame);
        }
    }

    Ok(())
}

async fn stream_video(
    mut transport: HostTransport,
    frames_tx: Sender<EncodedFrame>,
    mut frames_rx: Receiver<EncodedFrame>,
    stop: Arc<AtomicBool>,
    target_bitrate: Arc<std::sync::atomic::AtomicU32>,
    force_keyframe_requested: Arc<AtomicBool>,
    monitor_id: Arc<AtomicUsize>,
    runtime: Arc<dyn webrtc::runtime::Runtime>,
) {
    let connected = webrtc::runtime::timeout(
        runtime.as_ref(),
        CONNECTION_TIMEOUT,
        transport.connected.recv(),
    )
    .await;

    if !matches!(connected, Ok(Some(()))) {
        stop.store(true, Ordering::Release);
        let _ = transport.peer_connection.close().await;
        return;
    }

    if let Err(error) = start_capture_thread(
        monitor_id,
        frames_tx,
        Arc::clone(&stop),
        target_bitrate,
        force_keyframe_requested,
    ) {
        eprintln!("capture pipeline stopped: {error}");
        stop.store(true, Ordering::Release);
        let _ = transport.peer_connection.close().await;
        return;
    }

    let ssrc = match transport.video_track.ssrcs().await.first().copied() {
        Some(ssrc) => ssrc,
        None => {
            stop.store(true, Ordering::Release);
            let _ = transport.peer_connection.close().await;
            return;
        }
    };
    let payload_type = match transport.video_sender.get_parameters().await {
        Ok(parameters) => parameters
            .rtp_parameters
            .codecs
            .iter()
            .find(|codec| {
                codec
                    .rtp_codec
                    .mime_type
                    .eq_ignore_ascii_case(MIME_TYPE_H264)
            })
            .map(|codec| codec.payload_type),
        Err(_) => None,
    };
    let Some(payload_type) = payload_type else {
        stop.store(true, Ordering::Release);
        let _ = transport.peer_connection.close().await;
        return;
    };

    while let Some(frame) = frames_rx.recv().await {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let sample = Sample {
            data: frame.data.into(),
            duration: FRAME_DURATION,
            ..Sample::new(Instant::now())
        };
        if transport
            .video_track
            .sample_writer(ssrc, payload_type)
            .write_sample(&sample)
            .await
            .is_err()
        {
            break;
        }
    }

    stop.store(true, Ordering::Release);
    let _ = transport.peer_connection.close().await;
}

async fn adapt_bitrate(
    sender: Arc<dyn RtpSender>,
    target_bitrate: Arc<std::sync::atomic::AtomicU32>,
    stop: Arc<AtomicBool>,
    runtime: Arc<dyn webrtc::runtime::Runtime>,
) {
    while !stop.load(Ordering::Acquire) {
        runtime.sleep(BITRATE_SAMPLE_INTERVAL).await;
        if stop.load(Ordering::Acquire) {
            break;
        }

        let Ok(report) = sender.get_stats(Instant::now()).await else {
            continue;
        };
        let feedback = report.iter().filter_map(|entry| match entry {
            rtc::statistics::report::RTCStatsReportEntry::RemoteInboundRtp(stats) => {
                Some((stats.fraction_lost, stats.round_trip_time))
            }
            _ => None,
        });
        let mut saw_feedback = false;
        let (mut worst_loss, mut worst_rtt): (f64, f64) = (0.0, 0.0);
        for (loss, rtt) in feedback {
            saw_feedback = true;
            worst_loss = worst_loss.max(loss);
            worst_rtt = worst_rtt.max(rtt);
        }
        if !saw_feedback {
            continue;
        }

        let current = target_bitrate.load(Ordering::Relaxed);
        let next = if worst_loss >= 0.10 || worst_rtt >= 0.7 {
            current.saturating_mul(65) / 100
        } else if worst_loss >= 0.03 || worst_rtt >= 0.35 {
            current.saturating_mul(82) / 100
        } else if worst_loss < 0.01 && worst_rtt < 0.2 {
            current.saturating_mul(108) / 100
        } else {
            current
        }
        .clamp(MIN_BITRATE_BPS, MAX_BITRATE_BPS);

        if next != current {
            target_bitrate.store(next, Ordering::Relaxed);
        }
    }
}

fn normalize_annex_b(data: Vec<u8>) -> Vec<u8> {
    if data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1]) {
        return data;
    }

    let mut annex_b = Vec::with_capacity(data.len() + 8);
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
            return data;
        }
        annex_b.extend_from_slice(&[0, 0, 0, 1]);
        annex_b.extend_from_slice(&data[index..index + length]);
        index += length;
    }

    if index == data.len() {
        annex_b
    } else {
        data
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use rtc::peer_connection::configuration::media_engine::MIME_TYPE_H264;
    use rtc::peer_connection::configuration::RTCConfigurationBuilder;
    use rtc::peer_connection::sdp::RTCSessionDescription;
    use rtc::rtp_transceiver::{RTCRtpTransceiverDirection, RTCRtpTransceiverInit};
    use webrtc::peer_connection::{
        PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
        RTCPeerConnectionState,
    };
    use webrtc::runtime::channel;

    use super::*;

    struct ControllerHandler {
        gather_tx: Sender<()>,
        connected_tx: Sender<()>,
    }

    #[async_trait]
    impl PeerConnectionEventHandler for ControllerHandler {
        async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
            if state == RTCIceGatheringState::Complete {
                let _ = self.gather_tx.try_send(());
            }
        }

        async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
            if state == RTCPeerConnectionState::Connected {
                let _ = self.connected_tx.try_send(());
            }
        }
    }

    #[test]
    #[ignore = "requires local UDP sockets"]
    fn negotiates_h264_host_answer_over_localhost() {
        let runtime = webrtc::runtime::default_runtime().expect("WebRTC runtime is available");
        let test_runtime = Arc::clone(&runtime);

        runtime.block_on(Box::pin(async move {
            let mut media_engine = MediaEngine::default();
            media_engine
                .register_default_codecs()
                .expect("default codecs register");

            let (gather_tx, mut gather_rx) = channel::<()>(1);
            let (connected_tx, mut connected_rx) = channel::<()>(1);
            let controller = PeerConnectionBuilder::new()
                .with_configuration(RTCConfigurationBuilder::new().build())
                .with_media_engine(media_engine)
                .with_handler(Arc::new(ControllerHandler {
                    gather_tx,
                    connected_tx,
                }))
                .with_runtime(Arc::clone(&test_runtime))
                .with_udp_addrs(vec!["127.0.0.1:0".to_string()])
                .build()
                .await
                .expect("controller peer connection builds");

            controller
                .add_transceiver_from_kind(
                    RtpCodecKind::Video,
                    Some(RTCRtpTransceiverInit {
                        direction: RTCRtpTransceiverDirection::Recvonly,
                        ..Default::default()
                    }),
                )
                .await
                .expect("controller video transceiver");

            let offer = controller
                .create_offer(None)
                .await
                .expect("controller creates offer");
            controller
                .set_local_description(offer)
                .await
                .expect("controller sets offer");

            webrtc::runtime::timeout(
                test_runtime.as_ref(),
                ICE_GATHERING_TIMEOUT,
                gather_rx.recv(),
            )
            .await
            .expect("controller ICE gathering timed out");

            let offer_sdp = controller
                .local_description()
                .await
                .expect("controller local description")
                .sdp;
            let mut host =
                accept_offer(None, "loopback".to_string(), offer_sdp.clone(), Vec::new())
                    .await
                    .expect("host accepts controller offer");

            eprintln!("offer:\n{}\nanswer:\n{}", offer_sdp, host.answer_sdp);
            assert!(
                host.answer_sdp.contains("H264/90000"),
                "{}",
                host.answer_sdp
            );
            let parameters = host
                .video_sender
                .get_parameters()
                .await
                .expect("host sender parameters");
            let h264 = parameters
                .rtp_parameters
                .codecs
                .iter()
                .find(|codec| {
                    codec
                        .rtp_codec
                        .mime_type
                        .eq_ignore_ascii_case(MIME_TYPE_H264)
                })
                .expect("host negotiated H264");
            assert_eq!(h264.payload_type, H264_PAYLOAD_TYPE);

            controller
                .set_remote_description(
                    RTCSessionDescription::answer(host.answer_sdp.clone())
                        .expect("host answer SDP parses"),
                )
                .await
                .expect("controller sets answer");

            webrtc::runtime::timeout(
                test_runtime.as_ref(),
                CONNECTION_TIMEOUT,
                host.connected.recv(),
            )
            .await
            .expect("host did not connect");
            webrtc::runtime::timeout(
                test_runtime.as_ref(),
                CONNECTION_TIMEOUT,
                connected_rx.recv(),
            )
            .await
            .expect("controller did not connect");

            host.peer_connection
                .close()
                .await
                .expect("host peer connection closes");
            controller
                .close()
                .await
                .expect("controller peer connection closes");
        }));
    }

    #[test]
    fn preserves_annex_b_nal_units() {
        let data = vec![0, 0, 0, 1, 0x67, 0x42, 0, 0, 1, 0x68];
        assert_eq!(normalize_annex_b(data.clone()), data);
    }

    #[test]
    fn converts_length_prefixed_nal_units() {
        let data = vec![0, 0, 0, 2, 0x67, 0x42, 0, 0, 0, 1, 0x68];
        let expected = vec![0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68];
        assert_eq!(normalize_annex_b(data), expected);
    }

    #[test]
    fn leaves_invalid_lengths_unchanged() {
        let data = vec![0, 0, 0, 9, 0x67, 0x42];
        assert_eq!(normalize_annex_b(data.clone()), data);
    }
}
