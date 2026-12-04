/**
 * Servidor Rendezvous + Relay WebSocket zero-knowledge de RandyDesk en Cloudflare Workers.
 * Seguridad y Roles:
 * - `AccessControlDO` (SQLite): gestiona 2 roles (`senior` y `junior`) con hashes SHA-256.
 *   - Sin clave: puede recibir soporte (`/ws/host/`), NO puede controlar otras PCs (`/ws/client/`).
 *   - `junior`: puede controlar máquinas mientras su clave esté activa (revocable en 1 clic).
 *   - `senior`: puede controlar máquinas + gestionar claves `junior`/`senior` vía `/api/admin/*`.
 *   - La clave maestra `SENIOR_MASTER_KEY` se guarda únicamente como secreto cifrado de Cloudflare.
 * - `HostRegistryDO`: propiedad TOFU por `host_id` con gracia offline de 15 min.
 * - `BridgeSessionDO`: puente exclusivo 1:1 E2E (X25519 + ChaCha20).
 */

import { DurableObject } from "cloudflare:workers";

const PAIRING_TIMEOUT_MS = 10_000;
const OWNER_OFFLINE_GRACE_MS = 15 * 60 * 1000;
const MAX_STATUS_IDS = 24;
const WS_OPEN = 1;
const SAFE_ID_RE = /^[A-Za-z0-9_-]{1,64}$/;
const HOST_TOKEN_RE = /^[A-Fa-f0-9]{32,128}$/;
const VALID_ROLES = new Set(["senior", "junior"]);

const RATE_WINDOW_MS = 60_000;
const POLICY_CACHE_TTL_MS = 30_000;
const KEY_CACHE_TTL_MS = 15_000;
const MAX_KEY_CACHE_ENTRIES = 256;
const RATE_LIMITS = {
  status: 30,
  client: 20,
  host: 20,
  admin: 60,
  me: 30,
};
const ipRateBuckets = new Map();
let policyCache = { value: null, expiresAt: 0 };
const keyVerdictCache = new Map();

/** Selecciona el `locationHint` de Durable Objects más cercano según el continente del request. */
function pickLocationHint(request) {
  const cf = request?.cf;
  const continent = typeof cf?.continent === "string" ? cf.continent.toUpperCase() : "";
  switch (continent) {
    case "SA":
      return "sam";
    case "NA": {
      const lon = Number(cf?.longitude);
      return Number.isFinite(lon) && lon < -98 ? "wnam" : "enam";
    }
    case "EU": {
      const lon = Number(cf?.longitude);
      return Number.isFinite(lon) && lon > 15 ? "eeur" : "weur";
    }
    case "AS":
      return "apac";
    case "OC":
      return "oc";
    case "AF":
      return "afr";
    default:
      return "sam";
  }
}

/** Obtiene el stub de `HostRegistryDO` aplicando `locationHint` opcional para nuevos IDs. */
function getHostStub(env, hostId, locationHint) {
  const id = env.HOST_DO.idFromName(hostId);
  return locationHint ? env.HOST_DO.get(id, { locationHint }) : env.HOST_DO.get(id);
}

/** Obtiene el stub de `BridgeSessionDO` ubicado cerca de la región del cliente. */
function getBridgeStub(env, sessionId, locationHint) {
  const id = env.BRIDGE_DO.idFromName(sessionId);
  return locationHint ? env.BRIDGE_DO.get(id, { locationHint }) : env.BRIDGE_DO.get(id);
}

/** Limpia las cachés locales de control de acceso tras cambios administrativos. */
function invalidateAccessCaches() {
  policyCache = { value: null, expiresAt: 0 };
  keyVerdictCache.clear();
}

/** Lee la política global con caché corta en el isolate para evitar saltos RPC en cada request. */
async function getCachedPolicy(env, bypassCache = false) {
  const now = Date.now();
  if (!bypassCache && policyCache.value && policyCache.expiresAt > now) {
    return policyCache.value;
  }
  const policy = await env.ACCESS_DO.getByName("global").getPolicy();
  policyCache = { value: policy, expiresAt: now + POLICY_CACHE_TTL_MS };
  return policy;
}

/** Comprueba y actualiza el cupo por IP en ventana de 60 s (en memoria del isolate). */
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

/** Genera `byteLen` bytes criptográficos en hexadecimal minúscula. */
function randomHex(byteLen = 16) {
  const bytes = new Uint8Array(byteLen);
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

/** Responde un rechazo limpio por WebSocket enviando `ERR:<mensaje>` antes de cerrar. */
function rejectWebSocketWithError(reasonText) {
  const pair = new WebSocketPair();
  const client = pair[0];
  const server = pair[1];
  server.accept();
  try {
    server.send(`ERR:${reasonText}`);
  } catch {
    // Ignorar error de envío en cierre inmediato.
  }
  safeClose(server, "unauthorized");
  return new Response(null, { status: 101, webSocket: client });
}

/**
 * Durable Object SQLite de control de acceso y roles (`senior` / `junior`).
 * Almacena únicamente hashes SHA-256 de las claves emitidas (nunca texto plano).
 */
export class AccessControlDO extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS users (
          id TEXT PRIMARY KEY,
          label TEXT NOT NULL,
          role TEXT NOT NULL,
          key_hash TEXT UNIQUE NOT NULL,
          active INTEGER NOT NULL DEFAULT 1,
          created_at INTEGER NOT NULL,
          last_used_at INTEGER
        )
      `);
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS policy (
          key TEXT PRIMARY KEY,
          val TEXT NOT NULL
        )
      `);
    });
  }

  /** Devuelve las banderas de política de acceso actuales (con valores seguros por defecto). */
  async getPolicy() {
    const rows = this.ctx.storage.sql
      .exec("SELECT key, val FROM policy WHERE key IN ('require_client_auth', 'require_host_auth')")
      .toArray();
    let requireClientAuth = true;
    let requireHostAuth = false;
    for (const row of rows) {
      if (row.key === "require_client_auth") {
        requireClientAuth = String(row.val) !== "0";
      } else if (row.key === "require_host_auth") {
        requireHostAuth = String(row.val) === "1";
      }
    }
    return {
      require_client_auth: requireClientAuth,
      require_host_auth: requireHostAuth,
    };
  }

  /** Actualiza la política de exigencia de claves para clientes y hosts. */
  async setPolicy(patch) {
    if (typeof patch?.require_client_auth === "boolean") {
      this.ctx.storage.sql.exec(
        "INSERT OR REPLACE INTO policy (key, val) VALUES ('require_client_auth', ?)",
        patch.require_client_auth ? "1" : "0",
      );
    }
    if (typeof patch?.require_host_auth === "boolean") {
      this.ctx.storage.sql.exec(
        "INSERT OR REPLACE INTO policy (key, val) VALUES ('require_host_auth', ?)",
        patch.require_host_auth ? "1" : "0",
      );
    }
    return this.getPolicy();
  }

  /** Verifica un `keyHash` SHA-256 contra SQLite y actualiza `last_used_at` si está activo. */
  async verifyKeyHash(keyHash) {
    const rows = this.ctx.storage.sql
      .exec(
        "SELECT id, label, role, active FROM users WHERE key_hash = ? LIMIT 1",
        keyHash,
      )
      .toArray();
    if (rows.length === 0) {
      return { authenticated: false, revoked: false, role: null, label: null, user_id: null };
    }
    const row = rows[0];
    const active = Number(row.active) === 1;
    if (!active) {
      return {
        authenticated: false,
        revoked: true,
        role: null,
        label: String(row.label),
        user_id: String(row.id),
      };
    }
    const now = Date.now();
    this.ctx.storage.sql.exec(
      "UPDATE users SET last_used_at = ? WHERE id = ?",
      now,
      String(row.id),
    );
    return {
      authenticated: true,
      revoked: false,
      role: String(row.role),
      label: String(row.label),
      user_id: String(row.id),
    };
  }

  /** Lista todos los usuarios registrados (sin exponer hashes ni claves). */
  async listUsers() {
    const rows = this.ctx.storage.sql
      .exec(
        "SELECT id, label, role, active, created_at, last_used_at FROM users ORDER BY created_at DESC",
      )
      .toArray();
    return rows.map((r) => ({
      id: String(r.id),
      label: String(r.label),
      role: String(r.role),
      active: Number(r.active) === 1,
      created_at: Number(r.created_at) || 0,
      last_used_at: r.last_used_at === null ? null : Number(r.last_used_at),
    }));
  }

  /** Crea un usuario con rol `junior` o `senior` (clave personalizada opcional o aleatoria). */
  async createUser(labelInput, roleInput, customKeyInput = null) {
    const label = String(labelInput || "").trim().slice(0, 64);
    if (!label) {
      return { error: "El nombre del usuario no puede estar vacío" };
    }
    const role = String(roleInput || "junior").trim().toLowerCase();
    if (!VALID_ROLES.has(role)) {
      return { error: "Rol inválido (usa 'senior' o 'junior')" };
    }
    const id = `u_${randomHex(6)}`;
    let accessKey;
    if (customKeyInput !== null && customKeyInput !== undefined && String(customKeyInput).trim() !== "") {
      accessKey = String(customKeyInput).trim();
      if (accessKey.length < 6 || accessKey.length > 128) {
        return { error: "La clave personalizada debe tener entre 6 y 128 caracteres" };
      }
    } else {
      const prefix = role === "senior" ? "rd_sr_" : "rd_jr_";
      accessKey = `${prefix}${randomHex(16)}`;
    }
    const keyHash = await sha256Hex(accessKey);
    const dup = this.ctx.storage.sql
      .exec("SELECT id FROM users WHERE key_hash = ? LIMIT 1", keyHash)
      .toArray();
    if (dup.length > 0) {
      return { error: "Ya existe un usuario con esa misma clave" };
    }
    const now = Date.now();

    this.ctx.storage.sql.exec(
      "INSERT INTO users (id, label, role, key_hash, active, created_at, last_used_at) VALUES (?, ?, ?, ?, 1, ?, NULL)",
      id,
      label,
      role,
      keyHash,
      now,
    );

    return {
      user: {
        id,
        label,
        role,
        active: true,
        created_at: now,
        last_used_at: null,
      },
      access_key: accessKey,
    };
  }

  /** Actualiza estado activo (revocar/reactivar), rol o etiqueta de un usuario existente. */
  async updateUser(id, patch) {
    const existing = this.ctx.storage.sql
      .exec(
        "SELECT id, label, role, active, created_at, last_used_at FROM users WHERE id = ? LIMIT 1",
        id,
      )
      .toArray();
    if (existing.length === 0) {
      return null;
    }
    const cur = existing[0];
    const nextLabel =
      typeof patch?.label === "string" && patch.label.trim().length > 0
        ? patch.label.trim().slice(0, 64)
        : String(cur.label);
    const nextRole =
      typeof patch?.role === "string" && VALID_ROLES.has(patch.role.trim().toLowerCase())
        ? patch.role.trim().toLowerCase()
        : String(cur.role);
    const nextActive =
      typeof patch?.active === "boolean" ? (patch.active ? 1 : 0) : Number(cur.active);

    this.ctx.storage.sql.exec(
      "UPDATE users SET label = ?, role = ?, active = ? WHERE id = ?",
      nextLabel,
      nextRole,
      nextActive,
      id,
    );
    return {
      id: String(cur.id),
      label: nextLabel,
      role: nextRole,
      active: nextActive === 1,
      created_at: Number(cur.created_at) || 0,
      last_used_at: cur.last_used_at === null ? null : Number(cur.last_used_at),
    };
  }

  /** Elimina permanentemente una clave de usuario. */
  async deleteUser(id) {
    const existing = this.ctx.storage.sql
      .exec("SELECT id FROM users WHERE id = ? LIMIT 1", id)
      .toArray();
    if (existing.length === 0) {
      return false;
    }
    this.ctx.storage.sql.exec("DELETE FROM users WHERE id = ?", id);
    return true;
  }
}

/** Resuelve la identidad del solicitante a partir del header `X-RandyDesk-Access-Key`. */
async function resolveAccessIdentity(request, env, options = {}) {
  const bypassCache = Boolean(options.bypassCache);
  const rawKey = (request.headers.get("X-RandyDesk-Access-Key") || "").trim();
  const policy = await getCachedPolicy(env, bypassCache);

  if (!rawKey) {
    return {
      authenticated: false,
      revoked: false,
      role: null,
      label: null,
      is_master: false,
      policy,
    };
  }

  const masterSecret = typeof env.SENIOR_MASTER_KEY === "string" ? env.SENIOR_MASTER_KEY.trim() : "";
  if (masterSecret.length > 0) {
    const [inHash, masterHash] = await Promise.all([sha256Hex(rawKey), sha256Hex(masterSecret)]);
    if (constantTimeEqual(inHash, masterHash)) {
      return {
        authenticated: true,
        revoked: false,
        role: "senior",
        label: "Senior Principal",
        is_master: true,
        policy,
      };
    }
  }

  const keyHash = await sha256Hex(rawKey);
  const now = Date.now();
  if (!bypassCache) {
    const cached = keyVerdictCache.get(keyHash);
    if (cached && cached.expiresAt > now) {
      return {
        authenticated: cached.verdict.authenticated,
        revoked: cached.verdict.revoked,
        role: cached.verdict.role,
        label: cached.verdict.label,
        is_master: false,
        policy,
      };
    }
  }

  const verdict = await env.ACCESS_DO.getByName("global").verifyKeyHash(keyHash);
  if (keyVerdictCache.size >= MAX_KEY_CACHE_ENTRIES) {
    for (const [k, v] of keyVerdictCache) {
      if (v.expiresAt <= now) {
        keyVerdictCache.delete(k);
      }
    }
    if (keyVerdictCache.size >= MAX_KEY_CACHE_ENTRIES) {
      keyVerdictCache.clear();
    }
  }
  keyVerdictCache.set(keyHash, { verdict, expiresAt: now + KEY_CACHE_TTL_MS });

  return {
    authenticated: verdict.authenticated,
    revoked: verdict.revoked,
    role: verdict.role,
    label: verdict.label,
    is_master: false,
    policy,
  };
}

/**
 * Durable Object por `host_id`: valida propiedad del ID por token SHA-256 (TOFU en SQLite),
 * mantiene el canal `/ws/host/<id>` en hibernación y reenvía señales `PAIR:<session_id>`.
 */
export class HostRegistryDO extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("PING", "PONG"));
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(
        "CREATE TABLE IF NOT EXISTS host_meta (key TEXT PRIMARY KEY, val TEXT NOT NULL)",
      );
    });
  }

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

  async isOnline() {
    const sockets = this.ctx.getWebSockets("host");
    return sockets.some((ws) => ws.readyState === WS_OPEN);
  }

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

  async webSocketMessage() {}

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
 * y reenvía frames binarios/texto cifrados E2E (X25519 + ChaCha20).
 */
export class BridgeSessionDO extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("PING", "PONG"));
  }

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

/** Atiende las rutas administrativas `/api/admin/*` exclusivas para el rol `senior`. */
async function handleAdminRoutes(request, url, env, clientIp) {
  if (!checkRateLimit("admin", clientIp)) {
    return Response.json(
      { error: "Demasiadas peticiones administrativas" },
      { status: 429, headers: { "Retry-After": "60" } },
    );
  }

  const identity = await resolveAccessIdentity(request, env, { bypassCache: true });
  if (!identity.authenticated || identity.role !== "senior") {
    return Response.json(
      { error: "Solo un usuario con rol Senior puede administrar accesos" },
      { status: 403 },
    );
  }

  const accessStub = env.ACCESS_DO.getByName("global");

  if (url.pathname === "/api/admin/users" && request.method === "GET") {
    const [users, policy] = await Promise.all([accessStub.listUsers(), accessStub.getPolicy()]);
    return Response.json({ users, policy }, { headers: { "Cache-Control": "no-store" } });
  }

  if (url.pathname === "/api/admin/users" && request.method === "POST") {
    let body = {};
    try {
      body = await request.json();
    } catch {
      return Response.json({ error: "JSON inválido" }, { status: 400 });
    }
    const created = await accessStub.createUser(body?.label, body?.role, body?.custom_key);
    if (created.error) {
      return Response.json({ error: created.error }, { status: 400 });
    }
    invalidateAccessCaches();
    return Response.json(created, { status: 201, headers: { "Cache-Control": "no-store" } });
  }

  if (url.pathname.startsWith("/api/admin/users/")) {
    const userId = url.pathname.slice("/api/admin/users/".length).replace(/^\/+|\/+$/g, "");
    if (!SAFE_ID_RE.test(userId)) {
      return Response.json({ error: "ID de usuario inválido" }, { status: 400 });
    }
    if (request.method === "PATCH") {
      let body = {};
      try {
        body = await request.json();
      } catch {
        return Response.json({ error: "JSON inválido" }, { status: 400 });
      }
      const updated = await accessStub.updateUser(userId, body);
      if (!updated) {
        return Response.json({ error: "Usuario no encontrado" }, { status: 404 });
      }
      invalidateAccessCaches();
      return Response.json({ user: updated }, { headers: { "Cache-Control": "no-store" } });
    }
    if (request.method === "DELETE") {
      const deleted = await accessStub.deleteUser(userId);
      if (!deleted) {
        return Response.json({ error: "Usuario no encontrado" }, { status: 404 });
      }
      invalidateAccessCaches();
      return Response.json({ deleted: true }, { headers: { "Cache-Control": "no-store" } });
    }
    return Response.json({ error: "Método no permitido" }, { status: 405 });
  }

  if (url.pathname === "/api/admin/policy" && request.method === "POST") {
    let body = {};
    try {
      body = await request.json();
    } catch {
      return Response.json({ error: "JSON inválido" }, { status: 400 });
    }
    const policy = await accessStub.setPolicy(body);
    invalidateAccessCaches();
    return Response.json({ policy }, { headers: { "Cache-Control": "no-store" } });
  }

  return Response.json({ error: "Ruta administrativa no encontrada" }, { status: 404 });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const clientIp = request.headers.get("CF-Connecting-IP") || "unknown";
    const isWs = request.headers.get("Upgrade")?.toLowerCase() === "websocket";

    if (!isWs && url.pathname.startsWith("/api/admin/")) {
      return handleAdminRoutes(request, url, env, clientIp);
    }

    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method Not Allowed", { status: 405 });
    }

    if (!isWs) {
      if (url.pathname === "/api/me" || url.pathname === "/api/me/") {
        if (!checkRateLimit("me", clientIp)) {
          return Response.json(
            { error: "Demasiadas peticiones" },
            { status: 429, headers: { "Retry-After": "60" } },
          );
        }
        const identity = await resolveAccessIdentity(request, env, { bypassCache: true });
        const canControl =
          !identity.policy.require_client_auth ||
          (identity.authenticated &&
            (identity.role === "senior" || identity.role === "junior"));
        return Response.json(
          {
            authenticated: identity.authenticated,
            revoked: identity.revoked,
            role: identity.role,
            label: identity.label,
            can_control: canControl,
            is_senior: identity.authenticated && identity.role === "senior",
            require_client_auth: identity.policy.require_client_auth,
            require_host_auth: identity.policy.require_host_auth,
          },
          { headers: { "Cache-Control": "no-store" } },
        );
      }

      if (url.pathname === "/api/status" || url.pathname === "/api/status/") {
        if (!checkRateLimit("status", clientIp)) {
          return new Response("Too Many Requests", {
            status: 429,
            headers: { "Retry-After": "60" },
          });
        }
        const identity = await resolveAccessIdentity(request, env);
        if (identity.policy.require_client_auth && !identity.authenticated) {
          return Response.json(
            { online: [] },
            { headers: { "Cache-Control": "no-store" } },
          );
        }
        const ids = parseStatusIds(url.searchParams.get("ids") || "");
        const checks = await Promise.all(
          ids.map(async (id) => {
            const online = await getHostStub(env, id, null).isOnline();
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
      const identity = await resolveAccessIdentity(request, env);
      if (identity.policy.require_host_auth && !identity.authenticated) {
        return new Response("Host access key required", { status: 403 });
      }
      const hostId = url.pathname.slice("/ws/host/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(hostId)) {
        return new Response("Invalid host ID", { status: 400 });
      }
      const locationHint = pickLocationHint(request);
      return getHostStub(env, hostId, locationHint).fetch(request);
    }

    if (url.pathname.startsWith("/ws/client/")) {
      if (!checkRateLimit("client", clientIp)) {
        return new Response("Too Many Requests", {
          status: 429,
          headers: { "Retry-After": "60" },
        });
      }
      const identity = await resolveAccessIdentity(request, env);
      if (identity.policy.require_client_auth) {
        if (identity.revoked) {
          return rejectWebSocketWithError(
            "Tu clave de acceso fue revocada por un Senior. Solicita una nueva clave.",
          );
        }
        if (
          !identity.authenticated ||
          (identity.role !== "senior" && identity.role !== "junior")
        ) {
          return rejectWebSocketWithError(
            "Acceso denegado: necesitas una clave Senior o Junior activa para controlar equipos.",
          );
        }
      }
      const targetId = url.pathname.slice("/ws/client/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(targetId)) {
        return new Response("Invalid target ID", { status: 400 });
      }
      const sessionId = randomHex(16);
      const locationHint = pickLocationHint(request);
      const internalUrl = `https://bridge.internal/client?target=${encodeURIComponent(targetId)}&session=${sessionId}`;
      return getBridgeStub(env, sessionId, locationHint).fetch(new Request(internalUrl, request));
    }

    if (url.pathname.startsWith("/ws/bridge/")) {
      const sessionId = url.pathname.slice("/ws/bridge/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(sessionId)) {
        return new Response("Invalid session ID", { status: 400 });
      }
      return getBridgeStub(env, sessionId, null).fetch(
        new Request("https://bridge.internal/bridge", request),
      );
    }

    return new Response("Not Found", { status: 404 });
  },
};
