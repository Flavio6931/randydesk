/**
 * Servidor Rendezvous + Relay WebSocket zero-knowledge de RandyDesk en Cloudflare Workers.
 * Arquitectura: 1 Durable Object por host (`HostRegistryDO`) + 1 Durable Object por sesión (`BridgeSessionDO`),
 * ambos con WebSocket Hibernation API y almacenamiento SQLite (compatible 100% con el plan Free).
 */

import { DurableObject } from "cloudflare:workers";

const PAIRING_TIMEOUT_MS = 10_000;
const MAX_STATUS_IDS = 64;
const WS_OPEN = 1;
const SAFE_ID_RE = /^[A-Za-z0-9_-]{1,64}$/;

/** Genera un identificador hexadecimal aleatorio de 128 bits para cada puente E2E. */
function randomHexId() {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) {
    out += bytes[i].toString(16).padStart(2, "0");
  }
  return out;
}

/** Cierra un WebSocket de forma segura con código normal 1000 sin lanzar excepciones. */
function safeClose(ws, reason = "closed") {
  try {
    ws.close(1000, reason);
  } catch {
    // El socket ya podía estar cerrado.
  }
}

/**
 * Durable Object por `host_id`: mantiene el canal de control del host (`/ws/host/<id>`)
 * en hibernación y reenvía señales `PAIR:<session_id>` cuando un cliente solicita conectarse.
 */
export class HostRegistryDO extends DurableObject {
  /** Acepta la conexión WebSocket del host y reemplaza cualquier canal anterior obsoleto. */
  async fetch(request) {
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    for (const prev of this.ctx.getWebSockets("host")) {
      safeClose(prev, "replaced");
    }

    const pair = new WebSocketPair();
    const client = pair[0];
    const server = pair[1];
    this.ctx.acceptWebSocket(server, ["host"]);

    return new Response(null, { status: 101, webSocket: client });
  }

  /** Indica por RPC si el host tiene un canal de control WebSocket activo. */
  async isOnline() {
    const sockets = this.ctx.getWebSockets("host");
    return sockets.some((ws) => ws.readyState === WS_OPEN);
  }

  /** Envía `PAIR:<sessionId>` al host conectado para que abra `/ws/bridge/<sessionId>`. */
  async requestPair(sessionId) {
    const sockets = this.ctx.getWebSockets("host");
    for (let i = sockets.length - 1; i >= 0; i -= 1) {
      const ws = sockets[i];
      if (ws.readyState !== WS_OPEN) {
        continue;
      }
      try {
        ws.send(`PAIR:${sessionId}`);
        return true;
      } catch {
        safeClose(ws, "send failed");
      }
    }
    return false;
  }

  async webSocketMessage() {
    // Los pings RFC 6455 se responden automáticamente sin despertar el DO.
  }

  async webSocketClose(ws) {
    safeClose(ws, "host closed");
  }

  async webSocketError(ws) {
    safeClose(ws, "host error");
  }
}

/**
 * Durable Object por `session_id`: empareja `/ws/client/<target_id>` con `/ws/bridge/<session_id>`
 * y reenvía frames binarios/texto cifrados E2E (X25519 + ChaCha20) sin inspeccionar su contenido.
 */
export class BridgeSessionDO extends DurableObject {
  /** Acepta el extremo cliente (disparando `PAIR`) o el extremo puente del host (enviando `READY`). */
  async fetch(request) {
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    const url = new URL(request.url);
    const pair = new WebSocketPair();
    const client = pair[0];
    const server = pair[1];

    if (url.pathname === "/client") {
      const targetId = url.searchParams.get("target") || "";
      const sessionId = url.searchParams.get("session") || "";
      this.ctx.acceptWebSocket(server, ["client"]);

      if (!SAFE_ID_RE.test(targetId) || !SAFE_ID_RE.test(sessionId)) {
        server.send("ERR:ID de equipo destino inválido");
        safeClose(server, "invalid target");
        return new Response(null, { status: 101, webSocket: client });
      }

      const hostStub = this.env.HOST_DO.getByName(targetId);
      const paired = await hostStub.requestPair(sessionId);
      if (!paired) {
        server.send("ERR:El equipo destino no está conectado al servidor Relay");
        safeClose(server, "host offline");
        return new Response(null, { status: 101, webSocket: client });
      }

      if (this.ctx.getWebSockets("bridge").length === 0) {
        await this.ctx.storage.setAlarm(Date.now() + PAIRING_TIMEOUT_MS);
      }
      return new Response(null, { status: 101, webSocket: client });
    }

    if (url.pathname === "/bridge") {
      this.ctx.acceptWebSocket(server, ["bridge"]);
      await this.ctx.storage.deleteAlarm();

      const clients = this.ctx
        .getWebSockets("client")
        .filter((ws) => ws.readyState === WS_OPEN);
      if (clients.length === 0) {
        safeClose(server, "client gone");
        return new Response(null, { status: 101, webSocket: client });
      }

      for (const peer of clients) {
        try {
          peer.send("READY");
        } catch {
          safeClose(peer, "ready failed");
          safeClose(server, "client failed");
        }
      }
      return new Response(null, { status: 101, webSocket: client });
    }

    return new Response("Not Found", { status: 404 });
  }

  /** Cancela la espera si el host no abrió `/ws/bridge/<session_id>` en 10 segundos. */
  async alarm() {
    const bridges = this.ctx
      .getWebSockets("bridge")
      .filter((ws) => ws.readyState === WS_OPEN);
    if (bridges.length > 0) {
      return;
    }

    for (const ws of this.ctx.getWebSockets("client")) {
      if (ws.readyState === WS_OPEN) {
        try {
          ws.send("ERR:El equipo destino no respondió al puente a tiempo");
        } catch {
          // Ignorar error al notificar timeout.
        }
      }
      safeClose(ws, "pairing timeout");
    }
  }

  /** Reenvía cada mensaje cifrado E2E al extremo opuesto del puente. */
  async webSocketMessage(ws, message) {
    const tags = this.ctx.getTags(ws);
    const peerTag = tags.includes("client") ? "bridge" : "client";
    const peers = this.ctx.getWebSockets(peerTag);

    if (peers.length === 0) {
      safeClose(ws, "peer missing");
      return;
    }

    for (const peer of peers) {
      if (peer.readyState !== WS_OPEN) {
        continue;
      }
      try {
        peer.send(message);
      } catch {
        safeClose(peer, "forward failed");
        safeClose(ws, "peer failed");
      }
    }
  }

  /** Cierra el extremo opuesto cuando cualquiera de los dos lados se desconecta. */
  async webSocketClose(ws) {
    const tags = this.ctx.getTags(ws);
    const peerTag = tags.includes("client") ? "bridge" : "client";
    await this.ctx.storage.deleteAlarm();
    for (const peer of this.ctx.getWebSockets(peerTag)) {
      safeClose(peer, "peer closed");
    }
  }

  async webSocketError(ws) {
    await this.webSocketClose(ws);
  }
}

/** Parsea hasta 64 IDs seguros desde `?ids=123,456` para `/api/status`. */
function parseStatusIds(rawParam) {
  if (!rawParam) {
    return [];
  }
  const seen = new Set();
  const out = [];
  for (const token of rawParam.split(/[,;]/)) {
    const cleaned = token
      .trim()
      .replace(/%2c/gi, "")
      .replace(/[^A-Za-z0-9_-]/g, "");
    if (!cleaned || cleaned.length > 32 || seen.has(cleaned)) {
      continue;
    }
    seen.add(cleaned);
    out.push(cleaned);
    if (out.length >= MAX_STATUS_IDS) {
      break;
    }
  }
  return out;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const isWs = request.headers.get("Upgrade")?.toLowerCase() === "websocket";

    if (!isWs) {
      if (url.pathname === "/api/status" || url.pathname === "/api/status/") {
        const ids = parseStatusIds(url.searchParams.get("ids") || "");
        const checks = await Promise.all(
          ids.map(async (id) => {
            const online = await env.HOST_DO.getByName(id).isOnline();
            return online ? id : null;
          }),
        );
        const online = checks.filter((id) => id !== null);
        return Response.json(
          { online },
          {
            headers: {
              "Cache-Control": "no-store",
            },
          },
        );
      }

      return new Response("RandyDesk Relay OK\n", {
        status: 200,
        headers: { "Content-Type": "text/plain; charset=utf-8" },
      });
    }

    if (url.pathname.startsWith("/ws/host/")) {
      const hostId = url.pathname.slice("/ws/host/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(hostId)) {
        return new Response("Invalid host ID", { status: 400 });
      }
      return env.HOST_DO.getByName(hostId).fetch(request);
    }

    if (url.pathname.startsWith("/ws/client/")) {
      const targetId = url.pathname.slice("/ws/client/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(targetId)) {
        return new Response("Invalid target ID", { status: 400 });
      }
      const sessionId = randomHexId();
      const internalUrl = `https://bridge.internal/client?target=${encodeURIComponent(targetId)}&session=${sessionId}`;
      return env.BRIDGE_DO.getByName(sessionId).fetch(new Request(internalUrl, request));
    }

    if (url.pathname.startsWith("/ws/bridge/")) {
      const sessionId = url.pathname.slice("/ws/bridge/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(sessionId)) {
        return new Response("Invalid session ID", { status: 400 });
      }
      return env.BRIDGE_DO.getByName(sessionId).fetch(
        new Request("https://bridge.internal/bridge", request),
      );
    }

    return new Response("Not Found", { status: 404 });
  },
};
