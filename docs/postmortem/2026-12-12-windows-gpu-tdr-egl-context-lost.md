# Windows GPU 驱动重置后 EGL 上下文永久丢失，窗口假死

> **English summary:** A GPU driver reset (TDR) removed ANGLE's D3D11 device. Flutter 3.35.5 never recreates a lost EGL context, so the window kept failing `eglMakeCurrent` and presented nothing while Dart and the Win32 loop stayed alive. The Windows runner now watches the external-texture raster heartbeat and restarts the process when it goes silent.

> 平台：Windows x86_64（RTX 4060 Laptop 独显实测）
> 时间：2026-12-12
> 相关文档：[`docs/DEBUGGING.md`](../DEBUGGING.md)、[`2026-07-30-windows-model-switch-process-crash.md`](2026-07-30-windows-model-switch-process-crash.md)

## 0. 一句话结论

用户报告"在 View 模型时应用出错"，stderr 反复打印：

```
EGL Error: Context Lost (12302) in .../egl/surface.cc:52
EGL Error: Context Lost (12302) in .../egl/context.cc:33
Could not make the context current to acquire the frame.
```

根因不是共享纹理协议的 bug，而是 **NVIDIA 驱动发生了一次 GPU 重置（TDR）**：Windows 系统日志在 17:37 记录 `nvlddmkm` 事件 153（`Error occurred on GPUID: 100`），WER 记录 `LiveKernelEvent 141`（`LKD_0x141_Tdr:6_IMAGE_nvlddmkm.sys_Ada`）。GPU 重置移除了 ANGLE 的 D3D11 device，EGL 上下文进入永久丢失状态。**Flutter 3.35.5 的 Windows embedder 不会重建上下文**（[flutter/flutter#190383](https://github.com/flutter/flutter/issues/190383)、[flutter/flutter#198127](https://github.com/flutter/flutter/issues/198127)）：raster 线程每帧 `eglMakeCurrent` 都失败，什么都不呈现，但 Dart isolate 和 Win32 消息循环仍活着，于是窗口看起来"假死"。

Rust 侧和 Dart 侧都没有死：日志里 context lost 之后仍然出现 `update: swapping native_handle=...`、`OpenSharedHandle: imported ...`、`update: returned texture_id=...`。这正是关键证据——**frame loop 还在跑，只有 Flutter 的光栅化上下文死了**。

修复（本次）：Windows runner 新增 **raster heartbeat watchdog**。外部纹理的 `ObtainDescriptor`（光栅线程）是心跳；`mark_frame_available`（平台线程）仍在持续时，如果心跳静默满 10 秒，就判定 EGL 上下文已永久丢失并**重启进程**。3 分钟内重启过又再次丢失时弹原生 MessageBox，避免重启循环。

---

## 1. 症状与误判边界

### 1.1 症状

- 打开 Viewer 加载模型后，窗口冻结在最后一帧（或黑/灰），拖动、缩放、按钮全部无视觉反馈。
- stderr 每帧重复两条 `Context Lost (12302)` 与 `Could not make the context current to acquire the frame.`。
- 进程没有退出；Dart 定时器、MethodChannel、Win32 消息循环都还在工作。
- 重启应用后一切正常，直到下一次 GPU 重置。

### 1.2 为什么不是共享纹理代码的 bug

- `TextureHandler::OpenSharedHandle` 在这些错误之后仍然成功：`imported 600x783 ... duplicated NT handle ...`。
- Dart 侧继续收到 `FrameEvent.updated` 并调用 `mark_frame_available`（日志里 `update: returned texture_id=...` 在 context lost 之后仍出现）。
- 错误全部来自 `eglMakeCurrent`：`surface.cc:52` 是 `Surface::MakeCurrent`，`context.cc:33` 是 `Context::MakeCurrent`。这是 ANGLE 报告 **device removed** 的方式（`EGL_CONTEXT_LOST`，0x300E / 12302）。
- 系统日志确认 GPU 重置：
  - `Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='nvlddmkm'}` → 事件 153，`Error occurred on GPUID: 100`。
  - `Get-WinEvent -FilterHashtable @{LogName='Application'}` → WER `LiveKernelEvent`，`P1=141`，`LKD_0x141_Tdr:6_IMAGE_nvlddmkm.sys_Ada`。

数据竞争、texture 注册生命周期、D3D12 teardown 都能在日志里找到各自的痕迹；本次三者都没有。**崩溃/错误码先于假设**：`12302` 直接指向 EGL 上下文丢失，先查 GPU 是否重置，不要先怀疑 handle 交换。

---

## 2. 为什么 Flutter 3.35.5 不能自愈

`flutter::egl::Manager` 在 engine 启动时创建 display / render context / resource context。上下文丢失后：

- `Surface::MakeCurrent` / `Context::MakeCurrent` 永远返回 `EGL_CONTEXT_LOST`；
- embedder 没有"context lost"通知 API，也不会重建 `Manager`；
- Dart 和平台线程照常运行，所以从外部看应用"没崩"，但永远不会再 present。

这是 2026-12-08 关闭的 flutter/flutter#198127 和仍开放的 #190383 描述的同一问题。完整修复需要在 embedder 内重建 EGL display/context（或至少向应用报告永久丢失）。**升级 Flutter 是真正的根治方向；当前版本只能在应用层做恢复。**

---

## 3. 修复：raster heartbeat watchdog + 进程重启

### 3.1 判定信号

`TextureHandler::ObtainDescriptor` 在 **光栅线程** 上、每次 Flutter 合成外部纹理时被调用；`MarkTextureFrameAvailable`（`mark_frame_available` channel）在 **平台线程** 上、每次 Rust 产出新帧时被调用。正常路径下两者同频。上下文丢失后：

- `mark_frame_available` 仍以 30/60/120 Hz 到达；
- `ObtainDescriptor` 完全静默。

因此 watchdog 的规则是：

```
纹理已注册满 10s
&& 窗口可见、未最小化、未被 DWM cloak
&& 正在收到 mark_frame_available
&& 距离上一次 ObtainDescriptor 满 10s（或从未采样）
=> EGL 上下文已永久丢失，重启进程
```

### 3.2 实现位置

- `app/windows/texture_handler.h` / `.cpp`
  - `ObtainDescriptor` 写入 `last_raster_sample_ns_`（`std::atomic`，光栅线程）。
  - `RegisterWithFlutter` 首次分配 texture id 时写入 `registered_at_ns_`；`update` 复用 id 时不重置（句柄交换期间光栅线程本就在采样）。
  - `RasterStalledFor(threshold)` / `ResetRasterWatchdog()` 供平台线程使用。
- `app/windows/runner/flutter_window.h` / `.cpp`
  - `mark_frame_available` 成功后调用 `MaybeRecoverFromLostContext()`（查询节流到 1 次/秒，避免 120 Hz 的 Win32/DWM 调用）。
  - 触发时 `PostMessage(WM_APP + ...)`，在消息循环里重启，不在 MethodChannel 回调里直接 `ExitProcess`。
  - `RestartApplication()`：`CreateProcessW` 同一 exe（工作目录固定为 bundle 目录）+ `--gpu-context-lost-restart`，然后 `ExitProcess`。**不优雅销毁 Flutter/ANGLE**：上下文已死，teardown 不可靠，且会拖住退出。
  - 重启循环保护：新进程若在 3 分钟内再次丢失，弹原生 MessageBox 说明驱动问题，然后退出，不再自动重启。
  - 误报防护：最小化 / 不可见 / `DWMWA_CLOAKED`（虚拟桌面切换）时暂停 watchdog；`WM_SIZE(SIZE_RESTORED)` 和 `WM_POWERBROADCAST`（睡眠唤醒）重置心跳时钟，给光栅线程新的 10 秒窗口。
  - 诊断环境变量：
    - `L2D_GPU_WATCHDOG_DEBUG=1`：每秒打印 `last raster sample N s ago`。
    - `L2D_FAKE_RASTER_STALL=1`：10 秒后强制判定丢失，用于不制造真实 TDR 也能演练重启路径；该变量不会传给新进程。

### 3.3 为什么不是纯 Dart 修复

Dart 无法观察 raster 线程是否仍在 present（#190383 已确认 `SetNextFrameCallback`、`ForceRedraw` 在冻结时都不可靠）。这个信号只在 runner 的 external-texture 回调里存在。

---

## 4. 验证

自动化/构建：

- `flutter build windows --release` 成功。
- `L2D_FAKE_RASTER_STALL=1` 实测：打开 Viewer 后 10 秒旧进程退出、日志打印 `watchdog restarted the app (pid ...)`，新进程正常启动。
- 新进程（无 fake 变量）打开同一个模型，模型正常渲染并持续运行 16 秒以上，无二次重启。
- `L2D_GPU_WATCHDOG_DEBUG=1` 实测：正常播放时心跳 0.00–0.02 s。
- 最小化 16 秒后恢复：同一 PID 存活，无误报。
- 用一个 topmost 全屏窗口完全遮挡应用 16 秒：Flutter 仍持续采样外部纹理（心跳 0.00–0.01 s），无误报。

手工 GPU 门禁（未制造真实 TDR）：

- 真实 TDR 无法在受控环境制造；本次没有人为触发 `nvlddmkm` 重置。自动重启路径由 fake-stall 钩子端到端覆盖，但**真实 TDR 下的完整恢复仍需下次发生时确认**。
- 记录的 TDR 时间点（2026-12-12 14:36、17:37）与用户运行 Viewer 的时段吻合；事件日志是只读证据，无法回放。

---

## 5. 局限与后续

1. 这是**恢复**，不是阻止 TDR。若驱动反复重置，应更新/重装显卡驱动；watchdog 只能保证应用不会永久假死。
2. 如果 TDR 同时移除了 Rust 的 D3D12 device，frame loop 会停止发 `Updated`，watchdog 收不到 mark 事件，无法触发。此时 Dart 的错误横幅仍会出现（raster 通常还活着），用户可手动重启。若要覆盖这一路径，需要 Dart 侧在 frame loop 报错时主动通知 runner，或在 embedder 层修复。
3. 真正的根治是升级到支持 EGL 上下文恢复/上报的 Flutter 版本（#190383），并把 `--gpu-context-lost-restart` 的重启逻辑降级为兜底。
4. Debug / `flutter run` 下 watchdog 仍会重启进程；父进程退出后 `flutter run` 会话结束，新进程独立运行。开发时若在打断点，可通过不设置 `L2D_FAKE_RASTER_STALL` 避免误触发（真实 TDR 仍会重启）。
5. 重启后应用回到 Library 页面；`lastSelectedModelPath` 已持久化，打开 Viewer 会重新加载上次模型。若要让重启后直接回到 Viewer，需要额外的 Dart 启动参数与路由逻辑。

---

## 6. 修改文件

| 文件 | 改动 |
| --- | --- |
| `app/windows/texture_handler.h` | raster heartbeat 原子时间戳、`RasterStalledFor` / `ResetRasterWatchdog` / 诊断接口 |
| `app/windows/texture_handler.cpp` | `ObtainDescriptor` 心跳写入、注册/注销时重置、检测实现 |
| `app/windows/runner/flutter_window.h` | watchdog 状态、重启/循环保护/暂停方法 |
| `app/windows/runner/flutter_window.cpp` | mark 后的丢失检测、`WM_APP` 重启消息、`WM_SIZE`/`WM_POWERBROADCAST` 重置、`CreateProcessW` 重启 |
| `docs/DEBUGGING.md` | 现象、系统日志排查、环境变量与重启行为 |
| `docs/ARCHITECTURE.md` | Windows 路径补充 watchdog 红线 |
| `docs/STATUS.md` / `CHANGELOG.md` | 能力矩阵、已知限制与变更记录 |
| `AGENTS.md` | 渲染红线：不要移除 heartbeat / 重启恢复 |
