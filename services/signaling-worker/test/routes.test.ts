import { exports } from "cloudflare:workers";
import { expect, it } from "vitest";

it.each([
  ["GET", "/", 404],
  ["GET", "/ws/other", 404],
  ["GET", "/ws", 426],
  ["POST", "/ws", 426],
] as const)("%s %s returns %i without details", async (method, path, status) => {
  const response = await exports.default.fetch("https://worker.test" + path, { method });
  expect(response.status).toBe(status);
  expect(await response.text()).toBe("");
});
