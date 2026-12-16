#ifndef RUNNER_FLUTTER_WINDOW_H_
#define RUNNER_FLUTTER_WINDOW_H_

#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <flutter/method_channel.h>

#include <chrono>
#include <memory>

#include "win32_window.h"

class TextureHandler;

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
  // GPU-context-loss watchdog.
  //
  // Flutter 3.35.5 never recovers from a lost ANGLE EGL context (a GPU
  // driver reset/TDR removes the engine's D3D11 device): every frame fails
  // `eglMakeCurrent`, nothing is presented, and the window freezes while
  // Dart and the Win32 message loop keep running
  // (flutter/flutter#190383, flutter/flutter#198127). While the Viewer is
  // marking frames, a silent external-texture raster heartbeat means that
  // state. Restarting the process is the only in-app recovery on this
  // engine version.
  void MaybeRecoverFromLostContext();
  void HandleGpuContextLost();
  void RestartApplication();
  void SuspendRasterWatchdog();

  // True while a recovery restart is already scheduled so repeated marks
  // cannot post the recovery message twice.
  bool gpu_recovery_pending_ = false;
  // Set when this process was launched by RestartApplication(); a second
  // loss shortly after that restart prompts instead of looping.
  bool launched_after_gpu_loss_ = false;
  // True while the window is minimized/cloaked/invisible; the raster thread
  // is legitimately idle then and the watchdog clock is reset on resume.
  bool raster_watchdog_suspended_ = false;
  // `L2D_GPU_WATCHDOG_DEBUG` prints the heartbeat age once per second.
  bool raster_watchdog_debug_ = false;
  std::chrono::steady_clock::time_point process_start_time_ =
      std::chrono::steady_clock::now();
  std::chrono::steady_clock::time_point last_watchdog_log_time_ =
      std::chrono::steady_clock::now();
  // Win32 visibility/DWM queries are throttled to once per second; marks
  // arrive at up to 120 Hz.
  std::chrono::steady_clock::time_point last_watchdog_check_time_ =
      std::chrono::steady_clock::now();
  // Previous mark time. A gap (sleep, debugger break, modern standby) means
  // the raster thread was legitimately paused, so the heartbeat gets a fresh
  // stall window instead of restarting the app.
  std::chrono::steady_clock::time_point last_mark_time_{};
  // `L2D_FAKE_RASTER_STALL` simulates the lost-context state after ten
  // seconds of marking; used to exercise the restart path without a TDR.
  bool fake_raster_stall_ = false;

  // The project to run.
  flutter::DartProject project_;

  // The Flutter instance hosted by this window.
  std::unique_ptr<flutter::FlutterViewController> flutter_controller_;

  // Manages the D3D11 import of the Rust-side D3D12 shared texture.
  std::unique_ptr<TextureHandler> texture_handler_;

  // Held alive so the Dart-side `register`/`mark_frame_available`/
  // `unregister` calls keep reaching the handler set in OnCreate.
  std::unique_ptr<flutter::MethodChannel<>> texture_channel_;

  // Immersive fullscreen state (live2d_viewer/immersive channel).
  std::unique_ptr<flutter::MethodChannel<>> immersive_channel_;
  bool is_fullscreen_ = false;
  LONG_PTR saved_style_ = 0;
  RECT saved_rect_ = {};
};

#endif  // RUNNER_FLUTTER_WINDOW_H_
