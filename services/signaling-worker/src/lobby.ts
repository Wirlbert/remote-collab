import { DurableObject } from "cloudflare:workers";
import { encode, error, readMessage, type Message } from "./protocol";

type Peer = {
  peerId: string;
  ip: string;
  role: "idle" | "host" | "guest";
  code?: string;
  sessionId?: string;
};

function peer(ws: WebSocket): Peer {
  return ws.deserializeAttachment();
}

export class Lobby extends DurableObject<Env> {
  private readonly sql: SqlStorage;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS codes(
        code TEXT PRIMARY KEY, host TEXT UNIQUE NOT NULL, host_name TEXT NOT NULL,
        expires_at INTEGER NOT NULL, failures INTEGER NOT NULL DEFAULT 0
      );
      CREATE TABLE IF NOT EXISTS requests(
        request_id TEXT PRIMARY KEY, code TEXT NOT NULL, host TEXT UNIQUE NOT NULL,
        guest TEXT UNIQUE NOT NULL, guest_name TEXT NOT NULL, deadline INTEGER NOT NULL
      );
      CREATE TABLE IF NOT EXISTS sessions(
        session_id TEXT PRIMARY KEY, host TEXT UNIQUE NOT NULL, guest TEXT UNIQUE NOT NULL
      );
      CREATE TABLE IF NOT EXISTS ip_failures(ip TEXT NOT NULL, at INTEGER NOT NULL);
      CREATE INDEX IF NOT EXISTS failures_ip ON ip_failures(ip);
      CREATE INDEX IF NOT EXISTS failures_time ON ip_failures(at);
      CREATE INDEX IF NOT EXISTS expiry ON codes(expires_at);
      CREATE INDEX IF NOT EXISTS timeout ON requests(deadline);
    `);
  }

  fetch(request: Request): Response {
    const ip = request.headers.get("CF-Connecting-IP") ?? "unknown";
    const [client, server] = Object.values(new WebSocketPair());
    const peerId = crypto.randomUUID();
    this.ctx.acceptWebSocket(server, [peerId]);
    server.serializeAttachment({ peerId, ip, role: "idle" } satisfies Peer);
    return new Response(null, { status: 101, webSocket: client });
  }

  private socket(id: string): WebSocket | undefined {
    return this.ctx.getWebSockets(id)[0];
  }

  private send(id: string, message: Message) {
    const ws = this.socket(id);
    if (ws?.readyState === WebSocket.OPEN) ws.send(encode(message));
  }

  private resetPeer(id: string) {
    const ws = this.socket(id);
    if (ws) ws.serializeAttachment({ peerId: id, ip: peer(ws).ip, role: "idle" } satisfies Peer);
  }

  private register(ws: WebSocket, name: string, now: number) {
    const host = peer(ws);
    if (this.sql.exec<{ n: number }>("SELECT count(*) AS n FROM codes").one().n >= 1_000_000) {
      return this.send(host.peerId, error("bad_request"));
    }
    const expiresAt = now + 600_000;
    for (;;) {
      const [random] = crypto.getRandomValues(new Uint32Array(1));
      // Discard the incomplete range to keep every six-digit value equally likely.
      if (random >= 4_294_000_000) continue;
      const code = String(random % 1_000_000).padStart(6, "0");
      const inserted = this.sql.exec(
        "INSERT INTO codes(code,host,host_name,expires_at) VALUES(?,?,?,?) ON CONFLICT(code) DO NOTHING",
        code, host.peerId, name, expiresAt,
      );
      if (!inserted.rowsWritten) continue;
      ws.serializeAttachment({ ...host, role: "host", code } satisfies Peer);
      return this.send(host.peerId, { type: "host.registered", code, expiresAt });
    }
  }

  private expire(now: number) {
    const expired = this.sql.exec<{ host: string }>(
      "DELETE FROM codes WHERE expires_at <= ? RETURNING host", now,
    ).toArray();
    for (const { host } of expired) {
      this.resetPeer(host);
      this.send(host, error("code_expired"));
    }
  }

  private schedule() {
    const { next } = this.sql.exec<{ next: number | null }>(
      "SELECT min(expires_at) AS next FROM codes",
    ).one();
    return next === null ? this.ctx.storage.deleteAlarm() : this.ctx.storage.setAlarm(next);
  }

  alarm() {
    this.expire(Date.now());
    return this.schedule();
  }

  webSocketMessage(ws: WebSocket, data: string | ArrayBuffer) {
    const message = readMessage(ws, data);
    if (!message) return;
    const now = Date.now();
    this.expire(now);
    const sender = peer(ws);
    if (message.type === "host.register" && sender.role === "idle") {
      this.register(ws, message.deviceName, now);
    } else {
      this.send(sender.peerId, error("bad_request"));
    }
    return this.schedule();
  }
}
