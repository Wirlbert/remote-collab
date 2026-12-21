import { DurableObject } from "cloudflare:workers";
import { encode, error, readMessage, type Message } from "./protocol";

type Pending = { request_id: string; host: string; guest: string; code: string; deadline: number };

type Session = {
  session_id: string; host: string; guest: string;
  host_token: string | null; guest_token: string | null;
  host_offline_until: number | null; guest_offline_until: number | null;
};

function token() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, "0")).join("");
}

function matches(secret: string | null, supplied: Uint8Array) {
  return secret !== null && supplied.length === 32
    && crypto.subtle.timingSafeEqual(new TextEncoder().encode(secret), supplied);
}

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
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair(
      encode({ type: "ping" }), encode({ type: "pong" }),
    ));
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
    // Upgrade v1 tables in place. Existing sessions have no resume credentials.
    const columns = new Set(this.sql.exec<{ name: string }>("PRAGMA table_info(sessions)").toArray().map(c => c.name));
    for (const role of ["host", "guest"]) {
      for (const [suffix, type] of [["token", "TEXT"], ["offline_until", "INTEGER"]]) {
        const name = `${role}_${suffix}`;
        if (!columns.has(name)) this.sql.exec(`ALTER TABLE sessions ADD COLUMN ${name} ${type}`);
      }
    }
  }

  fetch(request: Request): Response {
    const ip = request.headers.get("CF-Connecting-IP") ?? "unknown";
    const active = this.ctx.getWebSockets().filter(
      (ws) => ws.readyState === WebSocket.OPEN && peer(ws).ip === ip,
    );
    if (active.length >= 20) return new Response(null, { status: 429 });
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

  private join(ws: WebSocket, code: string, name: string, now: number) {
    const guest = peer(ws);
    const registration = this.sql.exec<{ host: string }>(
      "SELECT host FROM codes WHERE code = ?", code,
    ).toArray()[0];
    if (!registration) {
      const { n } = this.sql.exec<{ n: number }>(
        "SELECT count(*) AS n FROM ip_failures WHERE ip = ?", guest.ip,
      ).one();
      if (n >= 10) return this.send(guest.peerId, error("invalid_code", "rate_limited"));
      this.sql.exec("INSERT INTO ip_failures(ip,at) VALUES(?,?)", guest.ip, now);
      return this.send(guest.peerId, error("invalid_code"));
    }
    const { host } = registration;
    if (this.sql.exec("SELECT 1 FROM requests WHERE host = ?", host).toArray().length) {
      this.failedAttempt(code);
      return this.send(guest.peerId, error("invalid_code"));
    }

    const requestId = crypto.randomUUID();
    this.sql.exec(
      "INSERT INTO requests(request_id,code,host,guest,guest_name,deadline) VALUES(?,?,?,?,?,?)",
      requestId, code, host, guest.peerId, name, now + 35_000,
    );
    ws.serializeAttachment({ ...guest, role: "guest", code } satisfies Peer);
    this.send(guest.peerId, { type: "join.pending" });
    this.send(host, { type: "join.request", requestId, guestName: name });
  }

  private cancelRequests(host: string) {
    const pending = this.sql.exec<{ guest: string }>(
      "DELETE FROM requests WHERE host = ? RETURNING guest", host,
    ).toArray();
    for (const { guest } of pending) {
      this.resetPeer(guest);
      this.send(guest, error("invalid_code"));
    }
  }

  private failedAttempt(code: string) {
    this.sql.exec("UPDATE codes SET failures = failures + 1 WHERE code = ?", code);
    const locked = this.sql.exec<{ host: string }>(
      "DELETE FROM codes WHERE code = ? AND failures >= 5 RETURNING host", code,
    ).toArray()[0];
    if (!locked) return;
    this.resetPeer(locked.host);
    this.send(locked.host, error("code_locked"));
    this.cancelRequests(locked.host);
  }

  private reject(request: Pending, reason: "rejected" | "timeout") {
    this.failedAttempt(request.code);
    this.resetPeer(request.guest);
    this.send(request.guest, { type: "join.rejected", reason });
  }

  private decide(ws: WebSocket, requestId: string, accept: boolean, now: number) {
    const host = peer(ws);
    const request = this.sql.exec<Pending>(
      "SELECT * FROM requests WHERE request_id = ?", requestId,
    ).toArray()[0];
    // A late decision may cross a Guest cancellation. Keep the Host's code alive.
    if (!request && host.code && host.role === "host") return;
    if (!request || request.host !== host.peerId) return this.send(host.peerId, error("bad_request"));

    this.sql.exec("DELETE FROM requests WHERE request_id = ?", requestId);
    const guestSocket = this.socket(request.guest);
    if (guestSocket?.readyState !== WebSocket.OPEN) {
      return this.send(host.peerId, { type: "join.cancelled", requestId });
    }
    if (!accept) {
      return this.reject(request, now >= request.deadline - 5_000 ? "timeout" : "rejected");
    }
    const { host_name: hostName } = this.sql.exec<{ host_name: string }>(
      "DELETE FROM codes WHERE code = ? RETURNING host_name", request.code,
    ).one();
    const sessionId = crypto.randomUUID();
    const hostToken = token(), guestToken = token();
    this.sql.exec("INSERT INTO sessions(session_id,host,guest,host_token,guest_token) VALUES(?,?,?,?,?)",
      sessionId, host.peerId, request.guest, hostToken, guestToken);
    ws.serializeAttachment({ ...host, code: undefined, sessionId } satisfies Peer);
    guestSocket.serializeAttachment({ ...peer(guestSocket), code: undefined, sessionId } satisfies Peer);
    this.send(request.guest, { type: "join.accepted", sessionId, hostName, resumeToken: guestToken });
    this.send(host.peerId, { type: "session.started", sessionId, resumeToken: hostToken });
  }

  private resume(ws: WebSocket, sessionId: string, resumeToken: string, now: number) {
    const sender = peer(ws);
    const session = this.sql.exec<Session>("SELECT * FROM sessions WHERE session_id = ?", sessionId).toArray()[0];
    if (sender.role === "idle" && session) {
      const supplied = new TextEncoder().encode(resumeToken);
      const valid = { host: matches(session.host_token, supplied), guest: matches(session.guest_token, supplied) };
      for (const role of ["host", "guest"] as const) {
        const deadline = session[`${role}_offline_until`];
        if (valid[role] && deadline !== null && deadline > now) {
          this.sql.exec(`UPDATE sessions SET ${role} = ?, ${role}_offline_until = NULL WHERE session_id = ?`,
            sender.peerId, sessionId);
          ws.serializeAttachment({ ...sender, role, sessionId } satisfies Peer);
          return this.send(sender.peerId, { type: "session.resumed", sessionId });
        }
      }
    }
    this.send(sender.peerId, error("resume_failed"));
  }

  private expire(now: number) {
    const lost = this.sql.exec<Session>(
      "DELETE FROM sessions WHERE host_offline_until <= ? OR guest_offline_until <= ? RETURNING *", now, now,
    ).toArray();
    for (const session of lost) {
      for (const role of ["host", "guest"] as const) {
        if (session[`${role}_offline_until`] !== null) continue;
        this.resetPeer(session[role]);
        this.send(session[role], { type: "peer.left", sessionId: session.session_id, reason: "disconnected" });
      }
    }
    this.sql.exec("DELETE FROM ip_failures WHERE at <= ?", now - 60_000);
    const expired = this.sql.exec<{ host: string }>(
      "DELETE FROM codes WHERE expires_at <= ? RETURNING host", now,
    ).toArray();
    for (const { host } of expired) {
      this.resetPeer(host);
      this.send(host, error("code_expired"));
      this.cancelRequests(host);
    }
    const timedOut = this.sql.exec<Pending>(
      "DELETE FROM requests WHERE deadline <= ? RETURNING *", now,
    ).toArray();
    for (const request of timedOut) this.reject(request, "timeout");
  }

  private schedule() {
    const { next } = this.sql.exec<{ next: number | null }>(
      `SELECT min(t) AS next FROM (
        SELECT min(expires_at) AS t FROM codes
        UNION ALL SELECT min(host_offline_until) FROM sessions
        UNION ALL SELECT min(guest_offline_until) FROM sessions
        UNION ALL SELECT min(deadline) FROM requests
        UNION ALL SELECT min(at) + 60000 FROM ip_failures
      )`,
    ).one();
    return next === null ? this.ctx.storage.deleteAlarm() : this.ctx.storage.setAlarm(next);
  }

  alarm() {
    this.expire(Date.now());
    return this.schedule();
  }

  private sessionPeer(id: string, sessionId: string) {
    const session = this.sql.exec<{ host: string; guest: string }>(
      "SELECT host,guest FROM sessions WHERE session_id = ?", sessionId,
    ).toArray()[0];
    if (session?.host === id) return session.guest;
    if (session?.guest === id) return session.host;
  }

  private leave(id: string, sessionId: string, reason: "left" | "disconnected") {
    const other = this.sessionPeer(id, sessionId);
    if (!other) return this.send(id, error("bad_request"));
    this.sql.exec("DELETE FROM sessions WHERE session_id = ?", sessionId);
    this.resetPeer(id);
    this.resetPeer(other);
    this.send(other, { type: "peer.left", sessionId, reason });
  }

  webSocketClose(ws: WebSocket) {
    const { peerId, sessionId, role } = peer(ws);
    if (sessionId && (role === "host" || role === "guest")) {
      this.sql.exec(
        `UPDATE sessions SET ${role}_offline_until = ?
         WHERE session_id = ? AND ${role} = ? AND ${role}_offline_until IS NULL`,
        Date.now() + Number(this.env.RESUME_GRACE_MS), sessionId, peerId,
      );
    }
    this.sql.exec("DELETE FROM codes WHERE host = ?", peerId);
    this.cancelRequests(peerId);
    const cancelled = this.sql.exec<Pending>(
      "DELETE FROM requests WHERE guest = ? RETURNING *", peerId,
    ).toArray();
    for (const request of cancelled) {
      this.send(request.host, { type: "join.cancelled", requestId: request.request_id });
    }
    return this.schedule();
  }

  webSocketError(ws: WebSocket) {
    return this.webSocketClose(ws);
  }

  webSocketMessage(ws: WebSocket, data: string | ArrayBuffer) {
    if (ws.readyState !== WebSocket.OPEN) return;
    const message = readMessage(ws, data);
    if (!message) return;
    if (message.type === "ping") return ws.send(encode({ type: "pong" }));
    const now = Date.now();
    this.expire(now);
    const sender = peer(ws);
    if (message.type === "host.register" && sender.role === "idle") {
      this.register(ws, message.deviceName, now);
    } else if (message.type === "guest.join" && sender.role === "idle") {
      this.join(ws, message.code, message.deviceName, now);
    } else if (message.type === "host.decision") {
      this.decide(ws, message.requestId, message.accept, now);
    } else if (message.type === "session.resume") {
      this.resume(ws, message.sessionId, message.resumeToken, now);
    } else if (message.type === "signal") {
      const { sessionId, payload } = message;
      const other = this.sessionPeer(sender.peerId, sessionId);
      if (other) this.send(other, { type: "signal", sessionId, payload });
      else this.send(sender.peerId, error("bad_request"));
    } else if (message.type === "session.leave") {
      this.leave(sender.peerId, message.sessionId, "left");
    } else {
      this.send(sender.peerId, error("bad_request"));
    }
    return this.schedule();
  }
}
