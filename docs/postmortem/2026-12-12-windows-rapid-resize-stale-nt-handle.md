# Windows rapid resize: stale NT handle surfaced as a texture registration error

> **English summary:** Rapid window resizing can close a shared-texture NT
> handle before the Windows runner duplicates it. `DuplicateHandle` then fails
> with `ERROR_INVALID_HANDLE`, and the runner used to answer `-1`, which Dart
> reported as a permanent `texture register returned invalid id: -1` banner.
> The runner now classifies that error as a stale handle: `update` keeps the
> current texture, `register` returns a retry sentinel, and Dart retries on the
> next `Updated` event without tearing the texture down.

> 日期: 2026-12-12
> 项目: l2d-viewer (Flutter Windows viewer + Rust 共享纹理)
> 症状: 启动应用、打开 Viewer 后快速反复拖动窗口右边缘改变宽度，数次后 UI
> 出现 `texture register returned invalid id: -1`

---

## TL;DR

这不是 D3D12 资源损坏或 ANGLE 失败，而是**共享纹理 NT handle 的跨线程生命周期
竞态**：

1. 窗口尺寸变化 → Rust 下一帧 `SharedOffscreenTexture::new` 重建 D3D12 共享纹理，
   `Drop` 立即 `CloseHandle` 旧 NT handle。
2. 同一帧的 `FrameEvent.updated` 已把旧 handle 数值发给 Dart。
3. 快速继续拖动时，Rust 可能已经再次重建纹理并关闭该 handle，而 Dart 的
   `update`/`register` 才到达 Windows runner 的 platform thread。
4. runner 的 `DuplicateHandle` 返回 `ERROR_INVALID_HANDLE`，旧实现返回 `-1`，
   Dart 把它当成致命注册失败：清空 `textureId`、显示错误横幅；而后续成功
   注册又不会清除该错误，于是横幅一直留在 UI 上。

修复原则：**过期 handle 是快速 resize 的正常现象，不是渲染失败**。runner 区分
`kStaleHandle` 与真正的导入失败；`update` 静默保留当前纹理并返回现有 id，
`register` 返回 `-2` 让 Dart 在下一帧用最新 handle 重试。Dart 侧不再因单次
`update` 失败拆除 `TextureLayer`，并在后续注册成功时清除该注册错误。

---

## 复现

最稳定的触发方式是在 Viewer 第一次注册纹理期间就开始 resize：

1. 启动 release 版，点击 Viewer 打开模型。
2. 点击后立即用 `SetWindowPos` 在 900/1500 px 之间反复切换（约 2–4 ms 一次）。
3. 旧版本 stderr/stdout 出现：

```text
[live2d/texture] OpenSharedHandle: DuplicateHandle failed for handle=0x1378 with GLE=6
[live2d/texture] update: returned texture_id=-1
```

同时 UI 显示 `texture register returned invalid id: -1`。GLE 6 是
`ERROR_INVALID_HANDLE`，说明 handle 在到达 platform thread 前已被生产者关闭。

---

## 根因细节

`crates/mocari_host/src/render/shared_offscreen.rs` 的 `Drop` 会关闭
`CreateSharedHandle` 生成的原始 NT handle；这是必要的，否则每次 resize 都会泄漏
一个内核 handle 并间接持有 D3D12 资源。C++ `TextureHandler` 在注册/更新时会
`DuplicateHandle` 到自己的句柄表，因此已经注册的旧纹理仍然有效（ANGLE 也持有
自己的引用）。

问题只在于**尚未被 duplicate 的中间 handle**：方法通道是异步的，Dart 收到
`Updated(handle_N)` 后发出 `update(handle_N)`，但 platform thread 处理它之前，
帧循环可能已经创建 `handle_{N+1}` 并关闭 `handle_N`。快速连续 resize 会让
这个窗口反复出现。该竞态无法靠“再多等一帧”彻底消除，除非引入消费者确认协议
或在 Rust 侧长时间保留每一代纹理（会显著增加显存占用）。

因此选择在消费者侧容忍过期 handle：它携带的帧本来就已经被更新的一帧取代，
跳过这次 swap 不会丢失最新内容——下一个 `Updated` 一定携带当前代 handle。

---

## 修复

### C++ runner

- `TextureHandler::OpenSharedHandle` 返回
  `kOk | kStaleHandle | kError`；`DuplicateHandle` 的
  `ERROR_INVALID_HANDLE` 归类为 `kStaleHandle`，其余错误仍为 `kError`。
- `update` 收到 stale handle：不改变当前 `{handle,width,height}`，直接返回
  已注册的 Flutter texture id。`TextureLayer` 保持存活，raster thread 继续
  采样上一帧。
- `register` 收到 stale handle：返回 `-2`（`kStaleTextureHandleId`）。此时没有
  可回退的已注册纹理，但下一帧的 `Updated` 会携带新 handle，Dart 直接重试。

### Dart provider

- `TextureMethodChannel.staleHandle = -2`；`register`/`update` 原样透传。
- `_onFrameUpdated`:
  - `-2`：记录 debug 日志并返回，不设置 `textureId`，不显示错误。
  - `update` 失败（负数/异常）：保留当前纹理和 id，下一帧重试；不再清空
    `textureId` 或显示横幅。
  - `register` 真正的 `-1`/异常：仍然显示错误（说明不是 stale handle）。
  - 后续注册成功且当前错误正是本模块设置的纹理注册错误时，清除错误并把状态
    恢复为 `ready`，避免一次瞬时失败永久卡住横幅。
- `stopFrameLoop` 清除 `_textureRegisterError`。

仍然禁止在 resize 期间 unregister/register：那会在 raster thread 绘制
`TextureLayer` 时销毁它，触发 `std::future_error` → fastfail（见
`2026-07-30-windows-model-switch-process-crash.md`）。本修复只影响异步
`update` 失败的语义。

---

## 验证

- 修复前：立即 resize 复现脚本捕获到 `DuplicateHandle ... GLE=6` 与
  `update: returned texture_id=-1`，UI 出现目标错误横幅。
- 修复后：同一脚本（点击后立即在 900/1500 px 间切换 800+ 次）不再出现 `-1`
  或错误横幅；极端 resize 后模型继续渲染。
- 新增 `app/test/providers/renderer_provider_handle_swap_test.dart` 回归用例：
  - stale `update` 保留 texture id 并在下一帧重试；
  - stale `register` 静默重试；
  - 失败的 `update` 不清空纹理、不显示错误；
  - 后续成功注册清除先前的注册错误。
- `flutter analyze`、`flutter test`、`flutter build windows --release` 通过。

## 相关文件

- `app/windows/texture_handler.{h,cpp}`
- `app/windows/runner/flutter_window.cpp`
- `app/lib/bridge/texture_method_channel.dart`
- `app/lib/providers/renderer_provider.dart`
- `app/test/providers/renderer_provider_handle_swap_test.dart`
- `crates/mocari_host/src/render/shared_offscreen.rs`（handle 关闭时机，未改动）
