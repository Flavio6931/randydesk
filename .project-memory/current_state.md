# Estado Actual — RandyDesk

- **Proyecto:** RandyDesk (escritorio remoto en Rust puro para Windows, inspirado en RustDesk)
- **Versión actual:** `0.9.5`
- **Regla del proyecto:** Cada mejora incrementa la versión en `Cargo.toml` (`[workspace.package].version`) y publica un nuevo Release `vX.Y.Z` en GitHub con `RandyDesk.exe`.
- **Servidor Relay propio (Cloudflare Workers Free — \$0/GB ilimitado, 24/7):** `wss://randydesk-relay.copiaste2024.workers.dev` (preconfigurado por defecto en `RandyDesk.exe`; migración automática desde la URL vieja de Render; blindado contra secuestro de ID y abuso de cuota)
- **GitHub vinculado:** cuenta `Flavio6931` (`Flavio Morales <copiaste2024@gmail.com>`)
- **Repositorio:** https://github.com/Flavio6931/randydesk
- **Último Release:** `v0.9.5` — https://github.com/Flavio6931/randydesk/releases/tag/v0.9.5
- **Descarga directa (`RandyDesk.exe`):** https://github.com/Flavio6931/randydesk/releases/download/v0.9.5/RandyDesk.exe
- **Diseño Figma (`Obsidian Craft`):** https://www.figma.com/design/8cPEueVwbe7tsD2wJ5Gq6G
- **Bóveda Obsidian:** `RandyDesk Vault` (`C:\Users\Flavio\Documents\RandyDesk Vault`)

## Tareas Pendientes
- [ ] Actualizar a `v0.9.5` (`Buscar actualización → Actualizar a v0.9.5`) para instancia única sin iconos duplicados en bandeja y fallback automático de puerto UDP.
- [ ] Diseñar e implementar sistema de **roles / control de acceso** en el servidor Cloudflare Relay (para decidir quién puede usar el servicio).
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
- **Instancia Única y Fallback de Puerto UDP (`v0.9.5`):** Añadido Mutex Win32 `Local\RandyDesk_SingleInstance_GUI_v1` + evento `Local\RandyDesk_RestoreEvent_v1` en `tray.rs`/`main.rs` (si se abre otra copia, restaura la ventana existente desde la bandeja y cierra en <5 ms, eliminando iconos duplicados), cierre de ventanas GUI antiguas durante `--apply-update` (`updater.rs`) y fallback automático a puerto UDP libre del SO si `21118` está ocupado (`service.rs`).
- **Hardening de Seguridad #2 y #3 (`v0.9.4`):** Anti-secuestro de `host_id` en Cloudflare `HostRegistryDO` (token persistente de 256 bits `host_claim_token.txt` -> `X-RandyDesk-Host-Token` -> `owner_hash` SHA-256 en SQLite, rechaza impostores con `403`), bloqueo de 3er oyente en `BridgeSessionDO` (`409`), rate-limit por IP + `MAX_STATUS_IDS = 24`; y en el Host (`session.rs` / `relay_agent.rs`): autenticación estricta antes de instanciar DXGI, `AuthRateLimiter` con backoff exponencial (`30s..300s`) y tope atómico `MAX_CONCURRENT_SESSIONS = 4`.
- **Relay en Cloudflare Workers Free (`v0.9.3`):** Reemplazado Render (suspendido por límite Hobby de 5 GB/mes) por un Cloudflare Worker (`cloudflare-relay/src/worker.js` + `wrangler.jsonc`) con Durable Objects SQLite (`HostRegistryDO` por host y `BridgeSessionDO` por sesión) + WebSocket Hibernation desplegado en `wss://randydesk-relay.copiaste2024.workers.dev` (ancho de banda \$0 ilimitado, 0s cold start, verificado con 10/10 pruebas E2E en vivo). Actualizado `DEFAULT_RELAY_URL` y añadida migración automática `migrate_legacy_relay_url` en `settings.json` y `service_config.json`.
- **Servicio SYSTEM bajo demanda (`v0.9.2`):** `RandyDeskService` ahora se instala con `SERVICE_DEMAND_START` (Manual) y DACL SDDL de mínimo privilegio para `Interactive Users` (`IU`: solo iniciar/detener/consultar sin UAC); la GUI arranca el servicio automáticamente al abrirse y lo detiene limpiamente en ~250 ms al cerrarse (`win_service.rs`, `host_panel.rs`, `app.rs`), dejando **0 procesos en segundo plano** y detectando servicios antiguos en modo `Automático` para migrarlos con 1 clic.
- **Identidad y Pulido (`v0.9.1`):** Rediseño completo en Figma (**Obsidian Craft 2.0** con `00 · Brand & Logo`, `01..04`), nuevo logotipo vectorial **Portal R** incrustado como `.ico` multi-resolución en `RandyDesk.exe` (`build.rs`) + bandeja/ventana HiDPI (`tray.rs`), y eliminación de la tarjeta flotante de telemetría en sesión (`session_bar.rs` / `session_tab.rs`).
- **Fase 3 (`v0.9.0`):** P2P directo por Internet (STUN RFC 5389 + UDP hole punching coordinado con reutilización del mismo socket UDP en QUIC `"P2P directo"`), codificador H.264 GPU por Media Foundation MFT con fallback automático a OpenH264 (`h264_hw.rs`), multi-sesión simultánea por pestañas (`session_tab.rs`, barra superior con `Inicio` y aislamiento de hook/entrada), presencia Online/Offline (`GET /api/status?ids=...` + `PresenceTracker`) y miniaturas reales `272×152` en tarjetas (`cards.rs`, `config.rs`).
