import { evictDurableObject, runDurableObjectAlarm, runInDurableObject } from "cloudflare:test";
import { expect, it } from "vitest";
import { connect, newLobby, register } from "./client";

it("retains unique codes and hibernating sockets until their 10-minute alarm", async () => {
  const lobby = newLobby();
  const host = await connect(lobby);
  const other = await connect(lobby);
  const before = Date.now();
  const { code, expiresAt } = await register(host);
  expect(code).toMatch(/^\d{6}$/);
  expect(expiresAt).toBeGreaterThanOrEqual(before + 600_000);
  expect(expiresAt).toBeLessThanOrEqual(Date.now() + 600_000);
  expect((await register(other)).code).not.toBe(code);
  await evictDurableObject(lobby);
  await runInDurableObject(lobby, async (_, state) => {
    expect(await state.storage.getAlarm()).toBe(expiresAt);
    const { host } = state.storage.sql.exec<{ host: string }>(
      "SELECT host FROM codes WHERE code = ?", code,
    ).one();
    expect(state.getWebSockets(host)[0].deserializeAttachment()).toMatchObject({ code, role: "host" });
    state.storage.sql.exec("UPDATE codes SET expires_at = 0 WHERE code = ?", code);
  });
  expect(await runDurableObjectAlarm(lobby)).toBe(true);
  expect((await host.receive("error")).code).toBe("code_expired");
  await register(host);
  other.send({ type: "host.register", deviceName: "duplicate" });
  expect((await other.receive("error")).code).toBe("bad_request");
});
