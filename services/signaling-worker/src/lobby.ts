import { DurableObject } from "cloudflare:workers";

export class Lobby extends DurableObject<Env> {
  fetch(): Response {
    return new Response(null, { status: 501 });
  }
}
