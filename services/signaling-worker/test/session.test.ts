import { evictDurableObject } from "cloudflare:test";
import { expect, it } from "vitest";
import { approve, connect, join, newLobby, register } from "./client";

it.each(["left", "disconnected"] as const)("relays only between paired peers until %s", async (reason) => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const guest = await connect(lobby);
  const other = await connect(lobby);
  const { code } = await register(host);
  const sessionId = await approve(host, guest, await join(host, guest, code));
  await evictDurableObject(lobby);

  const offer = { type: "signal", sessionId, payload: { kind: "offer", sdp: "opaque" } } as const;
  other.send(offer);
  expect((await other.receive("error")).code).toBe("bad_request");
  other.send({ type: "session.leave", sessionId });
  expect((await other.receive("error")).code).toBe("bad_request");
  host.send({ ...offer, sessionId: crypto.randomUUID() });
  expect((await host.receive("error")).code).toBe("bad_request");

  host.send(offer);
  expect(await guest.receive("signal")).toMatchObject(offer);
  const answer = { ...offer, payload: { kind: "answer", sdp: "answer" } } as const;
  guest.send(answer);
  expect(await host.receive("signal")).toMatchObject(answer);
  const payload = { kind: "candidate", candidate: "ice", sdpMid: "0", sdpMLineIndex: 0 } as const;
  host.send({ ...offer, payload });
  expect(await guest.receive("signal")).toMatchObject({ sessionId, payload });

  if (reason === "left") guest.send({ type: "session.leave", sessionId });
  else guest.ws.close();
  expect(await host.receive("peer.left")).toMatchObject({ sessionId, reason });
  host.send(offer);
  expect((await host.receive("error")).code).toBe("bad_request");
  await register(host);
  if (reason === "left") await register(guest);
});

it("revokes pending requests and the code on Host disconnect", async () => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const guest = await connect(lobby);
  const { code } = await register(host);
  await join(host, guest, code);
  host.ws.close();
  expect((await guest.receive("error")).code).toBe("invalid_code");
  guest.send({ type: "guest.join", deviceName: "Guest", code });
  expect((await guest.receive("error")).code).toBe("invalid_code");
  await register(guest);
});
