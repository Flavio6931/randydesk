# Estado Actual — RandyDesk

- **Proyecto:** RandyDesk (escritorio remoto en Rust + Tauri v2 para Windows, inspirado en RustDesk)
- **Versión actual:** `1.0.1`
- **Regla del proyecto:** Cada mejora incrementa la versión en `Cargo.toml` (`[workspace.package].version`) y publica un nuevo Release `vX.Y.Z` en GitHub con `RandyDesk.exe`.
- **Servidor Relay propio (Cloudflare Workers Free — \$0/GB ilimitado, 24/7):** `wss://randydesk-relay.copiaste2024.workers.dev` (preconfigurado por defecto en `RandyDesk.exe`; migración automática desde la URL vieja de Render; blindado contra secuestro de ID con gracia offline de 15 min, protección de cuota y control de acceso por roles `senior` / `junior` en `AccessControlDO` con claves personalizadas opcionales)
- **GitHub vinculado:** cuenta `Flavio6931` (`Flavio Morales <copiaste2024@gmail.com>`)
- **Repositorio:** https://github.com/Flavio6931/randydesk
- **Último Release:** `v1.0.1` — https://github.com/Flavio6931/randydesk/releases/tag/v1.0.1
- **Descarga directa (`RandyDesk.exe`):** https://github.com/Flavio6931/randydesk/releases/download/v1.0.1/RandyDesk.exe
- **Diseño Figma (`Obsidian Craft 2.0`):** https://www.figma.com/design/8cPEueVwbe7tsD2wJ5Gq6G?node-id=29-2
- **Bóveda Obsidian:** `RandyDesk Vault` (`C:\Users\Flavio\Documents\RandyDesk Vault`)

## Tareas Pendientes
- [ ] Probar en vivo `RandyDesk v1.0.1` (ventana *frameless* Tauri v2 + React/Tailwind Obsidian Craft 2.0, pestañas multi-sesión, streaming binario `<canvas>`, Roles Senior/Junior, Servicio `SYSTEM`, actualizador obligatorio y gestor de archivos).
- [ ] *(Opcional)* Añadir barra de progreso en vivo de subidas/descargas de archivos hacia el frontend y guardado de miniatura en cierre anómalo.
- [ ] *(Opcional — auditoría puntos #1 y #4)* Blindar ECC/X25519 (`was_contributory()` + channel binding), endurecer ACLs de `ProgramData` y añadir firma/SHA-256 en `updater.rs`.
- [ ] *(Diferido por decisión del usuario)* Evaluar #10 (Modo Privacidad) y #11 (Chat / confirmación entrante).

## Ideas Futuras Guardadas (Alternativas \$0 para `randydesk-relay`)
1. **En tu propia casa (PC vieja, mini-PC o Raspberry Pi) — \$0:**
   - Ejecutar `randydesk-relay.exe` 24/7 + **DuckDNS** (dominio gratis) abriendo el puerto `21119` en el router, o con **Cloudflare Tunnel (`cloudflared`)** si hay CGNAT.
   - *Pros:* tráfico ilimitado y nunca se duerme.
   - *Contra:* depende de la luz e internet de casa.
2. **En Oracle Cloud *Always Free* (servidor Linux dedicado en la nube) — \$0:**
   - VM Linux permanente con IP pública fija y **10 TB/mes gratis** que nunca se duerme *(pide tarjeta solo para verificar identidad, cobra \$0)*.

## Últimas Tareas Completadas
- **Fix Frontend Incrustado en Tauri v2 (`v1.0.1`):** Activado `default = ["custom-protocol"]` (`tauri/custom-protocol`) en `crates/randydesk-tauri/Cargo.toml` para que `RandyDesk.exe` incruste `apps/randydesk-ui/dist` directamente en el binario en lugar de apuntar a `localhost:5173` (`18.95 MB`, verificado `index.html` + bundles JS/CSS embebidos).
- **Migración Completa a Tauri v2 + React/Tailwind (`v1.0.0`):** Creado backend nativo `crates/randydesk-tauri/` (`RandyDesk.exe` único, 38 comandos IPC, streaming binario de video RGBA 24B LE + RGBA vía `Channel<InvokeResponseBody>`, persistencia 100% retrocompatible en `%APPDATA%\RandyDesk\RandyDesk\config\`, Cloudflare `AccessControlDO`, actualizador obligatorio, audio WASAPI, archivos cifrados, bandeja + instancia única y flags CLI) y frontend **Obsidian Craft 2.0** en `apps/randydesk-ui/` (`React + TypeScript + Vite + Tailwind CSS + lucide-react`, 100% en español). Verificado con `npm run build`, `cargo clippy --workspace --all-targets -- -D warnings`, **80/80** tests y auditoría cero secretos.
- **Rediseño Obsidian Craft 2.0 (`v0.9.9`):** Diseñadas 4 pantallas en Figma (`05 · Obsidian Craft 2.0`) y portadas 1:1 a Rust (`egui`) manteniendo 1 solo `RandyDesk.exe` ligero: ventana *frameless* con barra superior propia (logo vectorial, pestañas integradas, pill de rol, drag/doble-clic, redimensionamiento en los 8 bordes y botones custom), navegación lateral integrada (**Equipos** · **Roles y Accesos** · **Ajustes**) con tarjeta fija **Este equipo**, Command Bar + toggle **Cuadrícula / Lista compacta**, **Panel Senior** a pantalla completa con campo **Clave personalizada (opcional)** (`custom_key`), columna **Último uso** (`last_used_at`) y switches de política, vista de **Ajustes** (Relay + Servicio `SYSTEM` + guía), y **Barra Flotante de Sesión 2.0**.
- **Sistema de Roles Senior / Junior (`v0.9.8`):** Añadido Durable Object SQLite `AccessControlDO` en Cloudflare Workers (`cloudflare-relay/src/worker.js` + `wrangler.jsonc`, migración `v2`) con secreto cifrado `SENIOR_MASTER_KEY`, endpoints `/api/me` y `/api/admin/*` (`users`, `policy`) y validación de cabecera `X-RandyDesk-Access-Key` en `/ws/client/` y `/api/status` (las PCs que solo reciben soporte `/ws/host/` siguen sin requerir clave por defecto).
- **Actualización Obligatoria en Vivo (`v0.9.7`):** Comprobación ultraligera `HEAD` a `github.com/.../releases/latest` (sin cuota de GitHub API ni consumo de Cloudflare) al abrir y cada 45 s en segundo plano (`updater.rs`); en cuanto existe una versión más nueva, detiene la recepción y muestra una pantalla bloqueante Obsidian Craft (`app.rs`) que impide avanzar hasta pulsar **Actualizar ahora**.
- **Fix de Token Persistente y Reinicio de Relay en Servicio SYSTEM (`v0.9.6`):** Corregido bloqueo `403` cuando `ProgramData` no era escribible por usuario normal (`load_or_create_host_claim_token` ahora usa fallback a `%APPDATA%` y nunca envía un token efímero no persistido), gracia offline de 15 min en Cloudflare `HostRegistryDO` (`owner_hash_v2` + `owner_seen_ms`), y reinicio automático del Servicio `SYSTEM` bajo demanda al guardar cambios de Relay (`set_relay_url` en `host_panel.rs`).
- **Instancia Única y Fallback de Puerto UDP (`v0.9.5`):** Añadido Mutex Win32 `Local\RandyDesk_SingleInstance_GUI_v1` + evento `Local\RandyDesk_RestoreEvent_v1` en `tray.rs`/`main.rs`, cierre de ventanas GUI antiguas durante `--apply-update` (`updater.rs`) y fallback automático a puerto UDP libre del SO si `21118` está ocupado (`service.rs`).
