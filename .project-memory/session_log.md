# Registro de Sesiones — RandyDesk

## 2026-11-26 — RandyDesk v0.9.1: Identidad Portal R (.ico + bandeja + Figma Obsidian Craft 2.0) y limpieza de HUD
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `0.9.1`.
  - [build.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/build.rs) y [tray.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/tray.rs): renderizador supersampled 4×4 del logotipo **Portal R** (`render_portal_r_rgba`), generación de `.ico` multi-resolución (`16/32/48/256 px`) compilado con `rc.exe` e incrustado en `RandyDesk.exe`, más icono `64×64` HiDPI de ventana y `32×32` en bandeja.
  - [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/session_bar.rs) y [session_tab.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/session_tab.rs): eliminada la tarjeta flotante superior derecha de telemetría (`session_monitor_card`) y la opción `"Mostrar calidad del monitor"` del menú `Pantalla`.
  - **Figma (`8cPEueVwbe7tsD2wJ5Gq6G`):** rediseño completo **Obsidian Craft 2.0** con página nueva `00 · Brand & Logo` (3 propuestas vectoriales + componentes exportables `512×512`), `01 · Design System` (`Geist` + `JetBrains Mono`), `02 · Lobby`, `03 · Sesión Remota & HUD` sin telemetría, y `04 · Gestor de Archivos`, con el icono **Portal R** unificado en todas las vistas.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 61 pruebas aprobadas.
  - `cargo build --workspace --release` + verificación del recurso `.ico` embebido + Release `v0.9.1` en GitHub.

## 2026-11-26 — RandyDesk v0.9.0 (Fase 3): P2P STUN/UDP Hole Punching, H.264 GPU Media Foundation, Multi-sesión por pestañas, Presencia y Miniaturas
- **Resumen técnico:**
  - `Cargo.toml`, `crates/randydesk-client/Cargo.toml` (+ `Cargo.lock`): versión `0.9.0`, feature `Win32_Media_MediaFoundation` y `jpeg-encoder` en `[dependencies]` del cliente.
  - [stun.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/stun.rs), [lib.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs) y [message.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/message.rs): `PROTOCOL_VERSION = 5`, cliente STUN RFC 5389 (`discover_public_addr_sync`, `is_private_or_cgnat`, `P2P_PUNCH_MAGIC`), y `ClientMsg::P2pPunch { client_public_addr }` al final del enum.
  - [lib.rs (relay)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-relay/src/lib.rs) y [relay_e2e.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-relay/tests/relay_e2e.rs): endpoint `GET /api/status?ids=...` devolviendo `{"online":[...]}` para presencia sin romper handshakes WebSocket.
  - [h264_hw.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/h264_hw.rs) y [h264_codec.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/h264_codec.rs): enumeración hardware `MFTEnumEx` (`MFT_CATEGORY_VIDEO_ENCODER`), desbloqueo MFT asíncrono (`MF_TRANSFORM_ASYNC_UNLOCK`, `MF_LOW_LATENCY`, cola de tokens `METransformNeedInput`), conversión `BGRA -> NV12` y fallback automático a OpenH264 CPU cuando no hay salida inmediata o falla.
  - [session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs), [service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/service.rs), [main.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/main.rs) y [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs): descubrimiento STUN previo sobre el `UdpSocket` entregado a `quinn::Endpoint`, anuncio público en `DirectEndpoints` y ráfaga `P2P_PUNCH_MAGIC` ante `ClientMsg::P2pPunch`.
  - [net.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/net.rs) y [relay_client.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/relay_client.rs): sondeo paralelo `JoinSet` de rutas locales, STUN + hole punch coordinado reutilizando el socket en `quinn::Endpoint` y etiqueta `"P2P directo"` sobre WAN.
  - [presence.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/presence.rs), [config.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/config.rs), [cards.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/cards.rs), [session_tab.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/session_tab.rs) y [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs): polling de presencia cada `15 s`, puntos verde/gris en tarjetas, miniaturas JPEG `272×152` guardadas cada `60 s` y al desconectar, y multi-sesión por pestañas (`Inicio` + sesiones paralelas con aislamiento estricto de hook/entrada).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 61 pruebas aprobadas (25 `randydesk-client`, 22 unit + 1 `quic_loopback` `randydesk-host`, 12 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + Release `v0.9.0` en GitHub (`RandyDesk.exe`, `randydesk-host.exe`, `randydesk-relay.exe`).

## 2026-11-26 — RandyDesk v0.8.0 (Fase 2): Transferencia de archivos (gestor dual + Drag & Drop) y Audio remoto WASAPI
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `0.8.0` y features `Win32_Media_Audio`, `Win32_System_Com`.
  - [audio_codec.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/audio_codec.rs), [lib.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs) y [message.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/message.rs): `PROTOCOL_VERSION = 4`, códec IMA-ADPCM estéreo 4:1 puro en Rust, `FILE_CHUNK_SIZE = 128 KiB`, variantes al final de `ClientMsg`/`HostMsg` (`SetAudioEnabled`, `FileListReq/Resp`, `FileUploadStart/Chunk/Finish`, `FileDownloadReq/Meta/Chunk`, `FileTransferDone/Error/Cancel`, `FileMkdir`, `AudioData`).
  - [audio.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/audio.rs) y [files.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/files.rs): captura WASAPI Loopback `48 kHz` estéreo con supresión de silencio (`AUDCLNT_BUFFERFLAGS_SILENT`), navegación segura (unidades Windows, `sanitize_file_name`), `.rdpart` con limpieza RAII en `Drop` y renombrado sin sobrescritura (`unique_dest_path`).
  - [session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs) y [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs): worker de audio opcional (`client_version >= 4`), envío sin bloqueos y despacho compartido `HostFileManager::handle_client_msg`.
  - [audio.rs (client)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/audio.rs), [file_manager.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/file_manager.rs), [net.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/net.rs), [relay_client.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/relay_client.rs), [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/session_bar.rs) y [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs): reproductor WASAPI independiente del FPS de `egui`, ventana dual local/remota con progreso y cancelación, Drag & Drop directo sobre la sesión, controles `Archivos` y `Audio` en el HUD.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 55 pruebas aprobadas (23 `randydesk-client`, 20 unit + 1 `quic_loopback` `randydesk-host`, 10 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + Release `v0.8.0` en GitHub.

## 2026-11-26 — RandyDesk v0.7.0 (Fase 1): Portapapeles automático, Multi-monitor, Cursor dinámico, Botones extra y Logs bajo demanda
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `0.7.0` y feature `Win32_System_DataExchange`.
  - [lib.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs) y [message.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/message.rs): `PROTOCOL_VERSION = 3` (compatible `>= 1`), variantes al final para mantener compatibilidad `bincode` (`MouseButton::Extra1/Extra2`, `ClientMsg::SelectMonitor`, `HostMsg::MonitorList`, `HostMsg::CursorShape`), tipos `MonitorInfo` y `CursorKind`.
  - [clipboard.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/clipboard.rs): `sequence_number()` vía `GetClipboardSequenceNumber()`, `hash_text()` FNV-1a y `ClipboardWatcher` anti-eco con límite `256 KiB`.
  - [capture.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/capture.rs): `list_monitors()` DXGI/GDI con índices 1:1 y `query_system_cursor()` vía `GetCursorInfo` + `LoadCursorW` cacheados.
  - [input.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/input.rs): `build_mouse_button_input` con `MOUSEEVENTF_XDOWN/XUP` (`0x0001`/`0x0002`) y `INPUT_DEBUG_LOGGING` apagado por defecto (`set_input_debug_logging`, `RANDYDESK_INPUT_LOG`).
  - [session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs), [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs), [service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/service.rs), [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/main.rs): `CapturerFactory` parametrizada por monitor, cambio de monitor en caliente sin cortar sesión, streaming de cambios de cursor y sincronización automática de portapapeles en ambos transportes.
  - [keymap.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/keymap.rs), [net.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/net.rs), [relay_client.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/relay_client.rs), [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/session_bar.rs), [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs): mapeo `Extra1/Extra2`, selector `Monitor` en `Pantalla`, checkbox de portapapeles automático en `Acciones`, toggle de log en `Teclado y ratón` y replicación `CursorIcon`.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 51 pruebas aprobadas (23 `randydesk-client`, 18 unit + 1 `quic_loopback` `randydesk-host`, 8 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + Release `v0.7.0` en GitHub (`RandyDesk.exe` y `randydesk-relay.exe`).

## 2026-11-26 — RandyDesk v0.6.1: Fix visual Obsidian Craft (`Segoe UI`, grid por filas, degradado suave y píldoras opacas)
- **Causa raíz visual observada en vivo (`v0.6.0`):**
  1. `ui.horizontal_wrapped` + `allocate_ui` generaba desplazamiento en escalera entre tarjetas vecinas.
  2. El rectángulo `lower_half` translúcido producía un corte horizontal duro a mitad del banner.
  3. `ui.add_sized(..., TextEdit::singleline(...))` dejaba cajas negras sin borde alineadas arriba a la izquierda.
  4. `from_rgba_unmultiplied` en `egui` lavaba las píldoras (`Relay E2E`, `UAC + SAS`, `Copiar`, `Desconectar`).
  5. Fuente bitmap por defecto de `egui` poco nítida y doble recuadro detrás del botón `...` de las tarjetas, además de hero sobre-estirado a `1920×1080`.
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión subida a `0.6.1`.
  - [theme.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/theme.rs): carga nativa de `C:\Windows\Fonts\segoeui.ttf`, constantes opacas `PILL_*`, `BANNER_GRADIENTS`, `paint_vertical_gradient_banner` (malla continua con esquinas redondeadas) y `styled_text_input` (borde visible + foco cobalto + centrado vertical).
  - [cards.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/cards.rs): grid determinista por filas (`chunks(cols)` con `272×152`, gap `16 px`), `allocate_exact_size`, banner con malla degradada, pill opaca superior y menú `...` de una sola capa.
  - [host_panel.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/host_panel.rs), [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs) y [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydesk-client/src/session_bar.rs): píldoras opacas (`PILL_*`), `content_w` acotado a `1180 px` en `CentralPanel`, y campos `styled_text_input` de `42 px` (dirección) / `34 px` (búsqueda) / `30 px` (contraseña).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 48 pruebas aprobadas (22 `randydesk-client`, 16 unit + 1 `quic_loopback` `randydesk-host`, 8 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + Release `v0.6.1` en GitHub (`target\release\RandyDesk.exe` `13,800,960` bytes; `dist\RandyDesk.exe` omitido sin matar el proceso abierto por el usuario).

## 2026-11-26 — RandyDesk v0.6.0: Rediseño UI Obsidian Craft (Figma -> egui)
- **Diseño en Figma:** https://www.figma.com/design/8cPEueVwbe7tsD2wJ5Gq6G (`01 · Design System` con variables/componentes, `02 · Lobby (Inicio)` 1240×740, `03 · Sesión Remota & HUD`).
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión subida a `0.6.0`.
  - [theme.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/theme.rs): tokens Obsidian Craft (`#0B0D11`, `#101319`, `#141821`, `#1B202C`, `#0D1016`, `#2F81F7`, `#10B981`, `#059669`, `#F59E0B`, `#FCA5A5`), bordes de 1 px (`#1F2533`/`#313B52`), banners profundos y helpers vectoriales (`draw_star`, `draw_lock_icon`, `draw_status_pill`).
  - [host_panel.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/host_panel.rs): sidebar `272 px` con tarjeta `"TU ID DE ACCESO"` (`Copiar`, `...`, `Relay E2E`, `LAN`, `Configurar PIN`), tarjeta dedicada `"Servicio SYSTEM"` (`UAC + SAS`) y sello inferior `Cifrado E2E · X25519 + ChaCha20`.
  - [cards.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/cards.rs): `HostCard` `256×148` (`12 px` radius), banner degradado oscuro con pill `Relay E2E`/`QUIC LAN`, estrella vectorial de favoritos y pie con nombre e ID/IP.
  - [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs): Hero ancho `"Controlar escritorio remoto"` con selector segmentado de códec (`H.264` / `JPEG` / `LZ4 Nítido`), pestañas segmentadas (`Recientes` / `Favoritos` / `Todos`), botón `+ Agregar` y footer con botón `Actualizar a vX.Y.Z`.
  - [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydesk-client/src/session_bar.rs): barra flotante glass (`12 px`), pill en vivo de transporte (`QUIC`/`Relay`), botón `Desconectar` rojo translúcido y tarjeta de telemetría sin solapamiento (`y = 58`).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 48 pruebas aprobadas (22 `randydesk-client`, 16 unit + 1 `quic_loopback` `randydesk-host`, 8 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + copia a `dist\`.

## 2026-11-26 — RandyDesk v0.5.3: Fix definitivo `Modo mapa (Teclado físico)` estilo RustDesk (`REA + Ghidra`) + Auto-Actualizador en 1 clic
- **Causa raíz confirmada con REA + Ghidra 12.2 (`RustDesk.exe` / `librustdesk.dll`) y fuente de RustDesk (`rdev` Windows + `keyboard.rs` + `input_service.rs`):**
  1. `Modo mapa` en `v0.5.2` enviaba `vk != 0` en lugar de scan code físico puro (`wVk = 0`, `KEYEVENTF_SCANCODE`), no filtraba el scan code sintético `0x021D` de `AltGr`, ni excluía `0x45` (`NumLock`/`Pause`) de `KEYEVENTF_EXTENDEDKEY`.
  2. `WH_KEYBOARD_LL` devolvía `LRESULT(1)` también en `WM_KEYUP`/`WM_SYSKEYUP` (a diferencia de RustDesk que bloquea solo `KeyDown` y siempre llama a `CallNextHookEx` en `KeyUp`, además de `CapsLock`/`NumLock`).
  3. Al perder foco en `Modo mapa` faltaba soltar todas las teclas físicas rastreadas (y hacer el doble pulso de `Alt`/`AltGr`), y `force_foreground` no usaba `AllowSetForegroundWindow(ASFW_ANY)`.
- **Resumen técnico:**
  - `Cargo.toml`, `crates/randydesk-client/Cargo.toml` (+ `Cargo.lock`): versión `0.5.3` y dependencia `reqwest 0.12` (`rustls-tls`, `stream`).
  - [win_hook.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/win_hook.rs): `build_map_key_event` (scan code puro `vk = 0`, filtro `0x021D`, exclusión `0x36`/`0x45`, `VK_PAUSE`/`VK_PACKET`), `should_block_locally` (solo `KeyDown`, deja pasar `KeyUp`, `CapsLock` y `NumLock`), seguimiento y liberación completa de `pressed_keys` (con doble pulso `Alt`/`AltGr`) y tests unitarios.
  - [input.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/input.rs): exclusión `0x45` junto a `0x36` para `KEYEVENTF_EXTENDEDKEY` y test `physical_scancode_mode_matches_rustdesk_rdev`.
  - [tray.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydesk-client/src/tray.rs) y [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydesk-client/src/session_bar.rs): `AllowSetForegroundWindow(ASFW_ANY)` + `SW_SHOW` en `force_foreground` y etiqueta explícita de `Modo físico` vs `Modo traducción`.
  - [updater.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/updater.rs), [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/main.rs) y [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs): botón de actualización en 1 clic (`Buscar actualización` / `Actualizar a vX.Y.Z`) consultando GitHub Releases, descarga con progreso y validación PE (`MZ`), reemplazo seguro (`--apply-update`, UAC solo si hace falta y actualización de `RandyDeskService`), relanzamiento y limpieza en `%TEMP%` (`--cleanup-file`).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 48 pruebas aprobadas (22 `randydesk-client`, 16 unit + 1 `quic_loopback` `randydesk-host`, 8 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + copia a `dist\`.

## 2026-11-26 — RandyDesk v0.5.2: Captura de teclado por foco estricto de `RandyDesk` y `Modo mapa` por defecto
- **Causa raíz identificada (video + `input_debug.log`):**
  1. `KeyboardMode::Translate` era el modo por defecto al conectar, dejando pasar teclas fuera del hook y rompiendo `Win+R`/`Win+E` por depender de `GetAsyncKeyState(VK_LWIN)` cuando el hook bloqueaba `Win`.
  2. La regla `cursor_pid == own_pid` hacía que el teclado siguiera secuestrado hacia la PC remota cuando otra ventana local (`OBS`, `SearchHost`, barra de tareas) tenía foco si el puntero permanecía sobre `RandyDesk`, y escapaba si el puntero tocaba la barra de tareas local.
  3. Faltaba enfoque automático al llegar el primer cuadro de la sesión remota.
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión subida a `0.5.2`.
  - [win_hook.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/win_hook.rs): `KeyboardMode::Map` como valor por defecto (`#[default]`), reemplazo de `cursor_pid` por `should_capture_for_focus(own_pid, fg_pid, window_focused)` (`set_window_focused`), limpieza de `is_cursor_over_own_window` y fix de `win_was_down` en `Modo traducción`.
  - [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/app.rs): enfoque automático único al conectar (`focused_on_connect` + `ensure_foreground()` + `ViewportCommand::Focus`) y sincronización continua de `set_window_focused(ctx.input(|i| i.focused))`.
  - [session_bar.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/session_bar.rs): `Modo mapa (Teclado físico · Recomendado)` primero en el menú y etiqueta clara de foco (`Teclado: PC remota (activo, N teclas)` vs `Teclado: Tu PC (haz clic aquí para controlar)`).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 43 pruebas aprobadas (18 `randydesk-client`, 15 unit + 1 `quic_loopback` `randydesk-host`, 8 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release` + copia limpia a `dist\`: `RandyDesk.exe` (`12,352,512` bytes) y `randydesk-relay.exe` (`2,768,384` bytes).

## 2026-11-26 — RandyDesk v0.5.1: Fix definitivo de teclado cliente y host `SYSTEM` estilo RustDesk
- **Causa raíz identificada (comparando código RustDesk y trazas reales en Windows 11):**
  1. `win_service.rs`: `spawn_worker_in_session` duplicaba el token de Session 0 con `SecurityIdentification` + `TokenSessionId` + `CREATE_NO_WINDOW`, en lugar de usar el token interactivo de `winlogon.exe` de la sesión activa (`DETACHED_PROCESS`), bloqueando `INPUT_KEYBOARD` bajo Windows 11 aunque el ratón funcionaba.
  2. `input.rs`: `sync_thread_to_input_desktop()` no pedía `GENERIC_WRITE`, consideraba `(None, None)` como escritorios iguales sin cambiar al Input Desktop y enviaba `KEYEVENTF_UNICODE` con `Shift` potencialmente retenido; además el log del servicio iba a `systemprofile\AppData` y hacía `flush()` síncrono.
  3. `win_hook.rs`: `low_level_kb_proc` hacía escritura y `flush()` síncronos a disco dentro del callback `WH_KEYBOARD_LL` (riesgo de `LowLevelHooksTimeout`) y `set_capture` no actualizaba `state.tx` al cambiar de canal abierto.
  4. `app.rs` + `egui-winit 0.29.1`: `mods.command == mods.ctrl` en Windows anulaba `AltGr`, y `egui-winit` convertía `Ctrl+C/X/V` en `egui::Event::Copy/Cut/Paste` sin emitir `Event::Key`.
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión subida a `0.5.1` y agregada feature `Win32_System_Diagnostics_ToolHelp`.
  - [win_service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/win_service.rs): `find_winlogon_pid_in_session` + `open_session_system_token` (token de `winlogon.exe` con `SecurityImpersonation`, fallback a Session 0) y `CreateProcessAsUserW` con `DETACHED_PROCESS`.
  - [input.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/input.rs): logger asíncrono en segundo plano sin bloqueo (`C:\ProgramData\RandyDesk\host_input_debug.log` en `SYSTEM`), `desktop_names_match`, `GENERIC_WRITE` + `CloseDesktop(current_desk)`, liberación de `Shift` en `UnicodeChar` y fallback `MAPVK_VK_TO_VSC`.
  - [win_hook.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/win_hook.rs) y [app.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydesk-client/src/app.rs): refresco de `state.tx` vía `same_channel`, `is_altgr_down()` (`VK_RMENU`), reenvío de `Copy`/`Cut`/`Paste` (`send_remote_ctrl_shortcut`) y trazas `[CLIENT-EGUI]` no bloqueantes.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 44 pruebas aprobadas (19 `randydesk-client`, 15 unit + 1 `quic_loopback` `randydesk-host`, 8 `randydesk-proto`, 1 `relay_e2e` `randydesk-relay`).
  - `cargo build --workspace --release`: compilación limpia de `target\release\RandyDesk.exe` (`12,352,512` bytes) y `target\release\randydesk-relay.exe` (`2,768,384` bytes, copiado a `dist\`; `dist\RandyDesk.exe` en uso por `v0.5.0` abierta).

## 2026-11-26 — RandyDesk v0.5.0 (Fase 2): Servicio `SYSTEM` (`SendSAS` / UAC), códec H.264 y promoción directa LAN/Tailscale
- **Resumen técnico:**
  - Versión subida a `0.5.0` en `Cargo.toml` (y `Cargo.lock`), agregando `openh264 = "0.9"` (`openh264 v0.9.10` compilado sin NASM externo vía MSVC) y features Win32 `Win32_Security_Authorization`, `Win32_System_Registry`, `Win32_System_RemoteDesktop`, `Win32_System_Services`.
  - Protocolo `v2` compatible hacia atrás (`MIN_PROTOCOL_VERSION = 1..=2`): agregados `CodecKind::H264`, `ClientMsg::SendSas` y `HostMsg::DirectEndpoints(Vec<String>)`.
  - Servicio Windows `NT AUTHORITY\SYSTEM` ([win_service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/win_service.rs)): instala/desinstala `RandyDeskService` (`C:\Program Files\RandyDesk\RandyDesk.exe`), migra ID/certificados TLS a `C:\ProgramData\RandyDesk\`, configura `SoftwareSASGeneration = 3`, ejecuta supervisor Session 0 → sesión consola activa (`CreateProcessAsUserW`) y permite `Ctrl+Alt+Del` (`sas.dll!SendSAS`), captura de UAC/pantalla de bloqueo (`capture.rs` cambia de escritorio con `sync_thread_to_input_desktop` y fallback GDI) y gestión con 1 clic en `host_panel.rs`.
  - Códec H.264 ([h264_codec.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/h264_codec.rs) + [decoder.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-client/src/decoder.rs)): streaming inter-frame OpenH264 (`ScreenContentRealTime`) con prevención de descarte de P-frames en `LatestFrameSlot`, más promoción automática de sesión Relay a QUIC directo en LAN/Tailscale (`probe_direct_quic` + `SwitchToDirect`).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 41 pruebas aprobadas (18 en `randydesk-client`, 13 unit + 1 `quic_loopback` en `randydesk-host`, 8 en `randydesk-proto`, 1 `relay_e2e` en `randydesk-relay`).
  - `cargo build --workspace --release` + copia a `dist\`: `RandyDesk.exe` (`12,302,848` bytes) y `randydesk-relay.exe` (`2,768,384` bytes).
- **Pendiente de verificación en vivo:**
  - Probar instalación del servicio `SYSTEM`, `Ctrl+Alt+Del (SAS)`, UAC/LockScreen, códec `H.264` y promoción automática LAN/Tailscale en ambas PCs.

## 2026-11-26 — RandyDesk v0.4.6 (Fase 1): Fix escritura/`win_down`/AltGr, barra colapsable y downscale fluido
- **Resumen técnico:**
  - Versión subida a `0.4.6` en `Cargo.toml` (y `Cargo.lock`), activando `Win32_System_Shutdown` para `LockWorkStation`.
  - `crates/randydesk-client/src/win_hook.rs`, `tray.rs`, `app.rs` y `crates/randydesk-host/src/input.rs`: aislada la regresión de escritura en `v0.4.5` (`input_debug.log` mostró `win_down` enclavado si `Win` se soltaba sobre `8488`/`7460` y `fg_pid=8480` de `SearchHost.exe` bloqueando `egui::Event::Text`). Se limpia `win_down` incondicionalmente en todo `WM_KEYUP`/`WM_SYSKEYUP` + resincronización con `GetAsyncKeyState`, se añade fallback `should_hook_capture_all_keys` cuando otra app retiene foreground con cursor encima, `SetActiveWindow`/`SetFocus` en `force_foreground`, soporte AltGr (`@`, `\`, `{}`) y log `[HOST-UNI]` ante fallos UIPI.
  - `crates/randydesk-client/src/session_bar.rs` y `app.rs`: barra flotante colapsable en pestaña mínima superior (`Ocultar` + `Fijar`), escala personalizada (`50%..=200%`), `Resolución de transmisión` (`100%`/`75%`/`50%`), `Mostrar cursor remoto`, `Bloquear pantalla remota`, `Ctrl+Alt+Del` marcado para Fase 2 (`SYSTEM`), `Invertir dirección de rueda`, `Intercambiar botones de ratón` y `Solo visualización`.
  - `crates/randydesk-proto/src/message.rs`, `crates/randydesk-host/src/{encoder.rs,power.rs,session.rs,relay_agent.rs}`, `crates/randydesk-client/src/{net.rs,relay_client.rs}`: variantes compatibles `ClientMsg::SetStreamScale(u8)` y `ClientMsg::LockWorkStation`, downscale rápido BGRA en `TileEncoder::encode_scaled` (promedio 2x2 al 50% y punto fijo 16.16), y `yield_now()` bajo saturación de envío en Relay.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 37 pruebas aprobadas (17 en `randydesk-client`, 10 unit + 1 `quic_loopback` en `randydesk-host`, 8 en `randydesk-proto`, 1 `relay_e2e` en `randydesk-relay`).
  - `cargo build --workspace --release` + copia a `dist\`: `RandyDesk.exe` (`11,395,072` bytes) y `randydesk-relay.exe` (`2,766,336` bytes).
- **Pendiente de verificación en vivo y siguiente fase:**
  - Probar `v0.4.6` en ambas PCs y confirmar inicio de **Fase 2 (`v0.5.0`)**: Servicio de Windows `NT AUTHORITY\SYSTEM` + `SendSAS` + códec H.264/P2P directo.

## 2026-11-26 — RandyDesk v0.4.5: Barra flotante estilo RustDesk y fix definitivo de foco / tecla `Win`
- **Resumen técnico:**
  - Versión subida a `0.4.5` en `Cargo.toml` (y `Cargo.lock`).
  - `crates/randydesk-client/src/win_hook.rs`: corregido bloqueo en Windows 11 donde `fg_pid` correspondía a `SearchHost.exe`; ahora `should_capture_for_pids(own_pid, fg_pid, cursor_pid)` captura también cuando `cursor_pid == own_pid` (`GetCursorPos` + `WindowFromPoint` + `GetAncestor(GA_ROOT)`). Añadido enum `KeyboardMode` (`Translate` y `Map`), `set_mode()` e `is_capturing_all_keys()`.
  - `crates/randydesk-client/src/tray.rs`: implementado `force_foreground` con `AttachThreadInput` + `BringWindowToTop` + `SetForegroundWindow` en `restore_window` y nuevo método público `TrayController::ensure_foreground()`.
  - `crates/randydesk-client/src/session_bar.rs`, `main.rs` y `app.rs`: reemplazada la barra fija superior por el apartado flotante centrado estilo RustDesk (`Pantalla`, `Acciones`, `Teclado`, `Desconectar`) más tarjeta flotante de métricas (`Mostrar calidad del monitor`), soporte `Escala adaptativa` / `Escala original` (`ScrollArea::both()`), protección para que clics en la barra/menús no pasen al escritorio remoto, y sincronización de foco `ensure_foreground()` al hacer clic dentro del canvas.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 34 pruebas aprobadas (15 en `randydesk-client`, 9 unit + 1 `quic_loopback` en `randydesk-host`, 8 en `randydesk-proto`, 1 `relay_e2e` en `randydesk-relay`).
  - `cargo build --workspace --release` + copia a `dist\`: `RandyDesk.exe` (`11,340,800` bytes) y `randydesk-relay.exe` (`2,766,336` bytes).
  - Publicado commit en `main` y Release `v0.4.5` en `Flavio6931/randydesk`.
- **Pendiente de verificación en vivo:**
  - Probar `v0.4.5` en ambas PCs (barra flotante, métricas, restauración desde bandeja y tecla `Win` sobre el escritorio remoto).

## 2026-11-24 — RandyDesk v0.4.4: Fluidez de video/red, fix bandeja Win32, hook dinámico y perfiles rápidos
- **Resumen técnico:**
  - Versión subida a `0.4.4` en `Cargo.toml` (y `Cargo.lock`).
  - `crates/randydesk-host/src/encoder.rs`: codificación paralela de tiles modificados con `std::thread::scope`, submuestreo JPEG `4:2:0` (`SamplingFactor::F_2_2`) cuando `quality < 85` y `4:4:4` (`R_4_4_4`) cuando `quality >= 85`, más calidad adaptativa en movimiento (`>35%` de tiles modificados reduce temporalmente `-16` con piso `42` y refresco nítido al cesar el movimiento).
  - `crates/randydesk-host/src/capture.rs`: reutilización de buffer `bgra: Vec<u8>` vía `recycle_buffer` y drenaje de hasta 8 cuadros acumulados DXGI (`AcquireNextFrame(0)`) cerrando cada `DxgiFrameGuard` entre llamadas.
  - `crates/randydesk-host/src/session.rs` y `relay_agent.rs`: reemplazo de `mpsc::channel(2)` por `Arc<LatestFrameSlot>` compartido para enviar siempre el cuadro más fresco sin lag acumulado, fusionando tiles y preservando `full_refresh` en keyframes pendientes.
  - `crates/randydesk-client/src/tray.rs` y `app.rs`: localizado y cacheado de `HWND` principal con `EnumWindows`, detección de minimizado con `IsIconic` + guarda `>= 450 ms`, ocultamiento directo con `ShowWindow(SW_HIDE)` (eliminando `ViewportCommand::Visible(false)` que congelaba `eframe/winit`) y restauración directa Win32 (`ShowWindow(SW_RESTORE)` + `SetForegroundWindow`).
  - `crates/randydesk-client/src/win_hook.rs`: ciclo dinámico de `WH_KEYBOARD_LL` en `set_capture()` estilo RustDesk (`windows.cc`) sin instalar hook al arranque, y registro de `VK_LWIN`/`VK_RWIN` en `input_debug.log`.
  - `crates/randydesk-proto/src/message.rs` y `crates/randydesk-client/src/app.rs`: calidad por defecto `72` (`StreamSettings::default` y `quality_input`) y 3 perfiles rápidos en la barra de sesión: `Rápido` (JPEG 52, 30 FPS), `Equilibrado` (JPEG 72, 30 FPS) y `Nítido` (LZ4 sin pérdida), conservando el slider JPEG.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 33 pruebas aprobadas (14 en `randydesk-client`, 9 unit + 1 `quic_loopback` en `randydesk-host`, 8 en `randydesk-proto`, 1 `relay_e2e` en `randydesk-relay`).
  - `cargo build --workspace --release`: generado `target\release\RandyDesk.exe` (`11,263,488` bytes) y `target\release\randydesk-relay.exe` (`2,766,336` bytes, copiado a `dist\`). `dist\RandyDesk.exe` (`11,174,400` bytes) no se sobreescribió porque `RandyDesk.exe` (PID `6060`) seguía en ejecución.
  - Publicado commit en `main` y Release `v0.4.4` en `Flavio6931/randydesk`.
- **Pendiente de verificación en vivo:**
  - Cerrar `RandyDesk.exe` (PID `6060`), copiar `target\release\RandyDesk.exe` a `dist\`, actualizar ambas PCs a `v0.4.4` y validar restauración desde bandeja, fluidez/perfiles y `VK_LWIN`/`VK_RWIN`.

## 2026-11-24 — RandyDesk v0.4.3: Teclado híbrido estilo RustDesk (`egui` + hook solo sistema + `enigo` VK)
- **Resumen técnico:**
  - Versión subida a `0.4.3` en `Cargo.toml`.
  - Aislada causa raíz tras prueba en vivo: con el modo `egui` (`KEYEVENTF_UNICODE` / `wVk`) la escritura sí funcionaba, mientras que secuestrar todo el teclado con `WH_KEYBOARD_LL` + `KEYEVENTF_SCANCODE` bloqueaba letras normales y Menú Inicio.
  - `crates/randydesk-client/src/win_hook.rs`: hook `WH_KEYBOARD_LL` limitado exclusivamente a teclas de sistema al estilo RustDesk (`windows.cc`: `VK_LWIN`/`VK_RWIN`, combos con `Win`, `Alt+Tab`, `Alt+Esc`, `Ctrl+Esc`, `PrintScreen`), dejando pasar teclas normales al flujo de ventana `egui`.
  - `crates/randydesk-client/src/app.rs`: flujo `egui::Event::Text` y `egui::Event::Key` siempre activo, sincronización de modificadores `Ctrl`/`Alt`/`Shift` con la PC remota, botón `Atajos Win: ON (N)` y retardo de `35 ms` entre `down` y `up` en el botón `Tecla Win`.
  - `crates/randydesk-host/src/input.rs`: inyección estilo `enigo` (`wVk + wScan` sin `KEYEVENTF_SCANCODE` cuando `vk != 0`), corrección en `ensure_input_desktop()` para no cerrar el handle de `GetThreadDesktop`, y log de diagnóstico en `%APPDATA%\RandyDesk\input_debug.log`.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 24 pruebas aprobadas (9 en `randydesk-client`, 5 en `randydesk-host`, 1 `quic_loopback`, 8 en `randydesk-proto`, 1 `relay_e2e`).
  - `cargo build --workspace --release`: generado `target\release\RandyDesk.exe` (`11,174,400` bytes) y `target\release\randydesk-relay.exe` (`2,766,336` bytes, copiado a `dist\`). `dist\RandyDesk.exe` no se sobreescribió porque `RandyDesk.exe` (`v0.4.2`, PID `10888`) seguía en ejecución.
  - Publicado commit en `main` y Release `v0.4.3` en `Flavio6931/randydesk`.
- **Pendiente de verificación en vivo:**
  - Cerrar `dist\RandyDesk.exe` (PID `10888`), copiar `target\release\RandyDesk.exe` a `dist\`, actualizar ambas PCs a `v0.4.3` y probar escritura, atajos, `Win` y `Atajos Win: ON`.

## 2026-11-24 — RandyDesk v0.4.2: Inyección por scancode estilo RustDesk, desktop activo y UIPI/Admin
- **Resumen técnico:**
  - Comparado con la arquitectura real de RustDesk (`libs/enigo/src/win/win_impl.rs`, `src/server/input_service.rs`, `src/platform/windows.cc` y `rustdesk-org/rdev/src/windows/{simulate,common,grab}.rs`).
  - Versión subida a `0.4.2` en `Cargo.toml` agregando features `Win32_Security`, `Win32_System_StationsAndDesktops` y `Win32_UI_Shell`.
  - Rediseñado `crates/randydesk-host/src/input.rs`: hilo dedicado FIFO `randydesk-input-injector`, adjunto dinámico al escritorio de entrada (`OpenInputDesktop` + `SetThreadDesktop`), inyección `KEYEVENTF_SCANCODE` con `wVk = 0`, resolución `MapVirtualKeyExW(..., MAPVK_VK_TO_VSC_EX, layout_foreground)`, reglas `0x36`/`VK_PACKET`, `RANDYDESK_INPUT_EXTRA_INFO`, detección UIPI (`is_process_elevated`, `is_foreground_window_elevated`, `uipi_block_detected`) y `relaunch_as_admin()`.
  - Endurecido `crates/randydesk-client/src/win_hook.rs`: `PeekMessageW` previo al hook, `GetMessageW(...).0 > 0`, `try_lock()` no bloqueante, filtro propio por `dwExtraInfo` y `release_modifiers_now()` sin apagar el canal.
  - Actualizados `app.rs`, `service.rs` y `host_panel.rs`: estado `Teclado: Fallback` si falla el hook, scan code `0x5B` explícito en botón `Tecla Win`, y badge/botón `Ejecutar como Admin` en barra lateral.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 23 pruebas aprobadas (8 en `randydesk-client`, 5 en `randydesk-host`, 1 `quic_loopback`, 8 en `randydesk-proto`, 1 `relay_e2e`).
  - `cargo build --workspace --release` + copia a `dist\`: `RandyDesk.exe` (`11,136,512` bytes) y `randydesk-relay.exe` (`2,766,336` bytes).
  - Publicado commit en `main` y Release `v0.4.2` en `Flavio6931/randydesk`.
- **Pendiente de verificación en vivo:**
  - Actualizar ambas PCs a `v0.4.2` y verificar teclado, atajos, `Win` y control de ventanas elevadas con `Ejecutar como Admin`.

## 2026-11-24 — RandyDesk v0.4.1: Replicación completa de teclado y fix visual `□`
- **Resumen técnico:**
  - Versión subida a `0.4.1` en `Cargo.toml` y añadida feature `Win32_System_LibraryLoader`.
  - Corregido `crates/randydesk-client/src/win_hook.rs`: pasa `GetModuleHandleW(None)` explícito a `SetWindowsHookExW`, valida `installed` real antes de suprimir eventos `egui`, fuerza `extended = true` en `VK_LWIN`/`VK_RWIN`, y captura mientras la ventana está en primer plano sin requerir que el mouse esté sobre el canvas.
  - Mejorado `crates/randydesk-host/src/input.rs`: resuelve `MapVirtualKeyW(vk, MAPVK_VK_TO_VSC)` cuando `scan == 0` y fuerza `KEYEVENTF_EXTENDEDKEY` en `VK_LWIN`/`VK_RWIN` (con test unitario `win_keys_always_include_extended_flag`).
  - Añadido toggle `Teclado: ON/OFF` en `app.rs` y reemplazados caracteres `●`/`○` por `painter().circle_filled(...)` en `app.rs` y `host_panel.rs`.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: 21 pruebas aprobadas (7 en `randydesk-client`, 4 en `randydesk-host`, 1 `quic_loopback`, 8 en `randydesk-proto`, 1 `relay_e2e`).
  - `cargo build --workspace --release`: generado `target\release\RandyDesk.exe` (`11,092,992` bytes) y `target\release\randydesk-relay.exe` (`2,766,336` bytes). *(Nota: `dist\RandyDesk.exe` estaba en uso por el usuario y no se sobreescribió localmente).*
  - Publicado Release `v0.4.1` en `Flavio6931/randydesk`.
- **Pendiente de verificación en vivo:**
  - Cerrar `dist\RandyDesk.exe` (incluida bandeja del sistema), abrir `target\release\RandyDesk.exe` (`v0.4.1`) y probar escritura/atajos/`Win` en sesión remota.

## 2026-11-30 — Servicio SYSTEM bajo demanda (`v0.9.2`)
- **Resumen técnico:**
  - `crates/randydesk-host/src/win_service.rs`: cambiado `RandyDeskService` de `SERVICE_AUTO_START` a `SERVICE_DEMAND_START` (Manual); aplicada DACL SDDL (`ON_DEMAND_SERVICE_SDDL`) en `install_service_now` que otorga a `Interactive Users` (`IU`) únicamente `CC/LC/SW/RP/WP/LO/RC` (sin `DC`, `SD`, `WD` ni `WO`) para iniciar/detener sin UAC ni escalación de privilegios; añadidos `is_service_on_demand()`, `start_service_now()` y `stop_service_now(timeout)`; reducido el sondeo de cierre del supervisor y `--host-worker` a `200 ms`/`150 ms` para apagado limpio en ~250 ms.
  - `crates/randydesk-client/src/host_panel.rs` y `app.rs`: arranque automático del servicio bajo demanda al abrir `RandyDesk.exe` sin lanzar host embebido mientras está en `Pending`/`Running`, apagado limpio en `shutdown_on_exit()` (`Drop` y salida por actualizador), detección de instalaciones legadas en modo `Automático` (`"Auto (antiguo)"` + botón `"Actualizar"`).
  - `Cargo.toml`: versión subida a `0.9.2`.
- **Verificación:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (**62/62** tests, incluido `on_demand_service_sddl_is_valid_and_least_privilege_for_interactive_user`) y `cargo build --workspace --release` exitosos.
- **Próximos pasos:** Validar en vivo actualizando `RandyDesk.exe` a `v0.9.2` y pulsando `Actualizar` en la tarjeta *Servicio SYSTEM* para confirmar 0 procesos al cerrar.

## 2026-12-03 — Migración de Relay a Cloudflare Workers Free (`v0.9.3`)
- **Causa:** Render suspendió `randydesk-relay.onrender.com` (`HTTP 503`, `x-render-routing: suspend-by-user`) al agotarse el límite de **5 GB/mes** de ancho de banda del plan Hobby.
- **Resumen técnico:**
  - `cloudflare-relay/src/worker.js` y `cloudflare-relay/wrangler.jsonc`: implementado Relay zero-knowledge en Cloudflare Workers con 2 clases Durable Objects SQLite (`HostRegistryDO` por `host_id` y `BridgeSessionDO` por `session_id`) + WebSocket Hibernation API + Observability/Traces. Desplegado vía Cloudflare API en `wss://randydesk-relay.copiaste2024.workers.dev`.
  - `crates/randydesk-proto/src/lib.rs`: `DEFAULT_RELAY_URL` actualizado a `wss://randydesk-relay.copiaste2024.workers.dev` + `LEGACY_RELAY_URL` y `migrate_legacy_relay_url()`.
  - `crates/randydesk-client/src/config.rs`, `app.rs` y `crates/randydesk-host/src/win_service.rs`: migración transparente desde `wss://randydesk-relay.onrender.com` al nuevo Relay al cargar `settings.json` o `service_config.json`.
  - `Cargo.toml`: versión subida a `0.9.3`.
- **Verificación:**
  - Prueba E2E en vivo contra `https://randydesk-relay.copiaste2024.workers.dev`: **10/10** checks pasando (`GET /`, `/api/status`, `/ws/host`, `PAIR`, `/ws/bridge`, `READY`, intercambio binario 32B bidireccional, propagación de cierre y `ERR:` cuando el host está offline).
  - `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (**63/63** tests) y `cargo build --workspace --release` exitosos.
- **Próximos pasos:** Abrir `RandyDesk.exe` (`v0.9.3`) y confirmar insignia verde `Relay E2E` conectada al borde de Cloudflare.

## 2026-12-03 — Hardening de Seguridad #2 y #3 (`v0.9.4`)
- **Resumen técnico:**
  - `cloudflare-relay/src/worker.js`: añadida propiedad criptográfica TOFU en SQLite (`HostRegistryDO`: `X-RandyDesk-Host-Token` -> `SHA-256` en `host_meta`, comparación en tiempo constante, rechaza secuestros con `403 Forbidden`), bloqueo de 3er oyente en `BridgeSessionDO` (`409`/`404`), `MAX_STATUS_IDS = 24`, bloqueo de métodos distintos a `GET`/`HEAD` (`405`) y rate-limit por IP en `/api/status`, `/ws/client/` y `/ws/host/` (`429`). Desplegado en `randydesk-relay.copiaste2024.workers.dev`.
  - `crates/randydesk-host/src/relay_agent.rs` y `win_service.rs`: generación persistente de token secreto 256-bit `host_claim_token.txt` (migrado también en `install_service_now`) enviado en `X-RandyDesk-Host-Token`.
  - `crates/randydesk-host/src/session.rs` y `relay_agent.rs`: `AuthRateLimiter` anti-fuerza bruta (5 fallos/60 s -> backoff exponencial `30s..300s` + retardo `400 ms`), tope atómico `MAX_CONCURRENT_SESSIONS = 4` compartido QUIC+Relay (`ActiveClientGuard::try_acquire`), y autenticación estricta antes de instanciar el capturador DXGI (anti-DoS).
  - `Cargo.toml`: versión subida a `0.9.4`.
- **Verificación:**
  - Prueba de seguridad en vivo contra Cloudflare Worker: **7/7** checks pasando (`405`, claim `101`, secuestro sin token `403`, secuestro con token falso `403`, dueño legítimo sigue online, puente desconocido `404`, reconexión con token válido `101`).
  - `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (**65/65** tests, incluidos tests de `AuthRateLimiter`, `MAX_CONCURRENT_SESSIONS` y `capturer_calls == 0` pre-auth) y `cargo build --workspace --release` exitosos.
- **Próximos pasos:** Actualizar `RandyDesk.exe` a `v0.9.4` y opcionalmente aplicar puntos #1 (ECC `was_contributory()` + channel binding) y #4 (ACLs en `ProgramData` + SHA-256 en `updater.rs`).

## 2026-12-03 — Instancia única y fallback automático de puerto UDP (`v0.9.5`)
- **Causa:** Abrir `RandyDesk.exe` estando minimizado en la bandeja creaba instancias duplicadas que colisionaban en UDP `21118` (`Puerto 21118 ocupado`, `Detenido`).
- **Resumen técnico:**
  - `crates/randydesk-client/src/tray.rs` y `main.rs`: implementado guardia RAII `SingleInstanceGuard` con `CreateMutexW("Local\\RandyDesk_SingleInstance_GUI_v1")` y evento `CreateEventW("Local\\RandyDesk_RestoreEvent_v1")` escuchado por `TrayController`; al lanzar una segunda copia GUI, restaura la ventana existente al frente y cierra la duplicada (con ventana de reintento de 2.5 s tras `--apply-update`).
  - `crates/randydesk-client/src/updater.rs`: envía `WM_CLOSE` a otras ventanas GUI de `RandyDesk` (`close_other_gui_instances`) antes de sustituir el binario.
  - `crates/randydesk-host/src/service.rs`: añadido `bind_udp_with_fallback(port)` que ante `AddrInUse` abre automáticamente un puerto UDP libre (`0`) para no bloquear ID/Relay/P2P aunque otra app (ej. RustDesk) use `21118`.
  - `Cargo.toml`: versión subida a `0.9.5`.
- **Verificación:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (**66/66** tests, incluido `bind_udp_with_fallback_picks_ephemeral_port_when_busy`) y `cargo build --workspace --release` exitosos.
- **Próximos pasos:** Actualizar `RandyDesk.exe` a `v0.9.5` y validar que al abrirlo dos veces restaura la misma ventana sin duplicar iconos en la bandeja.

## 2026-12-03 — Token persistente con fallback y reinicio automático del Servicio SYSTEM (`v0.9.6`)
- **Causa:** Cuando `C:\ProgramData\RandyDesk` no era escribible por un usuario estándar, `load_or_create_host_claim_token()` enviaba un token efímero no guardado y bloqueaba el ID con `403` en Cloudflare al cambiar al Servicio `SYSTEM`; además `set_relay_url()` guardaba `service_config.json` sin reiniciar el servicio activo.
- **Resumen técnico:**
  - `cloudflare-relay/src/worker.js` (commit `1786764`): gracia offline de 15 minutos en `HostRegistryDO` (`owner_hash_v2` + `owner_seen_ms`), manteniendo `403` anti-secuestro en vivo sin bloqueos permanentes.
  - `crates/randydesk-host/src/relay_agent.rs`: `load_or_create_host_claim_token() -> Option<String>` con fallback de lectura/escritura a `%APPDATA%` y garantía de nunca enviar un token que no se haya guardado en disco.
  - `crates/randydesk-client/src/host_panel.rs`: `set_relay_url()` reinicia automáticamente el Servicio `SYSTEM` bajo demanda (`stop_service_now` + `start_service_now`) para aplicar cambios de Relay en vivo.
  - `Cargo.toml`: versión subida a `0.9.6`.
- **Verificación:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (**67/67** tests) y `cargo build --workspace --release` exitosos.
- **Próximos pasos:** Actualizar a `v0.9.6` y retomar roles/control de acceso en Cloudflare Relay cuando Flavio indique.

## 2026-12-03 — Actualización obligatoria al iniciar y en vivo (`v0.9.7`)
- **Resumen técnico:**
  - `crates/randydesk-client/src/updater.rs`: añadido `fetch_latest_tag_via_redirect()` (`HEAD https://github.com/Flavio6931/randydesk/releases/latest` sin cuota de GitHub API ni uso de Cloudflare) con fallback a descarga directa si `api.github.com` limita por IP; añadidos `mandatory_release()`, `is_initial_check_pending()` y vigilante en segundo plano cada 45 s (`spawn_live_watcher`).
  - `crates/randydesk-client/src/app.rs`: pantalla de verificación inicial (`render_checking_update_screen`) y pantalla bloqueante de actualización obligatoria (`render_mandatory_update_screen`) que detiene el host, cierra sesiones y bloquea el acceso al Lobby hasta pulsar **Actualizar ahora** (con reintento obligatorio si falla la descarga).
  - `Cargo.toml`: versión subida a `0.9.7`.
- **Verificación:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (**68/68** tests, incluido `parses_release_tag_from_github_redirect_location`) y `cargo build --workspace --release` exitosos.
- **Próximos pasos:** Distribuir/actualizar a `v0.9.7`; desde esta versión en adelante toda nueva Release obligará a actualizar antes de usar RandyDesk.

## 2026-12-03 — `v0.9.8`: Sistema de Roles Senior / Junior (Cloudflare `AccessControlDO` + UI)
- **Resumen técnico:**
  - `cloudflare-relay/src/worker.js` y `cloudflare-relay/wrangler.jsonc`: añadido Durable Object SQLite `AccessControlDO` (migración `v2`) con tablas `users` y `policy`, validación en tiempo constante del secreto `SENIOR_MASTER_KEY`, endpoints `GET /api/me`, `GET/POST /api/admin/users`, `PATCH/DELETE /api/admin/users/:id` y `POST /api/admin/policy`. Las conexiones de control (`/ws/client/` y `/api/status`) exigen cabecera `X-RandyDesk-Access-Key` con rol `senior` o `junior` activo, mientras que las PCs que solo reciben soporte (`/ws/host/`) no requieren clave por defecto (`require_host_auth = false`).
  - `crates/randydesk-client/src/access_panel.rs` (nuevo), `app.rs`, `main.rs`, `config.rs`, `net.rs`, `relay_client.rs`, `presence.rs`, `session_tab.rs`: añadido `access_key` en `settings.json` (retrocompatible con configs previos), envío de `X-RandyDesk-Access-Key` en Relay y presencia, badge interactivo de rol en el pie del Lobby y modal **Roles y acceso al servidor** con Panel Senior para emitir, copiar, revocar, reactivar, cambiar rol y eliminar claves Junior/Senior y ajustar la política del servidor.
  - `Cargo.toml`: versión incrementada `0.9.7` → `0.9.8`.
- **Verificación ejecutada:**
  - Cloudflare Worker v2 desplegado en producción con `SENIOR_MASTER_KEY` cifrado; 9/9 pruebas E2E en vivo pasaron (anónimo bloqueado, host sin clave permitido, Senior maestro válido, creación/uso/revocación/eliminación de Junior, Junior bloqueado con `403` en rutas admin).
  - `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (69/69 tests OK), `cargo build --workspace --release` (OK).
- **Próximos pasos:**
  - Que Flavio actualice a `v0.9.8`, pegue su `SENIOR_MASTER_KEY` en la app y pruebe emitir/revocar una clave Junior en vivo.

## 2026-12-03 — Control de Acceso por Roles (`Senior` / `Junior`) (`v0.9.8`)
- **Cloudflare Relay (`cloudflare-relay/`):**
  - Añadido Durable Object SQLite `AccessControlDO` (migración `v2` en `wrangler.jsonc`) con tablas `users` y `policy`.
  - Protegidos `/ws/client/` (respuesta limpia `ERR:...` + cierre `1000` si no hay clave activa o fue revocada) y `/api/status` mediante cabecera `X-RandyDesk-Access-Key`, manteniendo `/ws/host/` libre de clave por defecto (`require_host_auth = false`) para que cualquier equipo remoto pueda recibir soporte sin credenciales.
  - Desplegado en producción en `wss://randydesk-relay.copiaste2024.workers.dev` con secreto cifrado `SENIOR_MASTER_KEY` (almacenado únicamente en Cloudflare Secrets) y validado en vivo con 9/9 pruebas E2E (`anon`, `host sin clave`, `senior`, creación/control/revocación/eliminación de `junior`).
- **Cliente Windows (`crates/randydesk-client/`):**
  - Añadido campo retrocompatible `access_key` en `config.rs` (`AppSettings`), cabecera `X-RandyDesk-Access-Key` en `relay_client.rs`, `net.rs`, `session_tab.rs` y `presence.rs`.
  - Creado `access_panel.rs` e integrado en `app.rs` y `main.rs`: badge dinámico de rol en el pie del Lobby (`Rol: Senior · Gestionar`, `Rol: Junior`, `Solo recibir · Ingresar clave`), bloqueo preventivo al intentar controlar un ID sin clave autorizada, y modal completo para validar clave personal y (si eres `Senior`) crear claves `Junior`/`Senior`, copiarlas, revocar/reactivar, cambiar rol, eliminar y alternar la política global.
- **Verificación:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (69/69 OK), `cargo build --workspace --release` OK. Publicado Release `v0.9.8` en `Flavio6931/randydesk`.

## 2026-12-03 — `v0.9.9`: Rediseño Obsidian Craft 2.0 (Frameless + Navegación Integrada + Clave Personalizada + HUD 2.0)
- **Resumen técnico:**
  - **Figma (`05 · Obsidian Craft 2.0 (v0.9.9)`):** diseñadas y validadas visualmente 4 pantallas desktop (`1240x740`) en `8cPEueVwbe7tsD2wJ5Gq6G` reutilizando las variables de color locales.
  - **`main.rs` y `theme.rs`:** habilitada ventana *frameless* (`with_decorations(false)`), carga de fuente monoespaciada (`CascadiaMono`/`consola`), iconos vectoriales nítidos (`draw_logo_mark`, `draw_monitor_icon`, `draw_shield_icon`, `draw_sliders_icon`, `draw_copy_icon`, `draw_grid_icon`, `draw_list_icon`, `draw_window_control_icon`) y `toggle_switch` animado.
  - **`app.rs` y `host_panel.rs`:** barra superior *frameless* integrada con drag, doble-clic para maximizar, redimensionamiento en los 8 bordes, pestañas de sesión, pill clicable de rol y controles propios de ventana; navegación lateral integrada (`Equipos`, `Roles y Accesos`, `Ajustes`) con tarjeta compacta fija **Este equipo**, Command Bar con selector de códec y vista integrada de **Ajustes** (Relay + Servicio `SYSTEM` + guía rápida).
  - **`cards.rs`:** tarjetas Obsidian Craft 2.0 con píldora flotante de estado y CTA hover **Conectar ahora**, más nuevo modo **Lista compacta** alternable en 1 clic.
  - **`access_panel.rs`:** vista integrada a ancho completo de **Roles y Control de Acceso** con campo **Clave personalizada (opcional)** (`custom_key`), visualización de **Último uso** (`last_used_at`) y switches de política global.
  - **`session_bar.rs`:** barra flotante de sesión refinada (píldora colapsada con métricas + barra expandida con píldoras de transporte/RTT/FPS y códec).
  - **`Cargo.toml`:** versión incrementada `0.9.8` → `0.9.9`.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (70/70 OK), `cargo build --workspace --release` (OK).
- **Próximos pasos:**
  - Validación visual en vivo de `RandyDesk v0.9.9` en el equipo de Flavio.


## 2026-12-03 — `v1.0.0`: Migración completa de UI a Tauri v2 + React/Tailwind (`Obsidian Craft 2.0`)
- **Resumen técnico:**
  - **`crates/randydesk-tauri/` (nuevo):** backend completo en Tauri v2 (`RandyDesk.exe`, 18.89 MB) que reutiliza `randydesk-proto` y `randydesk-host` e implementa los **38 comandos IPC** (host/servicio `SYSTEM` bajo demanda, libreta de equipos retrocompatible con `%APPDATA%\RandyDesk\RandyDesk\config\`, miniaturas JPEG Data URL, presencia, cliente Cloudflare `AccessControlDO`, actualizador obligatorio en vivo desde GitHub, sesiones QUIC + Relay E2E con promoción LAN/P2P y streaming binario de parches RGBA en `tauri::ipc::Channel<InvokeResponseBody>` con cabecera LE de 24 bytes, audio WASAPI 48 kHz, transferencia cifrada de archivos, bandeja Tauri v2 + guardia de instancia única y todos los flags CLI `--service`, `--install-service`, `--uninstall-service`, `--apply-update`, `--cleanup-file`, `--host-worker`).
  - **`apps/randydesk-ui/` (nuevo):** frontend React + TypeScript + Vite + Tailwind CSS + `lucide-react` con estética **Obsidian Craft 2.0** 100% en español: barra superior *frameless* con pestañas integradas y píldora de rol, barra lateral fija con tarjeta **Este equipo**, vistas **Equipos** (Command Bar + Cuadrícula / Lista compacta + modales), **Roles y Accesos** (Panel Senior + clave personalizada + switches de política), **Ajustes** (Relay + Servicio `SYSTEM` + PIN/puerto/LAN/Tailscale/TLS), vista de **Sesión Remota** (`<canvas>` binario + Barra Flotante 2.0 + Gestor de Archivos) y pantalla bloqueante de actualización obligatoria.
  - **`Cargo.toml` (+ `Cargo.lock`):** versión incrementada `0.9.9` → `1.0.0`, añadido `"crates/randydesk-tauri"` a `members` y configurado `default-members` excluyendo `randydesk-client` legado para que `cargo build --release` genere exclusivamente el ejecutable Tauri `RandyDesk.exe`.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): exit 0, 0 errores TypeScript/Vite (`dist/assets/index-*.js` 298 kB).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: **80/80** pruebas aprobadas (`randydesk-client` 28, `randydesk-host` 27+1 `quic_loopback`, `randydesk-proto` 13, `randydesk-relay` 1 `relay_e2e`, `randydesk-tauri` 10).
  - `cargo build --release`: `target\release\RandyDesk.exe` = `19,809,792` bytes (`18.89 MB`), auditoría de cero secretos aprobada y Release `v1.0.0` publicado en `Flavio6931/randydesk`.
- **Próximos pasos:**
  - Prueba visual e interactiva en vivo de `RandyDesk v1.0.0` en el equipo de Flavio.

## 2026-12-03 — `v1.0.1`: Fix `custom-protocol` en Tauri v2 (Frontend Incrustado)
- **Causa raíz:** `crates/randydesk-tauri/Cargo.toml` no activaba el feature `tauri/custom-protocol` por defecto, haciendo que `cargo build -p randydesk-tauri --release` generara un ejecutable apuntando a `devUrl` (`http://localhost:5173`) en lugar de incrustar `apps/randydesk-ui/dist`.
- **Corrección:** Añadido `[features] default = ["custom-protocol"]` (`custom-protocol = ["tauri/custom-protocol"]`) en `crates/randydesk-tauri/Cargo.toml` y versión subida a `1.0.1`.
- **Verificación:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (80/80 OK), `cargo build -p randydesk-tauri --release` OK (`18.95 MB`), verificado por inspección binaria que `index.html`, `index-n8B8QK6Y.css` e `index-Soavc4rV.js` están incrustados en `target\release\RandyDesk.exe`. Publicado Release `v1.0.1` y actualizado asset de `v1.0.0`.


## 2026-12-04 — `v1.0.2`: Instalador Integrado en Windows (estilo RustDesk) + Auto-Actualización Blindada en `Program Files`
- **Resumen técnico:**
  - **`crates/randydesk-tauri/src/installer.rs` (nuevo):** instalador y desinstalador nativo integrado en el mismo `RandyDesk.exe` (modo portable + instalación permanente en 1 clic):
    - Copia a `C:\Program Files\RandyDesk\RandyDesk.exe` (reintentos con respaldo `.old`), crea accesos directos en Menú Inicio (`ProgramData\Microsoft\Windows\Start Menu\Programs\RandyDesk.lnk`) y Escritorio Público (`Users\Public\Desktop\RandyDesk.lnk`).
    - Registra entrada en `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\RandyDesk` vía API Win32 (`DisplayName`, `DisplayVersion`, `Publisher`, `InstallLocation`, `DisplayIcon`, `UninstallString`, `NoModify`, `NoRepair`, `EstimatedSize`) para desinstalar desde **Configuración de Windows → Aplicaciones instaladas**.
    - Guarda `ServiceConfig`, migra identidad/certificados (`--source-dir`) e instala/actualiza `RandyDeskService` (`SYSTEM`), y relanza `C:\Program Files\RandyDesk\RandyDesk.exe` des-elevado vía `explorer.exe` para que WebView2 use el perfil normal del usuario.
    - Desinstalación limpia (`--uninstall-app` / `--uninstall-app-worker`): se autocopia a `%TEMP%\RandyDesk_uninstaller.exe` para poder borrar `C:\Program Files\RandyDesk\`, quita `RandyDeskService`, accesos directos y entrada del Registro, preserva `%APPDATA%\RandyDesk` y programa auto-borrado del temporal.
  - **`crates/randydesk-tauri/src/updater.rs`:** blindado para instalaciones en `Program Files` — detiene `RandyDeskService` antes de reemplazar el binario (evita bloqueo de archivo), actualiza `DisplayVersion`/`EstimatedSize` en el Registro tras el reemplazo, relanza des-elevado vía `explorer.exe` y limpia el temporal.
  - **`crates/randydesk-tauri/src/main.rs`, `commands.rs`, `host_service.rs`:** registrados flags `--install-app`, `--uninstall-app`, `--uninstall-app-worker` y 3 comandos IPC (`get_install_status`, `install_app_to_windows`, `uninstall_app_from_windows`).
  - **`apps/randydesk-ui/` (`types/randydesk.ts`, `lib/tauri.ts`, `App.tsx`, `Sidebar.tsx`, `SettingsView.tsx`):** añadida tarjeta **Instalación en Windows** en Ajustes (estado Portable/Instalado, ruta, badges de accesos/auto-actualización, botones **Instalar en Windows** / **Reparar / Actualizar accesos** y **Desinstalar de Windows**) y botón rápido en la barra lateral cuando corre en modo portable.
  - **`Cargo.toml` (+ `Cargo.lock`):** versión incrementada `1.0.1` → `1.0.2`.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): exit 0, `dist/assets/index-CiGMZjmA.js` (`302.46 kB`) + `index-CakPmeH-.css` (`36.20 kB`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: **82/82** pruebas aprobadas (`randydesk-client` 28, `randydesk-host` 27+1, `randydesk-proto` 13, `randydesk-relay` 1, `randydesk-tauri` 12 incluidos 2 tests de `installer`).
  - `cargo build -p randydesk-tauri --release`: OK (`target\release\RandyDesk.exe` = `19.03 MB`), verificado bundle JS/CSS y flag `--install-app` incrustados + auditoría cero secretos (`ZERO_SECRETS_OK`).
- **Próximos pasos:**
  - Validar en vivo en Windows: abrir `RandyDesk v1.0.2`, pulsar **Instalar en Windows**, verificar Menú Inicio/Escritorio, entrada en **Aplicaciones instaladas** y futura auto-actualización automática.


## 2026-12-04 — `v1.0.3`: Pack Completo de Mejoras de Conexión, Estabilidad Relay y P2P
- **Resumen técnico:**
  - **`cloudflare-relay/src/worker.js`:** añadido `pickLocationHint(request)` (`sam`/`enam`/`wnam`/`weur`/`eeur`/`apac`/`oc`/`afr`) en `BridgeSessionDO` y `HostRegistryDO` para enrutar puentes en la región más cercana; caché corta en isolate para `AccessControlDO` (`policy` 30 s, `verifyKeyHash` 15 s, bypass local de `SENIOR_MASTER_KEY`, invalidación inmediata en `/api/admin/*`, `bypassCache: true` en `/api/me` y `/api/admin/*`); y `setWebSocketAutoResponse(new WebSocketRequestResponsePair("PING", "PONG"))` en `HostRegistryDO` y `BridgeSessionDO`.
  - **`crates/randydesk-proto/src/stun.rs`:** `discover_public_addr_sync` ahora dispara solicitudes STUN en paralelo a todos los servidores `DEFAULT_STUN_SERVERS` aceptando la primera respuesta válida, más `resolve_nat_keepalive_target()`.
  - **`crates/randydesk-relay/src/lib.rs`:** soporte de latido textual `"PING"` → `"PONG"` en `handle_host_channel`.
  - **`crates/randydesk-host/src/relay_agent.rs`:** timeout de conexión (`10 s`), watchdog activo contra sockets zombi (`PING`/`PONG` cada 15 s con deadline de 8 s y fallback automático a `Message::Ping` si el servidor es antiguo), backoff exponencial con jitter (`1s → 2s → 4s → 8s`), refresco dinámico de IPs LAN/Tailscale en `direct_endpoints`, keepalive NAT UDP cada ~30 s, timeouts de 10 s en puente/handshake y watchdog de cliente inactivo (`60 s`).
  - **`crates/randydesk-tauri/src/relay_session.rs` y `session.rs`:** intercambio X25519 simultáneo (`-1 RTT`, 100% compatible con hosts `v1.0.2`), timeouts explícitos (`10 s` conexión/handshake, `12 s` `READY`), watchdog de sesión congelada (`15 s` sin tráfico/Pong), reconexión rápida (`500 ms → 1.5s → 3s → 5s`), sondeo LAN + descubrimiento STUN en paralelo (`tokio::join!`) y hole punching P2P en paralelo con `JoinSet` (`8` paquetes c/ `15 ms`).
  - **`Cargo.toml` (+ `Cargo.lock`):** versión incrementada `1.0.2` → `1.0.3`.
- **Verificación ejecutada:**
  - `node --check cloudflare-relay/src/worker.js`: OK (`WORKER_JS_SYNTAX_OK`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings, 0 errores.
  - `cargo test --workspace`: **83/83** pruebas aprobadas (incluyendo `next_backoff_grows_exponentially_and_caps_at_8s` y `relay_e2e`).
  - `cargo build -p randydesk-tauri --release`: OK, bundle incrustado y cero secretos verificados.
- **Despliegue y prueba en vivo en Cloudflare:** desplegado `randydesk-relay` (`etag: 011ef021...`, `2026-12-04T19:18:00Z`) preservando `ACCESS_DO`, `BRIDGE_DO`, `HOST_DO` y `SENIOR_MASTER_KEY`. Verificado en vivo: `GET /` `200 OK`, `GET /api/me` `200`, y WebSocket `/ws/host/` `"PING"` → `"PONG"` en **83 ms** desde el borde.


## 2026-12-04 — `v1.0.4`: H.264 GPU WebCodecs, Teclado Nativo (`Win`/`Alt+Tab`), Cursor Dinámico, Zoom `1:1`, Solo Lectura y Calidad Adaptativa
- **Resumen técnico:**
  - **Backend Rust (`crates/randydesk-tauri/`):**
    - `decoder.rs`: definido `H264_ANNEXB_MAGIC` (`0xFFFF_FFFE`), `pack_h264_annexb_bytes` (cabecera 24 B LE `[frame_w, frame_h, 0xFFFF_FFFE, flags, ts_us, data_len]` + Annex-B) y `annexb_contains_keyframe` (NAL IDR 5 / SPS 7) + 2 tests unitarios.
    - `win_hook.rs` (nuevo): `KeyboardHookGuard` con `WH_KEYBOARD_LL` en `KeyboardMode::Translate` (intercepta únicamente `Win`, `Win+*`, `Alt+Tab`, `Alt+Shift+Tab`, `Alt+Esc`, `Ctrl+Esc` y `PrintScreen` cuando RandyDesk está en primer plano, sin duplicar texto DOM), liberación determinista de modificadores y `UnhookWindowsHookEx` al desactivar/perder foco/cerrar/`Drop` + 3 tests unitarios.
    - `session.rs` y `relay_session.rs`: passthrough H.264 Annex-B con flag atómico por sesión (`SessionCmd::SetH264Passthrough` solicitando `ClientMsg::RequestKeyframe`), fallback transparente a OpenH264 CPU, campo `cursor: String` en `SharedSessionState`/`SessionStateDto`, mapeo completo `cursor_kind_to_css` (13 variantes de `CursorKind` + test unitario) y manejo de `HostMsg::CursorShape` tanto en QUIC como en Relay E2E.
    - `commands.rs`, `state.rs` y `main.rs`: parámetro `h264_passthrough: Option<bool>` en `open_session`, comandos IPC `set_h264_passthrough` y `set_keyboard_capture` (total 43 comandos), desactivación del hook en `close_session`/`shutdown_all()` y suspensión/reanudación en `WindowEvent::Focused`.
    - `Cargo.toml` (+ `Cargo.lock`): versión incrementada `1.0.3` → `1.0.4`.
  - **Frontend React/TypeScript (`apps/randydesk-ui/src/`):**
    - `lib/h264WebCodecs.ts` (nuevo): `isWebCodecsH264Supported()`, `extractAvcCodecFromAnnexB()` (SPS NAL tipo 7 → `avc1.PPCCLL`, fallback `'avc1.42E01F'`) y clase `H264WebCodecsPlayer` (`hardwareAcceleration: 'prefer-hardware'`, `optimizeForLatency: true`, espera primer keyframe, descarte de deltas con `decodeQueueSize > 3`, `frame.close()` garantizado en `finally`, fallback único y `dispose()` cerrando `VideoDecoder`).
    - `types/randydesk.ts`, `lib/tauri.ts` y `App.tsx`: campo `cursor?: string` en `SessionState`, `h264Passthrough` en `openSession` (enviando `isWebCodecsH264Supported()`), y wrappers `setH264Passthrough` / `setKeyboardCapture`.
    - `views/SessionView.tsx`: recepción dual H.264 GPU (`0xFFFF_FFFE`) / RGBA con fallback automático a CPU + toast y píldora `GPU`, cursor remoto real (`style.cursor`), Zoom `Ajustar` / `1:1` scrollable manteniendo coordenadas normalizadas exactas, modo `Solo lectura` (`viewOnly`), toggle `Win / Alt+Tab` (`captureSystemKeys`, con limpieza en blur/unmount) y calidad adaptativa automática cada 3 s con restauración tras 2 ciclos estables.
- **Verificación ejecutada:**
  - Auditoría de integración 1:1 (cabecera binaria `0xFFFF_FFFE`, comandos IPC, `cursor`, cierre determinista de `VideoFrame`/`VideoDecoder`/`UnhookWindowsHookEx`): aprobada sin desajustes.
  - `npm run build` (`apps/randydesk-ui/`): exit 0, 0 errores TS (`dist/assets/index-D3vGkMs4.css` 37.03 kB, `dist/assets/index-DaEUxVd3.js` 313.03 kB).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 errores, 0 warnings.
  - `cargo test --workspace`: **89/89** pruebas aprobadas (`randydesk-client` 28, `randydesk-host` 28+1 `quic_loopback`, `randydesk-proto` 13, `randydesk-relay` 1 `relay_e2e`, `randydesk-tauri` 18).
  - `cargo build -p randydesk-tauri --release`: OK (`target\release\RandyDesk.exe` = `20,036,096` bytes / `19.11 MB`), verificado por inspección binaria que `index.html`, `index-D3vGkMs4.css` e `index-DaEUxVd3.js` están incrustados y auditoría cero secretos aprobada.
- **Próximos pasos:**
  - Probar en vivo `RandyDesk v1.0.4` en Windows (sesión H.264 GPU con píldora `GPU`, atajos `Win`/`Alt+Tab`, cursor remoto, Zoom `1:1`, Solo lectura y calidad adaptativa).


## 2026-12-04 — `v1.0.5`: Nitidez 100% Nativa por Defecto, Pantalla Adaptativa Exacta y Barra Flotante en 1 Línea
- **Causa raíz diagnosticada desde captura real:** `autoQuality` arrancaba en `true` y reducía `scalePct` a `75%` + `imageRendering: 'pixelated'` ante picos de RTT; el `<canvas>` usaba solo `max-w-full max-h-full` dejando márgenes negros alrededor si la resolución remota era menor que la ventana; y los botones de la Barra Flotante 2.0 carecían de `whitespace-nowrap shrink-0`, partiendo texto en 2 renglones.
- **Resumen técnico:**
  - **`apps/randydesk-ui/src/views/SessionView.tsx`:** `autoQuality` por defecto en `false` (siempre escala nativa `100%` y `imageRendering: 'auto'`, manteniéndose opcional en el popover de Calidad); `ResizeObserver` sobre el stage para calcular el rectángulo exacto que llena el 100% del alto/ancho disponible en modo **Adaptativa** manteniendo proporción y precisión de mouse; Barra Flotante 2.0 compacta en 1 sola línea (`flex-nowrap whitespace-nowrap shrink-0`, `top-2`); perfil `Ultra` a `quality: 100`.
  - **`apps/randydesk-ui/src/views/HostsView.tsx` y `crates/randydesk-tauri/src/config.rs`:** conexiones nuevas, rápidas y tarjetas arrancan a **100% nitidez** (`quality: 100`, `H264` 60 FPS por defecto).
  - **`crates/randydesk-tauri/src/commands.rs` y `crates/randydesk-host/src/h264_codec.rs`:** rango de `jpeg_quality` ampliado a `35..=100` y bitrate H.264 máximo subido a **8.0 Mbps** a calidad `100`.
  - **`Cargo.toml` (+ `Cargo.lock`):** versión incrementada `1.0.4` → `1.0.5`.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): exit 0 (`index-D8bcUY8G.js` 314.26 kB + `index-BYjDWaMw.css` 37.15 kB).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings, 0 errores.
  - `cargo test --workspace`: **89/89** aprobados.
  - `cargo build -p randydesk-tauri --release`: OK (`19.11 MB`), bundle embebido y cero secretos verificados.


## 2026-12-04 — `v1.0.6`: Mini-Menú 100% Nativo (`LZ4` / `H.264 GPU`) + Fix Medidor de FPS y Estado `Estático`
- **Resumen técnico:**
  - **`apps/randydesk-ui/src/views/SessionView.tsx`:** simplificado el popover de Calidad (-228 líneas) a un mini-menú limpio `100% Nativo` (`whitespace-normal`, sin desborde) con 2 modos siempre a escala/calidad `100%` (`Nitidez nativa LZ4` sin pérdida y `Fluido GPU H.264` 60 FPS) + slider de volumen de audio remoto. Cuando la sesión está conectada y la pantalla no tiene cambios, muestra `Estático` (con tooltip *"Pantalla sin cambios · ahorrando red (0 KB/s)"*) en vez de `0 FPS`.
  - **`apps/randydesk-ui/src/views/HostsView.tsx` y `crates/randydesk-tauri/src/config.rs`:** `Lz4Rgba` (100% sin pérdida) como códec por defecto en conexión rápida y equipos nuevos.
  - **`crates/randydesk-tauri/src/session.rs`:** añadido `last_frame_at: Option<Instant>` y `update_fps_window(...)` para evitar que el primer cuadro tras una pausa de pantalla estática divida `1 / elapsed` mostrando `0 FPS`, y volver limpiamente a reposo tras 2.2 s sin cambios.
  - **`Cargo.toml` (+ `Cargo.lock`):** versión incrementada `1.0.5` → `1.0.6`.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): exit 0 (`index-CzlEcYu_.js` 310.32 kB + `index-B7XawaTl.css` 36.75 kB).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings.
  - `cargo test --workspace`: **89/89** aprobados.
  - `cargo build -p randydesk-tauri --release`: OK, bundle embebido y cero secretos verificados.


## 2026-12-04 — `v1.0.7`: Gestor de Archivos Pro (Progreso MB/s + Drag & Drop) + Hardening de Seguridad (SHA-256 / X25519 / ACLs)
- **Resumen técnico:**
  - **Progreso en vivo y Drag & Drop:**
    - `crates/randydesk-tauri/src/file_transfer.rs`: `TransferTracker` compartido + `FileTransferProgressDto` (`transfer_id`, `direction`, `file_name`, `bytes_done`, `total_bytes`, `percent`, `speed_bps`, `status`) actualizado en cada bloque de `128 KiB` en subidas y descargas + test unitario.
    - `crates/randydesk-tauri/src/session.rs`, `relay_session.rs`, `commands.rs`, `main.rs`: `transfers` en `SessionStateDto` y nuevo comando IPC `upload_dropped_files(session_id, local_paths, remote_dir)`.
    - `apps/randydesk-ui/src/` (`types/randydesk.ts`, `lib/tauri.ts`, `components/FileManagerDrawer.tsx`, `views/SessionView.tsx`): barras de progreso en vivo (`%`, `MB/MB`, `MB/s`) en el Gestor y en píldora flotante + `subscribeWindowFileDrop` (`onDragDropEvent`) con overlay visual *"Suelta para enviar al equipo remoto"*.
  - **Seguridad nivel bancario:**
    - `crates/randydesk-proto/src/e2e.rs`, `crates/randydesk-host/src/relay_agent.rs`, `crates/randydesk-tauri/src/relay_session.rs`: `E2eCipher::try_from_handshake` exigiendo `shared.was_contributory()` (RFC 7748) + test contra clave nula.
    - `crates/randydesk-tauri/src/updater.rs`: cálculo SHA-256 en streaming durante descarga y verificación obligatoria en tiempo constante contra `RandyDesk.exe.sha256` para Releases `>= 1.0.7` + test unitario.
    - `crates/randydesk-host/src/win_service.rs`: `harden_program_data_acl` con SIDs universales (`*S-1-5-18`, `*S-1-5-32-544`, `*S-1-5-11`) restringiendo escritura en `C:\ProgramData\RandyDesk\` y lectura de `host_key.der`/`host_claim_token.txt` solo a `SYSTEM`/`Administrators`.
  - **`Cargo.toml` (+ `Cargo.lock`):** versión incrementada `1.0.6` → `1.0.7`.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): exit 0 (`index-ITIsBvVp.js` + `index-nvq5cW8t.css`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings.
  - `cargo test --workspace`: **92/92** pruebas aprobadas.
  - `cargo build -p randydesk-tauri --release`: OK, `RandyDesk.exe.sha256` generado, bundle embebido y cero secretos verificados.

## 2026-12-07 — Fix Crítico de Desconexiones y Fluidez QUIC/P2P + Relay E2E (`v1.0.8`)
- **Diagnóstico (Root-Cause First):**
  - Verificados en vivo `RandyDeskService` local (`832618306`, estable en TCP `23115` sin cortes) y Cloudflare `BridgeSessionDO` (entrega hasta 6 MiB sin cierres).
  - Confirmados 3 bugs críticos responsables del ciclo infinito *"se conecta y se desconecta"* bajo LZ4 100% nativo (`DESKTOP-U4MVG76`, `DESKTOP-HPHK3E7`):
    1. `read_msg` (`framing.rs`) usaba `read_exact` (NO cancel-safe) dentro de `tokio::select! { biased; }` en cliente (`randydesk-tauri/src/session.rs`, `randydesk-client/src/net.rs`) y host (`randydesk-host/src/session.rs`): cada vez que ratón 90 Hz, audio 20 ms, cursor 50 ms o ping 2 s cancelaba una lectura multi-paquete LZ4, se perdían bytes parciales y fallaba con `FrameTooLarge`/desincronización.
    2. `session_supervisor` regresaba a Relay reiniciando `direct_probe_started = false` sin enfriamiento, provocando un bucle infinito `Relay → SwitchToDirect → caída QUIC → Relay`.
    3. En Relay E2E (`relay_agent.rs`), frames LZ4 grandes bloqueaban `writer_task` impidiendo enviar `HostMsg::Pong`, audio y cursor; y `RELAY_SESSION_IDLE_TIMEOUT` (`15s`) coincidía con `ws_ping_ticker` (`15s`) mientras el auto-`"PONG"` de Cloudflare ocultaba hosts colgados.
- **Cambios aplicados (`v1.0.8`):**
  - `crates/randydesk-proto/src/framing.rs` & `lib.rs`: nuevo `FramedReader<R>` 100% cancel-safe con reutilización de buffer y tests bajo preempción continua de `select!`.
  - `crates/randydesk-host/src/session.rs`: `FramedReader` en `ctrl_recv`, escritor dedicado `video_writer_task` (cero Head-of-Line blocking sobre entrada/control) y backpressure en `spawn_capture_worker` para todos los códecs.
  - `crates/randydesk-host/src/relay_agent.rs`: `split_video_frame_for_relay` (lotes `<= 256 KiB` para LZ4/JPEG, intercalando `ctrl_rx` entre lotes, 100% retrocompatible).
  - `crates/randydesk-host/src/tls.rs`: fallback seguro a `%APPDATA%` si `ProgramData\host_key.der` tiene ACL solo para `SYSTEM`/`Admin` en modo no elevado.
  - `crates/randydesk-tauri/src/session.rs`, `relay_session.rs` & `crates/randydesk-client/src/net.rs`: `FramedReader` en `ctrl_recv`/`video_recv`, circuito `direct_probe_cooldown` (`30s → 120s → Relay fijo`, reset si QUIC sano `>= 120s`) y watchdog Relay `25s` sobre actividad real del host.
  - `crates/randydesk-host/tests/quic_loopback.rs` & `crates/randydesk-relay/tests/relay_e2e.rs`: pruebas de estrés end-to-end HD LZ4 + cambio en vivo a H.264 bajo preempción cada 4 ms y Relay E2E fragmentado con Pongs continuos.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.87s`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings).
  - `cargo test --workspace`: **98/98 passed** (0 failed).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.25 MB`, SHA-256 `ef089949cb452baace88ff9cdaa129dbd7582fb2169f71e11dc1b0c6f0e9c8eb`).
- **Próximos pasos:** Actualizar equipos a `v1.0.8` y validar fluidez en vivo por QUIC/P2P directo y Relay E2E.

## 2026-12-07 — Motor 30 FPS Estables + `VideoQoS` ABR estilo RustDesk (`v1.0.9`)
- **Investigación REA en RustDesk:** Inspeccionado `C:\Program Files\RustDesk\librustdesk.dll` (`41.4 MB`, 346 exports PE + strings de `video_qos.rs`/`video_service.rs`: `FPS = 30`, `spf`, `fps= ratio= reduce_bitrate=`, `video_service::static_refresh`, `FullSpeedFps`, `AutoAdjustFps`).
- **Cambios aplicados (`v1.0.9`):**
  - `crates/randydesk-proto/src/message.rs` & `lib.rs`: constante universal `STABLE_TARGET_FPS = 30`.
  - `crates/randydesk-host/src/video_qos.rs` (nuevo): `WinTimerResolutionGuard` (`timeBeginPeriod(1)`/`timeEndPeriod(1)` vía `winmm.dll`), `FramePacer` sin deriva (`spf = 33_333 µs`), y `VideoQoS` ABR (`ratio 1.0 → 0.25` priorizando 30 FPS sobre bitrate en congestión y recuperando FPS antes que bitrate al despejarse la red) + 3 pruebas unitarias.
  - `crates/randydesk-host/src/capture.rs`: omite `CopyResource`/`Map` en actualizaciones DXGI de solo cursor (`LastPresentTime == 0` tras el primer cuadro) y acota drenaje a 4 frames.
  - `crates/randydesk-host/src/h264_codec.rs`, `session.rs`, `relay_agent.rs`: telemetría real de duración de envío + backpressure hacia `VideoQoS`, tope universal `30 FPS`, y `encode_with_ratio` (`6.0 Mbps` @ 30 FPS escalable por ABR).
  - `crates/randydesk-tauri/src/commands.rs`, `config.rs`, `session.rs`, `relay_session.rs`: tope universal `30 FPS`, `H264` por defecto en nuevos hosts (como RustDesk) y `count_unique_frame` por `frame_id` para evitar FPS inflados en lotes fragmentados de Relay + prueba unitaria.
  - `apps/randydesk-ui/src/views/HostsView.tsx` & `SessionView.tsx`: ambos modos (`Fluido GPU H.264 30 FPS · ABR` primero y `Nitidez nativa LZ4 30 FPS · Sin pérdida`) unificados a 30 FPS estables.
- **Verificación ejecutada:**
  - `npm run build`: OK (`1.76s`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings).
  - `cargo test --workspace`: **102/102 passed** (0 failed).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.30 MB`, SHA-256 `27eccd135f661c21fcecefe87235a440385806dcec84419bd7acaaa88be5817c`).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.9` y validar en vivo la estabilidad de 30 FPS + ABR.

## 2026-12-08 — Fix Sentido de Rueda del Mouse y Touchpad (`v1.0.10`)
- **Causa raíz:** El evento DOM `WheelEvent` (`deltaY > 0` = bajar) tiene signo vertical inverso al API Win32 `MOUSEEVENTF_WHEEL` (`mouseData > 0` = subir, `WHEEL_DELTA = 120`).
- **Cambios aplicados (`v1.0.10`):**
  - `crates/randydesk-tauri/src/commands.rs`: `dom_wheel_to_win32` invierte `delta_y` con validación de finitud y clamping seguro sin overflow, conservando `delta_x` horizontal + prueba de regresión `converts_dom_wheel_signs_to_win32_without_overflow`.
  - `apps/randydesk-ui/src/views/SessionView.tsx`: `handleWheel` normaliza `e.deltaMode` (píxeles/líneas/páginas) a escala nativa `WHEEL_DELTA = 120` preservando desplazamientos finos de touchpad.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.55s`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings).
  - `cargo test --workspace`: **103/103 passed** (0 failed).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.30 MB`, SHA-256 `9683c3ea8f685183438a3ade973f2e142f2d008e29357de31675cc3d115fd21c`).
- **Próximos pasos:** Actualizar a `v1.0.10` y validar scroll natural en vivo.


## 2026-12-08 — Bloqueo de Entrada Física Remota en 1 Clic + Ajustes Limpios por Rol Senior (`v1.0.11`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `1.0.11`.
  - [message.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/message.rs): añadida variante `ClientMsg::SetBlockRemoteInput(bool)` al final del enum (100% compatible con `PROTOCOL_VERSION = 5`) + cobertura en `roundtrip_client_and_host_messages`.
  - [input_block.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/input_block.rs) (nuevo), [lib.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/lib.rs), [session.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs) y [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs): gestor ref-counted con hilo dedicado `randydesk-input-block` (`WH_KEYBOARD_LL` + `WH_MOUSE_LL`) que bloquea entrada física local dejando pasar siempre los eventos remotos marcados con `RANDYDESK_INPUT_EXTRA_INFO` y las liberaciones `KEYUP`/`*BUTTONUP`; guardia RAII `RemoteInputBlockGuard` por sesión en QUIC y Relay con desbloqueo automático en `Drop` + 3 pruebas unitarias.
  - [session.rs (tauri)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/session.rs), [relay_session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/relay_session.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs) y [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs): comando IPC `set_block_remote_input`, preservación de estado durante promociones Relay ↔ QUIC directo y reinicio automático en caídas de red reales.
  - [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts) y [SessionView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SessionView.tsx): botón de 1 clic **Bloquear PC** en la barra flotante (sin atajo de teclado, por preferencia explícita del usuario) con indicador rojo activo, píldora clickable si la barra está contraída y sincronización automática al desconectar.
  - [App.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/App.tsx) y [SettingsView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SettingsView.tsx): **Opción A** en Ajustes — oculta URL del Relay, botones `Solo LAN`/`Guardar Relay` e identidad técnica (`IP LAN`, `Tailscale`, `Huella TLS`) a usuarios no Senior mostrando solo una tarjeta limpia de conexión automática; disponibles en un acordeón colapsado `Red y Relay avanzado [SENIOR]` exclusivo para rol Senior.
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.44s`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings).
  - `cargo test --workspace`: **106/106 passed** (0 failed).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.35 MB`, SHA-256 `be9f6d950bf1920e790e7375a2e461690699c44bd622ee58bb9d963fcbda8f6f`).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.11` y validar en vivo el botón **Bloquear PC** (y desbloqueo automático al desconectar) junto con la vista limpia de Ajustes por rol.


## 2026-12-08 — Login Senior/Junior por Usuario y Contraseña, Principal Protegido, Telemetría Cloudflare y Ajustes Compactos (`v1.0.12`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `1.0.12`.
  - [worker.js](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/cloudflare-relay/src/worker.js): añadidas tablas SQLite `sessions` (+ índice `idx_sessions_user_id`) y `usage_daily` en `AccessControlDO`; endpoints `POST /api/login` (rate-limit `10/min`, verificación SHA-256 en tiempo constante desde secretos cifrados `env.SENIOR_USERNAME`/`env.SENIOR_PASSWORD` + fallback a usuarios SQLite con tokens revocables `rd_sess_*`), `POST /api/logout` y `GET /api/admin/usage` (exclusivo Senior con batching de métricas en isolate + conteo de tráfico y sesiones en `BridgeSessionDO`); protección estricta de `master_senior` (`protected: true`, HTTP `403` en `PATCH`/`DELETE`, preservando `SENIOR_MASTER_KEY` legado y purgando `sessions` al revocar o eliminar). Desplegado en producción sobre `randydesk-relay.copiaste2024.workers.dev`.
  - [access.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/access.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs) y [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs): añadidos `ManagedUser.protected`, `LoginResp`, `ServerUsageDto`, clientes HTTP `api_login`/`api_logout`/`fetch_admin_usage` y comandos IPC `login_access_credentials` (almacena únicamente `resp.token`, nunca la contraseña) y `admin_get_server_usage`; actualizado `clear_access_key` para revocar el token previo en el servidor (`POST /api/logout`) + 4 pruebas unitarias en `access::tests`.
  - [randydesk.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/types/randydesk.ts), [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts), [AccessView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/AccessView.tsx) y [SettingsView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SettingsView.tsx): acceso dual (`Usuario y contraseña` + `Clave directa`) con botón `Cerrar sesión`, panel Senior de consumo diario UTC de Cloudflare (barras Workers/DO con umbrales semánticos, `Quedan X`, sesiones, tráfico `Ilimitado ($0/GB)` y reinicio UTC), insignia `PRINCIPAL · PROTEGIDO` ocultando acciones destructivas para cuentas protegidas, tarjeta `Conexión en la nube` compacta de 1 fila + tira de consumo Senior, y traslado de `Puerto local QUIC (UDP)` dentro del acordeón colapsado `Red y Relay avanzado [SENIOR]`.
- **Verificación ejecutada:**
  - Auditoría de seguridad y secretos: **0** credenciales, contraseñas o nombres de usuario reales en el repositorio, `git diff` y `dist/`.
  - Pruebas Cloudflare Worker: **13/13** locales (`node:sqlite`) + **7/7** checks HTTP en vivo contra `https://randydesk-relay.copiaste2024.workers.dev`.
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.43s`, 1597 módulos).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings).
  - `cargo test --workspace`: **110/110 passed** (0 failed).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.40 MB`, `20,346,880` bytes, SHA-256 `bb6c05ee0d5762d10bc98fa5d721390674c86d017c4ab997971b826ece04fd5a`).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.12` vía auto-actualizador y validar en vivo login por usuario/contraseña, protección de cuenta principal, telemetría Cloudflare y Ajustes compactos.


## 2026-12-08 — Minimizar / Ocultar en Bandeja del Sistema (`v1.0.13`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `1.0.13`.
  - [config.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/config.rs) y [state.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/state.rs): agregado `#[serde(default)] pub minimize_to_tray: bool` (default `false`) con prueba de retrocompatibilidad y roundtrip `minimize_to_tray_defaults_false_and_roundtrips_true`, `allow_exit: AtomicBool`, `minimize_to_tray_enabled()` y `prepare_exit()`.
  - [tray.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/tray.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs) y [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs): evento Win32 `Local\RandyDesk_ForceExitEvent_v1` disparado desde `close_other_gui_instances()` y escuchado junto a `RESTORE_INSTANCE_EVENT` mediante `WaitForMultipleObjects`/`WaitForSingleObject` sin pasar handles inválidos y con `CloseHandle` garantizado; menú de bandeja (`Abrir RandyDesk` / `Ocultar en bandeja` / `Salir de RandyDesk`); comandos IPC `set_minimize_to_tray` (con rollback si falla `save_settings`) y `hide_to_tray` (total 49 comandos IPC); `WindowEvent::CloseRequested` oculta la ventana y suspende `keyboard_hook` cuando `!allow_exit && minimize_to_tray_enabled()`, permitiendo siempre cierres intencionales (`prepare_exit()` en menú salir, `ForceExitEvent`, `apply_update_now`, `install_app_to_windows`, `uninstall_app_from_windows` y `relaunch_as_admin`).
  - [randydesk.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/types/randydesk.ts), [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts), [TitleBar.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/components/TitleBar.tsx), [App.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/App.tsx), [AccessView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/AccessView.tsx) y [SettingsView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SettingsView.tsx): botón `Enviar a la bandeja` en `TitleBar` + tooltip dinámico en `X`, sección local `Comportamiento en este equipo · Bandeja del sistema` (`Solo este PC`) en el Panel Senior y fila compacta sincronizada en `SettingsView` con actualización optimista y rollback.
- **Verificación ejecutada:**
  - Auditoría independiente (paridad IPC, seguridad Win32 `WaitForMultipleObjects`/`CloseHandle`/`ForceExitEvent`, seguridad de salida y UI 100% en español sin secretos): OK.
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.72s`, 1597 módulos).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings).
  - `cargo test --workspace`: **111/111 passed** (0 failed).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.46 MB`, `20,403,200` bytes, SHA-256 `5e109256da709a1359574843dd984655ad3302de2ac6aab7aa7cc8292ec60a4c`).
- **Próximos pasos:** Actualizar equipos a `v1.0.13` vía auto-actualizador y validar en vivo ocultación a bandeja, restauración y cierre limpio.


## 2026-12-09 — Avisos Locales/Remotos de Permisos `SYSTEM`, Detección UIPI en Vivo e Instalación Remota (`v1.0.14`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `1.0.14`.
  - [lib.rs (proto)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs) y [message.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/message.rs): subido `PROTOCOL_VERSION = 6` (`MIN_PROTOCOL_VERSION = 1`), añadidas al final de los enums las variantes `ClientMsg::RequestRemoteInstall` y `HostMsg::PrivilegeState { is_system, is_elevated, uipi_blocked }` con verificación roundtrip `bincode`.
  - [input.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/input.rs), [win_service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/win_service.rs), [session.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs) y [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs): añadida detección UIPI en tiempo real `is_uipi_currently_blocked()` (detectando `ERROR_ACCESS_DENIED` tanto en `OpenProcess` como en `OpenProcessToken` con cierre determinista de handles), `request_remote_install_elevated()` (no-op en `SYSTEM`, enfriamiento de 15 s anti-spam UAC y ruteo automático `--install-app` / `--install-service` ejecutado en `spawn_blocking`), emisión inicial de `HostMsg::PrivilegeState` y ticker de 500 ms exclusivamente cuando `client_version >= 6 && !is_system && !is_elevated`, más `ActiveRelayUrlGuard` con generación `AtomicU64` resistente a reinicios solapados + pruebas unitarias y E2E (`quic_loopback.rs`, `relay_e2e.rs`).
  - [session.rs (tauri)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/session.rs), [relay_session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/relay_session.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs) y [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs): propagación de `remote_is_system`, `remote_is_elevated` y `remote_uipi_blocked` en `SessionStateDto`/`SharedSessionState` (QUIC y Relay, reiniciando `remote_uipi_blocked` al reconectar) + comando IPC `request_remote_install` (total 50 comandos IPC) y prueba unitaria.
  - [randydesk.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/types/randydesk.ts), [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts), [App.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/App.tsx) y [SessionView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SessionView.tsx): tira ámbar local descartable para todos los roles (Cliente, Junior, Senior) con acción de 1 clic (`Instalar en Windows` / `Iniciar servicio SYSTEM` / `Activar servicio SYSTEM`) y auto-ocultado cuando corre `SYSTEM`; en sesión remota, barra flotante de 1 línea preservada con píldora clickable `Sin SYSTEM`, aviso flotante UIPI bajo la barra con reinicio automático en nuevos bloqueos (`false -> true`) y botón `Instalar servicio SYSTEM en PC remota` en `Acciones`.
- **Verificación ejecutada:**
  - Auditoría independiente (compatibilidad wire v6/bincode, cierre de handles Win32, cooldown 15 s y `spawn_blocking`, fix de carrera generacional en `ActiveRelayUrlGuard`, paridad IPC/TS/UI y escaneo de 0 secretos): OK.
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.60s`, 1597 módulos, `dist/assets/index-D5aDN1xa.js` `344.48 kB`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings, incluye `randydesk-client`).
  - `cargo test --workspace`: **115/115 passed** (0 failed: 28 `randydesk-client`, 38 unit + 2 `quic_loopback` `randydesk-host`, 16 `randydesk-proto`, 2 `relay_e2e` `randydesk-relay`, 29 `randydesk-tauri`).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.52 MB`, `20,464,128` bytes, SHA-256 `8b504e1dd98b76f79a19e3acea5207eb329ad13c4901831d7bc26c0a00ccc043`).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.14` vía auto-actualizador y validar en vivo avisos locales/remotos `SYSTEM`, alerta UIPI sobre Administrador de tareas/UAC y solicitud remota de instalación.



## 2026-12-09 — Transferencia Máxima LAN y Disco (`v1.0.15`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `1.0.15` y feature `Win32_Networking_WinSock` en `windows`.
  - [lib.rs (proto)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs) y [framing.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/framing.rs): subido `PROTOCOL_VERSION = 7` (`MIN_PROTOCOL_VERSION = 1`, `bincode` 100% retrocompatible), añadidos `FILE_CHUNK_SIZE_DIRECT = 1 MiB` y `FILE_IO_BUFFER_BYTES = 4 MiB` (manteniendo `FILE_CHUNK_SIZE = 128 KiB` en Relay/`< v7`), optimizado `write_msg` a una única asignación contigua sin `flush()` redundante y ajustado shrink de `FramedReader` a `8 MiB -> 2 MiB`.
  - [service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/service.rs), [tls.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/tls.rs), [files.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/files.rs), [session.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs), [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs) y [quic_loopback.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/tests/quic_loopback.rs): `tune_udp_socket_buffers` (`SO_SNDBUF`/`SO_RCVBUF` `4 MiB` + test `getsockopt`), transporte QUIC a `32/16/32 MiB` + `BbrConfig` + `MtuDiscoveryConfig`; stream bidireccional dedicado de archivos v7 con prioridades `ctrl=+10`, `video=+5`, `file=-10` (materializado con `HostMsg::Pong(0)` y RAII `AbortOnDrop`), fallback `< v7` en `128 KiB` y Relay priorizando control y video sobre archivos; E/S en disco de `4 MiB` (`BufReader`/`BufWriter`) en hilos dedicados con canal acotado(16), `set_len(total_size)` cuando `> 0`, `flush()` + `drop(writer)` antes de `fs::rename` y limpieza determinista de `.rdpart`.
  - [file_transfer.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/file_transfer.rs), [session.rs (tauri)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/session.rs), [relay_session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/relay_session.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs) y [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs): afinación UDP `4 MiB` (cliente directo + STUN) y QUIC `32/16/32 MiB` + `BbrConfig` + `MtuDiscoveryConfig`; aceptación de bi-stream dedicado en `host_version >= 7` con prioridad `-10`, subidas/descargas de `1 MiB` y control prioritario (`file_ctrl_rx` > `xfer_rx`); Relay E2E en `128 KiB` con `cmd_rx` prioritario (`biased;`); E/S de disco `4 MiB` + `set_len` + `drop(writer)` previo a `fs::rename`; velocidad EMA (`>= 400 ms`) + `eta_secs` y comando IPC `cancel_file_transfer` (total 51 comandos IPC).
  - [randydesk.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/types/randydesk.ts), [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts), [format.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/format.ts), [SessionView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SessionView.tsx) y [FileManagerDrawer.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/components/FileManagerDrawer.tsx): `eta_secs`, `cancelFileTransfer`, `formatEta`, ETA inline, botón cancelar `X` con toast y supresión de toast de error al cancelar (100% español).
- **Verificación ejecutada:**
  - Auditoría independiente completa (protocolo v7/`bincode`, UDP 4 MiB + QUIC 32/16/32 MiB BBR + MTU, stream dedicado + prioridades `+10/+5/-10` + fallback `< v7` + Relay `biased;`, disco Windows `set_len`/`BufWriter`/`drop` antes de `rename`/`.rdpart`, paridad IPC/UI y 0 secretos en diff y `dist/`): OK.
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.76s`, 1597 módulos, `dist/assets/index-D_NE8Jrw.js` `346.86 kB`, `dist/assets/index-iPr3Rv-0.css` `38.80 kB`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings, incluye `randydesk-client`).
  - `cargo test --workspace`: **121/121 passed** (0 failed: 28 `randydesk-client`, 40 unit + 3 `quic_loopback` `randydesk-host`, 16 `randydesk-proto`, 2 `relay_e2e` `randydesk-relay`, 32 `randydesk-tauri`).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.69 MB`, `20,643,328` bytes, SHA-256 `46687aa5ff6333ef05e3f097956b5b0754e3f94bfff98d7e0269e49cdb9a221c`).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.15` vía auto-actualizador y validar en vivo transferencias LAN/P2P de archivos grandes con velocidad EMA + ETA, cero lag de control y cancelación limpia.



## 2026-12-09 — Drop Exacto en Ventana Abierta/Escritorio/Papelera y Auto-Actualizador Rápido (`v1.0.16`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`): versión `1.0.16` y 6 features nuevas en `windows 0.58` (`Win32_System_Environment`, `Win32_System_Ole`, `Win32_System_Pipes`, `Win32_System_Variant`, `Win32_UI_HiDpi`, `Win32_UI_Shell_Common`).
  - [lib.rs (proto)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs): subido `PROTOCOL_VERSION = 8` (`MIN_PROTOCOL_VERSION = 1`, variantes `bincode` intactas), añadidos `DROP_AT_PREFIX = "__DROP_AT__:"`, `encode_drop_at_dir` (clamp `[0.0, 1.0]` y `NaN -> 0.5`) y `parse_drop_at_dir` + 2 tests unitarios.
  - [drop_target.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/drop_target.rs) (nuevo), [lib.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/lib.rs), [files.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/files.rs), [session.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs), [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs) y [win_service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/win_service.rs): conciencia HiDPI `Per-Monitor Aware V2` (`enable_per_monitor_dpi_awareness`), `resolve_active_user_desktop()` bajo `SYSTEM` vía `WTSQueryUserToken` + `SHGetKnownFolderPath(FOLDERID_Desktop)` (evitando `systemprofile` también en `default_browse_dir()`), resolución de ventana abierta del Explorador (`IShellWindows` + `ShellTabWindowClass` en pestañas Win11) y Papelera (`FOLDERID_RecycleBinFolder` / `{645FF040-5081-101B-9F08-00AA002F954E}`) con RAII (`ComAptGuard`, `CoTaskMemGuard`, `PidlGuard`, `HandleGuard`, `EnvBlockGuard`), fast-path en proceso + `CreateProcessAsUserW` (`CreateEnvironmentBlock` + `CREATE_NO_WINDOW` + pipe sin deadlock + timeout acotado con `TerminateProcess`), envío seguro a Papelera (`--recycle-file` validado por `is_safe_recycle_staging_path`, `SHFileOperationW` UTF-16 doble NUL `FO_DELETE | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI` y limpieza determinista de `randydesk_recycle_<id>` en éxito/error/cancelación/drop), `handle_client_msg_*_with_monitor` cableado en QUIC y Relay + 7 tests nuevos; `refresh_service_after_binary_update()` en `win_service.rs` sin recopiar binario ni ejecutar `icacls.exe`.
  - [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs), [session.rs (tauri)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/session.rs), [relay_session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/relay_session.rs) y [updater.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/updater.rs): manejo temprano y silencioso de `--probe-drop-target <x> <y>` (`i32` con soporte de negativos) y `--recycle-file <path>`; `upload_dropped_files` con `drop_x_norm`/`drop_y_norm` y saneamiento `sanitize_upload_remote_dir` en QUIC y Relay para retrocompatibilidad `< v8`; auto-actualizador rápido (`BACKGROUND_CHECK_INTERVAL = 20 s`, `HEAD` redirect sin roundtrip a `api.github.com`, `BufWriter` `1 MiB`, descarga paralela `.exe` + `.sha256` con `tokio::join!` manteniendo SHA-256 obligatorio `>= 1.0.7` y validación PE `MZ`, detención condicional de `RandyDeskService` solo en `Running | Pending`, eliminación de `sleep(400 ms)` y `refresh_service_after_binary_update()`) + 5 tests nuevos.
  - [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts) y [SessionView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SessionView.tsx): extracción de `payload.position` en `onDragDropEvent`, normalización `/ devicePixelRatio` al `canvas.getBoundingClientRect()` con respaldo `lastDropPosRef` y textos 100% en español.
- **Verificación ejecutada:**
  - Auditoría independiente completa (protocolo v8/`bincode`, HiDPI, `resolve_active_user_desktop` sin `systemprofile`, `IShellWindows`/`ShellTabWindowClass`/Papelera + RAII, `CreateProcessAsUserW` sin deadlock, seguridad `--recycle-file` + limpieza staging, flags CLI tempranos, retrocompatibilidad `< v8`, actualizador rápido + SHA-256 obligatorio, UI y 0 secretos en diff/`dist/`): OK.
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.66s`, 1597 módulos, `dist/assets/index-DYSw4tsw.js` `347.70 kB`, `dist/assets/index-iPr3Rv-0.css` `38.80 kB`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings, incluye `randydesk-client`).
  - `cargo test --workspace`: **135/135 passed** (0 failed: 28 `randydesk-client`, 47 unit + 3 `quic_loopback` `randydesk-host`, 18 `randydesk-proto`, 2 `relay_e2e` `randydesk-relay`, 37 `randydesk-tauri`).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `19.77 MB`, `20,725,248` bytes, SHA-256 `3bec8e25a95d3d7290c28cfc5df2521335b6ef02fd543245ffcd1d2333668c77`).
  - Smoke test real binario Release (`windows_subsystem = "windows"`): `--probe-drop-target 500 500` → `DIR:C:\Users\Flavio\Desktop` (exit `0`, `22 ms`, sin ventana); `--probe-drop-target -10 10` → `DIR:C:\Users\Flavio\Desktop` (exit `0`, `14 ms`); `--recycle-file "C:\Windows\System32\notepad.exe"` → rechazado (exit `1`, ruta de staging no permitida).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.16` vía auto-actualizador rápido y validar en vivo drop exacto sobre carpetas abiertas del Explorador (Win11 pestañas), Papelera y Escritorio bajo `SYSTEM`.




## 2026-12-10 — Bloq Mayús Real, Portapapeles Universal (`Ctrl+C`/`Ctrl+V`) y Chat en Vivo con Puente `SYSTEM` (`v1.0.17`)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) y `crates/randydesk-host/Cargo.toml`: versión `1.0.17`, feature `Win32_System_Memory` en `windows 0.58` y `zune-jpeg.workspace = true` en `randydesk-host`.
  - [lib.rs (proto)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/lib.rs) y [message.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-proto/src/message.rs): subido `PROTOCOL_VERSION = 9` (`MIN_PROTOCOL_VERSION = 1`), añadidos `ClipboardImageFormat::{Lz4Rgba, Jpeg}`, `ClipboardImagePayload` y las variantes estrictamente al final de cada enum para compatibilidad `bincode`: `InputEvent::LockStates`, `ClientMsg::{ClipboardImage, ChatMessage}` y `HostMsg::{ClipboardImage, ChatMessage}` + test roundtrip v9.
  - [input.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/input.rs), [clipboard.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/clipboard.rs), [chat.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/chat.rs) (nuevo), [service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/service.rs), [session.rs (host)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/session.rs), [relay_agent.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/relay_agent.rs) y [win_service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-host/src/win_service.rs): `read_local_lock_states()` + inyección diferencial de `InputEvent::LockStates` (`GetKeyState(vk) & 1`, con `RANDYDESK_INPUT_EXTRA_INFO`); portapapeles universal texto/imagen/archivos `CF_HDROP` (`CloseClipboard` + `GlobalUnlock` RAII, filtro `is_file()`, LZ4 RGBA y JPEG adaptativo con downsample 2×2 en `1..=4096 px`, techos `8 MiB` LAN / `700 KiB` Relay para imágenes y `2 MiB` LAN / `700 KiB` Relay para texto bajo el límite 1 MiB de Cloudflare Workers, `echo_grace_until` 350 ms contra Win11 Clipboard History, decodificación fuera del lock con aplicación atómica en `spawn_blocking`); módulo `chat.rs` con `HostChatHub` (sanitización/truncado seguro UTF-8 a `2000` chars, anillo de `200` mensajes) y servidor Named Pipe `\\.\pipe\RandyDeskHostChat_v1` lanzado con RAII en `run_host_worker` (SDDL `SY/BA/IU`, `reject_remote_clients(true)`, `LocalFree` RAII, lectura acotada cancel-safe); compuerta `client_version >= 9` en QUIC y Relay + tests unitarios.
  - [host_chat.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/host_chat.rs) (nuevo), [host_service.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/host_service.rs), [state.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/state.rs), [tray.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/tray.rs), [session.rs (tauri)](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/session.rs), [relay_session.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/relay_session.rs), [commands.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/commands.rs) y [main.rs](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/crates/randydesk-tauri/src/main.rs): sincronización real de `Bloq Mayús`/`Num`/`Despl` (`>= v9` sin toggle ciego, fallback `< v9` intacto) al autenticar, activar captura, recuperar foco, pulsar tecla de bloqueo y ante drift FIFO; `SessionClipboardSync` (jerarquía acíclica `poll_lock -> state`) con aplicación atómica anti-eco y encolado FIFO unificado en `cmd_tx` pre-`Ctrl+V`, detección `ctrl_only` inmune a `AltGr`, limpieza en `Ctrl+C`/`Ctrl+X` y subida `CF_HDROP` hacia `encode_drop_at_dir(last_mouse_norm)` emitiendo `"session-paste-notice"`; `HostChatBridge` (embebido + cliente Named Pipe `SYSTEM` cancel-safe, watermark inicial sin restaurar ventana por historial viejo y reinicio automático de marca tras reinicio de servicio/hub) emitiendo `"host-chat-message"` + `tray::restore_window_for_chat` solo en `from_remote == true`; 4 comandos IPC nuevos (`send_session_chat`, `get_host_chat_messages`, `send_host_chat_reply`, `clear_host_chat` -> total **55 comandos IPC**) + 12 tests nuevos.
  - [randydesk.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/types/randydesk.ts), [tauri.ts](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/lib/tauri.ts), [SessionView.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/views/SessionView.tsx), [HostChatWidget.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/components/HostChatWidget.tsx) (nuevo) y [App.tsx](file:///c:/Users/Flavio/Desktop/H4CK/Flavio/randydeskt/apps/randydesk-ui/src/App.tsx): filtro `e.repeat` para teclas de bloqueo, toasts de `"session-paste-notice"`, panel lateral `Chat con remoto` (`340px`, badge no leídos, 3 chips rápidos de soporte, aviso `Requiere v1.0.17 en remoto` solo cuando está conectado a `< v9`, aislamiento de teclado con `!chatOpen` en `shouldCaptureSystemKeys` y `stopPropagation`), y `HostChatWidget` flotante (`"Chat con soporte"`, píldora minimizada sin auto-abrir historial viejo, auto-apertura en mensajes remotos nuevos y soporte ante reinicio de IDs).
- **Verificación ejecutada:**
  - Auditoría independiente completa (2 rondas; detectó y verificó la corrección con tests de regresión de 4 defectos reales: restauración con historial viejo / reinicio de IDs en `host_chat.rs`, carrera anti-eco + FIFO pre-`Ctrl+V` en `session.rs`/`relay_session.rs`, tope Relay `700 KiB` en texto bajo límite 1 MiB Cloudflare Workers, y estado de reconexión/historial inicial en UI; 0 secretos en diff y `dist/`): OK.
  - `npm run build` (`apps/randydesk-ui/`): OK (`2.27s`, 1598 módulos, `dist/assets/index-Dv_s7ena.js` `365.65 kB`, `dist/assets/index-KB2S0ANC.css` `40.45 kB`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: OK (0 warnings, incluye `randydesk-client`).
  - `cargo test --workspace`: **160/160 passed** (0 failed: 28 `randydesk-client`, 59 unit + 3 `quic_loopback` `randydesk-host`, 19 `randydesk-proto`, 2 `relay_e2e` `randydesk-relay`, 49 `randydesk-tauri`).
  - `cargo build -p randydesk-tauri --release`: OK (`RandyDesk.exe`, `20.67 MB`, `21,671,424` bytes, SHA-256 `55ae0d82e23b77749ba4ef0779afa721287c8569668798879d2253a87dcec572`, `RandyDesk.exe.sha256` UTF-8 sin BOM verificado 100%).
- **Próximos pasos:** Actualizar ambos equipos a `v1.0.17` vía auto-actualizador rápido y validar en vivo sincronización de `Bloq Mayús`, Portapapeles Universal (`Ctrl+C`/`Ctrl+V` de texto, imágenes y archivos `CF_HDROP`) y Chat en vivo en modo embebido y bajo servicio `SYSTEM`.

## 2026-12-10 — `v1.0.18`: Portapapeles Privado Bajo Demanda (`Ctrl+V`/`Shift+Insert`) y Capturas Siempre Locales
- **Resumen técnico:**
  - **Portapapeles saliente bajo demanda (`crates/randydesk-tauri/src/{session.rs,relay_session.rs,commands.rs}`):** se eliminó la tarea de sondeo saliente cada `250 ms` (`watcher_task`) reemplazando `spawn_clipboard_tasks` por `spawn_clipboard_applier` (solo aplica contenido recibido desde el remoto → local con anti-eco atómico). El portapapeles local (tokens, contraseñas, texto, imágenes o `CF_HDROP`) ya nunca se escribe en el equipo remoto en segundo plano y se envía en orden estrictamente FIFO únicamente al pulsar `Ctrl+V` o `Shift+Insert` dentro de la sesión remota (o mediante `Acciones → Enviar portapapeles`). Se añadió `initial_paste_sync_pending` para permitir pegar lo copiado justo antes de conectar en el primer `Ctrl+V`/`Shift+Insert` (limpiándose automáticamente ante `Ctrl+C`/`Ctrl+X` remoto o al recibir datos remotos).
  - **Atajos de captura siempre locales (`crates/randydesk-tauri/src/{win_hook.rs,commands.rs}`):** se excluyó `Impr Pant` (`VK_SNAPSHOT = 0x2C`, solo o con `Alt`/`Win`) de `should_intercept_system_key` y de `send_key_event`; se detectó `Win + Shift + S` (`is_local_screenshot_shortcut`) liberando `Win`/`Shift` remotos y suprimiendo `'S'` al bajar (`LRESULT(1)`) para no escribir `'S'` ni disparar recortes en el remoto.
  - **Versión:** `Cargo.toml` subido de `1.0.17` → `1.0.18` (100% compatible con protocolo v9 / `v1.0.17`).
- **Verificación ejecutada:**
  - `npm run build` (`apps/randydesk-ui/`): OK (`1.83s`, 1598 módulos).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings.
  - `cargo test --workspace`: **162/162 passed** (`randydesk-client`: 28, `randydesk-host`: 59 + 3 `quic_loopback`, `randydesk-proto`: 19, `relay_e2e`: 2, `randydesk-tauri`: 51).
  - `cargo build -p randydesk-tauri --release`: OK (`21,679,104` bytes / `20.67 MB`, SHA-256 `7c9b8e2cf2ca092b0316e142b7f754da65cfd8c5bd23d4c4d09ebf2ff3351709`, manifiesto `RandyDesk.exe.sha256` UTF-8 sin BOM `80` bytes).
- **Próximos pasos:** Validar en vivo en ambos equipos actualizados a `v1.0.18` que copiar tokens o tomar capturas locales nunca toque el portapapeles ni dispare teclas en el remoto, y que `Ctrl+V` / `Shift+Insert` pegue texto, fotos y archivos al vuelo.

## 2026-12-10 — `v1.0.19`: Reactivación Instantánea de Junior sin Nueva Clave, Refresco en Vivo de Permisos y Blindaje Concurrencia Portapapeles
- **Resumen técnico:**
  - **Cloudflare Relay (`cloudflare-relay/src/worker.js` desplegado en vivo, `53,832` bytes, SHA-256 `17102ab8147191882a97490992f54f4910ceb3571a600bb79c588c50fe8d5f34`):**
    - En `AccessControlDO.updateUser`, al revocar (`active = 0`) ya no se ejecutan `DELETE FROM sessions` (el bloqueo sigue siendo inmediato porque `verifyKeyHash` verifica `users.active === 1` y devuelve `revoked: true`). Al reactivar (`active = 1`), el operador Junior recupera automáticamente su acceso con la misma sesión/clave sin crear otra ni re-loguearse. Solo `deleteUser` y `POST /api/logout` purgan sesiones.
    - En `/ws/client/`, `resolveAccessIdentity(request, env, { bypassCache: true })` elimina la ventana de caché de `15 s` por nodo Cloudflare al revocar o reactivar.
    - Desplegado con `keep_bindings: ["secret_text"]` preservando los 3 secretos cifrados (`SENIOR_USERNAME`, `SENIOR_PASSWORD`, `SENIOR_MASTER_KEY`) y los 3 Durable Objects (`ACCESS_DO`, `BRIDGE_DO`, `HOST_DO`).
  - **UI React (`apps/randydesk-ui/src/{App.tsx,views/AccessView.tsx}`):**
    - Sondeo inteligente de `getAccessMe()` únicamente cuando hay clave/sesión guardada (`6 s` al ver *Roles y Accesos* o estar en estado `revoked`, `25 s` en reposo visible, pausado si `document.visibilityState !== 'visible'`, y refresco instantáneo `0 ms` al enfocar ventana / cambiar a *Roles y Accesos*) con toasts en vivo al reactivarse, revocarse o cambiar de rol.
    - Botón manual `Actualizar` en `AccessView.tsx` junto a `Cerrar sesión` y textos actualizados en español.
  - **Estabilidad Win32 portapapeles (`crates/randydesk-host/src/clipboard.rs`, `crates/randydesk-tauri/src/commands.rs`):**
    - Durante pruebas multihilo del workspace se detectó y aisló una carrera real de corrupción de heap (`0xc0000374`) por llamadas concurrentes a `OpenClipboard(NULL)`/`CloseClipboard()` dentro del mismo proceso; se serializó todo acceso OS al portapapeles con `CLIPBOARD_OS_LOCK` (`set_text_checked` usado también desde `commands::copy_text`) y se añadió el test de regresión concurrente de 8 hilos (`concurrent_os_clipboard_reads_never_corrupt_process_heap`).
- **Verificación ejecutada:**
  - `node --check cloudflare-relay/src/worker.js` + despliegue Cloudflare API con verificación SHA-256 exacta + pruebas HTTP en vivo (`/` y `/api/me` `200 OK`).
  - `npm run build` (`apps/randydesk-ui/`): OK (`3.06s`, 1598 módulos).
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings.
  - `cargo test --workspace` (**2 pasadas completas consecutivas**): **163/163 passed** (`randydesk-client`: 28, `randydesk-host`: 60 + 3 `quic_loopback`, `randydesk-proto`: 19, `relay_e2e`: 2, `randydesk-tauri`: 51).
  - `cargo build -p randydesk-tauri --release`: OK (`21,686,784` bytes / `20.68 MB`, SHA-256 `e60ee76359e9c45255236eeedfc29d8f9a37e90d3c6639a8e450903afa52984a`, manifiesto `RandyDesk.exe.sha256` UTF-8 sin BOM `80` bytes).
- **Próximos pasos:** Probar en vivo con el Junior (`Fernando - Junior`): pulsar *Revocar* y luego *Reactivar* confirmando que no requiere nueva clave y que su insignia se actualiza automáticamente en pocos segundos (o al instante al enfocar/pulsar *Actualizar*).

---

## 2026-12-10 — Migración Nativa Rust + Iced 0.14 (`randydesk-core` + `randydesk-iced`, 0 WebView2)
- **Objetivo:** Eliminar por completo los 6 procesos de Microsoft Edge WebView2 (`~114–191 MB` RAM) conservando el diseño **Obsidian Craft 2.0** y el 100% de las funciones de RandyDesk.
- **Arquitectura implementada:**
  - `crates/randydesk-core`: motor compartido desacoplado de Tauri (`FrameSink`/`NativeFrameSink` sin empaquetado binario IPC por tile, `HostChatListener`, `PasteNoticeSink`, `single_instance` Win32 + `render_portal_r_rgba`, `actions.rs` con operaciones y pruebas unitarias compartidas). `randydesk-tauri` permanece intacto como respaldo seguro hasta confirmar QA visual.
  - `crates/randydesk-iced`: cliente nativo en **Iced 0.14** (`iced::daemon`, `wgpu`, `rfd 0.18`, `tray-icon 0.19`):
    - Tema **Obsidian Craft 2.0** (`theme.rs`, `icons.rs`, `format.rs`).
    - Bandeja Win32 en hilo dedicado (`tray.rs`, 0% CPU): al ocultar sin sesiones salientes abiertas destruye la ventana GPU (`window::close`) manteniendo el proceso en segundo plano (~12–18 MB) y recrea la ventana al hacer clic o recibir un chat remoto.
    - Canvas GPU nativo (`remote_canvas.rs`): shader WGSL + textura `wgpu` persistente con autoajuste sRGB/lineal, coalescing `O(1)` de notificaciones de cuadros (`frame_notify_flags`), escalado `Fit`/`Native`, cursor remoto y rueda Win32 natural.
    - Todas las vistas y overlays: `TitleBar`, `Sidebar`, `HostsView` (`HostModal`, `PasswordModal`, aviso local `SYSTEM`), `AccessView` (login dual, refresco en vivo, Panel Senior con consumo Cloudflare UTC y `PRINCIPAL · PROTEGIDO`), `SettingsView`, `SessionView` (barra flotante, popovers, banner UIPI, Drag & Drop, `FileManagerDrawer` con ETA/cancelar y Chat técnico `340px`), `HostChatWidget`, `ToastContainer` y `MandatoryUpdateScreen`.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - `cargo test --workspace`: **219/219 OK** (`randydesk-client`: 28, `randydesk-core`: 51, `randydesk-host`: 60 + 3 `quic_loopback`, `randydesk-iced`: 5, `randydesk-proto`: 19, `relay_e2e`: 2, `randydesk-tauri`: 51).
  - `cargo build -p randydesk-iced --release`: OK (`target\release\randydesk-iced.exe`, `28,771,840` bytes / `27.44 MB`).
- **Pendiente de verificación en vivo (usuario):** cerrar instancia actual `RandyDesk.exe` desde la bandeja, abrir `target\release\randydesk-iced.exe`, inspeccionar UI, sesión remota, bandeja y consumo real de RAM en el Administrador de tareas antes de promocionarlo como `RandyDesk.exe` oficial (`v2.0.0` / `v1.0.20`).


## 2026-12-11 — Pulido visual Obsidian Craft 2.0 en `randydesk-iced`
- **Resumen técnico:**
  - `crates/randydesk-iced/src/theme.rs` & `icons.rs`: pesos tipográficos reales (`FONT_MEDIUM`, `FONT_SEMIBOLD`, `FONT_BOLD`, `FONT_MONO_BOLD`), `input_ghost` transparente, `segment_box`, `card_top_accent_bar`, `preview_bottom_scrim`, `btn_overlay_icon`, `btn_card_surface`, `scrollable_dark` + `slim_vertical()`, `menu_dark`, `slider_obsidian` y nuevos iconos Lucide (`more_vertical`, `clock`).
  - `crates/randydesk-iced/src/views/{hosts,sidebar,titlebar,access,settings,session,overlays}.rs` & `app.rs`/`state_ui.rs`: tarjetas limpias en cuadrícula `responsive` (2 cols estándar / 3 cols `>= 1140 px`) con miniaturas `border_radius`, scrim inferior, badges flotantes (`• En línea`/`• Desconectado` y `★`), clic directo para conectar y menú discreto `⋮` (`Con PIN`, `Editar`, `Eliminar`); Command Bar y buscador sin doble borde; divisores `1 px` entre TitleBar/Sidebar/contenido; resplandor cobalto en `ESTE EQUIPO`; redimensionamiento nativo de bordes/esquina en ventana sin bordes (`East`/`West`/`South`/`SouthEast`).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings.
  - `cargo test --workspace`: **219/219** tests aprobados.
  - `cargo build -p randydesk-iced --release`: compilado (`27.48 MB`) y actualizado en `C:\Users\Flavio\Desktop\RandyDesk-Iced.exe`.
- **Próximos pasos:** Revisión visual en vivo por el usuario y decisión de promoción a binario oficial `RandyDesk.exe` (`v2.0.0` / `v1.0.20`).


## 2026-12-11 — Migración a arquitectura RustDesk: Flutter (Dart AOT) + C++ Win32 + `librandydesk.dll` (Rust FFI)
- **Resumen técnico:**
  - **Entorno:** Flutter `3.50.3` (Dart `3.14.3`) instalado en `C:\src\flutter` (`windows-desktop` activo). `pubspec.yaml` 100% puro Dart (cero plugins C++ externos, cero symlinks/Developer Mode).
  - **`crates/randydesk-ffi` (`librandydesk.dll`, `11.42 MiB`):** 12 símbolos C ABI panic-safe (`crates/randydesk-ffi/include/randydesk_ffi.h`), 11 flags CLI tempranos (`cli.rs`), 54 comandos JSON sobre `randydesk-core::actions` (`dispatch.rs`), ruta rápida RGBA/entrada sin JSON (`session_bridge.rs`) y 6 tests unitarios.
  - **`apps/randydesk-flutter/windows/runner/`:** runner C++ Win32 nativo (`main.cpp` con dispatch CLI temprano e instancia única antes de crear ventana/bandeja, `rgba_texture_registrar.{h,cpp}` sobre `FlutterDesktopTextureRegistrar` con callback directo desde Rust, `native_platform.{h,cpp}` con ventana frameless/Aero Snap, bandeja `Shell_NotifyIconW` en español, `WM_DROPFILES` con coords DIP y filtros UIPI, `GetOpenFileNameW`/`GetSaveFileNameW` en hilo aparte).
  - **`apps/randydesk-flutter/lib/`:** UI completa **Obsidian Craft 2.0** 100% en español (`TitleBar`, `Sidebar`, `HostsView` + modales, `AccessView` con Panel Senior + cuotas Cloudflare, `SettingsView`, `HostChatWidget`, `MandatoryUpdateModal`, `ToastOverlay`, `SessionView` con `Texture` externa 60 FPS, `keymap_flutter.dart`, `FileManagerDrawer` y `SessionChatPanel`).
- **Auditoría y verificación ejecutada:**
  - Auditoría independiente (`fl-qa`) detectó y resolvió bug de instancia duplicada/apagado en `main.cpp`/`main.dart` y resolución de `librandydesk.dll` junto a `Platform.resolvedExecutable`.
  - `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings.
  - `cargo test --workspace`: **225/225** passed.
  - `flutter analyze`: **No issues found!** · `flutter test`: **1/1** passed.
  - `flutter build windows --release`: bundle final en `apps/randydesk-flutter/build/windows/x64/runner/Release/` (**42.07 MiB**, 23 archivos, 4 binarios); smoke tests CLI Release (`--probe-drop-target 500 500` → exit `0`, `--recycle-file C:\Windows\win.ini` → exit `1`) OK.
- **Próximos pasos:** Prueba visual en vivo por el usuario, confirmación para borrar carpeta accidental `..\randydesk-flutter`, y decisión de adaptar instalador/updater para paquete Flutter oficial (`v2.0.0`).


## 2026-12-11 — RandyDesk v2.0.0: Empaquetador SFX `randydesk-bundle`, Instalador Flutter-aware y Release oficial (0 WebView2)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) & `apps/randydesk-flutter/pubspec.yaml`: incremento de versión `[workspace.package].version` a `"2.0.0"` y `2.0.0+1`; agregado `"crates/randydesk-bundle"` a `members` (excluido de `default-members` para evitar colisión de `RandyDesk.exe` en `cargo build --release`).
  - `crates/randydesk-host/src/win_service.rs` & `crates/randydesk-core/src/installer.rs`: soporte completo para el runtime Flutter (`copy_runtime_bundle_siblings`, `replace_file_with_retries`, staging de desinstalación en `%TEMP%\RandyDesk_uninstaller\` con limpieza determinista y borrado de `data\` y DLLs en `--uninstall-app-worker`), manteniendo compatibilidad 100% con binarios únicos (Tauri/Iced).
  - `crates/randydesk-bundle` (`Cargo.toml`, `build.rs`, `src/bundle_format.rs`, `src/main.rs`): formato determinista `RDBDL001` comprimido con zlib (`flate2`) + SHA-256 en memoria + validación anti-Zip-Slip + reemplazo atómico vía `.rdnew` (sin residuos). **Modo A (`--apply-update`)** 100% compatible con `v1.0.19` (`--target`, `--wait-pid`, `--reinstall-service`, `--no-launch`), actualiza `DisplayVersion` en Registro si existe y relanza des-elevado vía token shell de `explorer.exe` con `--cleanup-file`; **Modo B (portátil)** extrae en `%LOCALAPPDATA%\RandyDesk\runtime\v2.0.0-<hash12>\` con `.bundle_ok` y reenvía flags CLI síncronos o GUI.
- **Verificación ejecutada:**
  - `cargo build -p randydesk-ffi --release`: `target\release\librandydesk.dll` (`12,002,304` bytes).
  - `apps/randydesk-flutter`: `flutter analyze` (**0 issues**), `flutter test` (**1/1 passed**), `flutter build windows --release` (`23` archivos, `librandydesk.dll` `12,002,304` bytes).
  - `cargo build -p randydesk-bundle --release --target-dir target\release-sfx`: SFX `RandyDesk.exe` (`20,086,272` bytes / `19.16 MiB`, SHA-256 `5af08fe7b666978697b5a1081dfd3f249563f9e171910148201daed561fb5f77`).
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - `cargo test --workspace`: **239/239** passed (`randydesk-bundle`: 9, `randydesk-client`: 28, `randydesk-core`: 54, `randydesk-ffi`: 6, `randydesk-host`: 62 + 3 `quic_loopback`, `randydesk-iced`: 5, `randydesk-proto`: 19, `randydesk-relay`: 2 `relay_e2e`, `randydesk-tauri`: 51).
  - Simulación real E2E `v1.0.19` -> `v2.0.0` en `%TEMP%\rd_v2_release_sim`: `--apply-update --no-launch` (exit `0`, 23 archivos, 0 `.rdnew`), `--probe-drop-target 500 500` (exit `0`, `DIR:...`), `--recycle-file C:\Windows\win.ini` (exit `1`), modo portátil SFX `--probe-drop-target 500 500` (exit `0`) y verificación de versión `2.0.0` en SFX, Flutter EXE (`2.0.0+1`) y `librandydesk.dll`.
- **Próximos pasos:** Validar actualización en vivo `v1.0.19` -> `v2.0.0` en los equipos Senior y Junior y probar sesión remota completa sin procesos WebView2.


## 2026-12-11 — Limpieza y reorganización del repositorio (arquitectura oficial Flutter + Rust FFI)
- **Resumen técnico:**
  - Eliminados clientes legados y archivos obsoletos (`crates/randydesk-client`, `crates/randydesk-tauri`, `apps/randydesk-ui`, `crates/randydesk-iced`, `render.yaml`, `dist/`) más carpeta y acceso directo de prueba del Escritorio (`RandyDesk-Flutter`, `RandyDesk Flutter.lnk`).
  - Limpiado `Cargo.toml` / `Cargo.lock` (6 crates limpios, sin `eframe`/`tray-icon`/Tauri/Iced), `crates/randydesk-bundle/build.rs` (icono directo desde Flutter), `Dockerfile`, `.gitignore`, `README.md` y `.agents/AGENTS.md`.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings** (`3.65 s`).
  - `cargo test --workspace`: **155/155 passed** (`randydesk-bundle`: 9, `randydesk-core`: 54, `randydesk-ffi`: 6, `randydesk-host`: 62 + 3 `quic_loopback`, `randydesk-proto`: 19, `randydesk-relay`: 2 `relay_e2e`).
  - `flutter analyze`: **No issues found!** · `flutter test`: **1/1 passed**.
- **Próximos pasos:** Continuar evolución directa sobre `apps/randydesk-flutter` + `crates/randydesk-{proto,host,core,ffi,bundle}` (ej. decode H.264 por GPU / Modo Privacidad).


## 2026-12-11 — RandyDesk v2.0.1: GPU H.264 Zero-Copy (DXVA/D3D11), CRT Estático (/MT + +crt-static) y DelayLoad
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`), `apps/randydesk-flutter/pubspec.yaml` y `.cargo/config.toml`: versión `2.0.1` (`2.0.1+2` en Flutter) y enlazado CRT estático de Rust (`-C target-feature=+crt-static` en `x86_64-pc-windows-msvc`, 0 conflictos con `openh264-sys2`).
  - `crates/randydesk-core/src/{h264_hw_dec.rs,lib.rs,decoder.rs,session.rs}`: decodificador H.264 GPU Media Foundation DXVA/D3D11 (`CLSID_MSH264DecoderMFT` + `IMFDXGIDeviceManager` + `MF_LOW_LATENCY` + `CODECAPI_AVLowLatencyMode`), selección de adaptador por `AdapterLuid` de Flutter ANGLE, doble búfer ping-pong `SharedDxgiSlot` (`DXGI_FORMAT_B8G8R8A8_UNORM`, `D3D11_RESOURCE_MISC_SHARED` clásico vía `IDXGIResource::GetSharedHandle` bajo `Arc`), `ID3D11VideoProcessor` (`NV12 -> BGRA8` BT.601 estudio 100% en VRAM con recorte de aperture y `context.Flush()`), `upload_rgba` para JPEG/LZ4/OpenH264 sin parpadeo al alternar códecs, `readback_rgba` solo cada 30 s para miniaturas y orden estricto de `Drop` (COM/MFT/D3D11 antes de `MfSessionGuard`) con fallback 100% automático a OpenH264 CPU. `randydesk-proto` intacto.
  - `crates/randydesk-ffi/{include/randydesk_ffi.h,src/lib.rs,src/session_bridge.rs}`: 4 nuevos símbolos C ABI panic-safe (`randydesk_set_graphics_adapter_luid`, `randydesk_gpu_surface_supported`, `randydesk_session_acquire_gpu_surface` con códigos `-1`/`0`/`1`/`2`, `randydesk_release_gpu_surface`), elevando la superficie exportada a **16 exports**.
  - `apps/randydesk-flutter/windows/{CMakeLists.txt,runner/CMakeLists.txt,runner/rgba_texture_registrar.{h,cpp}}`: `CMP0091 NEW` + `CMAKE_MSVC_RUNTIME_LIBRARY` `/MT` uniforme en `flutter_wrapper_*` y `RandyDesk.exe`, `/DELAYLOAD:flutter_windows.dll` + `delayimp.lib`, y registro de textura `kFlutterDesktopGpuSurfaceTexture` (`kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle` + `BGRA8888`) leyendo el `AdapterLuid` con `FlutterDesktopPluginRegistrarGetGraphicsAdapter`, liberación autónoma `GpuSurfaceReleaseContext` y fallback intacto a `kFlutterDesktopPixelBufferTexture`.
- **Verificación y auditoría binaria REA ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**, 0 errores.
  - `cargo test --workspace`: **160/160 passed** (`bundle: 9`, `core: 58`, `ffi: 7`, `host: 62 + 3 quic_loopback`, `proto: 19`, `relay: 2 relay_e2e`), incluyendo pruebas reales GPU DXVA (`h264_hw_dec::tests`, `session::tests::handle_video_frame_publishes_gpu_surface_across_h264_and_lz4_switch`, `gpu_surface_ffi_contract_and_release_token_lifecycle`).
  - `apps/randydesk-flutter`: `flutter analyze` (**No issues found!**), `flutter test` (**1/1 passed**), `flutter build windows --release` (`23` archivos, 0 warnings `/W4 /WX`).
  - **Auditoría REA (`inspect_pe_imports` / `inspect_native_exports`):**
    - `RandyDesk.exe` (`419,328` bytes, SHA-256 `b37bad897f5e9cfe7a0b7f36546269b25b624eeae0e4b1c74cb03d7874870a32`, `ev_cff2e02e...`): **7** DLLs inmediatas del SO (162 funciones), **`MSVCP140.dll` = 0**, **`VCRUNTIME140.dll` = 0**, **`VCRUNTIME140_1.dll` = 0**; **`flutter_windows.dll`** en **`delay_imports`** (**29** funciones, 0 en tabla inmediata).
    - `librandydesk.dll` (`12,276,736` bytes, SHA-256 `fbddba58734ff047759aef89838666e685aa45d704348d0fb1ce773ae9d08dc9`, idéntica entre `target\release\` y `Release\`): **16 exports** confirmados (`ev_f2f8e56c...`), **18** DLLs del SO (313 funciones, `ev_2e44e5b5...`), **`MSVCP140.dll` = 0**, **`VCRUNTIME140.dll` = 0**.
  - Empaquetado SFX `randydesk-bundle` (`target\release-sfx\release\RandyDesk.exe`): `20,494,848` bytes (`19.55 MiB`), SHA-256 `7a663465940691e5cc83bc3736fcb07c48d5dd34681a52b6ab478b7caead4479` (`RandyDesk.exe.sha256` ASCII limpio sin BOM).
  - Smoke test E2E en `%TEMP%\rd_v201_smoke`: `--apply-update --target ... --no-launch` (exit `0`, `23` archivos, `FileVersion`/`ProductVersion` = `2.0.1+2`, hashes EXE y DLL exactos, limpieza completa del directorio temporal).
- **Próximos pasos:** Probar en vivo la actualización automática hacia `v2.0.1` en ambos equipos y validar consumo de CPU en decodificación H.264 GPU DXVA/D3D11 zero-copy.



## 2026-12-11 — RandyDesk v2.0.2: Hotfix Marco Frameless Win32 (eliminación de doble barra de título)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) y `apps/randydesk-flutter/pubspec.yaml`: bump a `2.0.2` (`2.0.2+3`).
  - `apps/randydesk-flutter/windows/runner/{flutter_window.cpp,native_platform.h,native_platform.cpp}`: movido el bloque `DwmExtendFrameIntoClientArea` + `SetWindowPos(..., SWP_FRAMECHANGED)` fuera del constructor de `NativePlatform` hacia `NativePlatform::ApplyFramelessFrame()` (llamado tras asignar `FlutterWindow::native_platform_`, sincronizando además el HWND hijo con `GetClientRect`/`MoveWindow`) para que `WM_NCCALCSIZE` ya sea interceptado desde el primer cuadro; añadido manejo de `WM_NCACTIVATE` (`DefWindowProcW(..., -1)` cuando `!IsIconic`) para impedir repintados fantasma de barra nativa al cambiar foco.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**, 0 errores.
  - `cargo test --workspace`: **160/160 passed**.
  - `apps/randydesk-flutter`: `flutter analyze` (**No issues found!**), `flutter test` (**1/1 passed**), `flutter build windows --release` (`419,840` bytes, 0 warnings `/W4 /WX`).
  - **Auditoría REA (`inspect_pe_imports`):** `RandyDesk.exe` (`8f5eb242...`) con **0** `MSVCP140`/`VCRUNTIME140` y **`flutter_windows.dll` (29 fns) en `delay_load`**.
  - **Empaquetado SFX y Smoke Test:** `target\release-sfx\release\RandyDesk.exe` (`20,498,944` bytes / `19.55 MiB`, SHA-256 `0b7f3d81fe52774b39bfc4c4c42455e06e814707d4b9c0cb376284aa64f4f9fd`); smoke test síncrono `--apply-update --target ... --no-launch` (exit `0`, `23` archivos, `2.0.2+3`, hashes EXE y DLL 100% coincidentes).
- **Próximos pasos:** Validar en vivo tras auto-actualizar a `v2.0.2` que la ventana muestra únicamente la barra Obsidian de Flutter y probar decodificación H.264 GPU en sesión remota.



## 2026-12-11 — RandyDesk v2.0.3: Rediseño Visual Obsidian Pro 2.5, Tipografía Embebida (Inter + JetBrainsMono) y Paleta Rápida Ctrl+K
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) y `apps/randydesk-flutter/pubspec.yaml`: bump a `2.0.3` (`2.0.3+4`) y registro de 6 fuentes TrueType SIL-OFL en `apps/randydesk-flutter/assets/fonts/` (`Inter` Regular/Medium/SemiBold/Bold + `JetBrainsMono` Medium/Bold, headers `00 01 00 00` verificados).
  - **Carcasa, tokens y primitivas (`apps/randydesk-flutter/lib/`):** `theme/obsidian_theme.dart` actualizado a **Obsidian Pro 2.5** (`surfaceRim`, `cobaltGlow`, `shadowFloating`, `ui()` Inter + `mono()` JetBrainsMono tabular); nuevo `widgets/obsidian_primitives.dart` (`ObsidianSurface`, `ObsidianPulseDot`, `ObsidianKeycap`, `ObsidianUsageBar`); nuevo `widgets/quick_connect_palette.dart` (`Ctrl+K` activo únicamente en el lobby de inicio sin interferir en sesiones remotas); `main.dart` con `CallbackShortcuts` + `AnimatedSwitcher(140ms)`; refinamiento completo de `titlebar.dart` (`40px`), `sidebar.dart` (`248px` con barra lateral Cobalt `3px`), `host_modals.dart`, `toast_overlay.dart` y `mandatory_update_modal.dart`.
  - **Lobby (`views/hosts_view.dart`):** cabecera compacta con `ObsidianPulseDot` y `ObsidianKeycap('Ctrl+K')`, Command Bar con foco luminoso Cobalt, cuadrícula 3×2 en `1280×800` (hasta 4 columnas en pantallas anchas), tarjetas refinadas y vista de lista en sentence case.
  - **Sesión Remota, HUD, Archivos y Chat (`views/session_view.dart`, `widgets/{file_manager_drawer.dart,session_chat_panel.dart,host_chat_widget.dart}`):** HUD flotante *Glass Pill* (`BackdropFilter`), telemetría compacta en vivo (`Códec · FPS · ms · Directo/Relay E2E`), botones agrupados con divisores, popovers `ObsidianSurface`, breadcrumb interactivo en gestor de archivos y chat/píldora local armonizados sin cambios en firmas ni lógica.
  - **Roles/Accesos y Ajustes (`views/{access_view.dart,settings_view.dart}`):** layout respirable `maxWidth: 980`, bloques `ObsidianSurface`, consumo Cloudflare Senior con `ObsidianUsageBar` + `ObsidianPulseDot`, selector segmentado de inicio de sesión y retroalimentación inline de guardado/copiado.
- **Verificación ejecutada:**
  - `apps/randydesk-flutter`: `flutter pub get` OK, `flutter analyze` (**No issues found!**), `flutter test` (**1/1 passed**), `flutter build windows --release` (`29` archivos, `RandyDesk.exe` `419,840` B SHA-256 `6d34f24b0f7444b3366de384769890e95a3327cf5e65a6f0c302299d2a2c213b`, `6` `.ttf` presentes en `data\flutter_assets\assets\fonts\`).
  - Rust: `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**), `cargo test --workspace` (**160/160 passed**: `bundle: 9`, `core: 58`, `ffi: 7`, `host: 62 + 3 quic_loopback`, `proto: 19`, `relay: 2 relay_e2e`), `cargo build -p randydesk-ffi --release` (`librandydesk.dll` `12,276,736` B, SHA-256 `77e5c1d622fbce24fbc0b41c7df94d2166efafde1b59ba2eff01975ecf55044b`, 100% idéntica en bundle Release).
  - **Auditoría REA (`rea inspect-pe-imports`, `ev_ebb8a1c09867c2686ef71ae7b786722d7a4a0dac1024d4d5cadaac5d46f14226`):** `RandyDesk.exe` con 7 DLLs inmediatas del SO (162 fns), **0** `MSVCP140`/`VCRUNTIME140` y **`flutter_windows.dll` (29 fns) en `delay_imports`**.
  - **Empaquetado SFX y Smoke Test síncrono:** `target\release-sfx\release\RandyDesk.exe` (`21,637,632` bytes / `20.64 MiB`, SHA-256 `1cfbccbd8ad3eed2fa6e52c68074f3743e2a1b8914cd590f6438944d0693c9fb`, `RandyDesk.exe.sha256` UTF-8 sin BOM); smoke test `--apply-update --target ... --no-launch` en `%TEMP%\rd_v203_smoke` (`ExitCode 0`, `ProductVersion 2.0.3+4`, `29` archivos, `0` `.rdnew`, `6` fuentes, hashes EXE/DLL 100% exactos, directorio temporal eliminado).
- **Próximos pasos:** Validar en vivo tras auto-actualizar a `v2.0.3` la experiencia visual **Obsidian Pro 2.5**, paleta `Ctrl+K`, cuadrícula 3×2, HUD *Glass Pill* y decodificación GPU H.264 DXVA/D3D11 zero-copy.



## 2026-12-12 — RandyDesk v2.0.4: Barra de Sesión Remota Compacta de 32px encima del Lienzo (cero obstrucción)
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) y `apps/randydesk-flutter/pubspec.yaml`: bump a `2.0.4` (`2.0.4+5`).
  - `apps/randydesk-flutter/lib/views/session_view.dart`: sustituida la píldora flotante que tapaba las pestañas de Chrome y cortaba el botón `Desconectar` por una barra delgada fija de `32 px` encima del lienzo remoto (`Column` -> `_buildDockedBar` + `Expanded(Stack)`), eliminando el ID duplicado y pasando a iconos compactos con tooltips (`Monitores`, `Calidad/Pantalla`, `Bloquear PC`, `Audio`, `Archivos`, `Chat` con badge numérico, `Acciones`, `Pantalla completa`, `Desconectar` y `Ocultar barra`). `Adaptativa / 1:1` movido al popover de Calidad y `Win/Alt+Tab` + `Solo lectura` al popover de Acciones. En modo oculto o pantalla completa se muestra una lengüeta superior mínima (`12–16 px`) que en pantalla completa despliega el HUD *Glass Pill* al acercar el mouse y se auto-oculta al retirarlo (`520 ms`).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**, 0 errores.
  - `cargo test --workspace`: **160/160 passed**.
  - `apps/randydesk-flutter`: `flutter analyze` (**No issues found!**), `flutter test` (**1/1 passed**), `flutter clean` (caché VS 2022 -> VS 2026) + `flutter build windows --release` (`28` archivos, `6` fuentes `.ttf`, `420,864` bytes).
  - **Auditoría REA (`inspect_pe_imports`):** `RandyDesk.exe` (`ae61546d...`) con **0** `MSVCP140`/`VCRUNTIME140` y **`flutter_windows.dll` (29 fns) en `delay_load`**.
  - **Empaquetado SFX y Smoke Test síncrono:** `target\release-sfx\release\RandyDesk.exe` (`21,641,728` bytes / `20.64 MiB`, SHA-256 `897caa97746d27b919ce9fbf360aced5dd6369896231d6f4a809846d885d16bb`); smoke test `--apply-update --no-launch` OK (`ExitCode 0`, `28` archivos, `2.0.4+5`, hashes EXE/DLL exactos).
- **Próximos pasos:** Validar visualmente en vivo tras auto-actualizar a `v2.0.4` en sesión remota (modo ventana, modo oculto y pantalla completa).



## 2026-12-12 — RandyDesk v2.0.5: Formateo Automático de ID Remoto `XXX XXX XXX` en Vivo
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) y `apps/randydesk-flutter/pubspec.yaml`: bump a `2.0.5` (`2.0.5+6`).
  - `apps/randydesk-flutter/lib/widgets/host_modals.dart` y `apps/randydesk-flutter/lib/views/hosts_view.dart`: añadido `RemoteIdInputFormatter` en la barra **Control remoto** y modal **Agregar / Editar equipo** (agrupación en vivo cada 3 dígitos hasta 9 dígitos, preservación de cursor, borrado natural con `Backspace` sobre espacios e integridad intacta para IPs/puertos/hostnames).
  - `apps/randydesk-flutter/test/widget_test.dart`: agregada prueba unitaria para `RemoteIdInputFormatter` (grupos 3-3-3, pegado con espacios, tope 9 dígitos, Backspace e IPs/hostnames).
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**, 0 errores.
  - `cargo test --workspace`: **160/160 passed**.
  - `apps/randydesk-flutter`: `flutter analyze` (**No issues found!**), `flutter test` (**2/2 passed**), `flutter build windows --release` (`28` archivos, `6` fuentes `.ttf`, `420,864` bytes).
  - **Auditoría REA (`inspect_pe_imports`):** `RandyDesk.exe` (`1416749d...`) con **0** `MSVCP140`/`VCRUNTIME140` y **`flutter_windows.dll` (29 fns) en `delay_load`**.
  - **Empaquetado SFX y Smoke Test síncrono:** `target\release-sfx\release\RandyDesk.exe` (`21,641,728` bytes / `20.64 MiB`, SHA-256 `50c6233602d6e4bcf7412f5bf9a9c16017d9368aae78a4163ca53759abfa7c5b`); smoke test `--apply-update --no-launch` OK (`ExitCode 0`, `28` archivos, `2.0.5+6`, hashes EXE/DLL exactos).
- **Próximos pasos:** Validar visualmente tras auto-actualizar a `v2.0.5` el formateo en vivo `XXX XXX XXX` al escribir/pegar IDs remotos y conexión con espacios.



## 2026-12-12 — RandyDesk v2.0.6: Bloqueo Estricto de Letras en Campo de ID Remoto
- **Resumen técnico:**
  - `Cargo.toml` (+ `Cargo.lock`) y `apps/randydesk-flutter/pubspec.yaml`: bump a `2.0.6` (`2.0.6+7`).
  - `apps/randydesk-flutter/lib/widgets/host_modals.dart`: endurecido `RemoteIdInputFormatter` (usado en la barra **Control remoto** de `hosts_view.dart` y el modal **Agregar / Editar equipo**) para prohibir por completo letras y símbolos inválidos tanto al escribir como al pegar (`dasdasd`, `mi-servidor.local`, `.` o `:` iniciales bloqueados; textos pegados como `ID: 832-618-306` limpian letras y formatean `832 618 306`), manteniendo la agrupación `XXX XXX XXX` (máx. 9 dígitos, Backspace fluido) y las direcciones IPv4 con puerto opcional (`192.168.1.25:21118`, sin letras ni `..`/`::`).
  - `apps/randydesk-flutter/test/widget_test.dart`: ampliada prueba de regresión de `RemoteIdInputFormatter` cubriendo bloqueo de letras/símbolos, limpieza de pegado, Backspace y validación de IPv4 + puerto.
- **Verificación ejecutada:**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**, 0 errores.
  - `cargo test --workspace`: **160/160 passed**.
  - `apps/randydesk-flutter`: `flutter analyze` (**No issues found!**), `flutter test` (**2/2 passed**), `flutter build windows --release` (`28` archivos, `6` fuentes `.ttf`, `420,864` bytes, `librandydesk.dll` SHA-256 `39D2C360...` coincidente).
  - **Auditoría REA (`inspect_pe_imports`, `ev_3d40970d...`):** `RandyDesk.exe` (`138ce75d...`) con **0** `MSVCP140`/`VCRUNTIME140` y **`flutter_windows.dll` (29 fns) en `delay_load`**.
  - **Empaquetado SFX y Smoke Test síncrono:** `target\release-sfx\release\RandyDesk.exe` (`21,641,728` bytes / `20.64 MiB`, SHA-256 `d5e50d880c419e2f89a6a418be6267c84699d650de0bdf089afbffeb6435343f`); smoke test `--apply-update --target <dir>\RandyDesk.exe --no-launch` OK (`ExitCode 0`, `28` archivos, `2.0.6+7`, hashes EXE/DLL exactos).
- **Próximos pasos:** Validar visualmente tras auto-actualizar a `v2.0.6` que el campo de ID remoto bloquea letras al escribir/pegar y sigue permitiendo IDs `XXX XXX XXX` e IPv4 locales.
d


## 2026-12-12 — Limpieza Estructural, Dependencias Muertas y Caché Debug
- **Resumen técnico:**
  - Eliminados archivos basura y duplicados: `apps/randydesk-flutter/.idea/`, `apps/randydesk-flutter/randydesk_flutter.iml`, plantilla vacía `apps/randydesk-flutter/README.md` y duplicado exacto `apps/randydesk-flutter/assets/icon.ico` (mismo SHA-256 que `windows/runner/resources/app_icon.ico`).
  - `apps/randydesk-flutter/pubspec.yaml` (+ `pubspec.lock`): eliminados `cupertino_icons` (0 referencias), entrada `assets/icon.ico` y comentarios de plantilla.
  - `crates/randydesk-core/Cargo.toml`: eliminada dependencia directa sin uso `arboard.workspace = true`.
  - `crates/randydesk-bundle/build.rs`: simplificado `find_portal_r_icon` a la única ruta real `apps/randydesk-flutter/windows/runner/resources/app_icon.ico`.
  - Caché `target/debug` y `target/tmp` purgada (`target/`: `23.3 GB` → `3.7 GB`; `8.5 GB` tras re-verificar tests en limpio = **~14.8 GB** ahorrados netos manteniendo cachés Release intactas).
- **Verificación ejecutada:**
  - `apps/randydesk-flutter`: `flutter pub get` (`- cupertino_icons 1.0.9`), `flutter analyze` (**No issues found!**), `flutter test` (**2/2 passed**).
  - Rust: `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**), `cargo test --workspace` (**160/160 passed**).
- **Próximos pasos:** Commit/push opcional de la limpieza a `main` cuando el usuario lo indique (no requiere subir versión ni publicar Release).
