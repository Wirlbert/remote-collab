export { Lobby } from "./lobby";

export default {
  fetch(request, env) {
    if (new URL(request.url).pathname !== "/ws") {
      return new Response(null, { status: 404 });
    }
    if (request.method !== "GET" || request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response(null, { status: 426 });
    }

    const lobby = env.LOBBY.get(env.LOBBY.idFromName("global"));
    // Preserve the edge-supplied CF-Connecting-IP and WebSocket handshake headers.
    return lobby.fetch(request);
  },
} satisfies ExportedHandler<Env>;
