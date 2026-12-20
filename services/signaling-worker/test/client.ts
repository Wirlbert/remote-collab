import { env } from "cloudflare:workers";
import { expect, onTestFinished } from "vitest";
import { decode, encode, type Message } from "../src/protocol";

export function newLobby() {
  return env.LOBBY.get(env.LOBBY.newUniqueId());
}

export function upgrade(lobby: ReturnType<typeof newLobby>, ip = "192.0.2.1") {
  return lobby.fetch("https://worker.test/ws", {
    headers: { Upgrade: "websocket", "CF-Connecting-IP": ip },
  });
}

export async function connect(lobby: ReturnType<typeof newLobby>, ip?: string) {
  const response = await upgrade(lobby, ip);
  expect(response.status).toBe(101);
  const ws = response.webSocket!;
  const messages = new ReadableStream<string>({
    start(controller) {
      ws.addEventListener("message", (event) => { controller.enqueue(String(event.data)); });
      ws.addEventListener("close", () => { controller.close(); });
    },
  }).getReader();
  ws.accept();
  onTestFinished(() => { if (ws.readyState === WebSocket.OPEN) ws.close(); });
  return {
    ws,
    send(message: Message) { ws.send(encode(message)); },
    async receive<T extends Message["type"]>(type: T) {
      const { value } = await messages.read();
      if (!value) throw new Error("Socket closed while waiting for " + type);
      const result = decode(value);
      if (typeof result === "string") throw new Error(value);
      expect(result.type, value).toBe(type);
      return result as Extract<Message, { type: T }>;
    },
  };
}

export type Client = Awaited<ReturnType<typeof connect>>;

export async function register(host: Client) {
  host.send({ type: "host.register", deviceName: "Host" });
  return host.receive("host.registered");
}

export async function join(host: Client, guest: Client, code: string) {
  guest.send({ type: "guest.join", code, deviceName: "Guest" });
  await guest.receive("join.pending");
  const request = await host.receive("join.request");
  expect(request.guestName).toBe("Guest");
  return request.requestId;
}

export async function approve(host: Client, guest: Client, requestId: string) {
  host.send({ type: "host.decision", requestId, accept: true });
  const { sessionId } = await host.receive("session.started");
  expect(await guest.receive("join.accepted")).toMatchObject({ sessionId, hostName: "Host" });
  return sessionId;
}
