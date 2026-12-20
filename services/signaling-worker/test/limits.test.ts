import { expect, it } from "vitest";
import { connect, newLobby, register, upgrade } from "./client";

it.each(["text", "binary"])("closes only the oversized %s sender with 1009", async (kind) => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const sender = await connect(lobby);
  const closed = new Promise<number>((resolve) => {
    sender.ws.addEventListener("close", (event) => { resolve(event.code); });
  });
  const size = 64 * 1024;
  const packet = '{"v":1,"type":"host.register","deviceName":"valid"}';
  sender.ws.send(packet.padEnd(size));
  await sender.receive("host.registered");
  expect(sender.ws.readyState).toBe(WebSocket.OPEN);
  sender.ws.send(kind === "text" ? "界".repeat(21846) : new ArrayBuffer(size + 1));
  expect((await sender.receive("error")).code).toBe("bad_request");
  expect(await closed).toBe(1009);
  await register(host);
});

it("rejects the 21st connection for one IP without affecting other sockets", async () => {
  const lobby = newLobby();
  const clients = [];
  for (let i = 0; i < 20; i++) clients.push(await connect(lobby));
  const response = await upgrade(lobby);
  expect(response.status).toBe(429);
  expect(response.webSocket).toBeNull();
  await register(clients[0]);
  await register(await connect(lobby, "192.0.2.2"));
  clients[0].ws.close();
  await register(clients[1]);
  await register(await connect(lobby));
});
