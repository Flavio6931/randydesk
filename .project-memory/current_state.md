# Estado Actual — RandyDesk

- **Proyecto:** RandyDesk (escritorio remoto en Rust puro para Windows, inspirado en RustDesk)
- **Versión actual:** `0.9.8`
- **Regla del proyecto:** Cada mejora incrementa la versión en `Cargo.toml` (`[workspace.package].version`) y publica un nuevo Release `vX.Y.Z` en GitHub con `RandyDesk.exe`.
- **Servidor Relay propio (Cloudflare Workers Free — \$0/GB ilimitado, 24/7):** `wss://randydesk-relay.copiaste2024.workers.dev` (preconfigurado por defecto en `RandyDesk.exe`; migración automática desde la URL vieja de Render; blindado contra secuestro de ID con gracia offline de 15 min, protección de cuota y control de acceso por roles `senior` / `junior` en `AccessControlDO`)
- **GitHub vinculado:** cuenta `Flavio6931` (`Flavio Morales <copiaste2024@gmail.com>`)
- **Repositorio:** https://github.com/Flavio6931/randydesk
- **Último Release:** `v0.9.8` — https://github.com/Flavio6931/randydesk/releases/tag/v0.9.8
- **Descarga directa (`RandyDesk.exe`):** https://github.com/Flavio6931/randydesk/releases/download/v0.9.8/RandyDesk.exe
- **Diseño Figma (`Obsidian Craft`):** https://www.figma.com/design/8cPEueVwbe7tsD2wJ5Gq6G
- **Bóveda Obsidian:** `RandyDesk Vault` (`C:\Users\Flavio\Documents\RandyDesk Vault`)

## Tareas Pendientes
- [ ] Actualizar a `v0.9.8` en la PC de Flavio, pegar su clave `SENIOR_MASTER_KEY` en **Roles / Clave** y probar la creación/revocación de una clave `Junior`.
- [ ] *(Opcional — auditoría puntos #1 y #4)* Blindar ECC/X25519 (`was_contributory()` + channel binding), endurecer ACLs de `ProgramData` y añadir firma/SHA-256 en `updater.rs`.
- [ ] Portar opcionalmente el diseño **Obsidian Craft 2.0** desde Figma (`01..04`) al código `egui`.
- [ ] *(Diferido por decisión del usuario)* Evaluar #10 (Modo Privacidad) y #11 (Chat / confirmación entrante).

## Ideas Futuras Guardadas (Alternativas \$0 para `randydesk-relay`)
1. **En tu propia casa (PC vieja, mini-PC o Raspberry Pi) — \$0:**
   - Ejecutar `randydesk-relay.exe` 24/7 + **DuckDNS** (dominio gratis) abriendo el puerto `21119` en el router, o con **Cloudflare Tunnel (`cloudflared`)** si hay CGNAT.
   - *Pros:* tráfico ilimitado y nunca se duerme.
   - *Contra:* depende de la luz e internet de casa.
2. **En Oracle Cloud *Always Free* (servidor Linux dedicado en la nube) — \$0:**
   - VM Linux permanente con IP pública fija y **10 TB/mes gratis** que nunca se duerme *(pide tarjeta solo para verificar identidad, cobra \$0)*.

## Últimas Tareas Completadas
- **Sistema de Roles Senior / Junior (`v0.9.8`):** Añadido Durable Object SQLite `AccessControlDO` en Cloudflare Workers (`cloudflare-relay/src/worker.js` + `wrangler.jsonc`, migración `v2`) con secreto cifrado `SENIOR_MASTER_KEY`, endpoints `/api/me` y `/api/admin/*` (`users`, `policy`) y validación de cabecera `X-RandyDesk-Access-Key` en `/ws/client/` y `/api/status` (las PCs que solo reciben soporte `/ws/host/` siguen sin requerir clave por defecto). En `RandyDesk.exe` (`access_panel.rs`, `app.rs`, `config.rs`, `net.rs`, `relay_client.rs`, `presence.rs`, `session_tab.rs`): persistencia local de `access_key`, badge interactivo de rol en el Lobby y modal unificado **Roles y acceso al servidor** con Panel Senior para crear, copiar, revocar, reactivar, cambiar rol y eliminar claves Junior/Senior en 1 clic. Verificado con 9/9 pruebas E2E en vivo contra Cloudflare y 69/69 tests Rust.
- **Actualización Obligatoria en Vivo (`v0.9.7`):** Comprobación ultraligera `HEAD` a `github.com/.../releases/latest` (sin cuota de GitHub API ni consumo de Cloudflare) al abrir y cada 45 s en segundo plano (`updater.rs`); en cuanto existe una versión más nueva, detiene la recepción y muestra una pantalla bloqueante Obsidian Craft (`app.rs`) que impide avanzar hasta pulsar **Actualizar ahora** (con reintento obligatorio si falla la descarga).
- **Fix de Token Persistente y Reinicio de Relay en Servicio SYSTEM (`v0.9.6`):** Corregido bloqueo `403` cuando `ProgramData` no era escribible por usuario normal (`load_or_create_host_claim_token` ahora usa fallback a `%APPDATA%` y nunca envía un token efímero no persistido), gracia offline de 15 min en Cloudflare `HostRegistryDO` (`owner_hash_v2` + `owner_seen_ms`), y reinicio automático del Servicio `SYSTEM` bajo demanda al guardar cambios de Relay (`set_relay_url` en `host_panel.rs`).
- **Instancia Única y Fallback de Puerto UDP (`v0.9.5`):** Añadido Mutex Win32 `Local\RandyDesk_SingleInstance_GUI_v1` + evento `Local\RandyDesk_RestoreEvent_v1` en `tray.rs`/`main.rs` (si se abre otra copia, restaura la ventana existente desde la bandeja y cierra en <5 ms, eliminando iconos duplicados), cierre de ventanas GUI antiguas durante `--apply-update` (`updater.rs`) y fallback automático a puerto UDP libre del SO si `21118` está ocupado (`service.rs`).
- **Hardening de Seguridad #2 y #3 (`v0.9.4`):** Anti-secuestro de `host_id` en Cloudflare `HostRegistryDO` (token persistente de 256 bits `host_claim_token.txt` -> `X-RandyDesk-Host-Token` -> `owner_hash` SHA-256 en SQLite, rechaza impostores con `403`), bloqueo de 3er oyente en `BridgeSessionDO` (`409`), rate-limit por IP + `MAX_STATUS_IDS = 24`; y en el Host (`session.rs` / `relay_agent.rs`): autenticación estricta antes de instanciar DXGI, `AuthRateLimiter` con backoff exponencial (`30s..300s`) y tope atómico `MAX_CONCURRENT_SESSIONS = 4`.
- **Relay en Cloudflare Workers Free (`v0.9.3`):** Reemplazado Render (suspendido por límite Hobby de 5 GB/mes) por un Cloudflare Worker (`cloudflare-relay/src/worker.js` + `wrangler.jsonc`) con Durable Objects SQLite (`HostRegistryDO` por host y `BridgeSessionDO` por sesión) + WebSocket Hibernation desplegado en `wss://randydesk-relay.copiaste2024.workers.dev` (ancho de banda \$0 ilimitado, 0s cold start, verificado con 10/10 pruebas E2E en vivo). Actualizado `DEFAULT_RELAY_URL` y añadida migración automática `migrate_legacy_relay_url` en `settings.json` y `service_config.json`.
