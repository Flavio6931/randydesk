#include "rgba_texture_registrar.h"

#include <dxgi.h>
#include <flutter/standard_method_codec.h>
#include <flutter_plugin_registrar.h>
#include <flutter_windows.h>

#include <new>
#include <utility>

namespace {

constexpr uint32_t kMaxTextureDimension = 16384;
constexpr char kChannelName[] = "randydesk/texture";

// Protege la instancia activa y el mapa `sessions_` frente al callback nativo
// de Rust (hilo decodificador) y el hilo plataforma de Flutter.
std::mutex g_registrar_mutex;
RgbaTextureRegistrar* g_active_registrar = nullptr;

// Extrae `sessionId` tanto si Dart pasa un String directo como un Map
// `{"sessionId": ...}` o `{"session_id": ...}`.
std::string ExtractSessionId(const flutter::EncodableValue* args) {
  if (!args) {
    return std::string();
  }
  if (const auto* str = std::get_if<std::string>(args)) {
    return *str;
  }
  if (const auto* map = std::get_if<flutter::EncodableMap>(args)) {
    for (const char* key : {"sessionId", "session_id"}) {
      auto it = map->find(flutter::EncodableValue(key));
      if (it != map->end()) {
        if (const auto* val = std::get_if<std::string>(&it->second)) {
          return *val;
        }
      }
    }
  }
  return std::string();
}

// Extrae un `textureId` numérico cuando `unregisterTexture` recibe un entero o Map.
bool ExtractTextureId(const flutter::EncodableValue* args,
                      int64_t* out_texture_id) {
  if (!args || !out_texture_id) {
    return false;
  }
  if (const auto* val64 = std::get_if<int64_t>(args)) {
    *out_texture_id = *val64;
    return true;
  }
  if (const auto* val32 = std::get_if<int32_t>(args)) {
    *out_texture_id = static_cast<int64_t>(*val32);
    return true;
  }
  if (const auto* map = std::get_if<flutter::EncodableMap>(args)) {
    for (const char* key : {"textureId", "texture_id"}) {
      auto it = map->find(flutter::EncodableValue(key));
      if (it != map->end()) {
        if (const auto* val64 = std::get_if<int64_t>(&it->second)) {
          *out_texture_id = *val64;
          return true;
        }
        if (const auto* val32 = std::get_if<int32_t>(&it->second)) {
          *out_texture_id = static_cast<int64_t>(*val32);
          return true;
        }
      }
    }
  }
  return false;
}

}  // namespace

HMODULE LoadRandyDeskDllFromExeDir() {
  std::wstring module_path(MAX_PATH, L'\0');
  for (;;) {
    const DWORD len = ::GetModuleFileNameW(
        nullptr, module_path.data(), static_cast<DWORD>(module_path.size()));
    if (len == 0) {
      return nullptr;
    }
    if (len < module_path.size() - 1) {
      module_path.resize(len);
      break;
    }
    if (module_path.size() >= 32768) {
      return nullptr;
    }
    module_path.resize(module_path.size() * 2);
  }

  const size_t slash = module_path.find_last_of(L"\\/");
  if (slash == std::wstring::npos) {
    return nullptr;
  }
  const std::wstring dll_path =
      module_path.substr(0, slash + 1) + L"librandydesk.dll";

  if (HMODULE existing = ::GetModuleHandleW(dll_path.c_str())) {
    return existing;
  }
  return ::LoadLibraryW(dll_path.c_str());
}

RgbaTextureRegistrar::RgbaTextureRegistrar(flutter::FlutterEngine* engine) {
  if (!engine) {
    return;
  }

  FlutterDesktopPluginRegistrarRef plugin_registrar =
      engine->GetRegistrarForPlugin("RandyDeskRgbaTextureRegistrar");
  if (plugin_registrar) {
    texture_registrar_ =
        FlutterDesktopRegistrarGetTextureRegistrar(plugin_registrar);

    // Consultar el adaptador DXGI exacto del motor Flutter (ANGLE/D3D11) para
    // alinear el dispositivo GPU compartido de `librandydesk.dll` por LUID.
    IDXGIAdapter* adapter = nullptr;
    if (FlutterDesktopPluginRegistrarGetGraphicsAdapter(plugin_registrar,
                                                        &adapter) &&
        adapter != nullptr) {
      DXGI_ADAPTER_DESC desc{};
      if (SUCCEEDED(adapter->GetDesc(&desc))) {
        const uint64_t luid_bits =
            (static_cast<uint64_t>(
                 static_cast<uint32_t>(desc.AdapterLuid.HighPart))
             << 32) |
            static_cast<uint64_t>(
                static_cast<uint32_t>(desc.AdapterLuid.LowPart));
        adapter_luid_ = static_cast<int64_t>(luid_bits);
        has_adapter_luid_ = true;
      }
      adapter->Release();
    }
  }

  {
    std::lock_guard<std::mutex> lock(g_registrar_mutex);
    g_active_registrar = this;
    EnsureLibraryLoadedLocked();
  }

  if (engine->messenger()) {
    channel_ = std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
        engine->messenger(), kChannelName,
        &flutter::StandardMethodCodec::GetInstance());
    channel_->SetMethodCallHandler(
        [this](const flutter::MethodCall<flutter::EncodableValue>& call,
               std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>
                   result) {
          HandleMethodCall(call, std::move(result));
        });
  }
}

RgbaTextureRegistrar::~RgbaTextureRegistrar() {
  Shutdown();
}

void RgbaTextureRegistrar::Shutdown() {
  RegisterFrameCallbackFn unregister_cb = nullptr;
  FlutterDesktopTextureRegistrarRef registrar = nullptr;
  std::vector<std::shared_ptr<SessionTexture>> entries_to_unregister;

  {
    std::lock_guard<std::mutex> lock(g_registrar_mutex);
    if (shutdown_done_) {
      return;
    }
    shutdown_done_ = true;

    if (g_active_registrar == this) {
      g_active_registrar = nullptr;
    }
    if (frame_cb_registered_ && register_frame_cb_fn_) {
      unregister_cb = register_frame_cb_fn_;
      frame_cb_registered_ = false;
    }
    registrar = texture_registrar_;
    texture_registrar_ = nullptr;

    entries_to_unregister.reserve(sessions_.size());
    for (auto& kv : sessions_) {
      if (kv.second) {
        kv.second->active.store(false, std::memory_order_release);
        entries_to_unregister.push_back(std::move(kv.second));
      }
    }
    sessions_.clear();
  }

  if (channel_) {
    channel_->SetMethodCallHandler(nullptr);
    channel_.reset();
  }

  if (unregister_cb) {
    unregister_cb(nullptr);
  }

  if (registrar) {
    for (auto& entry : entries_to_unregister) {
      if (entry && entry->texture_id >= 0) {
        auto* keep_alive = new std::shared_ptr<SessionTexture>(entry);
        FlutterDesktopTextureRegistrarUnregisterExternalTexture(
            registrar, entry->texture_id, &OnTextureUnregistered, keep_alive);
      }
    }
  }
}

void RgbaTextureRegistrar::EnsureLibraryLoadedLocked() {
  if (!dll_module_) {
    dll_module_ = LoadRandyDeskDllFromExeDir();
  }
  if (!dll_module_) {
    return;
  }
  if (!copy_rgba_fn_) {
    copy_rgba_fn_ = reinterpret_cast<CopyRgbaFn>(
        ::GetProcAddress(dll_module_, "randydesk_session_copy_rgba"));
  }
  if (!register_frame_cb_fn_) {
    register_frame_cb_fn_ = reinterpret_cast<RegisterFrameCallbackFn>(
        ::GetProcAddress(dll_module_,
                         "randydesk_session_register_frame_callback"));
  }
  if (!set_adapter_luid_fn_) {
    set_adapter_luid_fn_ = reinterpret_cast<SetGraphicsAdapterLuidFn>(
        ::GetProcAddress(dll_module_,
                         "randydesk_set_graphics_adapter_luid"));
  }
  if (!gpu_surface_supported_fn_) {
    gpu_surface_supported_fn_ = reinterpret_cast<GpuSurfaceSupportedFn>(
        ::GetProcAddress(dll_module_, "randydesk_gpu_surface_supported"));
  }
  if (!acquire_gpu_surface_fn_) {
    acquire_gpu_surface_fn_ = reinterpret_cast<AcquireGpuSurfaceFn>(
        ::GetProcAddress(dll_module_,
                         "randydesk_session_acquire_gpu_surface"));
  }
  if (!release_gpu_surface_fn_) {
    release_gpu_surface_fn_ = reinterpret_cast<ReleaseGpuSurfaceFn>(
        ::GetProcAddress(dll_module_, "randydesk_release_gpu_surface"));
  }
  if (!gpu_surface_probed_) {
    gpu_surface_probed_ = true;
    if (has_adapter_luid_ && set_adapter_luid_fn_) {
      set_adapter_luid_fn_(adapter_luid_);
    }
    if (gpu_surface_supported_fn_ && acquire_gpu_surface_fn_ &&
        release_gpu_surface_fn_) {
      gpu_surface_enabled_ = (gpu_surface_supported_fn_() == 1);
    } else {
      gpu_surface_enabled_ = false;
    }
  }
  if (!frame_cb_registered_ && register_frame_cb_fn_) {
    register_frame_cb_fn_(&RgbaTextureRegistrar::OnRustFrameAvailable);
    frame_cb_registered_ = true;
  }
}

void RgbaTextureRegistrar::HandleMethodCall(
    const flutter::MethodCall<flutter::EncodableValue>& call,
    std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result) {
  const std::string& method = call.method_name();
  const flutter::EncodableValue* args = call.arguments();

  if (method == "registerTexture") {
    const std::string session_id = ExtractSessionId(args);
    if (session_id.empty()) {
      result->Error("INVALID_ARGUMENT",
                    "Se requiere un sessionId no vacío para registerTexture");
      return;
    }
    const int64_t texture_id = RegisterSessionTexture(session_id);
    if (texture_id < 0) {
      result->Error("TEXTURE_REGISTER_FAILED",
                    "No se pudo registrar la textura externa de Flutter");
      return;
    }
    result->Success(flutter::EncodableValue(texture_id));
    return;
  }

  if (method == "unregisterTexture") {
    const std::string session_id = ExtractSessionId(args);
    if (!session_id.empty()) {
      const bool removed = UnregisterSessionTexture(session_id);
      result->Success(flutter::EncodableValue(removed));
      return;
    }
    int64_t texture_id = -1;
    if (ExtractTextureId(args, &texture_id)) {
      const bool removed = UnregisterTextureById(texture_id);
      result->Success(flutter::EncodableValue(removed));
      return;
    }
    result->Error("INVALID_ARGUMENT",
                  "Se requiere sessionId o textureId para unregisterTexture");
    return;
  }

  result->NotImplemented();
}

int64_t RgbaTextureRegistrar::RegisterSessionTexture(
    const std::string& session_id) {
  std::lock_guard<std::mutex> lock(g_registrar_mutex);
  if (shutdown_done_ || !texture_registrar_) {
    return -1;
  }

  EnsureLibraryLoadedLocked();

  auto existing = sessions_.find(session_id);
  if (existing != sessions_.end() && existing->second) {
    if (!existing->second->copy_rgba && copy_rgba_fn_) {
      existing->second->copy_rgba = copy_rgba_fn_;
    }
    if (!existing->second->acquire_gpu_surface && acquire_gpu_surface_fn_) {
      existing->second->acquire_gpu_surface = acquire_gpu_surface_fn_;
    }
    if (!existing->second->release_gpu_surface && release_gpu_surface_fn_) {
      existing->second->release_gpu_surface = release_gpu_surface_fn_;
    }
    return existing->second->texture_id;
  }

  auto entry = std::make_shared<SessionTexture>();
  entry->session_id = session_id;
  entry->copy_rgba = copy_rgba_fn_;
  entry->acquire_gpu_surface = acquire_gpu_surface_fn_;
  entry->release_gpu_surface = release_gpu_surface_fn_;

  const bool use_gpu = gpu_surface_enabled_ &&
                       entry->acquire_gpu_surface != nullptr &&
                       entry->release_gpu_surface != nullptr;
  entry->uses_gpu_surface = use_gpu;

  FlutterDesktopTextureInfo info{};
  if (use_gpu) {
    info.type = kFlutterDesktopGpuSurfaceTexture;
    info.gpu_surface_config.struct_size =
        sizeof(FlutterDesktopGpuSurfaceTextureConfig);
    info.gpu_surface_config.type =
        kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle;
    info.gpu_surface_config.callback =
        &RgbaTextureRegistrar::OnObtainGpuSurface;
    info.gpu_surface_config.user_data = entry.get();
  } else {
    info.type = kFlutterDesktopPixelBufferTexture;
    info.pixel_buffer_config.callback =
        &RgbaTextureRegistrar::OnCopyPixelBuffer;
    info.pixel_buffer_config.user_data = entry.get();
  }

  int64_t texture_id =
      FlutterDesktopTextureRegistrarRegisterExternalTexture(texture_registrar_,
                                                            &info);
  if (texture_id < 0 && use_gpu) {
    // Fallback automático al camino CPU RGBA8 si Flutter rechaza GPU surface.
    entry->uses_gpu_surface = false;
    FlutterDesktopTextureInfo fallback_info{};
    fallback_info.type = kFlutterDesktopPixelBufferTexture;
    fallback_info.pixel_buffer_config.callback =
        &RgbaTextureRegistrar::OnCopyPixelBuffer;
    fallback_info.pixel_buffer_config.user_data = entry.get();
    texture_id = FlutterDesktopTextureRegistrarRegisterExternalTexture(
        texture_registrar_, &fallback_info);
  }
  if (texture_id < 0) {
    return -1;
  }

  entry->texture_id = texture_id;
  sessions_.emplace(session_id, entry);

  // Señalizar una vez por si la sesión ya decodificó un cuadro inicial.
  FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable(
      texture_registrar_, texture_id);
  return texture_id;
}

bool RgbaTextureRegistrar::UnregisterSessionTexture(
    const std::string& session_id) {
  FlutterDesktopTextureRegistrarRef registrar = nullptr;
  std::shared_ptr<SessionTexture> entry;

  {
    std::lock_guard<std::mutex> lock(g_registrar_mutex);
    auto it = sessions_.find(session_id);
    if (it == sessions_.end()) {
      return false;
    }
    entry = std::move(it->second);
    sessions_.erase(it);
    registrar = texture_registrar_;
    if (entry) {
      entry->active.store(false, std::memory_order_release);
    }
  }

  if (registrar && entry && entry->texture_id >= 0) {
    auto* keep_alive = new std::shared_ptr<SessionTexture>(entry);
    FlutterDesktopTextureRegistrarUnregisterExternalTexture(
        registrar, entry->texture_id, &OnTextureUnregistered, keep_alive);
  }
  return true;
}

bool RgbaTextureRegistrar::UnregisterTextureById(int64_t texture_id) {
  FlutterDesktopTextureRegistrarRef registrar = nullptr;
  std::shared_ptr<SessionTexture> entry;

  {
    std::lock_guard<std::mutex> lock(g_registrar_mutex);
    for (auto it = sessions_.begin(); it != sessions_.end(); ++it) {
      if (it->second && it->second->texture_id == texture_id) {
        entry = std::move(it->second);
        sessions_.erase(it);
        break;
      }
    }
    if (!entry) {
      return false;
    }
    registrar = texture_registrar_;
    entry->active.store(false, std::memory_order_release);
  }

  if (registrar && entry->texture_id >= 0) {
    auto* keep_alive = new std::shared_ptr<SessionTexture>(entry);
    FlutterDesktopTextureRegistrarUnregisterExternalTexture(
        registrar, entry->texture_id, &OnTextureUnregistered, keep_alive);
  }
  return true;
}

// static
const FlutterDesktopPixelBuffer* RgbaTextureRegistrar::OnCopyPixelBuffer(
    size_t /*width*/,
    size_t /*height*/,
    void* user_data) {
  auto* entry = static_cast<SessionTexture*>(user_data);
  if (!entry || !entry->active.load(std::memory_order_acquire) ||
      !entry->copy_rgba) {
    return nullptr;
  }

  std::lock_guard<std::mutex> lock(entry->buffer_mutex);
  if (!entry->active.load(std::memory_order_acquire)) {
    return nullptr;
  }

  uint32_t frame_w = 0;
  uint32_t frame_h = 0;
  uint64_t seq = entry->last_seq;
  int32_t rc = 0;

  // Hasta 3 intentos por si la resolución remota cambia justo al redimensionar.
  for (int attempt = 0; attempt < 3; ++attempt) {
    uint8_t* dst =
        entry->rgba_buffer.empty() ? nullptr : entry->rgba_buffer.data();
    const size_t cap = entry->rgba_buffer.size();
    rc = entry->copy_rgba(entry->session_id.c_str(), dst, cap, &frame_w,
                          &frame_h, &seq);
    if (rc != -2) {
      break;
    }

    if (frame_w == 0 || frame_h == 0 || frame_w > kMaxTextureDimension ||
        frame_h > kMaxTextureDimension) {
      return nullptr;
    }
    const size_t required =
        static_cast<size_t>(frame_w) * static_cast<size_t>(frame_h) * 4u;
    entry->rgba_buffer.resize(required);
    // Invalidar dimensiones previas si el búfer fue realojado hasta copiar el nuevo cuadro.
    entry->width = 0;
    entry->height = 0;
    entry->pixel_buffer.buffer = nullptr;
  }

  if (rc == 1 && frame_w > 0 && frame_h > 0) {
    const size_t needed =
        static_cast<size_t>(frame_w) * static_cast<size_t>(frame_h) * 4u;
    if (entry->rgba_buffer.size() < needed) {
      return nullptr;
    }
    entry->width = frame_w;
    entry->height = frame_h;
    entry->last_seq = seq;
    entry->pixel_buffer.buffer = entry->rgba_buffer.data();
    entry->pixel_buffer.width = frame_w;
    entry->pixel_buffer.height = frame_h;
    entry->pixel_buffer.release_callback = nullptr;
    entry->pixel_buffer.release_context = nullptr;
    return &entry->pixel_buffer;
  }

  if (rc == 0 && entry->width > 0 && entry->height > 0) {
    const size_t needed = static_cast<size_t>(entry->width) *
                          static_cast<size_t>(entry->height) * 4u;
    if (entry->rgba_buffer.size() >= needed) {
      entry->pixel_buffer.buffer = entry->rgba_buffer.data();
      entry->pixel_buffer.width = entry->width;
      entry->pixel_buffer.height = entry->height;
      entry->pixel_buffer.release_callback = nullptr;
      entry->pixel_buffer.release_context = nullptr;
      return &entry->pixel_buffer;
    }
  }

  return nullptr;
}

// static
const FlutterDesktopGpuSurfaceDescriptor*
RgbaTextureRegistrar::OnObtainGpuSurface(size_t /*width*/,
                                         size_t /*height*/,
                                         void* user_data) {
  auto* entry = static_cast<SessionTexture*>(user_data);
  if (!entry || !entry->active.load(std::memory_order_acquire) ||
      !entry->acquire_gpu_surface || !entry->release_gpu_surface) {
    return nullptr;
  }

  std::lock_guard<std::mutex> lock(entry->buffer_mutex);
  if (!entry->active.load(std::memory_order_acquire)) {
    return nullptr;
  }

  void* handle = nullptr;
  uint32_t frame_w = 0;
  uint32_t frame_h = 0;
  uint64_t seq = entry->last_seq;
  void* release_token = nullptr;

  const int32_t rc = entry->acquire_gpu_surface(
      entry->session_id.c_str(), &handle, &frame_w, &frame_h, &seq,
      &release_token);

  const bool valid_frame =
      (rc == 1 || rc == 2) && handle != nullptr && frame_w > 0 && frame_h > 0 &&
      frame_w <= kMaxTextureDimension && frame_h <= kMaxTextureDimension;
  if (!valid_frame) {
    if (release_token != nullptr) {
      entry->release_gpu_surface(release_token);
    }
    return nullptr;
  }

  GpuSurfaceReleaseContext* release_ctx = nullptr;
  if (release_token != nullptr) {
    release_ctx = new (std::nothrow) GpuSurfaceReleaseContext{
        entry->release_gpu_surface, release_token};
    if (!release_ctx) {
      entry->release_gpu_surface(release_token);
      return nullptr;
    }
  }

  entry->width = frame_w;
  entry->height = frame_h;
  entry->last_seq = seq;

  entry->gpu_descriptor = {};
  entry->gpu_descriptor.struct_size =
      sizeof(FlutterDesktopGpuSurfaceDescriptor);
  entry->gpu_descriptor.handle = handle;
  entry->gpu_descriptor.width = static_cast<size_t>(frame_w);
  entry->gpu_descriptor.height = static_cast<size_t>(frame_h);
  entry->gpu_descriptor.visible_width = static_cast<size_t>(frame_w);
  entry->gpu_descriptor.visible_height = static_cast<size_t>(frame_h);
  entry->gpu_descriptor.format = kFlutterDesktopPixelFormatBGRA8888;
  entry->gpu_descriptor.release_callback =
      release_ctx ? &RgbaTextureRegistrar::OnReleaseGpuSurface : nullptr;
  entry->gpu_descriptor.release_context = release_ctx;
  return &entry->gpu_descriptor;
}

// static
void RgbaTextureRegistrar::OnReleaseGpuSurface(void* release_context) {
  auto* ctx = static_cast<GpuSurfaceReleaseContext*>(release_context);
  if (!ctx) {
    return;
  }
  if (ctx->release_fn && ctx->release_token) {
    ctx->release_fn(ctx->release_token);
  }
  delete ctx;
}

// static
void RgbaTextureRegistrar::OnTextureUnregistered(void* user_data) {
  auto* keep_alive =
      static_cast<std::shared_ptr<SessionTexture>*>(user_data);
  delete keep_alive;
}

// static
void RgbaTextureRegistrar::OnRustFrameAvailable(const char* session_id) {
  if (!session_id || session_id[0] == '\0') {
    return;
  }

  std::lock_guard<std::mutex> lock(g_registrar_mutex);
  if (!g_active_registrar || g_active_registrar->shutdown_done_ ||
      !g_active_registrar->texture_registrar_) {
    return;
  }

  auto it = g_active_registrar->sessions_.find(session_id);
  if (it == g_active_registrar->sessions_.end() || !it->second) {
    return;
  }
  if (!it->second->active.load(std::memory_order_acquire) ||
      it->second->texture_id < 0) {
    return;
  }

  FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable(
      g_active_registrar->texture_registrar_, it->second->texture_id);
}
