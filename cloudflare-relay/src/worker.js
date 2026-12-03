/**
 * Servidor Rendezvous + Relay WebSocket zero-knowledge de RandyDesk en Cloudflare Workers.
 * Seguridad:
 * - Propiedad criptográfica TOFU por `host_id` en SQLite (`X-RandyDesk-Host-Token` -> SHA-256).
 * - Bloqueo de 3er oyente en `BridgeSessionDO` (máximo 1 cliente + 1 puente por sesión).
 * - Rate-limit por IP en `/api/status`, `/ws/client/` y `/ws/host/`, con `MAX_STATUS_IDS = 24`.
 */

import { DurableObject } from "cloudflare:workers";

const PAIRING_TIMEOUT_MS = 10_000;
const OWNER_OFFLINE_GRACE_MS = 15 * 60 * 1000;
const MAX_STATUS_IDS = 24;
const WS_OPEN = 1;
const SAFE_ID_RE = /^[A-Za-z0-9_-]{1,64}$/;
const HOST_TOKEN_RE = /^[A-Fa-f0-9]{32,128}$/;

const RATE_WINDOW_MS = 60_000;
const RATE_LIMITS = {
  status: 30,
  client: 20,
  host: 20,
};
const ipRateBuckets = new Map();

/** Comprueba y actualiza el cupo por IP en ventana de 60 s (en memoria del isolate, coste 0 DO). */
function checkRateLimit(bucket, ip) {
  const limit = RATE_LIMITS[bucket];
  if (!limit) {
    return true;
  }
  const now = Date.now();
  if (ipRateBuckets.size > 2048) {
    for (const [k, v] of ipRateBuckets) {
      if (v.resetAt <= now) {
        ipRateBuckets.delete(k);
      }
    }
  }
  const key = `${bucket}:${ip}`;
  const entry = ipRateBuckets.get(key);
  if (!entry || entry.resetAt <= now) {
    ipRateBuckets.set(key, { count: 1, resetAt: now + RATE_WINDOW_MS });
    return true;
  }
  if (entry.count >= limit) {
    return false;
  }
  entry.count += 1;
  return true;
}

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

/** Calcula SHA-256 en hexadecimal minúscula usando Web Crypto API. */
async function sha256Hex(input) {
  const data = new TextEncoder().encode(input);
  const digest = await crypto.subtle.digest("SHA-256", data);
  const bytes = new Uint8Array(digest);
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) {
    out += bytes[i].toString(16).padStart(2, "0");
  }
  return out;
}

/** Comparación en tiempo constante para hashes hexadecimales de igual longitud. */
function constantTimeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < a.length; i += 1) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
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
 * Durable Object por `host_id`: valida propiedad del ID por token SHA-256 (TOFU en SQLite),
 * mantiene el canal `/ws/host/<id>` en hibernación y reenvía señales `PAIR:<session_id>`.
 */
export class HostRegistryDO extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(
        "CREATE TABLE IF NOT EXISTS host_meta (key TEXT PRIMARY KEY, val TEXT NOT NULL)",
      );
    });
  }

  /** Obtiene el propietario actual (`owner_hash_v2`) y su último timestamp en SQLite. */
  getOwnerRecord() {
    const rows = this.ctx.storage.sql
      .exec("SELECT key, val FROM host_meta WHERE key IN ('owner_hash_v2', 'owner_seen_ms')")
      .toArray();
    let hash = null;
    let seenMs = 0;
    for (const row of rows) {
      if (row.key === "owner_hash_v2") {
        hash = String(row.val);
      } else if (row.key === "owner_seen_ms") {
        seenMs = Number(row.val) || 0;
      }
    }
    return { hash, seenMs };
  }

  /** Persiste el `owner_hash_v2` y actualiza `owner_seen_ms` en SQLite. */
  setOwnerRecord(hash, seenMs) {
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO host_meta (key, val) VALUES ('owner_hash_v2', ?)",
      hash,
    );
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO host_meta (key, val) VALUES ('owner_seen_ms', ?)",
      String(seenMs),
    );
  }

  /** Acepta la conexión WebSocket del host verificando propiedad criptográfica del ID. */
  async fetch(request) {
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    const now = Date.now();
    const rawToken = (request.headers.get("X-RandyDesk-Host-Token") || "").trim();
    const hasValidToken = HOST_TOKEN_RE.test(rawToken);
    const activeHosts = this.ctx
      .getWebSockets("host")
      .filter((ws) => ws.readyState === WS_OPEN);
    const { hash: ownerHash, seenMs } = this.getOwnerRecord();
    const ownerStillProtected =
      ownerHash !== null && (activeHosts.length > 0 || now - seenMs < OWNER_OFFLINE_GRACE_MS);

    if (ownerStillProtected) {
      if (!hasValidToken) {
        return new Response("Host ID ownership token required", { status: 403 });
      }
      const incomingHash = await sha256Hex(rawToken);
      if (!constantTimeEqual(incomingHash, ownerHash)) {
        return new Response("Host ID ownership mismatch", { status: 403 });
      }
      this.setOwnerRecord(ownerHash, now);
    } else if (hasValidToken) {
      const incomingHash = await sha256Hex(rawToken);
      this.setOwnerRecord(incomingHash, now);
    } else if (activeHosts.length > 0) {
      return new Response("Host ID already active", { status: 409 });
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
    const { hash } = this.getOwnerRecord();
    if (hash !== null) {
      this.setOwnerRecord(hash, Date.now());
    }
    safeClose(ws, "host closed");
  }

  async webSocketError(ws) {
    safeClose(ws, "host error");
  }
}

/**
 * Durable Object por `session_id`: empareja exactamente 1 cliente con 1 puente del host
 * y reenvía frames binarios/texto cifrados E2E (X25519 + ChaCha20) sin inspeccionar su contenido.
 */
export class BridgeSessionDO extends DurableObject {
  /** Acepta el extremo cliente (disparando `PAIR`) o el extremo puente único del host (enviando `READY`). */
  async fetch(request) {
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    const url = new URL(request.url);

    if (url.pathname === "/client") {
      if (this.ctx.getWebSockets("client").length > 0) {
        return new Response("Session already has client", { status: 409 });
      }
      const pair = new WebSocketPair();
      const client = pair[0];
      const server = pair[1];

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
      if (this.ctx.getWebSockets("bridge").length > 0) {
        return new Response("Session already bridged", { status: 409 });
      }

      const clients = this.ctx
        .getWebSockets("client")
        .filter((ws) => ws.readyState === WS_OPEN);
      if (clients.length === 0) {
        return new Response("Session not waiting for bridge", { status: 404 });
      }

      const pair = new WebSocketPair();
      const client = pair[0];
      const server = pair[1];
      this.ctx.acceptWebSocket(server, ["bridge"]);
      await this.ctx.storage.deleteAlarm();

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

/** Parsea hasta 24 IDs seguros desde `?ids=123,456` para `/api/status`. */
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
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method Not Allowed", { status: 405 });
    }

    const url = new URL(request.url);
    const clientIp = request.headers.get("CF-Connecting-IP") || "unknown";
    const isWs = request.headers.get("Upgrade")?.toLowerCase() === "websocket";

    if (!isWs) {
      if (url.pathname === "/api/status" || url.pathname === "/api/status/") {
        if (!checkRateLimit("status", clientIp)) {
          return new Response("Too Many Requests", {
            status: 429,
            headers: { "Retry-After": "60" },
          });
        }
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
          { headers: { "Cache-Control": "no-store" } },
        );
      }

      return new Response("RandyDesk Relay OK\n", {
        status: 200,
        headers: { "Content-Type": "text/plain; charset=utf-8" },
      });
    }

    if (url.pathname.startsWith("/ws/host/")) {
      if (!checkRateLimit("host", clientIp)) {
        return new Response("Too Many Requests", {
          status: 429,
          headers: { "Retry-After": "60" },
        });
      }
      const hostId = url.pathname.slice("/ws/host/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(hostId)) {
        return new Response("Invalid host ID", { status: 400 });
      }
      return env.HOST_DO.getByName(hostId).fetch(request);
    }

    if (url.pathname.startsWith("/ws/client/")) {
      if (!checkRateLimit("client", clientIp)) {
        return new Response("Too Many Requests", {
          status: 429,
          headers: { "Retry-After": "60" },
        });
      }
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
