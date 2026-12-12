# Candel (`candel.app`)

**Commercial-grade, open-source Rust charting & trading terminal with 100% human–AI tool parity.**

Candel is built from the ground up in Rust to deliver 120–240 FPS GPU-accelerated charting (`wgpu`), institutional orderflow tools, deterministic backtesting, and an API-first autonomous AI engine where **every single drawing, analysis, and workspace tool available to a human is natively callable by the AI agent** through a single unified `ChartCommand` bus.

## Architecture Highlights

- **240 FPS GPU Chart Engine (`candel-render`):** Instanced `wgpu` rendering (Vulkan / Metal / DX12 / WebGPU) with camera-relative WGSL shaders to prevent floating-point jitter at large Unix timestamps.
- **100% Human–AI Tool Parity (`candel-core`):** Every action in Candel—trendlines, channels, Pitchforks, Fibs, Gann tools, Elliott Waves, Long/Short R:R boxes, indicators, alerts, and Bar Replay—flows through one typed, JSON-serializable `ChartCommand` enum with actor tagging (`Human` vs `AI`), layer isolation, and atomic undo/redo.
- **Ultra-Lean ARM64 Backend (`candel-daemon`):** Designed to run comfortably on a busy **Raspberry Pi 5** behind a standard reverse proxy (Nginx/Caddy) with **<80 MB idle RAM**, SQLite WAL storage, zero heavy DB servers, and hardened `systemd` cgroup limits.
- **Zero-Cost Edge Web Stack (`apps/candel-site`):** Static marketing site, docs, and WebGPU/WASM web terminal deployed directly via **GitHub Pages** to `candel.app`.

## Workspace Layout

```text
candel/
├── crates/
│   ├── candel-core/       # Fixed-point market types, full drawing catalog, unified ChartCommand bus
│   └── candel-render/     # wgpu instanced candlestick renderer, WGSL shaders, camera math
├── apps/
│   ├── candel-desktop/    # Native macOS / Windows / Linux terminal (eframe + egui + wgpu)
│   ├── candel-daemon/     # Ultra-lean Raspberry Pi 5 backend (axum + shared WS fan-out)
│   └── candel-site/       # candel.app GitHub Pages website
└── deploy/
    ├── rpi5/              # systemd cgroup unit + Caddy/Nginx reverse proxy configs
    └── github-workflows/  # CI & GitHub Pages workflow files (copy into .github/workflows/)
```

## Quick Start

```bash
# Run core unit tests (fixed-point math, ChartCommand undo/redo, CSV loader)
cargo test --workspace

# Run the native desktop charting terminal (v0.1)
cargo run --release -p candel-desktop

# Run the ultra-lean Raspberry Pi 5 daemon
cargo run --profile rpi5 -p candel-daemon
```

## Roadmap

See [ROADMAP.md](./ROADMAP.md) for the complete `v0.1` → `v2.0` engineering plan.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 (AGPL-3.0)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT; forks must preserve original attribution and use distinct branding.
