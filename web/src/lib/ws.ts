// WebSocket transport for `/ws/web` (JSON text + raw binary media/bundle frames)
// Supports both direct hub (`:7420`) and Home Assistant Ingress (`<base href="...">`).

export type BinaryServerFrame =
  | { kind: 'artwork'; entity: string; key: bigint; width: number; height: number; rgba: Uint8Array }
  | { kind: 'camera'; entity: string; takenMs: number; width: number; height: number; rgb: Uint8Array }
  | { kind: 'asset'; id: string; width: number; height: number; luma: Uint8Array }
  | { kind: 'bundle'; name: string; bytes: Uint8Array };

export interface WsCallbacks {
  onOpen: () => void;
  onJson: (msg: Record<string, unknown>) => void;
  onBinary: (frame: BinaryServerFrame) => void;
  onClose: (reason: string) => void;
  onAuthLost: () => void;
}

const PROTOCOL_VERSION = 6;
const HEARTBEAT_TIMEOUT_MS = 28_000;
const decoder = new TextDecoder();
const encoder = new TextEncoder();

export function buildWsUrl(): string {
  const base = new URL('./ws/web', document.baseURI);
  base.protocol = base.protocol === 'https:' ? 'wss:' : 'ws:';
  return base.toString();
}

export function buildApiUrl(path: string): string {
  return new URL(path.replace(/^\/+/, './'), document.baseURI).toString();
}

export function isIngressContext(): boolean {
  return new URL(document.baseURI).pathname.includes('/api/hassio_ingress/');
}

export function decodeBinaryServerFrame(buf: ArrayBuffer): BinaryServerFrame | null {
  const bytes = new Uint8Array(buf);
  if (bytes.length < 2) return null;
  const view = new DataView(buf);
  const tag = bytes[0];

  if (tag === 1 && bytes.length >= 15) {
    // Artwork: [1, key(8), w(2), h(2), entLen(2), entUtf8, rgba...]
    const key = view.getBigUint64(1, false);
    const width = view.getUint16(9, false);
    const height = view.getUint16(11, false);
    const entLen = view.getUint16(13, false);
    if (bytes.length < 15 + entLen) return null;
    const entity = decoder.decode(bytes.subarray(15, 15 + entLen));
    const rgba = bytes.slice(15 + entLen);
    return { kind: 'artwork', entity, key, width, height, rgba };
  }

  if (tag === 2 && bytes.length >= 15) {
    // CameraSnapshot: [2, takenMs(8), w(2), h(2), entLen(2), entUtf8, rgb...]
    const takenMs = Number(view.getBigUint64(1, false));
    const width = view.getUint16(9, false);
    const height = view.getUint16(11, false);
    const entLen = view.getUint16(13, false);
    if (bytes.length < 15 + entLen) return null;
    const entity = decoder.decode(bytes.subarray(15, 15 + entLen));
    const rgb = bytes.slice(15 + entLen);
    return { kind: 'camera', entity, takenMs, width, height, rgb };
  }

  if (tag === 3 && bytes.length >= 11) {
    // Asset: [3, w(4), h(4), idLen(2), idUtf8, luma...]
    const width = view.getUint32(1, false);
    const height = view.getUint32(5, false);
    const idLen = view.getUint16(9, false);
    if (bytes.length < 11 + idLen) return null;
    const id = decoder.decode(bytes.subarray(11, 11 + idLen));
    const luma = bytes.slice(11 + idLen);
    return { kind: 'asset', id, width, height, luma };
  }

  if (tag === 4 && bytes.length >= 3) {
    // Bundle: [4, nameLen(2), nameUtf8, bytes...]
    const nameLen = view.getUint16(1, false);
    if (bytes.length < 3 + nameLen) return null;
    const name = decoder.decode(bytes.subarray(3, 3 + nameLen));
    const payload = bytes.slice(3 + nameLen);
    return { kind: 'bundle', name, bytes: payload };
  }

  return null;
}

export function encodePutAssetFrame(req: number, name: string, data: Uint8Array): Uint8Array {
  const nameBytes = encoder.encode(name);
  const out = new Uint8Array(7 + nameBytes.length + data.length);
  const view = new DataView(out.buffer);
  out[0] = 1;
  view.setUint32(1, req, false);
  view.setUint16(5, nameBytes.length, false);
  out.set(nameBytes, 7);
  out.set(data, 7 + nameBytes.length);
  return out;
}

export function encodeImportBundleFrame(
  data: Uint8Array,
  withSecrets: boolean,
  apply: boolean,
): Uint8Array {
  const out = new Uint8Array(2 + data.length);
  out[0] = 2;
  out[1] = (withSecrets ? 1 : 0) | (apply ? 2 : 0);
  out.set(data, 2);
  return out;
}

function getOrCreateBrowserId(): string {
  const key = 'fl.browser.id.v1';
  try {
    const existing = localStorage.getItem(key);
    if (existing && /^[0-9a-f]{32}$/.test(existing)) return existing;
  } catch {
    // fallback below
  }
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  try {
    localStorage.setItem(key, hex);
  } catch {
    // ignore
  }
  return hex;
}

export class HubSocket {
  private ws: WebSocket | null = null;
  private closedByUser = false;
  private attempt = 0;
  private reconnectTimer: number | null = null;
  private watchdogTimer: number | null = null;
  private gotFirstFrame = false;
  private lastActivity = 0;
  private cb: WsCallbacks;

  constructor(cb: WsCallbacks) {
    this.cb = cb;
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', this.onVisibility);
      window.addEventListener('online', this.onOnline);
    }
  }

  connect(): void {
    this.closedByUser = false;
    this.clearTimers();
    if (this.ws) {
      try {
        this.ws.close();
      } catch {
        // ignore
      }
      this.ws = null;
    }

    const url = buildWsUrl();
    const ws = new WebSocket(url);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    this.gotFirstFrame = false;
    this.lastActivity = Date.now();

    ws.onopen = () => {
      if (this.ws !== ws) return;
      this.attempt = 0;
      this.lastActivity = Date.now();
      this.sendJson({ type: 'hello', version: PROTOCOL_VERSION });
      if (isIngressContext()) {
        this.sendJson({
          type: 'identify',
          browser: getOrCreateBrowserId(),
          agent: navigator.userAgent.slice(0, 120),
        });
      }
      this.startWatchdog();
      this.cb.onOpen();
    };

    ws.onmessage = (ev) => {
      if (this.ws !== ws) return;
      this.gotFirstFrame = true;
      this.lastActivity = Date.now();
      if (typeof ev.data === 'string') {
        try {
          const parsed = JSON.parse(ev.data) as Record<string, unknown>;
          this.cb.onJson(parsed);
        } catch {
          // ignore invalid JSON
        }
      } else if (ev.data instanceof ArrayBuffer) {
        const frame = decodeBinaryServerFrame(ev.data);
        if (frame) this.cb.onBinary(frame);
      }
    };

    ws.onerror = () => {
      // handled in onclose
    };

    ws.onclose = async (ev) => {
      if (this.ws !== ws) return;
      this.ws = null;
      this.clearWatchdog();
      if (this.closedByUser) return;

      // If handshake closed before any frame, verify `/auth` to distinguish revoked pairing vs transient hub drop.
      if (!this.gotFirstFrame) {
        try {
          const res = await fetch(buildApiUrl('auth'), { cache: 'no-store' });
          if (res.status === 401 || res.status === 403) {
            this.cb.onAuthLost();
            return;
          }
        } catch {
          // network down -> reconnect normally
        }
      }

      this.cb.onClose(ev.reason || `code ${ev.code}`);
      this.scheduleReconnect();
    };
  }

  sendJson(payload: Record<string, unknown>): boolean {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return false;
    this.ws.send(JSON.stringify(payload));
    return true;
  }

  sendBinary(bytes: Uint8Array): boolean {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return false;
    this.ws.send(bytes);
    return true;
  }

  destroy(): void {
    this.closedByUser = true;
    this.clearTimers();
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.onVisibility);
      window.removeEventListener('online', this.onOnline);
    }
    try {
      this.ws?.close();
    } catch {
      // ignore
    }
    this.ws = null;
  }

  private startWatchdog(): void {
    this.clearWatchdog();
    this.watchdogTimer = window.setInterval(() => {
      if (Date.now() - this.lastActivity > HEARTBEAT_TIMEOUT_MS) {
        try {
          this.ws?.close();
        } catch {
          // ignore
        }
      }
    }, 5_000);
  }

  private clearWatchdog(): void {
    if (this.watchdogTimer !== null) {
      clearInterval(this.watchdogTimer);
      this.watchdogTimer = null;
    }
  }

  private clearTimers(): void {
    this.clearWatchdog();
    if (this.reconnectTimer !== null) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }

  private scheduleReconnect(): void {
    if (this.closedByUser) return;
    const delay = Math.min(10_000, Math.round(450 * Math.pow(1.65, this.attempt)));
    this.attempt += 1;
    this.reconnectTimer = window.setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, delay);
  }

  private onVisibility = (): void => {
    if (document.visibilityState === 'visible' && !this.ws && !this.closedByUser) {
      this.attempt = 0;
      this.connect();
    }
  };

  private onOnline = (): void => {
    if (!this.ws && !this.closedByUser) {
      this.attempt = 0;
      this.connect();
    }
  };
}
