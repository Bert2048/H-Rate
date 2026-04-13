# H-Rate

<img src="res/ICON.png" width="20%">

A minimal always-on-top real-time currency and crypto HUD for the desktop. Built in Rust + egui.

![screenshot](docs/screenshot01.jpeg)

<img src="docs/screenshot02.jpg" width="57%">

## What it does

Displays live exchange rates as small floating cards on your desktop — always visible, always on top, never in your way. Each card shows the pair name, current price, and 24h change. Cards can be freely positioned anywhere on screen and their positions are remembered across restarts.

Double-click any card to open Settings, where you can manage pairs, convert between currencies, and adjust opacity.

## Features

- **Multi-card layout** — one independent floating window per pair, freely positionable
- **Always-on-top** — stays visible over other windows; no taskbar entry (ambient overlay only)
- **System tray** — right-click tray icon for Settings / Quit; no dock or taskbar clutter
- **Live rates** — polls Yahoo Finance every 60 s; price + 24h change% per card
- **Fallback sources** — switches to Binance (crypto) and open.er-api.com (forex) after 3 failed cycles
- **Rate cache** — last known prices shown instantly on startup while fresh data loads
- **Validate-on-add** — new symbols are verified against Yahoo Finance before being added
- **Currency converter** — convert any amount between any two tracked pairs via USD bridge; cross-rates supported
- **Opacity control** — separate sliders for card background (default 70%) and text (default 100%)
- **Position memory** — each card remembers its last position on screen

## Supported symbol formats

| Format | Example | Meaning |
|--------|---------|---------|
| `BASE-USD` | `BTC-USD` | Crypto vs USD |
| `BBBBQQQQ=X` | `EURUSD=X` | Forex pair (6-char base) |

Any symbol accepted by Yahoo Finance's `/v8/finance/chart/` endpoint can be added.

## Aesthetic

Retro-futuristic terminal style — phosphor amber on near-black, like a 1980s trading terminal. Monospace everywhere. Semi-transparent so your wallpaper shows through.

```
┌──────────────────┐  ┌──────────────────┐  ┌─────────────────┐
│ BTC/USD  +2.3%   │  │ EUR/USD  -0.1%   │  │ ETH/USD  +1.8%  │
│ 67,340           │  │ 1.0823           │  │ 3,412           │
└──────────────────┘  └──────────────────┘  └─────────────────┘
```

## Installation

Download the latest release from [Releases](../../releases) and run the `.exe` directly — no installer needed.

**Requirements:** Windows 10/11 (64-bit)

## Building from source

```bash
# Prerequisites: Rust toolchain (https://rustup.rs)
git clone https://github.com/MoizWaller/H-Rate.git
cd H-Rate
cargo build --release
# Binary: target/release/h-rate.exe
```

## Usage

- **Drag** any card to reposition it
- **Double-click** any card to open Settings
- **System tray** (right-click) → Settings / Quit
- In Settings → **Pairs**: add or remove tracked symbols; status dot shows live (green) / stale (red) / loading (dim)
- In Settings → **Converter**: convert an amount between any two tracked pairs via USD bridge
- In Settings → **Appearance**: adjust card background opacity and text opacity

## Config

Settings are stored at:
```
C:\Users\<user>\AppData\Roaming\h-rate\config.toml
```

Rate cache (for instant startup display):
```
C:\Users\<user>\AppData\Roaming\h-rate\rate-cache.json
```

Default pairs: BTC-USD, ETH-USD, USDCAD=X, CADCNY=X, USDCNY=X, EURUSD=X, GBPUSD=X, USDJPY=X, AUDUSD=X

## Tech stack

- [Rust](https://www.rust-lang.org/) — systems language
- [egui](https://github.com/emilk/egui) / [eframe](https://github.com/emilk/egui/tree/master/crates/eframe) 0.31 — immediate-mode GUI
- [ureq](https://github.com/algesten/ureq) — HTTP client (Yahoo Finance, Binance, open.er-api.com)
- [serde](https://github.com/serde-rs/serde) + [toml](https://github.com/toml-rs/toml) — config serialization
- [tray-icon](https://github.com/tauri-apps/tray-icon) — system tray integration

## License

MIT
