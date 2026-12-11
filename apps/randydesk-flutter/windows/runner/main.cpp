#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <shellapi.h>
#include <windows.h>

#include <cstdint>
#include <string>
#include <vector>

#include "flutter_window.h"
#include "rgba_texture_registrar.h"
#include "utils.h"

namespace {

using HandleCliEarlyFn = int32_t (*)(int32_t argc, const char* const* argv);
using InitRuntimeFn = int32_t (*)();
using ShutdownRuntimeFn = void (*)();

// Invoca `randydesk_handle_cli_early` desde `librandydesk.dll` (en el
// directorio del ejecutable) antes de inicializar COM, consola o Flutter GUI.
// Retorna >= 0 si el flag CLI interno fue atendido y el proceso debe salir
// inmediatamente; retorna -1 para continuar el arranque gráfico normal.
int32_t TryHandleCliEarly(HMODULE dll) {
  if (!dll) {
    return -1;
  }
  auto handle_cli_early = reinterpret_cast<HandleCliEarlyFn>(
      ::GetProcAddress(dll, "randydesk_handle_cli_early"));
  if (!handle_cli_early) {
    return -1;
  }

  int argc = 0;
  wchar_t** argv_w = ::CommandLineToArgvW(::GetCommandLineW(), &argc);
  if (!argv_w || argc <= 0) {
    return -1;
  }

  std::vector<std::string> utf8_args;
  utf8_args.reserve(static_cast<size_t>(argc));
  for (int i = 0; i < argc; ++i) {
    utf8_args.push_back(Utf8FromUtf16(argv_w[i]));
  }
  ::LocalFree(argv_w);

  std::vector<const char*> argv_ptrs;
  argv_ptrs.reserve(utf8_args.size());
  for (const auto& arg : utf8_args) {
    argv_ptrs.push_back(arg.c_str());
  }

  return handle_cli_early(static_cast<int32_t>(argv_ptrs.size()),
                          argv_ptrs.data());
}

// Ejecuta `randydesk_init` antes de crear la ventana/bandeja Win32 para
// detectar otra instancia activa (código 2) sin destello ni icono duplicado.
int32_t TryInitRuntime(HMODULE dll) {
  if (!dll) {
    return -1;
  }
  auto init_fn =
      reinterpret_cast<InitRuntimeFn>(::GetProcAddress(dll, "randydesk_init"));
  if (!init_fn) {
    return -1;
  }
  return init_fn();
}

void TryShutdownRuntime(HMODULE dll) {
  if (!dll) {
    return;
  }
  auto shutdown_fn = reinterpret_cast<ShutdownRuntimeFn>(
      ::GetProcAddress(dll, "randydesk_shutdown"));
  if (shutdown_fn) {
    shutdown_fn();
  }
}

}  // namespace

int APIENTRY wWinMain(_In_ HINSTANCE instance,
                      _In_opt_ HINSTANCE prev,
                      _In_ wchar_t* command_line,
                      _In_ int show_command) {
  HMODULE dll = LoadRandyDeskDllFromExeDir();

  // Atender flags CLI internos (--service, --host-worker, --probe-drop-target,
  // --recycle-file, --install-app, etc.) sin levantar GUI ni Flutter Engine.
  const int32_t early_rc = TryHandleCliEarly(dll);
  if (early_rc >= 0) {
    return static_cast<int>(early_rc);
  }

  // Adquirir instancia única e iniciar el motor Rust antes de crear la ventana
  // Flutter o registrar el icono de bandeja.
  if (dll) {
    const int32_t init_rc = TryInitRuntime(dll);
    if (init_rc == 2) {
      // Otra instancia ya está abierta y fue señalizada para restaurarse.
      return EXIT_SUCCESS;
    }
    if (init_rc != 0) {
      return EXIT_FAILURE;
    }
  }

  // Attach to console when present (e.g., 'flutter run') or create a
  // new console when running with a debugger.
  if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent()) {
    CreateAndAttachConsole();
  }

  // Initialize COM, so that it is available for use in the library and/or
  // plugins.
  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  int exit_code = EXIT_SUCCESS;
  {
    flutter::DartProject project(L"data");

    std::vector<std::string> command_line_arguments = GetCommandLineArguments();
    project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

    FlutterWindow window(project);
    Win32Window::Point origin(10, 10);
    Win32Window::Size size(1280, 800);
    if (!window.Create(L"RandyDesk", origin, size)) {
      exit_code = EXIT_FAILURE;
    } else {
      window.SetQuitOnClose(true);

      ::MSG msg;
      while (::GetMessage(&msg, nullptr, 0, 0)) {
        ::TranslateMessage(&msg);
        ::DispatchMessage(&msg);
      }
    }
  }

  // Garantiza apagado determinista del motor Rust tras destruir el engine Flutter.
  TryShutdownRuntime(dll);
  ::CoUninitialize();
  return exit_code;
}
