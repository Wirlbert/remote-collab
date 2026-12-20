import { expect, it } from "vitest";
import { decode, encode, readMessage } from "../src/protocol";
import fixtures from "./fixtures/v1.json";

// Encoded by collab_core::protocol::Message::encode from Rust's round_trip_v1 cases.
it.each(fixtures)("round trips $type", (wire) => {
  const message = decode(JSON.stringify(wire));
  if (typeof message === "string") throw new Error(message);
  expect(JSON.parse(encode(message))).toEqual(wire);
});

it("rejects malformed fields without confusing them with version mismatches", () => {
  for (const input of ["{", "{}", "null", '{"v":1,"type":"unknown"}',
    '{"v":1,"type":"session.leave","sessionId":"bad"}',
    '{"v":1,"type":"host.register","deviceName":1}',
    '{"v":1,"type":"error","code":"constructor","message":"x"}']) {
    expect(decode(input)).toBe("bad_request");
  }
  const signal = fixtures.find((m) => m.payload?.kind === "candidate")!;
  for (const index of [-1, 65536, 1.5, "0"]) {
    const payload = { ...signal.payload, sdpMLineIndex: index };
    expect(decode(JSON.stringify({ ...signal, payload }))).toBe("bad_request");
  }
  const payload = { kind: "candidate", candidate: "c" };
  expect(decode(JSON.stringify({ ...signal, payload }))).toMatchObject({ payload });
});

it("sends unsupported_version before closing with 1008", async () => {
  const [client, server] = Object.values(new WebSocketPair());
  client.accept();
  server.accept();
  const events: unknown[] = [];
  client.addEventListener("message", (event) => { events.push(JSON.parse(String(event.data))); });
  const closed = new Promise<void>((resolve) => client.addEventListener("close", (event) => {
    events.push(event.code);
    resolve();
  }));
  expect(readMessage(server, '{"v":99}')).toBeUndefined();
  await closed;
  expect(events).toEqual([{ v: 1, type: "error", code: "unsupported_version", message: "UnsupportedVersion" }, 1008]);
});
