# RandyDesk

Escritorio remoto nativo para Windows construido con **Flutter (Dart AOT) + C++ Win32 + Rust FFI (`librandydesk.dll`)**, sin WebView2 ni límites de tiempo, con estética **Obsidian Craft 2.0**, cifrado extremo a extremo **X25519 + ChaCha20-Poly1305** y control de acceso por roles (`Senior` / `Junior`).

## Estructura del proyecto

- `apps/randydesk-flutter/` — Interfaz oficial **Flutter (Dart AOT)** + runner C++ Win32 nativo (textura externa GPU, ventana frameless/Aero Snap, bandeja del sistema, Drag & Drop con coordenadas y diálogos nativos, sin plugins C++ externos).
- `crates/randydesk-proto/` — Protocolo binario v9 (`bincode`), framing cancel-safe, STUN RFC 5389, cifrado E2E e IMA-ADPCM.
- `crates/randydesk-host/` — Agente anfitrión Windows: captura DXGI/GDI, H.264 GPU Media Foundation / OpenH264, audio WASAPI, `SendInput`, bloqueo físico remoto, portapapeles universal, chat Named Pipe `SYSTEM`, transferencia de archivos con Drop exacto y servicio `RandyDeskService`.
- `crates/randydesk-core/` — Motor cliente compartido (QUIC/P2P + Relay E2E, accesos, instalador Windows, auto-actualizador obligatorio SHA-256, `WH_KEYBOARD_LL`).
- `crates/randydesk-ffi/` — Librería dinámica C ABI (`librandydesk.dll`) que conecta Flutter con `randydesk-core`.
- `crates/randydesk-bundle/` — Empaquetador autodescomprimible SFX (`RandyDesk.exe`, 1 solo archivo) para auto-actualización y ejecución portátil.
- `crates/randydesk-relay/` — Servidor Rendezvous Rust auto-hospedable (opcional, con `Dockerfile`).
- `cloudflare-relay/` — Servidor Rendezvous + Relay E2E + `AccessControlDO` desplegado en Cloudflare Workers.

## Compilación y verificación

```powershell
# 1. Verificación Rust (clippy + tests + librandydesk.dll Release)
cargo clippy --workspace --all-targets -- -D warnings; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo test --workspace; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build -p randydesk-ffi --release; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# 2. Compilación Flutter Windows Release
Push-Location apps\randydesk-flutter
flutter analyze; if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
flutter test; if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
flutter build windows --release; if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

# 3. Empaquetado final en 1 solo RandyDesk.exe (SFX)
$env:RANDYDESK_FLUTTER_BUNDLE_DIR = (Resolve-Path 'apps\randydesk-flutter\build\windows\x64\runner\Release').Path
cargo build -p randydesk-bundle --release --target-dir target\release-sfx
Remove-Item Env:\RANDYDESK_FLUTTER_BUNDLE_DIR
```
