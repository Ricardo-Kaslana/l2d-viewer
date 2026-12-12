#include "flutter_window.h"

#include <chrono>
#include <cstdio>
#include <dwmapi.h>
#include <optional>
#include <string>
#include <utility>

#include <flutter/encodable_value.h>
#include <flutter/standard_method_codec.h>
#include <flutter/plugin_registrar.h>

#include "flutter/generated_plugin_registrant.h"
#include "../texture_handler.h"

namespace {

// How long the raster thread may go without sampling the registered external
// texture while Dart keeps marking frames before the runner treats the EGL
// context as permanently lost. A healthy raster thread samples the texture on
// every marked frame, so this only trips after a GPU driver reset.
constexpr auto kRasterStallThreshold = std::chrono::seconds(10);

// A watchdog restart passes `--gpu-context-lost-restart`. If the fresh
// process loses its context again within this window, the GPU is still in a
// bad state; prompt instead of spawning another window (restart-loop guard).
constexpr auto kGpuRestartLoopWindow = std::chrono::minutes(3);

// Internal window message posted from MaybeRecoverFromLostContext() so the
// restart happens outside Flutter's method-channel callback.
constexpr UINT kGpuContextLostMessage = WM_APP + 0x4C32;

// Method-channel sentinel for `register`: the NT handle was superseded and
// closed by the Rust frame loop before the platform thread could duplicate
// it. This is expected during a rapid resize; Dart retries on the next
// Updated event (which carries a newer handle) without surfacing an error.
constexpr int64_t kStaleTextureHandleId = -2;

// The StandardMethodCodec encodes Dart `int` as either Int32 (when the
// value fits in `int32_t`) or Int64 otherwise. NT handles from
// `ID3D12Device::CreateSharedHandle` frequently have the high bit set
// (e.g. 0x80000040), so Dart serializes them as Int64. Earlier code
// used `std::get<int32_t>` which threw `bad_variant_access` on the
// Int64 case; this helper accepts either encoding and returns the
// value as a signed 64-bit integer (suitable for reinterpreting as
// `HANDLE` / `uintptr_t`).
int64_t ReadInt64Arg(const flutter::EncodableValue& value) {
  if (const int32_t* p = std::get_if<int32_t>(&value)) {
    return static_cast<int64_t>(*p);
  }
  if (const int64_t* p = std::get_if<int64_t>(&value)) {
    return *p;
  }
  return -1;
}

}  // namespace

FlutterWindow::FlutterWindow(const flutter::DartProject& project)
    : project_(project) {}

FlutterWindow::~FlutterWindow() {}

bool FlutterWindow::OnCreate() {
  if (!Win32Window::OnCreate()) {
    return false;
  }

  RECT frame = GetClientArea();

  // The size here must match the window dimensions to avoid unnecessary surface
  // creation / destruction in the startup path.
  flutter_controller_ = std::make_unique<flutter::FlutterViewController>(
      frame.right - frame.left, frame.bottom - frame.top, project_);
  // Ensure that basic setup of the controller was successful.
  if (!flutter_controller_->engine() || !flutter_controller_->view()) {
    return false;
  }
  RegisterPlugins(flutter_controller_->engine());
  SetChildContent(flutter_controller_->view()->GetNativeWindow());

  // Wire up the Live2D shared-texture MethodChannel.
  // The channel name MUST match `TextureMethodChannel` in
  // `app/lib/bridge/texture_method_channel.dart`.
  texture_handler_ = std::make_unique<TextureHandler>();
  if (!texture_handler_->Initialize()) {
    // Texture registration is unavailable, but the rest of the app
    // can still run. The Dart side will see -1 from `register`.
    texture_handler_.reset();
  }

  {
    const std::wstring command_line = ::GetCommandLineW();
    launched_after_gpu_loss_ =
        command_line.find(L"--gpu-context-lost-restart") !=
        std::wstring::npos;

    wchar_t value[2] = {};
    raster_watchdog_debug_ =
        ::GetEnvironmentVariableW(
            L"L2D_GPU_WATCHDOG_DEBUG", value,
            static_cast<DWORD>(ARRAYSIZE(value))) > 0;
    fake_raster_stall_ =
        ::GetEnvironmentVariableW(
            L"L2D_FAKE_RASTER_STALL", value,
            static_cast<DWORD>(ARRAYSIZE(value))) > 0;
  }

  flutter::BinaryMessenger* messenger =
      flutter_controller_->engine()->messenger();
  // The TextureRegistrar lives on the PluginRegistrar. We obtain the
  // registrar ref via the engine, then ask the PluginRegistrarManager
  // singleton to wrap it as a `PluginRegistrar` whose
  // `texture_registrar()` accessor returns the TextureRegistrar we
  // hand to TextureHandler.
  FlutterDesktopPluginRegistrarRef registrar_ref =
      flutter_controller_->engine()->GetRegistrarForPlugin(
          "live2d_viewer_texture");
  flutter::PluginRegistrar* plugin_registrar =
      flutter::PluginRegistrarManager::GetInstance()
          ->GetRegistrar<flutter::PluginRegistrar>(registrar_ref);
  flutter::TextureRegistrar* registrar = plugin_registrar->texture_registrar();

  static const char kChannelName[] = "live2d_viewer/texture";
  texture_channel_ = std::make_unique<flutter::MethodChannel<>>(
      messenger, kChannelName, &flutter::StandardMethodCodec::GetInstance());

  texture_channel_->SetMethodCallHandler(
      [this, registrar](const flutter::MethodCall<>& call,
                        std::unique_ptr<flutter::MethodResult<>> result) {
        const std::string& method = call.method_name();
        const flutter::EncodableMap* args =
            std::get_if<flutter::EncodableMap>(call.arguments());

        if (method == "register") {
          if (!args || !registrar || !texture_handler_) {
            result->Success(flutter::EncodableValue(static_cast<int64_t>(-1)));
            return;
          }
          auto w_it = args->find(flutter::EncodableValue("width"));
          auto h_it = args->find(flutter::EncodableValue("height"));
          auto n_it = args->find(flutter::EncodableValue("native_handle"));
          if (w_it == args->end() || h_it == args->end() || n_it == args->end()) {
            result->Success(flutter::EncodableValue(static_cast<int64_t>(-1)));
            return;
          }
          const auto width = static_cast<uint32_t>(ReadInt64Arg(w_it->second));
          const auto height = static_cast<uint32_t>(ReadInt64Arg(h_it->second));
          const auto handle = static_cast<uint64_t>(ReadInt64Arg(n_it->second));
          // width/height are sent by Dart for symmetry with the
          // TextureHandler C++ API; TextureHandler reads actual
          // dimensions from the D3D11Texture2D desc after
          // OpenSharedHandle.
          (void)width;
          (void)height;
          const TextureHandler::OpenSharedHandleResult open_result =
              texture_handler_->OpenSharedHandle(handle);
          if (open_result ==
              TextureHandler::OpenSharedHandleResult::kStaleHandle) {
            // The handle died before it reached us (a resize reallocated the
            // texture). There is no registered texture to fall back to, so
            // ask Dart to retry with the next Updated event instead of
            // tearing down the renderer with a fatal error.
            std::fprintf(stderr,
                         "[live2d/texture] register: handle 0x%llx was "
                         "already closed by the producer; retrying on the "
                         "next frame\n",
                         static_cast<unsigned long long>(handle));
            result->Success(
                flutter::EncodableValue(kStaleTextureHandleId));
            return;
          }
          if (open_result != TextureHandler::OpenSharedHandleResult::kOk) {
            result->Success(flutter::EncodableValue(static_cast<int64_t>(-1)));
            return;
          }
          const int64_t id = texture_handler_->RegisterWithFlutter(registrar);
          result->Success(flutter::EncodableValue(id));
        } else if (method == "update") {
          // In-place NT handle swap. On resize the Rust side reallocates
          // the offscreen D3D12 texture and mints a fresh NT handle; we
          // must point ANGLE at the new handle WITHOUT tearing down the
          // Flutter TextureLayer. Unregister+register (the old resize
          // path) destroys `texture_variant_` on the platform thread
          // while the raster thread is painting that layer, which makes
          // the engine throw an uncaught std::future_error across a
          // noexcept boundary -> terminate -> process abort (the
          // probabilistic resize crash). OpenSharedHandle atomically
          // swaps {handle,width,height} under state_mutex_, and
          // RegisterWithFlutter early-returns the EXISTING texture id
          // because flutter_texture_id_ is already set, so the layer is
          // never unregistered.
          if (!args || !registrar || !texture_handler_) {
            result->Success(flutter::EncodableValue(static_cast<int64_t>(-1)));
            return;
          }
          auto n_it = args->find(flutter::EncodableValue("native_handle"));
          if (n_it == args->end()) {
            result->Success(flutter::EncodableValue(static_cast<int64_t>(-1)));
            return;
          }
          const auto handle = static_cast<uint64_t>(ReadInt64Arg(n_it->second));
          const TextureHandler::OpenSharedHandleResult open_result =
              texture_handler_->OpenSharedHandle(handle);
          if (open_result ==
              TextureHandler::OpenSharedHandleResult::kStaleHandle) {
            // A rapid resize reallocated the texture and closed this NT
            // handle before the update landed. Keep the currently registered
            // texture and report its id: the raster thread can still sample
            // it, and the next Updated event (which already carries the
            // newest handle) will swap it in place.
            const int64_t id = texture_handler_->GetTextureId();
            std::fprintf(stderr,
                         "[live2d/texture] update: handle 0x%llx was already "
                         "closed by the producer; keeping texture id %lld\n",
                         static_cast<unsigned long long>(handle),
                         static_cast<long long>(id));
            result->Success(flutter::EncodableValue(id));
            return;
          }
          if (open_result != TextureHandler::OpenSharedHandleResult::kOk) {
            result->Success(flutter::EncodableValue(static_cast<int64_t>(-1)));
            return;
          }
          const int64_t id = texture_handler_->RegisterWithFlutter(registrar);
          result->Success(flutter::EncodableValue(id));
        } else if (method == "mark_frame_available") {
          if (!args || !registrar || !texture_handler_) {
            result->Success(flutter::EncodableValue());
            return;
          }
          // MarkTextureFrameAvailable takes the ID we returned from
          // `register`; we just need to propagate the ping.
          if (texture_handler_->MarkFrameAvailable(registrar)) {
            MaybeRecoverFromLostContext();
            result->Success(flutter::EncodableValue());
          } else {
            result->Error("mark_frame_available_failed",
                          "TextureRegistrar::MarkTextureFrameAvailable failed");
          }
        } else if (method == "unregister") {
          if (texture_handler_ && registrar) {
            texture_handler_->UnregisterFromFlutter(registrar);
            texture_handler_->ReleaseTexture();
          }
          result->Success(flutter::EncodableValue());
        } else {
          result->NotImplemented();
        }
      });

  // Immersive fullscreen channel (mirrors Android's live2d_viewer/immersive).
  static const char kImmersiveChannelName[] = "live2d_viewer/immersive";
  immersive_channel_ = std::make_unique<flutter::MethodChannel<>>(
      messenger, kImmersiveChannelName,
      &flutter::StandardMethodCodec::GetInstance());

  immersive_channel_->SetMethodCallHandler(
      [this](const flutter::MethodCall<>& call,
             std::unique_ptr<flutter::MethodResult<>> result) {
        const std::string& method = call.method_name();
        HWND hwnd = GetHandle();

        if (method == "enable") {
          if (is_fullscreen_) {
            result->Success(flutter::EncodableValue());
            return;
          }
          saved_style_ = GetWindowLongPtr(hwnd, GWL_STYLE);
          GetWindowRect(hwnd, &saved_rect_);
          SetWindowLongPtr(hwnd, GWL_STYLE,
                           (saved_style_ & ~WS_OVERLAPPEDWINDOW) | WS_POPUP);
          HMONITOR monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
          MONITORINFO info = {sizeof(MONITORINFO)};
          GetMonitorInfo(monitor, &info);
          SetWindowPos(hwnd, HWND_TOP, info.rcMonitor.left, info.rcMonitor.top,
                       info.rcMonitor.right - info.rcMonitor.left,
                       info.rcMonitor.bottom - info.rcMonitor.top,
                       SWP_FRAMECHANGED | SWP_SHOWWINDOW);
          is_fullscreen_ = true;
          result->Success(flutter::EncodableValue());
        } else if (method == "disable") {
          if (!is_fullscreen_) {
            result->Success(flutter::EncodableValue());
            return;
          }
          SetWindowLongPtr(hwnd, GWL_STYLE, saved_style_);
          SetWindowPos(hwnd, nullptr, saved_rect_.left, saved_rect_.top,
                       saved_rect_.right - saved_rect_.left,
                       saved_rect_.bottom - saved_rect_.top,
                       SWP_FRAMECHANGED | SWP_SHOWWINDOW);
          is_fullscreen_ = false;
          result->Success(flutter::EncodableValue());
        } else {
          result->NotImplemented();
        }
      });

  flutter_controller_->engine()->SetNextFrameCallback([&]() {
    this->Show();
  });

  // Flutter can complete the first frame before the "show window" callback is
  // registered. The following call ensures a frame is pending to ensure the
  // window is shown. It is a no-op if the first frame hasn't completed yet.
  flutter_controller_->ForceRedraw();

  return true;
}

void FlutterWindow::OnDestroy() {
  // Drop the channel first so Dart-side calls stop reaching the
  // handler while we tear down the texture resources.
  immersive_channel_.reset();
  texture_channel_.reset();
  if (texture_handler_) {
    texture_handler_.reset();
  }
  if (flutter_controller_) {
    flutter_controller_ = nullptr;
  }

  Win32Window::OnDestroy();
}

LRESULT
FlutterWindow::MessageHandler(HWND hwnd, UINT const message,
                              WPARAM const wparam,
                              LPARAM const lparam) noexcept {
  // Give Flutter, including plugins, an opportunity to handle window messages.
  if (flutter_controller_) {
    std::optional<LRESULT> result =
        flutter_controller_->HandleTopLevelWindowProc(hwnd, message, wparam,
                                                      lparam);
    if (result) {
      return *result;
    }
  }

  if (message == kGpuContextLostMessage) {
    HandleGpuContextLost();
    return 0;
  }

  switch (message) {
    case WM_FONTCHANGE:
      flutter_controller_->engine()->ReloadSystemFonts();
      break;
    case WM_SIZE:
      // Restoring from minimize makes the raster thread start sampling
      // again; give it a fresh stall window instead of counting the
      // minimized gap as a dead context.
      if (wparam == SIZE_RESTORED && texture_handler_) {
        texture_handler_->ResetRasterWatchdog();
      }
      break;
    case WM_POWERBROADCAST:
      // Modern Standby pauses both threads; wall time keeps moving. Without
      // this reset the first mark after resume would look like a ten-second
      // raster stall.
      if ((wparam == PBT_APMRESUMEAUTOMATIC ||
           wparam == PBT_APMRESUMESUSPEND) &&
          texture_handler_) {
        texture_handler_->ResetRasterWatchdog();
      }
      break;
  }

  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}

void FlutterWindow::MaybeRecoverFromLostContext() {
  if (!texture_handler_ || gpu_recovery_pending_) {
    return;
  }

  const auto now = std::chrono::steady_clock::now();
  // A gap between marks means the process was paused (sleep, debugger,
  // modern standby). Do not count that gap as a dead raster thread.
  if (last_mark_time_ != std::chrono::steady_clock::time_point{} &&
      now - last_mark_time_ > std::chrono::seconds(2)) {
    texture_handler_->ResetRasterWatchdog();
  }
  last_mark_time_ = now;

  // Throttle the Win32/DWM visibility queries; marks arrive at up to 120 Hz.
  if (now - last_watchdog_check_time_ < std::chrono::seconds(1)) {
    return;
  }
  last_watchdog_check_time_ = now;

  HWND hwnd = GetHandle();
  DWORD cloaked = 0;
  const bool is_cloaked =
      SUCCEEDED(::DwmGetWindowAttribute(
          hwnd, DWMWA_CLOAKED, &cloaked,
          static_cast<DWORD>(sizeof(cloaked)))) &&
      cloaked != 0;
  const bool available =
      ::IsWindowVisible(hwnd) && !::IsIconic(hwnd) && !is_cloaked;
  if (!available) {
    SuspendRasterWatchdog();
    return;
  }
  if (raster_watchdog_suspended_) {
    // The window just became available again: start a fresh stall window.
    raster_watchdog_suspended_ = false;
    texture_handler_->ResetRasterWatchdog();
  }

  if (raster_watchdog_debug_ &&
      now - last_watchdog_log_time_ >= std::chrono::seconds(1)) {
    last_watchdog_log_time_ = now;
    const double sample_age =
        texture_handler_->SecondsSinceLastRasterSample();
    if (sample_age < 0.0) {
      std::fprintf(stderr,
                   "[live2d/gpu] watchdog: raster thread has not sampled "
                   "the texture yet\n");
    } else {
      std::fprintf(stderr,
                   "[live2d/gpu] watchdog: last raster sample %.2fs ago\n",
                   sample_age);
    }
  }

  bool stalled = texture_handler_->RasterStalledFor(kRasterStallThreshold);
  if (fake_raster_stall_ &&
      texture_handler_->RasterWatchdogArmedFor(kRasterStallThreshold)) {
    stalled = true;
  }
  if (!stalled) {
    return;
  }

  gpu_recovery_pending_ = true;
  std::fprintf(
      stderr,
      "[live2d/gpu] raster thread has not sampled the shared texture for "
      "%.0f+s while frames are still being marked; treating the EGL context "
      "as permanently lost (GPU TDR/driver reset)\n",
      std::chrono::duration<double>(kRasterStallThreshold).count());
  std::fflush(stderr);
  // Do not restart inside the method-channel callback: post a message and
  // let the platform message loop handle it.
  ::PostMessageW(hwnd, kGpuContextLostMessage, 0, 0);
}

void FlutterWindow::SuspendRasterWatchdog() {
  if (raster_watchdog_suspended_) {
    return;
  }
  raster_watchdog_suspended_ = true;
  if (texture_handler_) {
    texture_handler_->ResetRasterWatchdog();
  }
}

void FlutterWindow::HandleGpuContextLost() {
  const auto now = std::chrono::steady_clock::now();
  const bool restarted_recently =
      launched_after_gpu_loss_ &&
      now - process_start_time_ < kGpuRestartLoopWindow;
  if (restarted_recently) {
    std::fprintf(stderr,
                 "[live2d/gpu] EGL context lost again shortly after a "
                 "watchdog restart; asking the user to restart manually\n");
    std::fflush(stderr);
    ::MessageBoxW(
        GetHandle(),
        L"The graphics driver reset the GPU and Flutter's rendering context "
        L"was lost again right after a restart. This window can no longer "
        L"render.\n\nThe app will close. Restart it manually; if this keeps "
        L"happening, update or reinstall the graphics driver.",
        L"Live2D Viewer - GPU reset", MB_OK | MB_ICONERROR | MB_SETFOREGROUND |
                                           MB_TOPMOST);
    // The Flutter engine cannot recover from EGL context loss in this
    // version; a frozen window is worse than a closed one.
    std::fflush(stderr);
    ::ExitProcess(1);
  }
  RestartApplication();
}

void FlutterWindow::RestartApplication() {
  wchar_t exe_path[MAX_PATH] = {};
  const DWORD path_len = ::GetModuleFileNameW(
      nullptr, exe_path, static_cast<DWORD>(ARRAYSIZE(exe_path)));
  if (path_len == 0 ||
      path_len >= static_cast<DWORD>(ARRAYSIZE(exe_path))) {
    std::fprintf(stderr,
                 "[live2d/gpu] watchdog restart failed: "
                 "GetModuleFileNameW error=%lu\n",
                 ::GetLastError());
    std::fflush(stderr);
    ::ExitProcess(1);
  }

  std::wstring command_line = ::GetCommandLineW();
  if (command_line.find(L"--gpu-context-lost-restart") ==
      std::wstring::npos) {
    command_line += L" --gpu-context-lost-restart";
  }
  // The fake-stall hook exists only to test the restart path; never carry
  // it into the new process.
  ::SetEnvironmentVariableW(L"L2D_FAKE_RASTER_STALL", nullptr);

  // Run the new instance from the bundle directory so the relative `data`
  // asset path resolves exactly like the current process, regardless of the
  // directory this instance happened to inherit.
  std::wstring working_dir = exe_path;
  const size_t last_separator = working_dir.find_last_of(L"\\/");
  if (last_separator != std::wstring::npos) {
    working_dir.resize(last_separator);
  }

  STARTUPINFOW startup_info{};
  startup_info.cb = sizeof(startup_info);
  PROCESS_INFORMATION process_info{};
  const BOOL created = ::CreateProcessW(
      exe_path, command_line.data(), nullptr, nullptr, FALSE, 0, nullptr,
      working_dir.empty() ? nullptr : working_dir.c_str(), &startup_info,
      &process_info);
  if (created) {
    ::CloseHandle(process_info.hThread);
    ::CloseHandle(process_info.hProcess);
    std::fprintf(stderr,
                 "[live2d/gpu] watchdog restarted the app (pid %lu); "
                 "exiting the frozen instance\n",
                 static_cast<unsigned long>(process_info.dwProcessId));
  } else {
    std::fprintf(stderr,
                 "[live2d/gpu] watchdog restart failed: CreateProcessW "
                 "error=%lu\n",
                 ::GetLastError());
  }
  std::fflush(stderr);
  // The engine's ANGLE teardown is not reliable after context loss and its
  // raster thread is failing every frame; skip Flutter/ANGLE destruction and
  // exit the broken process directly so the fresh instance can own the GPU.
  ::ExitProcess(created ? 0 : 1);
}
