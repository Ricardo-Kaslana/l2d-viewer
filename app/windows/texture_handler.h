#ifndef TEXTURE_HANDLER_H_
#define TEXTURE_HANDLER_H_

#include <d3d11_1.h>
#include <flutter/texture_registrar.h>
#include <atomic>
#include <chrono>
#include <memory>
#include <mutex>
#include <cstdint>
#include <wrl/client.h>

// Manages a D3D11 device and imports shared textures for Flutter rendering.
class TextureHandler {
 public:
  TextureHandler();
  ~TextureHandler();

  // Initialize the D3D11 device and immediate context.
  // Returns true on success.
  bool Initialize();

  // Result of OpenSharedHandle.
  enum class OpenSharedHandleResult {
    // The handle was duplicated and imported; the current
    // {handle,width,height} snapshot now points at it.
    kOk,
    // The NT handle was already closed by the producer. This is expected
    // during a rapid resize: the Rust frame loop reallocated the shared
    // texture and closed the old NT handle before this method-channel call
    // reached the platform thread. The current snapshot is still valid;
    // the next Updated event carries the newest handle.
    kStaleHandle,
    // A real import failure (D3D11 device, OpenSharedResource1, ...).
    kError,
  };

  // Open a shared texture handle (from D3D12 shared resource).
  // |handle| is the NT handle value exported by SharedTextureHandle
  // (minted by `ID3D12Device::CreateSharedHandle`). We duplicate it
  // into our own process handle table and hand the duplicate to
  // Flutter as a `kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle`,
  // letting ANGLE open it on its own D3D11 device (the cross-device
  // `eglBindTexImage` path was failing for a texture we opened on a
  // private D3D11 device; see docs/ARCHITECTURE.md).
  OpenSharedHandleResult OpenSharedHandle(uint64_t handle);

  // Get the width of the currently opened texture.
  // Returns 0 if no texture is open.
  uint32_t GetWidth() const;

  // Get the height of the currently opened texture.
  // Returns 0 if no texture is open.
  uint32_t GetHeight() const;

  // Register the current D3D11 texture with Flutter's texture registrar.
  // Returns the Flutter texture ID, or -1 on failure.
  int64_t RegisterWithFlutter(flutter::TextureRegistrar* registrar);

  // The Flutter texture ID minted by RegisterWithFlutter, or -1 when no
  // texture is registered. Used by the `update` handler to keep the
  // existing id when a stale handle is ignored.
  int64_t GetTextureId() const { return flutter_texture_id_; }

  // Unregister the texture from Flutter.
  void UnregisterFromFlutter(flutter::TextureRegistrar* registrar);

  // Notify Flutter that a new frame is available.
  bool MarkFrameAvailable(flutter::TextureRegistrar* registrar);

  // Release the D3D11 texture (but keep the device).
  void ReleaseTexture();

  // --- Raster-thread heartbeat ------------------------------------------
  //
  // `ObtainDescriptor` runs on Flutter's raster thread every time the
  // registered external texture is composited. After a GPU driver reset
  // (TDR) ANGLE's EGL context is permanently lost; Flutter 3.35.5 then fails
  // `eglMakeCurrent` on every frame and never recreates the context
  // (flutter/flutter#190383, flutter/flutter#198127). The Rust frame loop
  // keeps producing shared textures and Dart keeps calling
  // `mark_frame_available`, but the raster thread never samples the texture
  // again. The runner combines these two signals to detect that state and
  // restarts the app instead of leaving a frozen window behind.
  //
  // All three methods may only be called from the platform thread (the
  // method-channel handler / Win32 message loop). The raster thread only
  // writes `last_raster_sample_ns_`.
  //
  // Returns true when a texture has been registered for at least |threshold|
  // and the raster thread has not sampled it for |threshold| (or never
  // sampled it at all). The caller must only invoke this while frames are
  // actively being marked and the window is visible.
  bool RasterStalledFor(std::chrono::steady_clock::duration threshold) const;

  // Restart the stall clock without touching registration state. Called
  // after the window becomes visible again or the machine resumes from
  // sleep, where the raster thread is legitimately paused.
  void ResetRasterWatchdog();

  // Seconds since the raster thread last sampled the texture, or -1 when it
  // has never sampled the currently registered texture. Diagnostics only.
  double SecondsSinceLastRasterSample() const;

  // Returns true when a texture has been registered for at least |threshold|.
  // Used by the manual fake-stall test hook; not part of the recovery logic.
  bool RasterWatchdogArmedFor(
      std::chrono::steady_clock::duration threshold) const;

 private:
  // D3D11 Device1. Retained for diagnostic purposes (adapter LUID
  // comparison vs. the D3D12 device on the Rust side) and as a
  // fallback path if the DxgiSharedHandle route turns out to be
  // unsupported by the installed ANGLE.
  Microsoft::WRL::ComPtr<ID3D11Device1> device_;
  Microsoft::WRL::ComPtr<ID3D11DeviceContext> context_;

  // The duplicated NT handle for the D3D12 shared resource. We hand
  // this to Flutter via `kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle`
  // so ANGLE opens it on its own D3D11 device, avoiding the cross-device
  // `eglBindTexImage` failure we saw when opening the texture on a
  // private D3D11 device.
  //
  // Concurrency: `OpenSharedHandle`/`ReleaseTexture` run on the Flutter
  // platform thread, while `ObtainDescriptor` (the GpuSurfaceTexture
  // callback) runs on the raster thread. `state_mutex_` guards the
  // triple {shared_nt_handle_, width_, height_} so the raster thread
  // never observes a half-swapped handle+dimensions during a resize or
  // model switch. `prev_nt_handle_` holds the handle from the previous
  // generation: OpenSharedHandle closes it only when swapping in the
  // *next* handle, so a raster read that grabbed the old handle just
  // before the swap still points at a live NT handle for that frame
  // (one-generation deferral avoids a use-after-CloseHandle -> fastfail).
  mutable std::mutex state_mutex_;
  HANDLE shared_nt_handle_ = nullptr;
  HANDLE prev_nt_handle_ = nullptr;

  // Cached texture dimensions. Guarded by state_mutex_.
  uint32_t width_ = 0;
  uint32_t height_ = 0;

  // Flutter texture ID.
  int64_t flutter_texture_id_ = -1;

  // GPU surface texture wrapper for Flutter, held as the TextureVariant
  // (std::variant) that TextureRegistrar::RegisterTexture expects.
  std::unique_ptr<flutter::TextureVariant> texture_variant_;

  // Internal callback that provides the surface descriptor to Flutter.
  const FlutterDesktopGpuSurfaceDescriptor* ObtainDescriptor(size_t width,
                                                             size_t height);

  // Steady-clock nanoseconds for the raster watchdog heartbeats.
  static int64_t SteadyNowNs();

  // Set when a *new* Flutter texture id is minted in RegisterWithFlutter;
  // cleared in UnregisterFromFlutter/ReleaseTexture. All writes happen on
  // the platform thread; atomic keeps the heartbeat lock-free for the read
  // path in the mark handler.
  std::atomic<int64_t> registered_at_ns_{0};
  // Written by ObtainDescriptor on the raster thread, read on the platform
  // thread. 0 means "not sampled since registration".
  std::atomic<int64_t> last_raster_sample_ns_{0};
};

#endif  // TEXTURE_HANDLER_H_
