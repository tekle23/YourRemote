import type { IceServer } from "@/types";

export function toBrowserIceServers(servers: IceServer[]): RTCIceServer[] {
  return servers.map((server) => ({
    urls: Array.isArray(server.urls) ? server.urls : [server.urls],
    ...(server.username ? { username: server.username } : {}),
    ...(server.credential ? { credential: server.credential } : {}),
  }));
}

export async function waitForIceGathering(
  peerConnection: RTCPeerConnection,
  timeoutMs = 8_000,
): Promise<void> {
  if (peerConnection.iceGatheringState === "complete") return;

  await new Promise<void>((resolve) => {
    let timer = 0;
    const finish = () => {
      window.clearTimeout(timer);
      peerConnection.removeEventListener("icegatheringstatechange", check);
      resolve();
    };
    const check = () => {
      if (peerConnection.iceGatheringState === "complete") finish();
    };
    timer = window.setTimeout(finish, timeoutMs);
    peerConnection.addEventListener("icegatheringstatechange", check);
    check();
  });
}
