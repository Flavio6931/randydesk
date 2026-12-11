#ifndef RUNNER_RGBA_TEXTURE_REGISTRAR_H_
#define RUNNER_RGBA_TEXTURE_REGISTRAR_H_

#include <flutter/encodable_value.h>
#include <flutter/flutter_engine.h>
#include <flutter/method_channel.h>
#include <flutter_texture_registrar.h>
#include <windows.h>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

// Carga `librandydesk.dll` desde el directorio del ejecutable actual
// (reutilizando el módulo si ya se encuentra cargado en el proceso).
HMODULE LoadRandyDeskDllFromExeDir();

// Registra texturas externas RGBA8 de Flutter respaldadas por `librandydesk.dll`
// y expone el MethodChannel `"randydesk/texture"` para registrar/desregistrar
// sesiones de video remoto con notificación directa desde el hilo decodificador.
class RgbaTextureRegistrar {
 public:
  explicit RgbaTextureRegistrar(flutter::FlutterEngine* engine);
  ~RgbaTextureRegistrar();

  RgbaTextureRegistrar(const RgbaTextureRegistrar&) = delete;
  RgbaTextureRegistrar& operator=(const RgbaTextureRegistrar&) = delete;

  // Desregistra el callback nativo y libera todas las texturas activas antes
  // de destruir el motor Flutter.
  void Shutdown();

 private:
  using CopyRgbaFn = int32_t (*)(const char* session_id,
                                 uint8_t* dst,
                                 size_t dst_cap,
                                 uint32_t* out_width,
                                 uint32_t* out_height,
                                 uint64_t* out_seq);
  using FrameAvailableCallback = void (*)(const char* session_id);
  using RegisterFrameCallbackFn = void (*)(FrameAvailableCallback cb);

  struct SessionTexture {
    std::string session_id;
    int64_t texture_id = -1;
    CopyRgbaFn copy_rgba = nullptr;
    std::atomic<bool> active{true};

    // Protege `rgba_buffer`, `pixel_buffer` y dimensiones en el hilo raster.
    std::mutex buffer_mutex;
    std::vector<uint8_t> rgba_buffer;
    uint32_t width = 0;
    uint32_t height = 0;
    uint64_t last_seq = 0;
    FlutterDesktopPixelBuffer pixel_buffer{};
  };

  void EnsureLibraryLoadedLocked();
  void HandleMethodCall(
      const flutter::MethodCall<flutter::EncodableValue>& call,
      std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result);

  int64_t RegisterSessionTexture(const std::string& session_id);
  bool UnregisterSessionTexture(const std::string& session_id);
  bool UnregisterTextureById(int64_t texture_id);

  static const FlutterDesktopPixelBuffer* OnCopyPixelBuffer(size_t width,
                                                            size_t height,
                                                            void* user_data);
  static void OnTextureUnregistered(void* user_data);
  static void OnRustFrameAvailable(const char* session_id);

  FlutterDesktopTextureRegistrarRef texture_registrar_ = nullptr;
  std::unique_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel_;

  HMODULE dll_module_ = nullptr;
  CopyRgbaFn copy_rgba_fn_ = nullptr;
  RegisterFrameCallbackFn register_frame_cb_fn_ = nullptr;
  bool frame_cb_registered_ = false;
  bool shutdown_done_ = false;

  std::unordered_map<std::string, std::shared_ptr<SessionTexture>> sessions_;
};

#endif  // RUNNER_RGBA_TEXTURE_REGISTRAR_H_
