/*
 * RandyDesk FFI C ABI (librandydesk.dll)
 *
 * Puente nativo panic-safe entre el runner C++/Flutter Windows y `randydesk-core`.
 * Todas las cadenas devueltas como `char*` son UTF-8 terminadas en NUL y deben
 * liberarse con `randydesk_free_string`.
 */

#ifndef RANDYDESK_FFI_H
#define RANDYDESK_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#if defined(_WIN32)
  #if defined(RANDYDESK_FFI_EXPORTS)
    #define RANDYDESK_API __declspec(dllexport)
  #else
    #define RANDYDESK_API __declspec(dllimport)
  #endif
#else
  #define RANDYDESK_API
#endif

/* =========================================================================
 * Memoria de cadenas
 * ========================================================================= */

/**
 * Libera una cadena UTF-8 asignada por `randydesk_invoke` o `randydesk_poll_events`.
 * Es seguro pasar `NULL` (no-op).
 */
RANDYDESK_API void randydesk_free_string(char* ptr);

/* =========================================================================
 * Arranque CLI silencioso y ciclo de vida del motor
 * ========================================================================= */

/**
 * Procesa los flags CLI internos de RandyDesk antes de inicializar Flutter GUI:
 *   --probe-drop-target <x> <y>
 *   --recycle-file <path>
 *   --service
 *   --install-service [--host-id <id>] [--source-dir <dir>]
 *   --uninstall-service
 *   --install-app [--host-id <id>] [--source-dir <dir>] [--wait-pid <pid>]
 *   --uninstall-app
 *   --uninstall-app-worker [--wait-pid <pid>]
 *   --apply-update --target <path> [--wait-pid <pid>] [--reinstall-service]
 *   --cleanup-file <path> (limpia temporal y retorna -1 para continuar lanzando GUI)
 *   --host-worker
 *
 * Retorno:
 *   >= 0 : comando CLI atendido; el proceso debe salir inmediatamente con ese exit code.
 *   -1   : lanzamiento GUI normal; continuar inicializando la ventana Flutter.
 */
RANDYDESK_API int32_t randydesk_handle_cli_early(int32_t argc, const char* const* argv);

/**
 * Inicializa el runtime Tokio global, el mutex/eventos de instancia única Win32,
 * `AppState` (host embebido/servicio SYSTEM, actualizador en vivo, puente de chat,
 * gestor de sesiones) y la cola acotada de eventos push.
 *
 * Es idempotente si ya fue inicializado en este proceso.
 *
 * Retorno:
 *   0  : inicializado correctamente.
 *   2  : ya existe otra instancia GUI ejecutándose (fue señalizada para restaurarse;
 *        la instancia actual debe cerrar limpiamente con exit code 0).
 *  -1  : error de inicialización.
 */
RANDYDESK_API int32_t randydesk_init(void);

/**
 * Apaga de forma determinista el hook de teclado, sesiones remotas (guardando miniaturas),
 * puente de chat, host embebido, servicio bajo demanda, mutex single-instance y runtime Tokio.
 * Es seguro llamarlo varias veces.
 */
RANDYDESK_API void randydesk_shutdown(void);

/* =========================================================================
 * Comandos JSON (control/configuración) y eventos push
 * ========================================================================= */

/**
 * Ejecuta un comando de alto nivel de `randydesk-core::actions`.
 *
 * @param cmd       Nombre del comando UTF-8 (p. ej. "get_host_info", "connect_session").
 * @param args_json Objeto JSON con parámetros (puede ser `NULL` o "" para `{}`).
 * @return          Cadena JSON `{"ok":true,"data":...}` o `{"ok":false,"error":"..."}`.
 *                  Debe liberarse con `randydesk_free_string`.
 *
 * Comandos soportados:
 *   Host/Instalación: get_host_info, get_install_status, set_host_password, set_host_port,
 *     set_host_running, install_service, start_service, uninstall_service,
 *     relaunch_as_admin, install_app, uninstall_app, copy_text
 *   Ajustes/Actualización: get_settings, set_minimize_to_tray, set_relay_url,
 *     get_update_state, check_update_now, apply_update_now, prepare_exit, set_window_focused
 *   Equipos/Presencia: list_hosts, save_host, delete_host, toggle_favorite, check_presence
 *   Roles/Accesos: get_access_identity, login_access_credentials, save_access_key,
 *     clear_access_key, admin_list_users, admin_create_user, admin_patch_user,
 *     admin_delete_user, admin_update_policy, admin_get_server_usage
 *   Chat local: get_host_chat_messages, send_host_chat_reply, clear_host_chat
 *   Sesión remota: connect_session, disconnect_session, get_session_state,
 *     set_session_video, set_session_audio, set_session_monitor,
 *     set_session_keyboard_capture, set_session_block_remote_input,
 *     send_session_special, request_remote_install, send_session_chat,
 *     list_remote_files, download_remote_file, upload_remote_file,
 *     upload_dropped_files, cancel_file_transfer
 */
RANDYDESK_API char* randydesk_invoke(const char* cmd, const char* args_json);

/**
 * Drena todos los eventos push acumulados en un arreglo JSON:
 *   `[{"type":"show_window"}, {"type":"force_exit"},
 *     {"type":"host_chat_message","id":...,"from_remote":true,"sender":"...","text":"...","timestamp_unix":...},
 *     {"type":"session_paste_notice","session_id":"...","kind":"info|success|error","message":"..."}]`
 *
 * Devuelve `"[]"` cuando no hay eventos pendientes.
 * Debe liberarse con `randydesk_free_string`.
 */
RANDYDESK_API char* randydesk_poll_events(void);

/* =========================================================================
 * Ruta rápida sin JSON: Video RGBA (textura externa Flutter) y Entrada
 * ========================================================================= */

/**
 * Callback nativo invocado desde el hilo decodificador cuando un nuevo cuadro RGBA
 * está disponible para `session_id` (cadena UTF-8 terminada en NUL válida solo durante
 * la invocación). Usa coalescing atómico O(1) para evitar tormentas de notificaciones.
 */
typedef void (*randydesk_frame_callback_t)(const char* session_id);

/**
 * Registra (o desregistra pasando `NULL`) el callback C++ que marca disponible
 * la textura externa de Flutter (`FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable`).
 */
RANDYDESK_API void randydesk_session_register_frame_callback(randydesk_frame_callback_t cb);

/**
 * Copia el último framebuffer RGBA8 de `session_id` hacia `dst` sin serialización JSON.
 *
 * @param session_id  ID de sesión UTF-8 (p. ej. "sess-1").
 * @param dst         Búfer destino RGBA8 (`width * height * 4` bytes). Puede ser `NULL` solo si `dst_cap == 0`.
 * @param dst_cap     Capacidad disponible en bytes de `dst`.
 * @param out_width   [out] Ancho del cuadro en píxeles (no nulo).
 * @param out_height  [out] Alto del cuadro en píxeles (no nulo).
 * @param out_seq     [in,out] Pasar el último `frame_seq` copiado (0 inicialmente) para omitir
 *                    cuadros sin cambios (retorna 0). Se actualiza al nuevo `frame_seq` cuando retorna 1.
 *
 * Retorno:
 *   1  : cuadro nuevo copiado a `dst` (`out_width`, `out_height`, `out_seq` actualizados).
 *   0  : sin cuadro aún o `frame_seq` sin cambios respecto a `*out_seq`.
 *  -1  : argumentos inválidos (punteros nulos, UTF-8 inválido o `dst == NULL && dst_cap > 0`).
 *  -2  : `dst_cap < width * height * 4`. Se escriben `out_width` y `out_height` requeridos
 *        (sin alterar `*out_seq`) para que C++ redimensione su búfer y reintente de inmediato.
 */
RANDYDESK_API int32_t randydesk_session_copy_rgba(
    const char* session_id,
    uint8_t* dst,
    size_t dst_cap,
    uint32_t* out_width,
    uint32_t* out_height,
    uint64_t* out_seq);

/* =========================================================================
 * Ruta GPU zero-copy: Textura compartida DXGI (Media Foundation DXVA/D3D11)
 * ========================================================================= */

/**
 * Configura el `AdapterLuid` empaquetado (`(HighPart << 32) | LowPart`) del adaptador
 * DXGI utilizado por Flutter ANGLE para compartir superficies en la misma GPU.
 */
RANDYDESK_API void randydesk_set_graphics_adapter_luid(int64_t luid);

/**
 * Comprueba si el adaptador configurado soporta texturas BGRA8 compartidas por handle DXGI
 * clásico (`D3D11_RESOURCE_MISC_SHARED`).
 *
 * Retorno:
 *   1 : soportado (activar `kFlutterDesktopGpuSurfaceTexture`).
 *   0 : no soportado (usar fallback `kFlutterDesktopPixelBufferTexture`).
 */
RANDYDESK_API int32_t randydesk_gpu_surface_supported(void);

/**
 * Adquiere la última superficie GPU DXGI compartida de `session_id` sin copiar píxeles a CPU.
 *
 * @param session_id        ID de sesión UTF-8 (p. ej. "sess-1").
 * @param out_handle        [out] Handle DXGI clásico (`HANDLE`) de la textura BGRA8.
 * @param out_width         [out] Ancho en píxeles de la superficie.
 * @param out_height        [out] Alto en píxeles de la superficie.
 * @param out_seq           [in,out] Última secuencia GPU observada por Flutter.
 * @param out_release_token [out] Token opaco (AddRef) que DEBE liberarse con
 *                          `randydesk_release_gpu_surface` siempre que el retorno sea `1` o `2`.
 *
 * Retorno:
 *   1  : nueva superficie GPU adquirida (`*out_seq` actualizado).
 *   2  : misma superficie GPU válida para redibujado de Flutter (`*out_seq` sin cambios;
 *        `*out_release_token` sigue debiendo liberarse con `randydesk_release_gpu_surface`).
 *   0  : sesión inexistente o aún sin superficie GPU disponible.
 *  -1  : argumentos inválidos o error interno.
 */
RANDYDESK_API int32_t randydesk_session_acquire_gpu_surface(
    const char* session_id,
    void** out_handle,
    uint32_t* out_width,
    uint32_t* out_height,
    uint64_t* out_seq,
    void** out_release_token);

/**
 * Libera el token de retención devuelto por `randydesk_session_acquire_gpu_surface`.
 * Es seguro pasar `NULL` (no-op).
 */
RANDYDESK_API void randydesk_release_gpu_surface(void* release_token);

/**
 * Envía movimiento de ratón con coordenadas normalizadas `[0.0, 1.0]`.
 * Retorna `0` en éxito o `-1` en error/argumentos inválidos.
 */
RANDYDESK_API int32_t randydesk_session_mouse_move(
    const char* session_id,
    double x_norm,
    double y_norm);

/**
 * Envía pulsación/liberación de botón de ratón (`0=izq, 1=medio, 2=der, 3=extra1, 4=extra2`).
 * Retorna `0` en éxito o `-1` en error/argumentos inválidos.
 */
RANDYDESK_API int32_t randydesk_session_mouse_button(
    const char* session_id,
    uint8_t button,
    bool pressed);

/**
 * Envía evento de rueda de ratón en convención Flutter/DOM (`dy > 0` bajar, `dx > 0` derecha).
 * Retorna `0` en éxito o `-1` en error/argumentos inválidos.
 */
RANDYDESK_API int32_t randydesk_session_mouse_wheel(
    const char* session_id,
    double dx,
    double dy);

/**
 * Envía evento de teclado (código físico DOM `KeyA`/`Enter`/`CapsLock` y carácter UTF-8 `key_str`).
 * Integra sincronización real de Bloq Mayús/Num/Despl y portapapeles privado bajo demanda (Ctrl+V/Shift+Insert).
 * Retorna `0` en éxito o `-1` en error/argumentos inválidos.
 */
RANDYDESK_API int32_t randydesk_session_key_event(
    const char* session_id,
    const char* dom_code,
    const char* key_str,
    bool pressed,
    bool ctrl,
    bool alt,
    bool shift,
    bool meta);

#ifdef __cplusplus
}
#endif

#endif /* RANDYDESK_FFI_H */
