# RandyDesk — Contexto del Proyecto

- **Tipo:** Aplicación de escritorio remoto para Windows en Rust + Tauri v2 (estilo RustDesk, sin límites de tiempo).
- **Versión actual:** `1.0.8` (regla del repo: cada mejora sube `[workspace.package].version` en `Cargo.toml` y publica Release `vX.Y.Z` en `Flavio6931/randydesk` con `RandyDesk.exe` y `RandyDesk.exe.sha256`).
- **Stack principal:** Rust 2021, Tauri v2 (`randydesk-tauri` + WebView2 + `tauri-plugin-dialog`) + React 18 / TypeScript / Vite / Tailwind CSS (`apps/randydesk-ui/`, estética **Obsidian Craft 2.0**), `quinn` (QUIC + TLS 1.3 TOFU + STUN/UDP hole punching), `tokio-tungstenite` + X25519/ChaCha20-Poly1305 (Relay E2E), `openh264` + Windows Media Foundation MFT (`h264_hw.rs`), IMA-ADPCM 4:1 WASAPI (`audio_codec.rs`), `jpeg-encoder`/`zune-jpeg`, `lz4_flex`, `windows 0.58` (DXGI/GDI, `SendInput`, `WH_KEYBOARD_LL`, SCM `LocalSystem`, `SendSAS`).

## Arquitectura por Crates
- `crates/randydesk-proto`: protocolo binario (`bincode` con límite 32 MiB), framing cancel-safe (`FramedReader` + `read_msg`/`write_msg`), auth SHA-256 HMAC, cifrado E2E X25519+ChaCha20, STUN RFC 5389 (`stun.rs`) e IMA-ADPCM (`PROTOCOL_VERSION = 5`, compatible desde `1`).
- `crates/randydesk-host`: agente anfitrión embebible y de servicio:
  - `capture.rs`: DXGI Desktop Duplication con drenaje y fallback GDI + seguimiento de escritorio activo (`Default`/`Winlogon`).
  - `encoder.rs`, `h264_codec.rs` & `h264_hw.rs`: tiles (JPEG/LZ4) y streaming H.264 GPU Media Foundation con fallback automático a OpenH264 CPU.
  - `audio.rs` & `files.rs`: captura WASAPI Loopback `48 kHz` estéreo y servidor seguro de transferencia de archivos (`128 KiB`, `.rdpart`).
  - `input.rs` & `power.rs`: hilo FIFO `SendInput` (`enigo` VK+scan) adjunto al Input Desktop activo, detección UIPI, `LockWorkStation`, `SendSAS`.
  - `win_service.rs`: servicio `RandyDeskService` (`NT AUTHORITY\SYSTEM`, `SERVICE_DEMAND_START` bajo demanda + DACL `IU` sin UAC al abrir/cerrar) en `C:\Program Files\RandyDesk\`, estado en `C:\ProgramData\RandyDesk\`, supervisor Session 0 -> consola activa.
  - `session.rs` & `relay_agent.rs`: servidor QUIC LAN/P2P (`FramedReader` cancel-safe + escritor `video_send` desacoplado + backpressure de captura + socket compartido STUN/`P2P_PUNCH_MAGIC`), agente saliente Relay E2E (`wss://randydesk-relay.copiaste2024.workers.dev`) con fragmentación de `VideoFrame` `<= 256 KiB` y anuncio de `DirectEndpoints`.
- `crates/randydesk-tauri`: ejecutable principal unificado (`RandyDesk.exe`, ~19.25 MB) en Tauri v2 con 44 comandos IPC, instalador integrado en Windows (`installer.rs`: `Program Files`, accesos directos, Registro `Uninstall`, relanzamiento des-elevado), streaming binario de frames RGBA y passthrough H.264 Annex-B (`0xFFFF_FFFE` para WebCodecs GPU) por `tauri::ipc::Channel<InvokeResponseBody>` (cabecera LE 24 bytes), `FramedReader` cancel-safe en QUIC y circuito anti-bucle `direct_probe_cooldown` en `session_supervisor`, hook de teclado nativo `WH_KEYBOARD_LL` en modo `Translate` (`win_hook.rs`), replicación de cursor remoto (`HostMsg::CursorShape`), progreso de transferencia de archivos en vivo + drag-and-drop (`upload_dropped_files`), persistencia retrocompatible (`%APPDATA%\RandyDesk\RandyDesk\config\`), bandeja nativa + instancia única, cliente Cloudflare `AccessControlDO`, actualizador obligatorio en vivo con verificación SHA-256 compatible con `Program Files`, audio WASAPI y todos los flags CLI (`--service`, `--install-service`, `--uninstall-service`, `--install-app`, `--uninstall-app`, `--uninstall-app-worker`, `--apply-update`, `--cleanup-file`, `--host-worker`).
- `apps/randydesk-ui/`: frontend React + TypeScript + Vite + Tailwind CSS (**Obsidian Craft 2.0**, 100% en español) empaquetado en `dist/` e incrustado dentro de `RandyDesk.exe`.
- `crates/randydesk-client`: cliente GUI legado en `eframe`/`egui` (excluido de `default-members` en `Cargo.toml` para evitar colisión de `RandyDesk.exe` en `cargo build --release`).
- `crates/randydesk-relay`: servidor WebSocket Rendezvous Rust auto-hospedable (`randydesk-relay.exe`).
- `cloudflare-relay/`: servidor Rendezvous + Relay E2E en producción sobre Cloudflare Workers + Durable Objects SQLite (`HostRegistryDO` + `BridgeSessionDO` + `AccessControlDO`) + WebSocket Hibernation (`wss://randydesk-relay.copiaste2024.workers.dev`).

## Reglas Técnicas del Proyecto
- Textos de interfaz siempre en español.
- Mantener compatibilidad `bincode`: agregar variantes nuevas solo al final de `ClientMsg`, `HostMsg` y `CodecKind`.
- En Windows PowerShell 5.1 encadenar comandos con `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }` (no usar `&&`).
- Verificar siempre con `npm run build` (en `apps/randydesk-ui/`), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` y `cargo build --release` (o `cargo build -p randydesk-tauri --release`) tras la última edición.
