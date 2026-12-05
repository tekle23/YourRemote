import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import {
  Clipboard,
  FileUp,
  Maximize2,
  Minimize2,
  Monitor,
  PhoneOff,
  ShieldCheck,
  Signal,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { apiRequest } from "@/lib/api";
import { signaling } from "@/lib/signaling";
import {
  addWebRtcHostCandidate,
  closeWebRtcHost,
  injectRemoteInput,
  getMonitors,
  getPreferredMonitorId,
  isTauri,
  restartWebRtcHost,
  setHostMonitor,
  setPreferredMonitorId,
  setHostInputEnabled,
  startWebRtcHost,
} from "@/lib/tauri";
import { toBrowserIceServers } from "@/lib/webrtc";
import { formatDate } from "@/lib/utils";
import { useDeviceStore } from "@/stores/device";
import { useSessionStore } from "@/stores/session";
import type { MonitorInfo, RemoteInputEvent, RemoteSession, SessionEvent } from "@/types";

export function SessionPage() {
  const { id } = useParams();
  const navigate = useNavigate();
  const active = useSessionStore((s) => s.active);
  const setActive = useSessionStore((s) => s.setActive);
  const setStatus = useSessionStore((s) => s.setStatus);
  const device = useDeviceStore((s) => s.device);
  const iceServers = useDeviceStore((s) => s.iceServers);
  const [fullscreen, setFullscreen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [remoteStarted, setRemoteStarted] = useState(false);
  const [transportStatus, setTransportStatus] = useState("Preparing secure session");
  const videoRef = useRef<HTMLVideoElement>(null);
  const lastPointerSentAt = useRef(0);
  const unicodeKeys = useRef(new Set<string>());
  const pressedKeys = useRef(new Map<string, number>());
  const pressedButtons = useRef(new Set<number>());
  const hostMonitorIdRef = useRef<number | undefined>(getPreferredMonitorId());
  const hostInputEnabledRef = useRef(false);
  const [hostInputEnabled, setHostInputEnabledState] = useState(false);
  const [hostSessionReady, setHostSessionReady] = useState(false);
  const [hostMonitors, setHostMonitors] = useState<MonitorInfo[]>([]);
  const [hostMonitorId, setHostMonitorId] = useState<number | undefined>(
    getPreferredMonitorId,
  );

  useEffect(() => {
    async function load() {
      if (!active && id) {
        try {
          const session = await apiRequest<RemoteSession>(`/api/v1/sessions/${id}`);
          setActive(session);
        } catch (error) {
          setStatus(error instanceof Error ? error.message : "Session not found");
        }
      }
    }
    void load();
  }, [active, id, setActive, setStatus]);

  useEffect(() => {
    function onChange() {
      setFullscreen(Boolean(document.fullscreenElement));
    }
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, []);

  const sessionId = active?.id ?? id;
  const eventsQuery = useQuery({
    queryKey: ["session-events", sessionId],
    queryFn: () => apiRequest<SessionEvent[]>(`/api/v1/sessions/${sessionId}/events`),
    enabled: Boolean(sessionId),
  });

  const ended = active ? ["terminated", "rejected", "expired"].includes(active.status) : false;
  const role =
    active && device
      ? active.host_device_uid === device.device_uid
        ? "host"
        : active.controller_device_uid === device.device_uid
          ? "controller"
          : null
      : null;

  useEffect(() => {
    if (role !== "host") return;
    let cancelled = false;
    void getMonitors().then((monitors) => {
      if (cancelled) return;
      setHostMonitors(monitors);
      const preferred = getPreferredMonitorId();
      const selected = monitors.some((monitor) => monitor.id === preferred)
        ? preferred
        : monitors.find((monitor) => monitor.primary)?.id ?? monitors[0]?.id;
      hostMonitorIdRef.current = selected;
      setHostMonitorId(selected);
      setPreferredMonitorId(selected);
    });
    return () => {
      cancelled = true;
    };
  }, [role]);

  useEffect(() => {
    if (!active || !device || !role || ended) return;
    const activeSession = active;

    setRemoteStarted(false);
    setTransportStatus(role === "host" ? "Waiting for the viewer" : "Preparing connection");

    if (role === "host") {
      hostInputEnabledRef.current = false;
      setHostInputEnabledState(false);
      setHostSessionReady(false);
      let started = false;
      let restarting = false;
      let cancelled = false;
      let nativeReady = false;
      const pendingCandidates: RTCIceCandidateInit[] = [];
      let unlisten: (() => void) | undefined;
      let listenerReady = Promise.resolve();
      if (isTauri()) {
        listenerReady = listen<{ sessionId: string; candidate: RTCIceCandidateInit }>("webrtc-ice", (event) => {
          if (cancelled || event.payload.sessionId !== activeSession.id) return;
          signaling.send({
            type: "webrtc.ice",
            v: 1,
            session_id: activeSession.id,
            candidate: event.payload.candidate,
          });
        }).then((stopListening) => {
          if (cancelled) stopListening();
          else unlisten = stopListening;
        });
      }
      const unsubscribe = signaling.subscribeWebrtc((message) => {
        if (cancelled || message.session_id !== activeSession.id) {
          return;
        }
        if (message.type === "webrtc.ice" && message.candidate) {
          const candidate = message.candidate as RTCIceCandidateInit;
          if (!nativeReady) pendingCandidates.push(candidate);
          else void addWebRtcHostCandidate(activeSession.id, candidate).catch(() => {});
          return;
        }
        if (message.type !== "webrtc.offer") return;
        if (started) {
          if (restarting) return;
          restarting = true;
          nativeReady = false;
          setTransportStatus("Restoring the connection");
          void restartWebRtcHost(activeSession.id, message.sdp)
            .then(async (answerSdp) => {
              if (cancelled) return;
              nativeReady = true;
              for (const candidate of pendingCandidates.splice(0)) {
                await addWebRtcHostCandidate(activeSession.id, candidate).catch(() => {});
              }
              const sent = signaling.send({
                type: "webrtc.answer",
                v: 1,
                session_id: activeSession.id,
                sdp: answerSdp,
              });
              setTransportStatus(sent ? "Connection restarted" : "Signaling is offline");
            })
            .catch((error) => {
              if (!cancelled) {
                setTransportStatus(
                  error instanceof Error ? error.message : "Could not restart screen sharing",
                );
              }
            })
            .finally(() => {
              restarting = false;
            });
          return;
        }
        started = true;
        setTransportStatus("Negotiating WebRTC");
        void listenerReady
          .then(() =>
            startWebRtcHost(
              activeSession.id,
              message.sdp,
              iceServers,
              hostMonitorIdRef.current,
              Boolean(activeSession.permissions?.control),
            ),
          )
          .then(async (answerSdp) => {
            if (cancelled) return;
            nativeReady = true;
            setHostSessionReady(true);
            for (const candidate of pendingCandidates.splice(0)) {
              await addWebRtcHostCandidate(activeSession.id, candidate).catch(() => {});
            }
            const sent = signaling.send({
              type: "webrtc.answer",
              v: 1,
              session_id: activeSession.id,
              sdp: answerSdp,
            });
            setTransportStatus(sent ? "Streaming this screen" : "Signaling is offline");
          })
          .catch((error) => {
            if (cancelled) return;
            started = false;
            setTransportStatus(
              error instanceof Error ? error.message : "Could not start screen sharing",
            );
          });
      });
      const unsubscribeInput = signaling.subscribeInput((message) => {
        if (
          cancelled ||
          !activeSession.permissions?.control ||
          !hostInputEnabledRef.current ||
          message.session_id !== activeSession.id
        ) {
          return;
        }
        void injectRemoteInput(activeSession.id, message.event).catch(() => {});
      });

      return () => {
        cancelled = true;
        unsubscribe();
        unsubscribeInput();
        unlisten?.();
        void setHostInputEnabled(activeSession.id, false).catch(() => {});
        hostInputEnabledRef.current = false;
        setHostSessionReady(false);
        void closeWebRtcHost(activeSession.id);
      };
    }

    let peerConnection: RTCPeerConnection | null = null;
    let disposed = false;
    let remoteDescriptionReady = false;
    const pendingCandidates: (RTCIceCandidateInit | null)[] = [];
    let restartAttempts = 0;
    let restartInProgress = false;
    let restartTimer: number | undefined;

    function clearRestartTimer() {
      if (restartTimer !== undefined) {
        window.clearTimeout(restartTimer);
        restartTimer = undefined;
      }
    }

    async function restartConnection() {
      if (disposed || !peerConnection || restartInProgress) return;
      if (restartAttempts >= 3) {
        setTransportStatus("Could not reconnect. End this session and try again.");
        return;
      }
      const pc = peerConnection;
      restartAttempts += 1;
      restartInProgress = true;
      remoteDescriptionReady = false;
      pendingCandidates.length = 0;
      setTransportStatus(`Restoring connection (${restartAttempts}/3)`);

      try {
        if (pc.signalingState !== "stable") {
          await pc.setLocalDescription({ type: "rollback" });
        }
        const offer = await pc.createOffer({ iceRestart: true });
        await pc.setLocalDescription(offer);
        if (disposed) return;
        const description = pc.localDescription;
        if (!description) throw new Error("WebRTC did not create a restart offer");
        if (
          !signaling.send({
            type: "webrtc.offer",
            v: 1,
            session_id: activeSession.id,
            sdp: description.sdp,
          })
        ) {
          throw new Error("Signaling is offline");
        }
        clearRestartTimer();
        restartTimer = window.setTimeout(() => {
          restartInProgress = false;
          void restartConnection();
        }, 8_000);
      } catch (error) {
        restartInProgress = false;
        if (!disposed) {
          setTransportStatus(
            error instanceof Error ? error.message : "Could not restart the connection",
          );
          clearRestartTimer();
          restartTimer = window.setTimeout(() => void restartConnection(), 2_000);
        }
      }
    }

    const unsubscribe = signaling.subscribeWebrtc((message) => {
      if (disposed || message.session_id !== activeSession.id || !peerConnection) return;
      if (message.type === "webrtc.answer") {
        void peerConnection
          .setRemoteDescription({ type: "answer", sdp: message.sdp })
          .then(() => {
            restartInProgress = false;
            clearRestartTimer();
            remoteDescriptionReady = true;
            for (const candidate of pendingCandidates.splice(0)) {
              void peerConnection?.addIceCandidate(candidate).catch(() => {});
            }
            if (!disposed) setTransportStatus("Connecting media");
          })
          .catch((error) => {
            if (!disposed) {
              setTransportStatus(
                error instanceof Error ? error.message : "Could not apply the WebRTC answer",
              );
            }
          });
      } else if (message.type === "webrtc.ice" && message.candidate) {
        const candidate = message.candidate as RTCIceCandidateInit;
        if (!remoteDescriptionReady) pendingCandidates.push(candidate);
        else void peerConnection.addIceCandidate(candidate).catch(() => {});
      }
    });

    async function connect() {
      try {
        const pc = new RTCPeerConnection({ iceServers: toBrowserIceServers(iceServers) });
        peerConnection = pc;
        pc.onicecandidate = (event) => {
          if (disposed) return;
          signaling.send({
            type: "webrtc.ice",
            v: 1,
            session_id: activeSession.id,
            candidate: event.candidate?.toJSON() ?? null,
          });
        };

        pc.ontrack = (event) => {
          if (disposed) return;
          const stream = event.streams[0] ?? new MediaStream([event.track]);
          if (videoRef.current) {
            videoRef.current.srcObject = stream;
            void videoRef.current.play().catch(() => {
              /* autoplay may require a user gesture */
            });
          }
          setRemoteStarted(true);
          setTransportStatus("Receiving the remote screen");
        };

        pc.onconnectionstatechange = () => {
          if (disposed) return;
          switch (pc.connectionState) {
            case "connected":
              restartAttempts = 0;
              restartInProgress = false;
              clearRestartTimer();
              setTransportStatus("Receiving the remote screen");
              break;
            case "disconnected":
              setTransportStatus("Connection interrupted");
              if (restartTimer === undefined) {
                restartTimer = window.setTimeout(() => {
                  restartTimer = undefined;
                  void restartConnection();
                }, 3_000);
              }
              break;
            case "failed":
              setTransportStatus("WebRTC connection failed");
              clearRestartTimer();
              void restartConnection();
              break;
            case "closed":
              setTransportStatus("Connection closed");
              break;
            default:
              break;
          }
        };

        pc.addTransceiver("video", { direction: "recvonly" });
        const offer = await pc.createOffer();
        await pc.setLocalDescription(offer);
        if (disposed) return;

        const description = pc.localDescription;
        if (!description) throw new Error("WebRTC did not create a local description");
        const sent = signaling.send({
          type: "webrtc.offer",
          v: 1,
          session_id: activeSession.id,
          sdp: description.sdp,
        });
        if (!sent) throw new Error("Signaling is offline");
        setTransportStatus("Waiting for the host");
      } catch (error) {
        if (!disposed) {
          setTransportStatus(
            error instanceof Error ? error.message : "Could not start the remote screen",
          );
        }
      }
    }

    void connect();

    return () => {
      disposed = true;
      unsubscribe();
      clearRestartTimer();
      peerConnection?.close();
      if (videoRef.current) videoRef.current.srcObject = null;
    };
  }, [active, device, ended, iceServers, role]);

  async function toggleHostInput() {
    if (!active || role !== "host" || !hostSessionReady || !active.permissions?.control) return;
    const enabled = !hostInputEnabledRef.current;
    try {
      await setHostInputEnabled(active.id, enabled);
      hostInputEnabledRef.current = enabled;
      setHostInputEnabledState(enabled);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not change remote input access.");
    }
  }

  async function changeHostMonitor(monitorId: number) {
    if (!active || role !== "host" || !hostSessionReady) return;
    try {
      await setHostMonitor(active.id, monitorId);
      hostMonitorIdRef.current = monitorId;
      setHostMonitorId(monitorId);
      setPreferredMonitorId(monitorId);
      setTransportStatus("Switched shared display");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not switch the shared display.");
    }
  }

  function sendInput(event: RemoteInputEvent) {
    if (!active || role !== "controller" || !active.permissions?.control) return;
    signaling.send({ type: "input.event", v: 1, session_id: active.id, event });
  }

  function sendPointerMove(element: HTMLVideoElement, clientX: number, clientY: number) {
    const now = performance.now();
    if (now - lastPointerSentAt.current < 33) return;
    const point = getVideoPoint(element, clientX, clientY);
    if (!point) return;
    lastPointerSentAt.current = now;
    sendInput({ kind: "mouse.move", x: point.x, y: point.y });
  }

  function sendPointerButton(button: number, pressed: boolean) {
    const name = button === 0 ? "left" : button === 1 ? "middle" : button === 2 ? "right" : null;
    if (name) sendInput({ kind: "mouse.button", button: name, pressed });
  }

  async function toggleFullscreen() {
    try {
      if (document.fullscreenElement) {
        await document.exitFullscreen();
      } else {
        await document.documentElement.requestFullscreen();
      }
    } catch {
      /* fullscreen may be blocked in preview */
    }
  }

  async function disconnect() {
    if (!active) {
      navigate("/");
      return;
    }
    setBusy(true);
    try {
      await apiRequest<RemoteSession>(`/api/v1/sessions/${active.id}/terminate`, {
        method: "POST",
        body: { reason: "user_hangup" },
      });
      setStatus("You ended the remote session.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not end the session.");
    } finally {
      setActive(null);
      setBusy(false);
      navigate("/");
    }
  }

  if (!active) {
    return (
      <div className="flex h-[60vh] flex-col items-center justify-center gap-3 text-center">
        <Monitor className="h-8 w-8 text-muted-foreground" />
        <p className="text-sm text-muted-foreground">No active session.</p>
        <Button variant="outline" onClick={() => navigate("/")}>
          Back to dashboard
        </Button>
      </div>
    );
  }

  const permissions = active.permissions ?? {};

  return (
    <div className="space-y-4">
      <div className="flex flex-col justify-between gap-3 sm:flex-row sm:items-center">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">
              {active.target_name || active.host_device_uid || "Remote session"}
            </h1>
            <Badge tone={ended ? "neutral" : "success"} dot>
              {active.status}
            </Badge>
          </div>
          <p className="text-xs text-muted-foreground">
            {active.code} · host {active.host_device_uid} · controller{" "}
            {active.controller_device_uid}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="outline" size="sm" onClick={toggleFullscreen}>
            {fullscreen ? <Minimize2 className="h-4 w-4" /> : <Maximize2 className="h-4 w-4" />}
            {fullscreen ? "Exit full screen" : "Full screen"}
          </Button>
          <Button variant="danger" size="sm" onClick={disconnect} disabled={busy}>
            <PhoneOff className="h-4 w-4" />
            Disconnect
          </Button>
        </div>
      </div>

      <div className="grid gap-4 lg:grid-cols-4">
        <Card className="overflow-hidden lg:col-span-3">
          <div className="flex items-center justify-between border-b border-border px-4 py-2 text-xs text-muted-foreground">
            <div className="flex items-center gap-2">
              <Signal className="h-3.5 w-3.5 text-success" />
              {transportStatus}
            </div>
            <span className="font-mono">{active.code}</span>
          </div>
          <div className="relative flex aspect-video w-full items-center justify-center bg-[#05070f]">
            <div className="pointer-events-none absolute inset-0 opacity-40 [background-image:radial-gradient(circle_at_center,rgba(99,102,241,0.18),transparent_60%)]" />
            {role === "controller" ? (
              <>
                <video
                  ref={videoRef}
                  autoPlay
                  playsInline
                  muted
                  tabIndex={permissions.control ? 0 : -1}
                  aria-label={permissions.control ? "Remote screen. Click to send mouse and keyboard input." : "Remote screen"}
                  className="absolute inset-0 z-10 h-full w-full bg-black object-contain"
                  onPointerMove={(event) =>
                    sendPointerMove(event.currentTarget, event.clientX, event.clientY)
                  }
                  onPointerDown={(event) => {
                    if (!getVideoPoint(event.currentTarget, event.clientX, event.clientY)) return;
                    event.currentTarget.focus();
                    event.currentTarget.setPointerCapture(event.pointerId);
                    sendPointerMove(event.currentTarget, event.clientX, event.clientY);
                    if (!pressedButtons.current.has(event.button)) {
                      pressedButtons.current.add(event.button);
                      sendPointerButton(event.button, true);
                    }
                  }}
                  onPointerUp={(event) => {
                    if (pressedButtons.current.delete(event.button)) sendPointerButton(event.button, false);
                  }}
                  onPointerCancel={(event) => {
                    if (pressedButtons.current.delete(event.button)) sendPointerButton(event.button, false);
                  }}
                  onWheel={(event) => {
                    if (event.deltaY === 0) return;
                    event.preventDefault();
                    sendInput({ kind: "mouse.wheel", delta: Math.sign(event.deltaY) * 120 });
                  }}
                  onKeyDown={(event) => {
                    if (event.nativeEvent.isComposing) return;
                    const oneCharacter = Array.from(event.key).length === 1;
                    const altGr = event.ctrlKey && event.altKey;
                    if (oneCharacter && !event.metaKey && (!event.ctrlKey && !event.altKey || altGr)) {
                      event.preventDefault();
                      unicodeKeys.current.add(event.code);
                      sendInput({ kind: "text", text: event.key });
                      return;
                    }
                    if (event.repeat || event.keyCode === 0 || pressedKeys.current.has(event.code)) return;
                    event.preventDefault();
                    pressedKeys.current.set(event.code, event.keyCode);
                    sendInput({ kind: "key", virtual_key: event.keyCode, pressed: true });
                  }}
                  onKeyUp={(event) => {
                    if (unicodeKeys.current.delete(event.code)) {
                      event.preventDefault();
                      return;
                    }
                    const virtualKey = pressedKeys.current.get(event.code);
                    if (virtualKey === undefined) return;
                    event.preventDefault();
                    pressedKeys.current.delete(event.code);
                    sendInput({ kind: "key", virtual_key: virtualKey, pressed: false });
                  }}
                  onBlur={() => {
                    for (const virtualKey of pressedKeys.current.values()) {
                      sendInput({ kind: "key", virtual_key: virtualKey, pressed: false });
                    }
                    pressedKeys.current.clear();
                    for (const button of pressedButtons.current) sendPointerButton(button, false);
                    pressedButtons.current.clear();
                    unicodeKeys.current.clear();
                  }}
                />
                {!remoteStarted && (
                  <div className="relative z-20 max-w-sm px-6 text-center">
                    <Monitor className="mx-auto h-10 w-10 text-primary/80" />
                    <h2 className="mt-3 text-sm font-medium text-white">
                      {ended ? "Session ended" : "Waiting for the remote screen"}
                    </h2>
                    <p className="mt-1 text-xs text-slate-400">{transportStatus}</p>
                  </div>
                )}
              </>
            ) : (
              <div className="relative z-10 max-w-sm px-6 text-center">
                <Monitor className="mx-auto h-10 w-10 text-primary/80" />
                <h2 className="mt-3 text-sm font-medium text-white">
                  {ended ? "Session ended" : "Sharing this screen"}
                </h2>
                <p className="mt-1 text-xs text-slate-400">
                  {ended
                    ? "The remote session is no longer active."
                    : role === "host"
                      ? `${transportStatus}. Keep this window open while the viewer is connected.`
                      : "Resolving the session role for this device."}
                </p>
                {role === "host" && permissions.control && !ended && (
                  <Button
                    className="mt-4"
                    variant={hostInputEnabled ? "danger" : "outline"}
                    size="sm"
                    onClick={toggleHostInput}
                    disabled={!hostSessionReady}
                  >
                    {hostInputEnabled ? "Pause remote input" : "Enable remote input"}
                  </Button>
                )}
                {role === "host" && hostMonitors.length > 1 && !ended && (
                  <label className="mt-3 block space-y-1.5 text-left text-xs">
                    <span className="text-slate-300">Shared display</span>
                    <select
                      className="h-9 w-full rounded-md border border-border bg-background px-3 text-foreground"
                      value={hostMonitorId === undefined ? "" : String(hostMonitorId)}
                      disabled={!hostSessionReady}
                      onChange={(event) => void changeHostMonitor(Number(event.target.value))}
                    >
                      {hostMonitors.map((monitor) => (
                        <option key={monitor.id} value={monitor.id}>
                          {monitor.name || `Display ${monitor.id}`} · {monitor.width}×{monitor.height}
                        </option>
                      ))}
                    </select>
                  </label>
                )}
              </div>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-3 border-t border-border px-4 py-2 text-[11px] text-muted-foreground">
            <span className="inline-flex items-center gap-1">
              <ShieldCheck className="h-3.5 w-3.5 text-success" /> Encrypted transport
            </span>
            <span className="inline-flex items-center gap-1">
              <Clipboard className="h-3.5 w-3.5" /> Clipboard{" "}
              {permissions.clipboard ? "enabled" : "off"}
            </span>
            <span className="inline-flex items-center gap-1">
              <FileUp className="h-3.5 w-3.5" /> File transfer{" "}
              {permissions.file_transfer ? "enabled" : "off"}
            </span>
          </div>
        </Card>

        <div className="space-y-4">
          <Card>
            <CardHeader>
              <CardTitle>Permissions</CardTitle>
              <CardDescription>Snapshot for this session</CardDescription>
            </CardHeader>
            <CardContent className="space-y-2 pt-3 text-xs">
              {[
                ["View screen", permissions.view],
                ["Control input", permissions.control],
                ["File transfer", permissions.file_transfer],
                ["Clipboard", permissions.clipboard],
                ["Audio", permissions.audio],
              ].map(([label, granted]) => (
                <div key={String(label)} className="flex items-center justify-between">
                  <span className="text-muted-foreground">{label}</span>
                  <Badge tone={granted ? "success" : "neutral"}>
                    {granted ? "Allowed" : "Off"}
                  </Badge>
                </div>
              ))}
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Timeline</CardTitle>
              <CardDescription>{eventsQuery.data?.length ?? 0} events</CardDescription>
            </CardHeader>
            <CardContent className="space-y-2 pt-3">
              {eventsQuery.data?.map((event) => (
                <div key={event.id} className="text-[11px]">
                  <div className="font-medium">{event.event_type}</div>
                  <div className="text-muted-foreground">{formatDate(event.created_at)}</div>
                </div>
              ))}
              {!eventsQuery.isLoading && (eventsQuery.data?.length ?? 0) === 0 && (
                <p className="text-[11px] text-muted-foreground">No events recorded yet.</p>
              )}
            </CardContent>
          </Card>
        </div>
      </div>
    </div>
  );
}

function getVideoPoint(
  video: HTMLVideoElement,
  clientX: number,
  clientY: number,
): { x: number; y: number } | null {
  if (!video.videoWidth || !video.videoHeight) return null;
  const rect = video.getBoundingClientRect();
  const scale = Math.min(rect.width / video.videoWidth, rect.height / video.videoHeight);
  const width = video.videoWidth * scale;
  const height = video.videoHeight * scale;
  const left = rect.left + (rect.width - width) / 2;
  const top = rect.top + (rect.height - height) / 2;
  if (clientX < left || clientX > left + width || clientY < top || clientY > top + height) {
    return null;
  }
  return {
    x: Math.max(0, Math.min(1, (clientX - left) / width)),
    y: Math.max(0, Math.min(1, (clientY - top) / height)),
  };
}
