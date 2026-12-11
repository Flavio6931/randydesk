#ifndef RUNNER_NATIVE_PLATFORM_H_
#define RUNNER_NATIVE_PLATFORM_H_

#include <flutter/encodable_value.h>
#include <flutter/flutter_engine.h>
#include <flutter/method_channel.h>
#include <windows.h>

#include <cstdint>
#include <memory>
#include <mutex>
#include <string>
#include <unordered_map>

// Puente nativo Win32 <-> Dart (`MethodChannel("randydesk/native")`) sin plugins
// de terceros: ventana sin marco (resize/Aero Snap nativos), bandeja del sistema,
// arrastrar y soltar archivos (WM_DROPFILES) y diálogos Abrir/Guardar archivo.
//
// Dart -> C++: startDrag, minimize, toggleMaximize, isMaximized, setFullscreen,
//   hideToTray, showWindow, exitApp, setMinimizeToTray, pickUploadFiles, pickSaveFile.
// C++ -> Dart: onWindowMaximizedChanged, onWindowFocusChanged, onCloseRequested,
//   onTrayAction, onFilesDropped.
class NativePlatform {
 public:
  NativePlatform(flutter::FlutterEngine* engine, HWND top_level, HWND child);
  ~NativePlatform();

  NativePlatform(const NativePlatform&) = delete;
  NativePlatform& operator=(const NativePlatform&) = delete;

  // Aplica el marco sin barra nativa (DWM + WM_NCCALCSIZE) y sincroniza el
  // tamaño del HWND hijo Flutter. Debe llamarse después de asignar el puntero
  // miembro en `FlutterWindow` para que `HandleTopLevelMessage` intercepte
  // `WM_NCCALCSIZE`.
  void ApplyFramelessFrame();

  // Libera icono de bandeja, subclase del hijo y canal antes de destruir el motor.
  void Shutdown();

  // Intercepta mensajes de la ventana superior. Devuelve true si se consumió
  // el mensaje (con `*result` válido); en caso contrario solo observa.
  bool HandleTopLevelMessage(HWND hwnd,
                             UINT message,
                             WPARAM wparam,
                             LPARAM lparam,
                             LRESULT* result);

 private:
  struct AsyncState {
    std::mutex mutex;
    bool alive = true;
    flutter::FlutterEngine* engine = nullptr;
    uint64_t next_request_id = 1;
    std::unordered_map<uint64_t,
                       std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>>
        pending_results;
  };

  void HandleMethodCall(
      const flutter::MethodCall<flutter::EncodableValue>& call,
      std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result);

  void Invoke(const char* method, flutter::EncodableMap args);
  void ShowMainWindow();
  void HideToTray();
  void ExitApp();
  bool ToggleMaximize();
  void SetFullscreen(bool fullscreen);
  void StartDrag();
  void AddTrayIcon();
  void RemoveTrayIcon();
  void ShowTrayMenu();
  void HandleDropFiles(HWND source, HDROP drop);
  void HandleCloseRequest();
  LRESULT HitTestEdges(HWND hwnd, LPARAM lparam) const;
  void PickFiles(
      bool save,
      const std::wstring& default_name,
      std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result);

  static LRESULT CALLBACK ChildSubclassProc(HWND hwnd,
                                            UINT message,
                                            WPARAM wparam,
                                            LPARAM lparam);

  flutter::FlutterEngine* engine_ = nullptr;
  HWND top_level_ = nullptr;
  HWND child_ = nullptr;
  std::unique_ptr<flutter::MethodChannel<flutter::EncodableValue>> channel_;
  std::shared_ptr<AsyncState> async_state_;

  bool shutdown_done_ = false;
  bool minimize_to_tray_ = false;
  bool last_maximized_ = false;
  bool tray_added_ = false;
  UINT taskbar_created_msg_ = 0;
  HICON tray_icon_ = nullptr;

  bool fullscreen_ = false;
  bool fullscreen_was_maximized_ = false;
  LONG_PTR fullscreen_saved_style_ = 0;
  RECT fullscreen_saved_rect_{};
};

#endif  // RUNNER_NATIVE_PLATFORM_H_
