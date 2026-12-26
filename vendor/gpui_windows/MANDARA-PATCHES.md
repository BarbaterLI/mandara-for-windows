# Mandara's patches to `gpui_windows`

Vendored from [zed-industries/zed] at commit
`ec86047d67acd6fddd81392f44ed6ebcc6e7f531` (`crates/gpui_windows`) —
the same revision Mandara pins GPUI itself to. The manifest was
standalone-ified exactly the way `vendor/gpui_linux`'s was: the
workspace-inherited fields and dependencies are spelled out with the
specs from Zed's root `Cargo.toml` at that revision, the crate keeps its
own workspace root, and its own builds patch `gpui` onto Mandara's
vendored core.

## Status: vendored unchanged, patches pending stage 0

The Windows port's plan (stage 1, P1.3) needs four capabilities this
upstream does not offer Mandara:

1. **Pixel-perfect transparency with click-through** on GPU-rendered
   windows. Upstream's Windows transparency rides an undocumented
   composition branch; there is no input-region equivalent at all.
   Routes under evaluation (the plan's stage 0 probe S2 decides):
   a DirectComposition swap chain with premultiplied alpha, or the
   software `UpdateLayeredWindow` path (already implemented portably in
   `mandara-platform-windows::layered_window` as the fallback).
2. **Input regions**: the Win32 form is `WS_EX_TRANSPARENT` toggling
   driven by cursor containment in the committed region's union — the
   driver lives in `mandara-platform-windows` (`click_through`,
   `WindowsPlatform::refresh_hit_testing`); the wiring into this
   crate's window/message loop lands here.
3. **Edge reservations**: AppBars (`SHAppBarMessage`), implemented in
   `mandara-platform-windows::appbar`; the notification channel feeds
   this crate's event loop.
4. **The desktop layer**: the `WorkerW` mount behind the desktop icons
   (`mandara-platform-windows::desktop_layer`).

Each patch lands here marked `// Mandara patch:` in the source and
listed below when it does; until then this file documents the intent
only. The renderer decision (keep upstream's DirectX renderer versus
routing Windows through Mandara's patched wgpu) is the plan's §4.5 open
question — stage 0 measures both.

[zed-industries/zed]: https://github.com/zed-industries/zed
