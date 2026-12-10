/**
 * Servidor Rendezvous + Relay WebSocket zero-knowledge de RandyDesk en Cloudflare Workers.
 * Seguridad y Roles:
 * - `AccessControlDO` (SQLite): gestiona 2 roles (`senior` y `junior`), sesiones revocables (`sessions`)
 *   y métricas diarias UTC (`usage_daily`), almacenando únicamente hashes SHA-256.
 *   - Sin clave: puede recibir soporte (`/ws/host/`), NO puede controlar otras PCs (`/ws/client/`).
 *   - `junior`: puede controlar máquinas mientras su clave esté activa (revocable en 1 clic).
 *   - `senior`: puede controlar máquinas + gestionar claves `junior`/`senior` vía `/api/admin/*`.
 *   - Las credenciales del Senior Principal (`SENIOR_USERNAME`, `SENIOR_PASSWORD` y `SENIOR_MASTER_KEY`
 *     legada) se guardan únicamente como secretos cifrados de Cloudflare.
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
const DAILY_WORKER_LIMIT = 100_000;
const DAILY_DO_LIMIT = 100_000;
const USAGE_FLUSH_REQ_THRESHOLD = 10;
const USAGE_FLUSH_INTERVAL_MS = 30_000;
const BRIDGE_USAGE_FLUSH_BYTES = 5 * 1024 * 1024;
const RATE_LIMITS = {
  status: 30,
  client: 20,
  host: 20,
  admin: 60,
  me: 30,
  login: 10,
};
const ipRateBuckets = new Map();
let policyCache = { value: null, expiresAt: 0 };
const keyVerdictCache = new Map();
let pendingUsage = {
  dayUtc: "",
  workerReqs: 0,
  doReqs: 0,
  sessions: 0,
  relayBytes: 0,
  lastFlushMs: 0,
};
let inFlightUsageFlush = null;

/** Devuelve la fecha UTC actual en formato `YYYY-MM-DD`. */
function currentUtcDay(nowMs = Date.now()) {
  return new Date(nowMs).toISOString().slice(0, 10);
}

/** Calcula los segundos restantes hasta el próximo reinicio diario `00:00:00 UTC`. */
function secondsUntilNextUtcMidnight(nowMs = Date.now()) {
  const d = new Date(nowMs);
  const nextMidnightMs = Date.UTC(
    d.getUTCFullYear(),
    d.getUTCMonth(),
    d.getUTCDate() + 1,
    0,
    0,
    0,
  );
  return Math.max(0, Math.ceil((nextMidnightMs - nowMs) / 1000));
}

/** Lee las credenciales del Senior Principal desde los secretos de entorno de Cloudflare. */
function getSeniorPrincipalConfig(env) {
  const username = typeof env?.SENIOR_USERNAME === "string" ? env.SENIOR_USERNAME.trim() : "";
  const password = typeof env?.SENIOR_PASSWORD === "string" ? env.SENIOR_PASSWORD.trim() : "";
  return {
    username,
    password,
    configured: username.length > 0 && password.length > 0,
  };
}

/** Calcula el hash de versión del Senior Principal para invalidar sesiones si rotan los secretos. */
async function computeMasterVersion(env) {
  const cfg = getSeniorPrincipalConfig(env);
  if (!cfg.configured) {
    return "";
  }
  return sha256Hex(`master:${cfg.username.toLowerCase()}:${cfg.password}`);
}

/** Calcula el tamaño en bytes de un mensaje WebSocket binario o de texto. */
function messageByteLength(message) {
  if (typeof message === "string") {
    return new TextEncoder().encode(message).byteLength;
  }
  if (message && typeof message.byteLength === "number") {
    return message.byteLength;
  }
  return 0;
}

/** Vacía el búfer de métricas del isolate hacia `AccessControlDO` (en segundo plano o forzado). */
async function flushPendingUsage(env, ctx, options = {}) {
  const force = Boolean(options.force);
  const awaitFlush = Boolean(options.awaitFlush);
  const now = Date.now();
  const hasPending =
    pendingUsage.workerReqs > 0 ||
    pendingUsage.doReqs > 0 ||
    pendingUsage.sessions > 0 ||
    pendingUsage.relayBytes > 0;
  if (!hasPending) {
    if (awaitFlush && inFlightUsageFlush) {
      await inFlightUsageFlush;
    }
    return;
  }
  if (
    !force &&
    pendingUsage.workerReqs < USAGE_FLUSH_REQ_THRESHOLD &&
    now - pendingUsage.lastFlushMs < USAGE_FLUSH_INTERVAL_MS
  ) {
    return;
  }

  const day = pendingUsage.dayUtc || currentUtcDay(now);
  const delta = {
    workerReqs: pendingUsage.workerReqs,
    doReqs: pendingUsage.doReqs + 1,
    sessions: pendingUsage.sessions,
    relayBytes: pendingUsage.relayBytes,
  };
  pendingUsage = {
    dayUtc: currentUtcDay(now),
    workerReqs: 0,
    doReqs: 0,
    sessions: 0,
    relayBytes: 0,
    lastFlushMs: now,
  };

  const prev = inFlightUsageFlush;
  const task = (async () => {
    if (prev) {
      await prev;
    }
    await env.ACCESS_DO.getByName("global").addUsage(day, delta);
  })()
    .catch(() => {
      // No degradar el tráfico si falla la telemetría de uso.
    })
    .finally(() => {
      if (inFlightUsageFlush === task) {
        inFlightUsageFlush = null;
      }
    });
  inFlightUsageFlush = task;
  if (awaitFlush) {
    await task;
  } else if (ctx && typeof ctx.waitUntil === "function") {
    ctx.waitUntil(task);
  }
}

/** Acumula peticiones del Worker/DO en el búfer del isolate y dispara flush al superar umbrales. */
function recordUsage(env, ctx, workerDelta = 0, doDelta = 0) {
  const now = Date.now();
  const today = currentUtcDay(now);
  if (pendingUsage.dayUtc && pendingUsage.dayUtc !== today) {
    void flushPendingUsage(env, ctx, { force: true, awaitFlush: false });
  }
  if (!pendingUsage.dayUtc) {
    pendingUsage.dayUtc = today;
  }
  pendingUsage.workerReqs += workerDelta;
  pendingUsage.doReqs += doDelta;

  if (
    pendingUsage.workerReqs >= USAGE_FLUSH_REQ_THRESHOLD ||
    now - pendingUsage.lastFlushMs >= USAGE_FLUSH_INTERVAL_MS
  ) {
    void flushPendingUsage(env, ctx, { force: false, awaitFlush: false });
  }
}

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
  pendingUsage.doReqs += 1;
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
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS sessions (
          token_hash TEXT PRIMARY KEY,
          user_id TEXT NOT NULL,
          created_at INTEGER NOT NULL
        )
      `);
      this.ctx.storage.sql.exec(`
        CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions (user_id)
      `);
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS usage_daily (
          day_utc TEXT PRIMARY KEY,
          worker_requests INTEGER NOT NULL DEFAULT 0,
          do_requests INTEGER NOT NULL DEFAULT 0,
          sessions_opened INTEGER NOT NULL DEFAULT 0,
          relay_bytes INTEGER NOT NULL DEFAULT 0,
          updated_at INTEGER NOT NULL
        )
      `);
    });
  }

  /** Devuelve el último timestamp de uso registrado para el Senior Principal (o `null`). */
  async getMasterLastUsedAt() {
    const rows = this.ctx.storage.sql
      .exec("SELECT val FROM policy WHERE key = 'master_last_used_at' LIMIT 1")
      .toArray();
    if (rows.length === 0) {
      return null;
    }
    const parsed = Number(rows[0].val);
    return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
  }

  /** Registra una sesión revocable por hash SHA-256 y devuelve la política actual. */
  async createSession(tokenHash, userId) {
    const now = Date.now();
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO sessions (token_hash, user_id, created_at) VALUES (?, ?, ?)",
      tokenHash,
      userId,
      now,
    );
    if (typeof userId === "string" && userId.startsWith("master_senior:")) {
      this.ctx.storage.sql.exec(
        "INSERT OR REPLACE INTO policy (key, val) VALUES ('master_last_used_at', ?)",
        String(now),
      );
    }
    return this.getPolicy();
  }

  /** Elimina una sesión revocable específica por su hash SHA-256. */
  async deleteSession(tokenHash) {
    this.ctx.storage.sql.exec("DELETE FROM sessions WHERE token_hash = ?", tokenHash);
    return true;
  }

  /** Autentica a un usuario registrado por nombre y hash SHA-256 de su clave, emitiendo token revocable. */
  async loginUser(username, passwordHash) {
    const rows = this.ctx.storage.sql
      .exec(
        "SELECT id, label, role, active FROM users WHERE LOWER(TRIM(label)) = LOWER(TRIM(?)) AND key_hash = ? LIMIT 1",
        username,
        passwordHash,
      )
      .toArray();
    if (rows.length === 0) {
      return { status: "invalid" };
    }
    const row = rows[0];
    if (Number(row.active) === 0) {
      return { status: "revoked" };
    }
    const now = Date.now();
    const userId = String(row.id);
    this.ctx.storage.sql.exec("UPDATE users SET last_used_at = ? WHERE id = ?", now, userId);

    const token = `rd_sess_${randomHex(24)}`;
    const tokenHash = await sha256Hex(token);
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO sessions (token_hash, user_id, created_at) VALUES (?, ?, ?)",
      tokenHash,
      userId,
      now,
    );
    const policy = await this.getPolicy();
    return {
      status: "ok",
      token,
      user: {
        id: userId,
        label: String(row.label),
        role: String(row.role),
      },
      policy,
    };
  }

  /** Acumula métricas diarias UTC de uso del servidor en la tabla `usage_daily`. */
  async addUsage(dayUtc, delta) {
    const day =
      typeof dayUtc === "string" && /^\d{4}-\d{2}-\d{2}$/.test(dayUtc)
        ? dayUtc
        : currentUtcDay();
    const wReqs = Math.max(0, Math.trunc(Number(delta?.workerReqs) || 0));
    const dReqs = Math.max(0, Math.trunc(Number(delta?.doReqs) || 0));
    const sess = Math.max(0, Math.trunc(Number(delta?.sessions) || 0));
    const bytes = Math.max(0, Math.trunc(Number(delta?.relayBytes) || 0));
    if (wReqs === 0 && dReqs === 0 && sess === 0 && bytes === 0) {
      return;
    }
    const now = Date.now();
    this.ctx.storage.sql.exec(
      `INSERT INTO usage_daily (day_utc, worker_requests, do_requests, sessions_opened, relay_bytes, updated_at)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(day_utc) DO UPDATE SET
         worker_requests = worker_requests + excluded.worker_requests,
         do_requests = do_requests + excluded.do_requests,
         sessions_opened = sessions_opened + excluded.sessions_opened,
         relay_bytes = relay_bytes + excluded.relay_bytes,
         updated_at = excluded.updated_at`,
      day,
      wReqs,
      dReqs,
      sess,
      bytes,
      now,
    );
  }

  /** Devuelve las métricas diarias UTC acumuladas y el conteo total de usuarios activos. */
  async getUsage(dayUtc, hasSeniorPrincipal = false) {
    const day =
      typeof dayUtc === "string" && /^\d{4}-\d{2}-\d{2}$/.test(dayUtc)
        ? dayUtc
        : currentUtcDay();
    const rows = this.ctx.storage.sql
      .exec(
        "SELECT worker_requests, do_requests, sessions_opened, relay_bytes FROM usage_daily WHERE day_utc = ? LIMIT 1",
        day,
      )
      .toArray();
    const activeRows = this.ctx.storage.sql
      .exec("SELECT COUNT(*) AS cnt FROM users WHERE active = 1")
      .toArray();
    const row = rows[0] || {};
    const dbActive = Number(activeRows[0]?.cnt) || 0;
    const workerUsed = Math.max(0, Number(row.worker_requests) || 0);
    const doUsed = Math.max(0, Number(row.do_requests) || 0);
    const sessionsToday = Math.max(0, Number(row.sessions_opened) || 0);
    const relayBytesToday = Math.max(0, Number(row.relay_bytes) || 0);
    return {
      day_utc: day,
      resets_in_secs: secondsUntilNextUtcMidnight(),
      worker_requests_used: workerUsed,
      worker_requests_limit: DAILY_WORKER_LIMIT,
      worker_requests_remaining: Math.max(0, DAILY_WORKER_LIMIT - workerUsed),
      do_requests_used: doUsed,
      do_requests_limit: DAILY_DO_LIMIT,
      do_requests_remaining: Math.max(0, DAILY_DO_LIMIT - doUsed),
      sessions_today: sessionsToday,
      relay_bytes_today: relayBytesToday,
      active_users: dbActive + (hasSeniorPrincipal ? 1 : 0),
      bandwidth_unlimited: true,
    };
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

  /** Verifica un `keyHash` SHA-256 contra claves directas (`users`) y sesiones revocables (`sessions`). */
  async verifyKeyHash(keyHash, masterVer = "", masterLabel = "") {
    const rows = this.ctx.storage.sql
      .exec(
        "SELECT id, label, role, active FROM users WHERE key_hash = ? LIMIT 1",
        keyHash,
      )
      .toArray();
    if (rows.length > 0) {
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

    const sessRows = this.ctx.storage.sql
      .exec("SELECT user_id FROM sessions WHERE token_hash = ? LIMIT 1", keyHash)
      .toArray();
    if (sessRows.length === 0) {
      return { authenticated: false, revoked: false, role: null, label: null, user_id: null };
    }

    const sessUserId = String(sessRows[0].user_id);
    if (sessUserId.startsWith("master_senior:")) {
      const expected =
        typeof masterVer === "string" && masterVer.length > 0 ? `master_senior:${masterVer}` : "";
      if (!expected || !constantTimeEqual(sessUserId, expected)) {
        this.ctx.storage.sql.exec("DELETE FROM sessions WHERE token_hash = ?", keyHash);
        return { authenticated: false, revoked: false, role: null, label: null, user_id: null };
      }
      this.ctx.storage.sql.exec(
        "INSERT OR REPLACE INTO policy (key, val) VALUES ('master_last_used_at', ?)",
        String(Date.now()),
      );
      return {
        authenticated: true,
        revoked: false,
        role: "senior",
        label:
          typeof masterLabel === "string" && masterLabel.trim().length > 0
            ? masterLabel.trim()
            : "Senior Principal",
        user_id: "master_senior",
      };
    }

    const userRows = this.ctx.storage.sql
      .exec("SELECT id, label, role, active FROM users WHERE id = ? LIMIT 1", sessUserId)
      .toArray();
    if (userRows.length === 0) {
      this.ctx.storage.sql.exec("DELETE FROM sessions WHERE token_hash = ?", keyHash);
      return { authenticated: false, revoked: false, role: null, label: null, user_id: null };
    }

    const userRow = userRows[0];
    if (Number(userRow.active) === 0) {
      return {
        authenticated: false,
        revoked: true,
        role: null,
        label: String(userRow.label),
        user_id: String(userRow.id),
      };
    }

    this.ctx.storage.sql.exec(
      "UPDATE users SET last_used_at = ? WHERE id = ?",
      Date.now(),
      String(userRow.id),
    );
    return {
      authenticated: true,
      revoked: false,
      role: String(userRow.role),
      label: String(userRow.label),
      user_id: String(userRow.id),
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
      protected: false,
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
        protected: false,
        created_at: now,
        last_used_at: null,
      },
      access_key: accessKey,
    };
  }

  /** Actualiza estado activo (revocar/reactivar), rol o etiqueta de un usuario existente. */
  async updateUser(id, patch) {
    if (id === "master_senior") {
      return null;
    }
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
    // Conservamos `sessions` al revocar (`active = 0`): `verifyKeyHash` bloquea al instante con
    // `revoked: true` y, al reactivar (`active = 1`), el operador recupera su sesión sin nueva clave.
    return {
      id: String(cur.id),
      label: nextLabel,
      role: nextRole,
      active: nextActive === 1,
      protected: false,
      created_at: Number(cur.created_at) || 0,
      last_used_at: cur.last_used_at === null ? null : Number(cur.last_used_at),
    };
  }

  /** Elimina permanentemente una clave de usuario y revoca todas sus sesiones activas. */
  async deleteUser(id) {
    if (id === "master_senior") {
      return false;
    }
    const existing = this.ctx.storage.sql
      .exec("SELECT id FROM users WHERE id = ? LIMIT 1", id)
      .toArray();
    if (existing.length === 0) {
      return false;
    }
    this.ctx.storage.sql.exec("DELETE FROM sessions WHERE user_id = ?", id);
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

  const principal = getSeniorPrincipalConfig(env);
  const masterSecret = typeof env.SENIOR_MASTER_KEY === "string" ? env.SENIOR_MASTER_KEY.trim() : "";
  if (masterSecret.length > 0) {
    const [inHash, masterHash] = await Promise.all([sha256Hex(rawKey), sha256Hex(masterSecret)]);
    if (constantTimeEqual(inHash, masterHash)) {
      return {
        authenticated: true,
        revoked: false,
        role: "senior",
        label: principal.username || "Senior Principal",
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
        is_master: cached.verdict.user_id === "master_senior",
        policy,
      };
    }
  }

  const masterVer = await computeMasterVersion(env);
  pendingUsage.doReqs += 1;
  const verdict = await env.ACCESS_DO.getByName("global").verifyKeyHash(
    keyHash,
    masterVer,
    principal.username,
  );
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
    is_master: verdict.user_id === "master_senior",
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
    this.sessionBytes = 0;
    this.sessionMsgs = 0;
    this.sessionCounted = false;
    this.sessionBridged = false;
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("PING", "PONG"));
  }

  /** Envía el tráfico y mensajes acumulados del puente hacia `AccessControlDO.addUsage`. */
  async flushBridgeUsage(isClosing = false) {
    const bytes = this.sessionBytes;
    const msgs = this.sessionMsgs;
    const countSession = !this.sessionCounted && (this.sessionBridged || msgs > 0);
    if (bytes === 0 && msgs === 0 && !countSession) {
      return;
    }
    this.sessionBytes = 0;
    this.sessionMsgs = 0;
    if (countSession) {
      this.sessionCounted = true;
    }
    const doReqs =
      msgs > 0 ? Math.max(1, Math.ceil(msgs / 20)) : isClosing && countSession ? 1 : 0;
    try {
      await this.env.ACCESS_DO.getByName("global").addUsage(currentUtcDay(), {
        workerReqs: 0,
        doReqs,
        sessions: countSession ? 1 : 0,
        relayBytes: bytes,
      });
    } catch {
      // No interrumpir la sesión Relay si falla el registro de métricas.
    }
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
      this.sessionBridged = true;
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

    this.sessionMsgs += 1;
    this.sessionBytes += messageByteLength(message);
    if (this.sessionBytes >= BRIDGE_USAGE_FLUSH_BYTES) {
      const flushTask = this.flushBridgeUsage(false);
      if (typeof this.ctx.waitUntil === "function") {
        this.ctx.waitUntil(flushTask);
      } else {
        void flushTask;
      }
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
    await this.flushBridgeUsage(true);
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

/** Atiende `POST /api/login` con usuario + contraseña y emite una sesión revocable `rd_sess_*`. */
async function handleLogin(request, env, clientIp) {
  if (!checkRateLimit("login", clientIp)) {
    return Response.json(
      { error: "Demasiados intentos de inicio de sesión. Espera un minuto." },
      { status: 429, headers: { "Retry-After": "60", "Cache-Control": "no-store" } },
    );
  }

  let body = {};
  try {
    body = await request.json();
  } catch {
    return Response.json(
      { error: "JSON inválido" },
      { status: 400, headers: { "Cache-Control": "no-store" } },
    );
  }

  const username = typeof body?.username === "string" ? body.username.trim() : "";
  const password = typeof body?.password === "string" ? body.password.trim() : "";
  if (!username || !password) {
    return Response.json(
      { error: "Debes ingresar usuario y contraseña." },
      { status: 400, headers: { "Cache-Control": "no-store" } },
    );
  }

  const accessStub = env.ACCESS_DO.getByName("global");
  const principal = getSeniorPrincipalConfig(env);
  if (principal.configured) {
    const [inUserHash, seniorUserHash, inPassHash, seniorPassHash] = await Promise.all([
      sha256Hex(username.toLowerCase()),
      sha256Hex(principal.username.toLowerCase()),
      sha256Hex(password),
      sha256Hex(principal.password),
    ]);
    const userMatches = constantTimeEqual(inUserHash, seniorUserHash);
    const passMatches = constantTimeEqual(inPassHash, seniorPassHash);
    if (userMatches && passMatches) {
      const masterVer = await computeMasterVersion(env);
      const token = `rd_sess_${randomHex(24)}`;
      const tokenHash = await sha256Hex(token);
      pendingUsage.doReqs += 1;
      const policy = await accessStub.createSession(tokenHash, `master_senior:${masterVer}`);
      return Response.json(
        {
          token,
          identity: {
            authenticated: true,
            revoked: false,
            role: "senior",
            label: principal.username,
            can_control: true,
            is_senior: true,
            require_client_auth: policy.require_client_auth,
            require_host_auth: policy.require_host_auth,
          },
        },
        { status: 200, headers: { "Cache-Control": "no-store" } },
      );
    }
  }

  const passHash = await sha256Hex(password);
  pendingUsage.doReqs += 1;
  const loginResult = await accessStub.loginUser(username, passHash);
  if (loginResult.status === "revoked") {
    return Response.json(
      { error: "Tu cuenta fue revocada por un Senior." },
      { status: 403, headers: { "Cache-Control": "no-store" } },
    );
  }
  if (loginResult.status === "ok") {
    const role = loginResult.user.role;
    return Response.json(
      {
        token: loginResult.token,
        identity: {
          authenticated: true,
          revoked: false,
          role,
          label: loginResult.user.label,
          can_control:
            !loginResult.policy.require_client_auth || role === "senior" || role === "junior",
          is_senior: role === "senior",
          require_client_auth: loginResult.policy.require_client_auth,
          require_host_auth: loginResult.policy.require_host_auth,
        },
      },
      { status: 200, headers: { "Cache-Control": "no-store" } },
    );
  }

  return Response.json(
    { error: "Usuario o contraseña incorrectos" },
    { status: 401, headers: { "Cache-Control": "no-store" } },
  );
}

/** Atiende `POST /api/logout`, revocando el token de sesión enviado en `X-RandyDesk-Access-Key`. */
async function handleLogout(request, env, clientIp) {
  if (!checkRateLimit("me", clientIp)) {
    return Response.json(
      { error: "Demasiadas peticiones" },
      { status: 429, headers: { "Retry-After": "60", "Cache-Control": "no-store" } },
    );
  }
  const rawKey = (request.headers.get("X-RandyDesk-Access-Key") || "").trim();
  if (rawKey.length > 0) {
    const tokenHash = await sha256Hex(rawKey);
    pendingUsage.doReqs += 1;
    await env.ACCESS_DO.getByName("global").deleteSession(tokenHash);
    invalidateAccessCaches();
  }
  return Response.json({ ok: true }, { headers: { "Cache-Control": "no-store" } });
}

/** Atiende las rutas administrativas `/api/admin/*` exclusivas para el rol `senior`. */
async function handleAdminRoutes(request, url, env, ctx, clientIp) {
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

  if (
    (url.pathname === "/api/admin/usage" || url.pathname === "/api/admin/usage/") &&
    request.method === "GET"
  ) {
    pendingUsage.doReqs += 1;
    await flushPendingUsage(env, ctx, { force: true, awaitFlush: true });
    const principal = getSeniorPrincipalConfig(env);
    const usage = await accessStub.getUsage(currentUtcDay(), principal.username.length > 0);
    return Response.json(usage, { headers: { "Cache-Control": "no-store" } });
  }

  if (
    (url.pathname === "/api/admin/users" || url.pathname === "/api/admin/users/") &&
    request.method === "GET"
  ) {
    const principal = getSeniorPrincipalConfig(env);
    pendingUsage.doReqs += principal.username.length > 0 ? 3 : 2;
    const [dbUsers, policy, masterLastUsedAt] = await Promise.all([
      accessStub.listUsers(),
      accessStub.getPolicy(),
      principal.username.length > 0 ? accessStub.getMasterLastUsedAt() : Promise.resolve(null),
    ]);
    const users =
      principal.username.length > 0
        ? [
            {
              id: "master_senior",
              label: principal.username,
              role: "senior",
              active: true,
              protected: true,
              created_at: 0,
              last_used_at: masterLastUsedAt,
            },
            ...dbUsers,
          ]
        : dbUsers;
    return Response.json({ users, policy }, { headers: { "Cache-Control": "no-store" } });
  }

  if (url.pathname === "/api/admin/users" && request.method === "POST") {
    let body = {};
    try {
      body = await request.json();
    } catch {
      return Response.json({ error: "JSON inválido" }, { status: 400 });
    }
    pendingUsage.doReqs += 1;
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
      if (userId === "master_senior") {
        return Response.json(
          {
            error:
              "La cuenta Senior Principal está protegida y no puede modificarse ni eliminarse.",
          },
          { status: 403, headers: { "Cache-Control": "no-store" } },
        );
      }
      let body = {};
      try {
        body = await request.json();
      } catch {
        return Response.json({ error: "JSON inválido" }, { status: 400 });
      }
      pendingUsage.doReqs += 1;
      const updated = await accessStub.updateUser(userId, body);
      if (!updated) {
        return Response.json({ error: "Usuario no encontrado" }, { status: 404 });
      }
      invalidateAccessCaches();
      return Response.json({ user: updated }, { headers: { "Cache-Control": "no-store" } });
    }
    if (request.method === "DELETE") {
      if (userId === "master_senior") {
        return Response.json(
          {
            error:
              "La cuenta Senior Principal está protegida y no puede modificarse ni eliminarse.",
          },
          { status: 403, headers: { "Cache-Control": "no-store" } },
        );
      }
      pendingUsage.doReqs += 1;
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
    pendingUsage.doReqs += 1;
    const policy = await accessStub.setPolicy(body);
    invalidateAccessCaches();
    return Response.json({ policy }, { headers: { "Cache-Control": "no-store" } });
  }

  return Response.json({ error: "Ruta administrativa no encontrada" }, { status: 404 });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const clientIp = request.headers.get("CF-Connecting-IP") || "unknown";
    const isWs = request.headers.get("Upgrade")?.toLowerCase() === "websocket";

    recordUsage(env, ctx, 1, 0);

    if (!isWs && (url.pathname === "/api/login" || url.pathname === "/api/login/")) {
      if (request.method !== "POST") {
        return new Response("Method Not Allowed", { status: 405 });
      }
      return handleLogin(request, env, clientIp);
    }

    if (!isWs && (url.pathname === "/api/logout" || url.pathname === "/api/logout/")) {
      if (request.method !== "POST") {
        return new Response("Method Not Allowed", { status: 405 });
      }
      return handleLogout(request, env, clientIp);
    }

    if (!isWs && url.pathname.startsWith("/api/admin/")) {
      return handleAdminRoutes(request, url, env, ctx, clientIp);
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
        pendingUsage.doReqs += ids.length;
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
      pendingUsage.doReqs += 1;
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
      const identity = await resolveAccessIdentity(request, env, { bypassCache: true });
      if (identity.policy.require_client_auth) {
        if (identity.revoked) {
          return rejectWebSocketWithError(
            "Tu acceso fue revocado temporalmente por un Senior. Espera a que lo reactive o solicita una nueva clave.",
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
      pendingUsage.doReqs += 2;
      const locationHint = pickLocationHint(request);
      const internalUrl = `https://bridge.internal/client?target=${encodeURIComponent(targetId)}&session=${sessionId}`;
      return getBridgeStub(env, sessionId, locationHint).fetch(new Request(internalUrl, request));
    }

    if (url.pathname.startsWith("/ws/bridge/")) {
      const sessionId = url.pathname.slice("/ws/bridge/".length).replace(/^\/+|\/+$/g, "");
      if (!SAFE_ID_RE.test(sessionId)) {
        return new Response("Invalid session ID", { status: 400 });
      }
      pendingUsage.doReqs += 1;
      return getBridgeStub(env, sessionId, null).fetch(
        new Request("https://bridge.internal/bridge", request),
      );
    }

    return new Response("Not Found", { status: 404 });
  },
};
