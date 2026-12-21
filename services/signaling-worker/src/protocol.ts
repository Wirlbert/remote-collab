const errors = {
  invalid_code: "InvalidCode",
  code_expired: "CodeExpired",
  code_locked: "CodeLocked",
  unsupported_version: "UnsupportedVersion",
  resume_failed: "ResumeFailed",
  bad_request: "BadRequest",
};
export type ErrorCode = keyof typeof errors;

type Payload =
  | { kind: "offer" | "answer"; sdp: string }
  | { kind: "candidate"; candidate: string; sdpMid?: string | null; sdpMLineIndex?: number | null };

export type Message =
  | { type: "ping" }
  | { type: "pong" }
  | { type: "session.resume"; sessionId: string; resumeToken: string }
  | { type: "session.resumed"; sessionId: string }
  | { type: "host.register"; deviceName: string }
  | { type: "host.registered"; code: string; expiresAt: number }
  | { type: "guest.join"; code: string; deviceName: string }
  | { type: "join.pending" }
  | { type: "join.request"; requestId: string; guestName: string }
  | { type: "join.cancelled"; requestId: string }
  | { type: "host.decision"; requestId: string; accept: boolean }
  | { type: "join.accepted"; sessionId: string; hostName: string; resumeToken?: string }
  | { type: "session.started"; sessionId: string; resumeToken?: string }
  | { type: "join.rejected"; reason: "timeout" | "rejected" }
  | { type: "signal"; sessionId: string; payload: Payload }
  | { type: "session.leave"; sessionId: string }
  | { type: "peer.left"; sessionId: string; reason: "left" | "disconnected" }
  | { type: "error"; code: ErrorCode; message: string };

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function uuid(value: unknown): value is string {
  return typeof value === "string" && /^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$/i.test(value);
}

function isPayload(p: unknown): p is Payload {
  if (!object(p)) return false;
  if (p.kind === "offer" || p.kind === "answer") return typeof p.sdp === "string";
  const index = p.sdpMLineIndex;
  return p.kind === "candidate" && typeof p.candidate === "string"
    && (p.sdpMid == null || typeof p.sdpMid === "string")
    && (index == null || (typeof index === "number" && Number.isInteger(index) && index >= 0 && index <= 65535));
}

function isMessage(m: Record<string, unknown>): m is Message {
  switch (m.type) {
    case "host.register": return typeof m.deviceName === "string";
    case "host.registered": return typeof m.code === "string" && Number.isSafeInteger(m.expiresAt);
    case "guest.join": return typeof m.code === "string" && typeof m.deviceName === "string";
    case "ping":
    case "pong":
    case "join.pending": return true;
    case "join.request": return uuid(m.requestId) && typeof m.guestName === "string";
    case "join.cancelled": return uuid(m.requestId);
    case "host.decision": return uuid(m.requestId) && typeof m.accept === "boolean";
    case "session.resume": return uuid(m.sessionId) && typeof m.resumeToken === "string";
    case "join.accepted":
    case "session.started":
      return uuid(m.sessionId) && (m.type === "session.started" || typeof m.hostName === "string")
        && (m.resumeToken == null || typeof m.resumeToken === "string");
    case "session.resumed":
    case "session.leave": return uuid(m.sessionId);
    case "join.rejected": return m.reason === "timeout" || m.reason === "rejected";
    case "signal": return uuid(m.sessionId) && isPayload(m.payload);
    case "peer.left": return uuid(m.sessionId) && (m.reason === "left" || m.reason === "disconnected");
    case "error": return typeof m.code === "string" && Object.hasOwn(errors, m.code) && typeof m.message === "string";
    default: return false;
  }
}

export function encode(message: Message): string {
  return JSON.stringify({ v: 1, ...message });
}

export function decode(text: string): Message | "bad_request" | "unsupported_version" {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return "bad_request";
  }
  if (!object(value) || !Object.hasOwn(value, "v")) return "bad_request";
  if (value.v !== 1) return "unsupported_version";
  if (!isMessage(value)) return "bad_request";
  if ("requestId" in value && uuid(value.requestId)) value.requestId = value.requestId.toLowerCase();
  if ("sessionId" in value && uuid(value.sessionId)) value.sessionId = value.sessionId.toLowerCase();
  // Serde drops unknown fields and serializes absent Option values as null.
  if (value.type === "signal") {
    const p = value.payload;
    value.payload = p.kind === "candidate"
      ? { kind: p.kind, candidate: p.candidate, sdpMid: p.sdpMid ?? null, sdpMLineIndex: p.sdpMLineIndex ?? null }
      : { kind: p.kind, sdp: p.sdp };
  }
  return value;
}

export function error(code: ErrorCode, message = errors[code]): Message {
  return { type: "error", code, message };
}

export function readMessage(ws: WebSocket, data: string | ArrayBuffer): Message | undefined {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data).byteLength : data.byteLength;
  if (bytes > 64 * 1024) {
    ws.send(encode(error("bad_request")));
    ws.close(1009);
    return;
  }
  const result = typeof data === "string" ? decode(data) : "bad_request";
  if (typeof result !== "string") return result;
  ws.send(encode(error(result)));
  if (result === "unsupported_version") ws.close(1008);
}
