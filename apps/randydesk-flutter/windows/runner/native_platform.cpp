#include "native_platform.h"

#include <commdlg.h>
#include <dwmapi.h>
#include <flutter/standard_method_codec.h>
#include <shellapi.h>
#include <windowsx.h>

#include <algorithm>
#include <thread>
#include <utility>
#include <vector>

#include "resource.h"
#include "utils.h"

namespace {

constexpr char kChannelName[] = "randydesk/native";
constexpr UINT kTrayCallbackMessage = WM_APP + 1;
constexpr UINT kExitAppMessage = WM_APP + 2;
constexpr UINT kTrayIconId = 1;
constexpr UINT kMenuOpen = 1;
constexpr UINT kMenuHide = 2;
constexpr UINT kMenuExit = 3;
constexpr int kResizeBorderDip = 6;
constexpr int kMinWidthDip = 900;
constexpr int kMinHeightDip = 560;
constexpr wchar_t kPropSelf[] = L"RandyDeskNativeSelf";
constexpr wchar_t kPropOrigProc[] = L"RandyDeskNativeOrigProc";
// Mensaje legado necesario para que el arrastre de archivos funcione con
// procesos elevados (UIPI) junto con WM_DROPFILES.
constexpr UINT kWmCopyGlobalData = 0x0049;

std::wstring Utf16FromUtf8(const std::string& utf8) {
  if (utf8.empty()) {
    return std::wstring();
  }
  const int len = ::MultiByteToWideChar(CP_UTF8, 0, utf8.c_str(),
                                        static_cast<int>(utf8.size()), nullptr,
                                        0);
  if (len <= 0) {
    return std::wstring();
  }
  std::wstring out(static_cast<size_t>(len), L'\0');
  ::MultiByteToWideChar(CP_UTF8, 0, utf8.c_str(), static_cast<int>(utf8.size()),
                        out.data(), len);
  return out;
}

bool GetBoolArg(const flutter::EncodableValue* args,
                const char* key,
                bool fallback) {
  if (!args) {
    return fallback;
  }
  if (const auto* map = std::get_if<flutter::EncodableMap>(args)) {
    auto it = map->find(flutter::EncodableValue(key));
    if (it != map->end()) {
      if (const auto* b = std::get_if<bool>(&it->second)) {
        return *b;
      }
    }
  }
  return fallback;
}

std::string GetStringArg(const flutter::EncodableValue* args,
                         const char* key) {
  if (!args) {
    return std::string();
  }
  if (const auto* map = std::get_if<flutter::EncodableMap>(args)) {
    auto it = map->find(flutter::EncodableValue(key));
    if (it != map->end()) {
      if (const auto* s = std::get_if<std::string>(&it->second)) {
        return *s;
      }
    }
  }
  return std::string();
}

double DpiScale(HWND hwnd) {
  const UINT dpi = ::GetDpiForWindow(hwnd);
  return dpi == 0 ? 1.0 : static_cast<double>(dpi) / 96.0;
}

}  // namespace

NativePlatform::NativePlatform(flutter::FlutterEngine* engine,
                               HWND top_level,
                               HWND child)
    : engine_(engine), top_level_(top_level), child_(child) {
  async_state_ = std::make_shared<AsyncState>();
  async_state_->engine = engine;

  if (engine && engine->messenger()) {
    channel_ = std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
        engine->messenger(), kChannelName,
        &flutter::StandardMethodCodec::GetInstance());
    channel_->SetMethodCallHandler(
        [this](const flutter::MethodCall<flutter::EncodableValue>& call,
               std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>
                   result) { HandleMethodCall(call, std::move(result)); });
  }

  last_maximized_ = ::IsZoomed(top_level_) != FALSE;
  taskbar_created_msg_ = ::RegisterWindowMessageW(L"TaskbarCreated");

  // Permitir WM_DROPFILES incluso si la app corre elevada (administrador).
  for (HWND target : {top_level_, child_}) {
    if (!target) {
      continue;
    }
    ::ChangeWindowMessageFilterEx(target, WM_DROPFILES, MSGFLT_ALLOW, nullptr);
    ::ChangeWindowMessageFilterEx(target, WM_COPYDATA, MSGFLT_ALLOW, nullptr);
    ::ChangeWindowMessageFilterEx(target, kWmCopyGlobalData, MSGFLT_ALLOW,
                                  nullptr);
    ::DragAcceptFiles(target, TRUE);
  }

  // Subclase del HWND hijo (vista Flutter) para recibir WM_DROPFILES y ceder
  // los bordes de redimensionado a la ventana superior (HTTRANSPARENT).
  if (child_) {
    ::SetPropW(child_, kPropSelf, reinterpret_cast<HANDLE>(this));
    const LONG_PTR orig = ::SetWindowLongPtrW(
        child_, GWLP_WNDPROC,
        reinterpret_cast<LONG_PTR>(&NativePlatform::ChildSubclassProc));
    ::SetPropW(child_, kPropOrigProc, reinterpret_cast<HANDLE>(orig));
  }

  AddTrayIcon();
}

void NativePlatform::ApplyFramelessFrame() {
  if (!top_level_ || !::IsWindow(top_level_)) {
    return;
  }
  // Retira la barra nativa de Windows manteniendo sombra y esquinas redondeadas
  // de Windows 11, ahora que `FlutterWindow::native_platform_` ya está activo.
  const MARGINS margins{0, 0, 0, 1};
  ::DwmExtendFrameIntoClientArea(top_level_, &margins);
  ::SetWindowPos(top_level_, nullptr, 0, 0, 0, 0,
                 SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE |
                     SWP_NOZORDER | SWP_NOACTIVATE);

  if (child_ && ::IsWindow(child_)) {
    RECT rect{};
    if (::GetClientRect(top_level_, &rect)) {
      ::MoveWindow(child_, rect.left, rect.top, rect.right - rect.left,
                   rect.bottom - rect.top, TRUE);
    }
  }
}

NativePlatform::~NativePlatform() {
  Shutdown();
}

void NativePlatform::Shutdown() {
  if (shutdown_done_) {
    return;
  }
  shutdown_done_ = true;

  if (async_state_) {
    std::unordered_map<uint64_t,
                       std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>>>
        stale_results;
    {
      std::lock_guard<std::mutex> lock(async_state_->mutex);
      async_state_->alive = false;
      async_state_->engine = nullptr;
      stale_results.swap(async_state_->pending_results);
    }
    // Libera resultados pendientes en el hilo plataforma mientras el engine sigue vivo.
    stale_results.clear();
  }

  if (channel_) {
    channel_->SetMethodCallHandler(nullptr);
    channel_.reset();
  }

  RemoveTrayIcon();

  if (child_ && ::IsWindow(child_)) {
    const auto orig =
        reinterpret_cast<LONG_PTR>(::GetPropW(child_, kPropOrigProc));
    if (orig) {
      ::SetWindowLongPtrW(child_, GWLP_WNDPROC, orig);
    }
    ::RemovePropW(child_, kPropOrigProc);
    ::RemovePropW(child_, kPropSelf);
    ::DragAcceptFiles(child_, FALSE);
  }
  if (top_level_ && ::IsWindow(top_level_)) {
    ::DragAcceptFiles(top_level_, FALSE);
  }
  child_ = nullptr;
  engine_ = nullptr;
}

void NativePlatform::Invoke(const char* method, flutter::EncodableMap args) {
  if (!channel_ || shutdown_done_) {
    return;
  }
  channel_->InvokeMethod(
      method, std::make_unique<flutter::EncodableValue>(std::move(args)));
}

bool NativePlatform::HandleTopLevelMessage(HWND hwnd,
                                           UINT message,
                                           WPARAM wparam,
                                           LPARAM lparam,
                                           LRESULT* result) {
  if (shutdown_done_) {
    return false;
  }

  if (taskbar_created_msg_ != 0 && message == taskbar_created_msg_) {
    tray_added_ = false;
    AddTrayIcon();
    return false;
  }

  switch (message) {
    case WM_NCCALCSIZE: {
      // Ventana sin marco: el área cliente ocupa toda la ventana. Al maximizar
      // se ajusta al área de trabajo del monitor para no solapar la barra de tareas.
      if (wparam == TRUE) {
        auto* params = reinterpret_cast<NCCALCSIZE_PARAMS*>(lparam);
        if (::IsZoomed(hwnd)) {
          MONITORINFO info{};
          info.cbSize = sizeof(info);
          HMONITOR monitor =
              ::MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
          if (::GetMonitorInfoW(monitor, &info)) {
            params->rgrc[0] = info.rcWork;
          }
        }
      }
      *result = 0;
      return true;
    }

    case WM_NCACTIVATE: {
      if (!::IsIconic(hwnd)) {
        // Evita que DefWindowProc repinte una barra de título nativa fantasma
        // al cambiar el foco mientras el área cliente cubre toda la ventana.
        *result = ::DefWindowProcW(hwnd, message, wparam,
                                   static_cast<LPARAM>(-1));
        return true;
      }
      return false;
    }

    case WM_NCHITTEST: {
      const LRESULT hit = HitTestEdges(hwnd, lparam);
      if (hit != HTCLIENT) {
        *result = hit;
        return true;
      }
      *result = HTCLIENT;
      return true;
    }

    case WM_GETMINMAXINFO: {
      auto* info = reinterpret_cast<MINMAXINFO*>(lparam);
      const double scale = DpiScale(hwnd);
      info->ptMinTrackSize.x = static_cast<LONG>(kMinWidthDip * scale);
      info->ptMinTrackSize.y = static_cast<LONG>(kMinHeightDip * scale);
      *result = 0;
      return true;
    }

    case WM_CLOSE:
      HandleCloseRequest();
      *result = 0;
      return true;

    case WM_SIZE: {
      if (wparam == SIZE_MAXIMIZED || wparam == SIZE_RESTORED) {
        const bool maximized = wparam == SIZE_MAXIMIZED;
        if (maximized != last_maximized_) {
          last_maximized_ = maximized;
          Invoke("onWindowMaximizedChanged",
                 {{flutter::EncodableValue("maximized"),
                   flutter::EncodableValue(maximized)}});
        }
      }
      return false;
    }

    case WM_ACTIVATE:
      Invoke("onWindowFocusChanged",
             {{flutter::EncodableValue("focused"),
               flutter::EncodableValue(LOWORD(wparam) != WA_INACTIVE)}});
      return false;

    case WM_DROPFILES:
      HandleDropFiles(hwnd, reinterpret_cast<HDROP>(wparam));
      *result = 0;
      return true;

    case kTrayCallbackMessage: {
      const UINT event = static_cast<UINT>(LOWORD(lparam));
      if (event == WM_LBUTTONDBLCLK) {
        ShowMainWindow();
        Invoke("onTrayAction", {{flutter::EncodableValue("action"),
                                 flutter::EncodableValue("open")}});
      } else if (event == WM_RBUTTONUP || event == WM_CONTEXTMENU) {
        ShowTrayMenu();
      }
      *result = 0;
      return true;
    }

    case kExitAppMessage:
      if (::IsWindow(hwnd)) {
        ::DestroyWindow(hwnd);
      }
      *result = 0;
      return true;

    default:
      return false;
  }
}

LRESULT NativePlatform::HitTestEdges(HWND hwnd, LPARAM lparam) const {
  if (fullscreen_ || ::IsZoomed(hwnd) || ::IsIconic(hwnd)) {
    return HTCLIENT;
  }
  RECT rect{};
  if (!::GetWindowRect(hwnd, &rect)) {
    return HTCLIENT;
  }
  const double scale = DpiScale(hwnd);
  const int border = std::max(1, static_cast<int>(kResizeBorderDip * scale));
  const int corner = border * 2;
  const int x = GET_X_LPARAM(lparam);
  const int y = GET_Y_LPARAM(lparam);

  const bool left = x < rect.left + border;
  const bool right = x >= rect.right - border;
  const bool top = y < rect.top + border;
  const bool bottom = y >= rect.bottom - border;

  const bool near_left = x < rect.left + corner;
  const bool near_right = x >= rect.right - corner;
  const bool near_top = y < rect.top + corner;
  const bool near_bottom = y >= rect.bottom - corner;

  if ((top && near_left) || (left && near_top)) return HTTOPLEFT;
  if ((top && near_right) || (right && near_top)) return HTTOPRIGHT;
  if ((bottom && near_left) || (left && near_bottom)) return HTBOTTOMLEFT;
  if ((bottom && near_right) || (right && near_bottom)) return HTBOTTOMRIGHT;
  if (left) return HTLEFT;
  if (right) return HTRIGHT;
  if (top) return HTTOP;
  if (bottom) return HTBOTTOM;
  return HTCLIENT;
}

// static
LRESULT CALLBACK NativePlatform::ChildSubclassProc(HWND hwnd,
                                                   UINT message,
                                                   WPARAM wparam,
                                                   LPARAM lparam) {
  auto* self = static_cast<NativePlatform*>(::GetPropW(hwnd, kPropSelf));
  const auto orig =
      reinterpret_cast<WNDPROC>(::GetPropW(hwnd, kPropOrigProc));
  if (!orig) {
    return ::DefWindowProcW(hwnd, message, wparam, lparam);
  }

  if (self && !self->shutdown_done_) {
    if (message == WM_NCHITTEST) {
      // Los bordes pertenecen a la ventana superior (redimensionado nativo).
      HWND parent = ::GetParent(hwnd);
      if (parent && self->HitTestEdges(parent, lparam) != HTCLIENT) {
        return HTTRANSPARENT;
      }
    } else if (message == WM_DROPFILES) {
      self->HandleDropFiles(hwnd, reinterpret_cast<HDROP>(wparam));
      return 0;
    }
  }
  return ::CallWindowProcW(orig, hwnd, message, wparam, lparam);
}

void NativePlatform::HandleDropFiles(HWND source, HDROP drop) {
  if (!drop) {
    return;
  }
  POINT pt{};
  ::DragQueryPoint(drop, &pt);
  const double scale = DpiScale(source);

  flutter::EncodableList paths;
  const UINT count = ::DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0);
  for (UINT i = 0; i < count; ++i) {
    const UINT len = ::DragQueryFileW(drop, i, nullptr, 0);
    if (len == 0) {
      continue;
    }
    std::wstring buffer(static_cast<size_t>(len) + 1, L'\0');
    const UINT copied =
        ::DragQueryFileW(drop, i, buffer.data(), static_cast<UINT>(buffer.size()));
    buffer.resize(copied);
    const std::string utf8 = Utf8FromUtf16(buffer.c_str());
    if (!utf8.empty()) {
      paths.emplace_back(utf8);
    }
  }
  ::DragFinish(drop);

  if (paths.empty()) {
    return;
  }

  // Coordenadas lógicas (DIP) relativas al área cliente, como Flutter.
  flutter::EncodableMap args;
  args[flutter::EncodableValue("paths")] =
      flutter::EncodableValue(std::move(paths));
  args[flutter::EncodableValue("x")] =
      flutter::EncodableValue(static_cast<double>(pt.x) / scale);
  args[flutter::EncodableValue("y")] =
      flutter::EncodableValue(static_cast<double>(pt.y) / scale);
  Invoke("onFilesDropped", std::move(args));
}

void NativePlatform::HandleCloseRequest() {
  // Con "minimizar a bandeja" activo se oculta de inmediato (sin parpadeo) y
  // Dart es notificado igualmente; sin la opción, Dart decide (ocultar o salir).
  if (minimize_to_tray_) {
    ::ShowWindow(top_level_, SW_HIDE);
  }
  Invoke("onCloseRequested", {});
}

void NativePlatform::HandleMethodCall(
    const flutter::MethodCall<flutter::EncodableValue>& call,
    std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result) {
  const std::string& method = call.method_name();
  const flutter::EncodableValue* args = call.arguments();

  if (method == "startDrag") {
    result->Success();
    StartDrag();
  } else if (method == "minimize") {
    ::ShowWindow(top_level_, SW_MINIMIZE);
    result->Success();
  } else if (method == "toggleMaximize") {
    result->Success(flutter::EncodableValue(ToggleMaximize()));
  } else if (method == "isMaximized") {
    result->Success(flutter::EncodableValue(::IsZoomed(top_level_) != FALSE));
  } else if (method == "setFullscreen") {
    SetFullscreen(GetBoolArg(args, "fullscreen", false));
    result->Success();
  } else if (method == "hideToTray") {
    HideToTray();
    result->Success();
  } else if (method == "showWindow") {
    ShowMainWindow();
    result->Success();
  } else if (method == "exitApp") {
    result->Success();
    ExitApp();
  } else if (method == "setMinimizeToTray") {
    minimize_to_tray_ = GetBoolArg(args, "enabled", false);
    result->Success();
  } else if (method == "pickUploadFiles") {
    PickFiles(false, std::wstring(), std::move(result));
  } else if (method == "pickSaveFile") {
    PickFiles(true, Utf16FromUtf8(GetStringArg(args, "defaultName")),
              std::move(result));
  } else {
    result->NotImplemented();
  }
}

void NativePlatform::StartDrag() {
  ::ReleaseCapture();
  ::SendMessageW(top_level_, WM_NCLBUTTONDOWN, HTCAPTION, 0);
}

bool NativePlatform::ToggleMaximize() {
  if (fullscreen_) {
    return false;
  }
  if (::IsZoomed(top_level_)) {
    ::ShowWindow(top_level_, SW_RESTORE);
  } else {
    ::ShowWindow(top_level_, SW_MAXIMIZE);
  }
  return ::IsZoomed(top_level_) != FALSE;
}

void NativePlatform::SetFullscreen(bool fullscreen) {
  if (fullscreen == fullscreen_) {
    return;
  }

  if (fullscreen) {
    fullscreen_was_maximized_ = ::IsZoomed(top_level_) != FALSE;
    if (fullscreen_was_maximized_) {
      ::ShowWindow(top_level_, SW_RESTORE);
    }
    ::GetWindowRect(top_level_, &fullscreen_saved_rect_);
    fullscreen_saved_style_ = ::GetWindowLongPtrW(top_level_, GWL_STYLE);

    MONITORINFO info{};
    info.cbSize = sizeof(info);
    HMONITOR monitor =
        ::MonitorFromWindow(top_level_, MONITOR_DEFAULTTONEAREST);
    if (!::GetMonitorInfoW(monitor, &info)) {
      return;
    }
    fullscreen_ = true;
    ::SetWindowLongPtrW(top_level_, GWL_STYLE,
                        (fullscreen_saved_style_ & ~WS_OVERLAPPEDWINDOW) |
                            WS_POPUP);
    ::SetWindowPos(top_level_, HWND_TOP, info.rcMonitor.left,
                   info.rcMonitor.top,
                   info.rcMonitor.right - info.rcMonitor.left,
                   info.rcMonitor.bottom - info.rcMonitor.top,
                   SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
  } else {
    fullscreen_ = false;
    ::SetWindowLongPtrW(top_level_, GWL_STYLE, fullscreen_saved_style_);
    ::SetWindowPos(top_level_, nullptr, fullscreen_saved_rect_.left,
                   fullscreen_saved_rect_.top,
                   fullscreen_saved_rect_.right - fullscreen_saved_rect_.left,
                   fullscreen_saved_rect_.bottom - fullscreen_saved_rect_.top,
                   SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED |
                       SWP_SHOWWINDOW);
    if (fullscreen_was_maximized_) {
      ::ShowWindow(top_level_, SW_MAXIMIZE);
    }
    const MARGINS margins{0, 0, 0, 1};
    ::DwmExtendFrameIntoClientArea(top_level_, &margins);
  }
}

void NativePlatform::ShowMainWindow() {
  if (::IsIconic(top_level_)) {
    ::ShowWindow(top_level_, SW_RESTORE);
  } else {
    ::ShowWindow(top_level_, SW_SHOW);
  }
  ::BringWindowToTop(top_level_);
  ::SetForegroundWindow(top_level_);
}

void NativePlatform::HideToTray() {
  ::ShowWindow(top_level_, SW_HIDE);
}

void NativePlatform::ExitApp() {
  RemoveTrayIcon();
  ::ShowWindow(top_level_, SW_HIDE);
  if (top_level_ && ::IsWindow(top_level_)) {
    ::PostMessageW(top_level_, kExitAppMessage, 0, 0);
  } else {
    ::PostQuitMessage(0);
  }
}

void NativePlatform::AddTrayIcon() {
  if (tray_added_ || !top_level_) {
    return;
  }
  if (!tray_icon_) {
    tray_icon_ = static_cast<HICON>(::LoadImageW(
        ::GetModuleHandleW(nullptr), MAKEINTRESOURCEW(IDI_APP_ICON), IMAGE_ICON,
        ::GetSystemMetrics(SM_CXSMICON), ::GetSystemMetrics(SM_CYSMICON),
        LR_DEFAULTCOLOR));
  }

  NOTIFYICONDATAW data{};
  data.cbSize = sizeof(data);
  data.hWnd = top_level_;
  data.uID = kTrayIconId;
  data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
  data.uCallbackMessage = kTrayCallbackMessage;
  data.hIcon = tray_icon_;
  wcscpy_s(data.szTip, L"RandyDesk");
  tray_added_ = ::Shell_NotifyIconW(NIM_ADD, &data) != FALSE;
}

void NativePlatform::RemoveTrayIcon() {
  if (tray_added_ && top_level_) {
    NOTIFYICONDATAW data{};
    data.cbSize = sizeof(data);
    data.hWnd = top_level_;
    data.uID = kTrayIconId;
    ::Shell_NotifyIconW(NIM_DELETE, &data);
    tray_added_ = false;
  }
  if (tray_icon_) {
    ::DestroyIcon(tray_icon_);
    tray_icon_ = nullptr;
  }
}

void NativePlatform::ShowTrayMenu() {
  HMENU menu = ::CreatePopupMenu();
  if (!menu) {
    return;
  }
  ::AppendMenuW(menu, MF_STRING, kMenuOpen, L"Abrir RandyDesk");
  ::AppendMenuW(menu, MF_STRING, kMenuHide, L"Ocultar en bandeja");
  ::AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
  ::AppendMenuW(menu, MF_STRING, kMenuExit, L"Salir de RandyDesk");

  POINT cursor{};
  ::GetCursorPos(&cursor);
  // Necesario para que el menú se cierre al hacer clic fuera.
  ::SetForegroundWindow(top_level_);
  const UINT cmd = static_cast<UINT>(::TrackPopupMenu(
      menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD, cursor.x,
      cursor.y, 0, top_level_, nullptr));
  ::PostMessageW(top_level_, WM_NULL, 0, 0);
  ::DestroyMenu(menu);

  switch (cmd) {
    case kMenuOpen:
      ShowMainWindow();
      Invoke("onTrayAction", {{flutter::EncodableValue("action"),
                               flutter::EncodableValue("open")}});
      break;
    case kMenuHide:
      HideToTray();
      Invoke("onTrayAction", {{flutter::EncodableValue("action"),
                               flutter::EncodableValue("hide")}});
      break;
    case kMenuExit:
      Invoke("onTrayAction", {{flutter::EncodableValue("action"),
                               flutter::EncodableValue("exit")}});
      break;
    default:
      break;
  }
}

void NativePlatform::PickFiles(
    bool save,
    const std::wstring& default_name,
    std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result) {
  std::shared_ptr<AsyncState> state = async_state_;
  const HWND owner = top_level_;
  uint64_t request_id = 0;
  {
    std::lock_guard<std::mutex> lock(state->mutex);
    if (!state->alive || !state->engine) {
      return;
    }
    request_id = state->next_request_id++;
    state->pending_results.emplace(request_id, std::move(result));
  }

  // El diálogo bloquea: se ejecuta fuera del hilo de UI y la respuesta vuelve
  // al hilo de plataforma con PostPlatformThreadTask.
  std::thread([state, request_id, owner, save, default_name]() {
    const HRESULT com_hr =
        ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

    std::vector<std::wstring> selected;
    std::vector<wchar_t> buffer(save ? 4096 : 262144, L'\0');
    if (save && !default_name.empty()) {
      wcsncpy_s(buffer.data(), buffer.size(), default_name.c_str(), _TRUNCATE);
    }

    static const wchar_t kFilter[] = L"Todos los archivos\0*.*\0";
    OPENFILENAMEW ofn{};
    ofn.lStructSize = sizeof(ofn);
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = kFilter;
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buffer.data();
    ofn.nMaxFile = static_cast<DWORD>(buffer.size());

    bool ok = false;
    if (save) {
      ofn.lpstrTitle = L"Guardar archivo";
      ofn.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST |
                  OFN_OVERWRITEPROMPT | OFN_HIDEREADONLY;
      ok = ::GetSaveFileNameW(&ofn) != FALSE;
    } else {
      ofn.lpstrTitle = L"Subir archivo";
      ofn.Flags = OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST |
                  OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
      ok = ::GetOpenFileNameW(&ofn) != FALSE;
    }

    if (ok) {
      const wchar_t* first = buffer.data();
      const size_t first_len = wcsnlen(first, buffer.size());
      const wchar_t* next = first + first_len + 1;
      if (!save && next < buffer.data() + buffer.size() && *next != L'\0') {
        // Selección múltiple: directorio\0archivo1\0archivo2\0\0
        std::wstring dir(first, first_len);
        if (!dir.empty() && dir.back() != L'\\' && dir.back() != L'/') {
          dir.push_back(L'\\');
        }
        const wchar_t* end = buffer.data() + buffer.size();
        while (next < end && *next != L'\0') {
          const size_t len = wcsnlen(next, static_cast<size_t>(end - next));
          selected.push_back(dir + std::wstring(next, len));
          next += len + 1;
        }
      } else {
        selected.emplace_back(first, first_len);
      }
    }

    if (SUCCEEDED(com_hr)) {
      ::CoUninitialize();
    }

    std::vector<std::string> utf8_paths;
    utf8_paths.reserve(selected.size());
    for (const auto& path : selected) {
      std::string utf8 = Utf8FromUtf16(path.c_str());
      if (!utf8.empty()) {
        utf8_paths.push_back(std::move(utf8));
      }
    }

    std::lock_guard<std::mutex> lock(state->mutex);
    if (!state->alive || !state->engine) {
      return;
    }
    state->engine->PostPlatformThreadTask(
        [state, request_id, save, utf8_paths]() {
          std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> res;
          {
            std::lock_guard<std::mutex> guard(state->mutex);
            if (!state->alive) {
              return;
            }
            auto it = state->pending_results.find(request_id);
            if (it == state->pending_results.end()) {
              return;
            }
            res = std::move(it->second);
            state->pending_results.erase(it);
          }
          if (!res) {
            return;
          }
          if (save) {
            if (utf8_paths.empty()) {
              res->Success(flutter::EncodableValue());
            } else {
              res->Success(flutter::EncodableValue(utf8_paths[0]));
            }
          } else {
            flutter::EncodableList list;
            for (const auto& path : utf8_paths) {
              list.emplace_back(path);
            }
            res->Success(flutter::EncodableValue(std::move(list)));
          }
        });
  }).detach();
}
