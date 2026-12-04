# OxideGUI

**A lightweight, dependency-free 2D GUI framework, built from the ground up in Rust.**

`Rust 2021` · `v0.1.0` · `Software rendering` · `Experimental`

OxideGUI explores how much of a graphical interface stack can be built using the Rust standard library, without relying on third-party GUI toolkits, rendering engines, or image libraries. The project combines a reusable GUI library with a fictional desktop environment that exercises its public API.

> [!WARNING]
> **Experimental software — not production-ready.**
>
> Everything in this repository is experimental. Features may be incomplete, bugs and crashes may occur, and APIs or behavior can change without notice. OxideGUI is not currently used in real-world applications or production environments. Do not rely on it for critical workloads.

## Design philosophy

- **Own the stack:** implement rendering, image processing, widgets, and resource management in Rust rather than outsourcing them to external crates.
- **Keep the core reusable:** separate platform-specific code from the library and keep the demo outside the framework.
- **Make resource usage observable:** account for allocations, bound caches and queues, and avoid unnecessary rendering.
- **Preserve image quality:** support full-resolution content up to 4K within explicit dimension limits, rather than silently reducing image resolution to meet a budget.

## What's inside

| Area | Current implementation |
| --- | --- |
| Rendering | CPU-based 2D rendering, RGBA alpha blending, clipping, dirty regions, layered compositing, anti-aliased shapes, gradients and shadows |
| Image processing | Native PNG decoding and encoding, zlib/DEFLATE, transparency, Adam7 interlacing, nearest-neighbor and bilinear scaling |
| Resolution | Up to 3840 × 2160 in landscape or 2160 × 3840 in portrait |
| Widgets | Buttons, inputs, checkboxes, sliders, dropdowns, scrollbars, tabs, dialogs, tooltips, internal windows and more |
| Expand/collapse | Reversible time-based bounds animation with configurable easing and lazy expanded-only state |
| Layout | Flex, grid, absolute and nested layouts |
| Appearance | Built-in font rendering, light/dark themes, custom accent colors and interface scaling |
| Resources | Capacity-based allocation accounting, RAII resource leases, bounded pin-aware LRU caches and memory-pressure handling |
| Events and visibility | Bounded event queues, event coalescing, backpressure, fair multi-instance scheduling and occlusion culling |
| Platform | Native Windows backend through isolated Win32 FFI; headless backend for deterministic testing |

The library has **zero external Cargo dependencies**. This does not mean that native applications require no operating-system APIs or build tools.

## Architecture

```mermaid
flowchart TD
    A["OxideOS demo / future applications"] --> B["Public OxideGUI API"]
    B --> C["Widgets, layout and themes"]
    B --> D["Rendering, framebuffer and PNG"]
    B --> E["Resources, caches, events and visibility"]
    C --> D
    B --> F["Platform abstraction"]
    F --> G["Native Win32 backend"]
    F --> H["Headless backend"]
```

| Workspace member | Purpose |
| --- | --- |
| [`oxide-gui/`](oxide-gui/) | Standalone library, public API, rendering engine, platform abstraction and resource-management primitives |
| [`oxide-demo/`](oxide-demo/) | OxideOS, a fictional desktop environment built on the public library API |
| [`oxide-gui/tests/`](oxide-gui/tests/) | PNG, rendering, geometry, widgets, layout and resource-reliability tests |
| [`oxide-gui/examples/`](oxide-gui/examples/) | Rendering and widget stress benchmark |

## OxideOS — the demo

OxideOS is a demonstration application, **not an actual operating system**. It provides an interactive environment for experimenting with the framework, including:

- Widget Lab
- Calculator
- Text Editor
- Image Viewer
- Settings
- Resource Monitor

The demo exercises internal windows, wallpapers, theme switching, input handling, asset caching and visibility-aware rendering without being part of the GUI library itself.

## Expandable application windows

`Expandable<T>` animates the existing native window between compact and expanded client sizes.
Call `set_expanded_at` with `AppControl::elapsed_ms()` when the user toggles it, advance from
`Event::Tick::elapsed_ms`, request the interpolated size with `request_window_resize`, and call
`request_animation_ticks(is_animating())` so the backend uses a 16 ms timer only during motion.
Changing direction mid-flight continues from current progress. The same controller also supports
animating internal `Rect` bounds. Keep the app, editor buffers, focus manager and scroll positions
alive so their state survives the resize.

Use `Expandable<T>` to combine animation with optional expanded-only features, or use
`ExpansionController` and `LazyContent<T>` separately. Create expanded content on first use, then
choose whether collapse keeps it active, pauses it, or pauses and unloads it. Keep the document
model, focus manager, and scroll positions in the application state outside unloadable view
resources, preserving the user's current work when expanded tools are unloaded. The Windows
backend applies native resize requests and reports the resulting dimensions through
`Event::Resize`. A future Linux native backend can implement the same platform API; Linux GUI
window creation is not implemented yet.

Run the interactive Windows example with:

```sh
cargo run --target x86_64-pc-windows-gnu -p oxide-gui --example expandable_window
```

## Getting started

Install a recent Rust toolchain with Cargo. The project uses Rust edition 2021; a minimum supported Rust version has not yet been established. A suitable native linker/toolchain is required for the Windows GUI build.

```sh
git clone https://github.com/DasEtwa/OxideGUI.git
cd OxideGUI
cargo build --workspace
```



### Run the demo (Windows)

```sh
cargo run --release -p oxide-demo
```

Open the Resource Monitor at startup:

```sh
cargo run --release -p oxide-demo -- --diagnostics
```

Launch and automatically exit after a short smoke-test interval:

```sh
cargo run --release -p oxide-demo -- --smoke-exit-ms 1500
```

### Test and benchmark

```sh
cargo test --workspace
cargo run --release -p oxide-gui --example benchmark
cargo doc --no-deps -p oxide-gui --open
```

The benchmark exercises rendering, PNG decoding and widget workloads at 720p, 1080p, 1440p and 4K. Results depend on hardware, workload and build configuration. No fixed performance or memory-consumption guarantees are made.

## Platform and stability

| Target | Status |
| --- | --- |
| Windows desktop | Experimental native backend |
| Headless rendering and tests | Implemented |
| Linux / macOS native desktop | Not implemented |
| Custom OS integration | Future exploration |
| Terminal UI (TUI) | Future exploration; not implemented |

Resource accounting covers explicitly tracked resources; it is not a hard cap on the entire process's memory usage. The project still needs broader compatibility testing, profiling, API stabilization, and reliability validation before real-world use.

## Development direction

- Improve rendering efficiency and resource predictability under demanding workloads.
- Validate many simultaneously active GUI instances, including hidden and overlapping surfaces.
- Expand widget, image and platform regression tests.
- Explore additional native backends and reuse of platform-independent resource primitives in future TUIs.

## License

OxideGUI is licensed under the [Apache License 2.0](LICENSE). See the license for the terms governing use, modification, distribution, and patent rights. The software is provided on an AS IS basis, without warranties or conditions, subject to applicable law.

---

Built to explore what a self-contained Rust GUI stack can become.
