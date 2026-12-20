import { evictDurableObject, runDurableObjectAlarm, runInDurableObject } from "cloudflare:test";
import { expect, it } from "vitest";
import { approve, connect, join, newLobby, register } from "./client";

it("requires the right Host, survives eviction and consumes the code on approval", async () => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const guest = await connect(lobby);
  const other = await connect(lobby);
  const { code } = await register(host);
  await evictDurableObject(lobby);
  const requestId = await join(host, guest, code);
  other.send({ type: "host.decision", requestId, accept: true });
  expect((await other.receive("error")).code).toBe("bad_request");
  await evictDurableObject(lobby);
  await approve(host, guest, requestId);
  other.send({ type: "guest.join", code, deviceName: "other" });
  expect((await other.receive("error")).code).toBe("invalid_code");
});

it("counts refusals and both timeout paths, locking on the fifth failure", async () => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const guest = await connect(lobby);
  const { code } = await register(host);
  for (const elapsed of [0, 30_000, 35_000, 0, 0]) {
    const before = Date.now();
    const requestId = await join(host, guest, code);
    await runInDurableObject(lobby, async (_, state) => {
      const deadline = await state.storage.getAlarm();
      expect(deadline).toBeGreaterThanOrEqual(before + 35_000);
      expect(deadline).toBeLessThanOrEqual(Date.now() + 35_000);
      if (elapsed) state.storage.sql.exec("UPDATE requests SET deadline = deadline - ?", elapsed);
    });
    if (elapsed === 35_000) {
      expect(await runDurableObjectAlarm(lobby)).toBe(true);
    } else {
      host.send({ type: "host.decision", requestId, accept: false });
    }
    expect((await guest.receive("join.rejected")).reason).toBe(elapsed ? "timeout" : "rejected");
  }
  expect((await host.receive("error")).code).toBe("code_locked");
  guest.send({ type: "guest.join", code, deviceName: "Guest" });
  expect((await guest.receive("error")).code).toBe("invalid_code");
});

it("cancels the pending request when concurrent joins lock a code", async () => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const guest = await connect(lobby);
  const other = await connect(lobby);
  const { code } = await register(host);
  await join(host, guest, code);
  for (let i = 0; i < 5; i++) {
    other.send({ type: "guest.join", code, deviceName: "Other" });
    expect((await other.receive("error")).code).toBe("invalid_code");
  }
  expect((await host.receive("error")).code).toBe("code_locked");
  expect((await guest.receive("error")).code).toBe("invalid_code");
});

it("ignores stale approvals and does not count cancellations", async () => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const { code } = await register(host);
  for (let i = 0; i < 5; i++) {
    const guest = await connect(lobby);
    const requestId = await join(host, guest, code);
    guest.ws.close();
    expect((await host.receive("join.cancelled")).requestId).toBe(requestId);
    host.send({ type: "host.decision", requestId, accept: true });
  }
  const next = await connect(lobby);
  await approve(host, next, await join(host, next, code));
});

it("limits only unknown codes across connections from one IP in a rolling minute", async () => {
  const lobby = newLobby();
  const a = await connect(lobby);
  const b = await connect(lobby);
  const other = await connect(lobby, "192.0.2.2");
  async function invalid(client: typeof a) {
    client.send({ type: "guest.join", code: "invalid", deviceName: "Guest" });
    return (await client.receive("error")).message;
  }
  for (let i = 0; i < 10; i++) expect(await invalid(a)).toBe("InvalidCode");
  expect(await invalid(b)).toBe("rate_limited");
  expect(await invalid(other)).toBe("InvalidCode");
  const { code } = await register(other);
  await join(other, b, code);
  await runInDurableObject(lobby, (_, state) => {
    state.storage.sql.exec("UPDATE ip_failures SET at = at - 60000 WHERE rowid = 1");
  });
  expect(await invalid(a)).toBe("InvalidCode");
  expect(await invalid(a)).toBe("rate_limited");
});
