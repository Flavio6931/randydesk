#ifndef RUNNER_FLUTTER_WINDOW_H_
#define RUNNER_FLUTTER_WINDOW_H_

#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>

#include <memory>

#include "native_platform.h"
#include "rgba_texture_registrar.h"
#include "win32_window.h"

// A window that does nothing but host a Flutter view.
class FlutterWindow : public Win32Window {
 public:
  // Creates a new FlutterWindow hosting a Flutter view running |project|.
  explicit FlutterWindow(const flutter::DartProject& project);
  virtual ~FlutterWindow();

 protected:
  // Win32Window:
  bool OnCreate() override;
  void OnDestroy() override;
  LRESULT MessageHandler(HWND window, UINT const message, WPARAM const wparam,
                         LPARAM const lparam) noexcept override;

 private:
  // The project to run.
  flutter::DartProject project_;

  // The Flutter instance hosted by this window.
  std::unique_ptr<flutter::FlutterViewController> flutter_controller_;

  // Registrador de texturas externas RGBA8 alimentadas por librandydesk.dll.
  std::unique_ptr<RgbaTextureRegistrar> texture_registrar_;

  // Puente nativo Win32 (ventana sin marco, bandeja, drag&drop y diálogos).
  std::unique_ptr<NativePlatform> native_platform_;
};

#endif  // RUNNER_FLUTTER_WINDOW_H_
