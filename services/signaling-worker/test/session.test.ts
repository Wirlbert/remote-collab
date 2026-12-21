import { evictDurableObject, runDurableObjectAlarm, runInDurableObject } from "cloudflare:test";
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
  else {
    const start = Date.now();
    guest.ws.close();
    await expect.poll(() => runInDurableObject(lobby, (_, state) => state.storage.getAlarm())).not.toBeNull();
    await evictDurableObject(lobby);
    await runInDurableObject(lobby, async (_, state) => {
      const deadline = await state.storage.getAlarm();
      expect(deadline).toBeGreaterThanOrEqual(start + 60_000);
      expect(deadline).toBeLessThanOrEqual(Date.now() + 60_000);
      state.storage.sql.exec("UPDATE sessions SET guest_offline_until = 0");
    });
    await evictDurableObject(lobby);
    expect(await runDurableObjectAlarm(lobby)).toBe(true);
  }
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

it("auto-responds to a heartbeat after eviction", async () => {
  const lobby = newLobby();
  const client = await connect(lobby);
  await evictDurableObject(lobby);
  client.send({ type: "ping" });
  await client.receive("pong");
  await runInDurableObject(lobby, (_, state) => {
    expect(state.getWebSocketAutoResponseTimestamp(state.getWebSockets()[0])).not.toBeNull();
  });
});

it.each(["host", "guest"] as const)("resumes only the offline %s with its own token", async (role) => {
  const lobby = newLobby();
  const host = await connect(lobby), guest = await connect(lobby);
  const { code } = await register(host);
  const requestId = await join(host, guest, code);
  host.send({ type: "host.decision", requestId, accept: true });
  const started = await host.receive("session.started");
  const accepted = await guest.receive("join.accepted");
  const { sessionId } = started;
  const tokens = { host: started.resumeToken!, guest: accepted.resumeToken! };
  const other = role === "host" ? "guest" : "host";
  const online = { host, guest }[other];
  const next = await connect(lobby);
  const resume = { type: "session.resume", sessionId, resumeToken: tokens[role] } as const;
  next.send(resume);
  expect((await next.receive("error")).code).toBe("resume_failed");
  ({ host, guest })[role].ws.close();
  await expect.poll(() => runInDurableObject(lobby, (_, state) => state.storage.getAlarm())).not.toBeNull();
  await evictDurableObject(lobby);
  const signal = { type: "signal", sessionId, payload: { kind: "offer", sdp: "lost" } } as const;
  online.send(signal);
  next.send({ ...resume, resumeToken: tokens[other] });
  expect((await next.receive("error")).code).toBe("resume_failed");
  next.send(resume);
  expect((await next.receive("session.resumed")).sessionId).toBe(sessionId);
  await evictDurableObject(lobby);
  await runInDurableObject(lobby, async (_, state) => {
    expect(await state.storage.getAlarm()).toBeNull();
  });
  online.send({ ...signal, payload: { kind: "offer", sdp: "new" } });
  expect((await next.receive("signal")).payload).toMatchObject({ sdp: "new" });
  next.send(signal);
  expect(await online.receive("signal")).toMatchObject(signal);
});

it("upgrades existing sessions in place without issuing credentials", async () => {
  const lobby = newLobby();
  await runInDurableObject(lobby, (_, state) => {
    state.storage.sql.exec(`DROP TABLE sessions;
      CREATE TABLE sessions(session_id TEXT PRIMARY KEY, host TEXT UNIQUE NOT NULL, guest TEXT UNIQUE NOT NULL);
      INSERT INTO sessions VALUES ('s', 'a', 'b');`);
  });
  await evictDurableObject(lobby);
  await runInDurableObject(lobby, (_, state) => {
    expect(state.storage.sql.exec("SELECT * FROM sessions").one()).toEqual({
      session_id: "s", host: "a", guest: "b", host_token: null, guest_token: null,
      host_offline_until: null, guest_offline_until: null,
    });
  });
});
