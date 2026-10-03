# Omarchy AppImage Manager — System Architecture & Technical Specification

## 1. Overview & Vision
`omarchy-appimage` is a lightweight, blazing-fast, and visually stunning native AppImage manager built for Linux (specifically optimized for Omarchy / Hyprland / Quickshell environments).

It bridges the power of **Gear Lever** (automatic metadata extraction, `.upd_info` inspection, delta `.zsync` updates, GitHub Releases fallback, custom launch flags, and sandboxing) with modern terminal craftsmanship (**Ratatui** / **Rust** or **Bubble Tea** / **Go**).

---

## 2. Core Architectural Pillars

```
┌────────────────────────────────────────────────────────────────────────┐
│                        PRESENTATION LAYER                              │
│  ┌───────────────────────────────┐  ┌────────────────────────────────┐ │
│  │   Interactive TUI Frontend    │  │   Headless CLI / JSON IPC      │ │
│  │   (Ratatui / Lipgloss-styled) │  │   (Scripts, Hooks, Shell)      │ │
│  └───────────────┬───────────────┘  └───────────────┬────────────────┘ │
└──────────────────┼──────────────────────────────────┼──────────────────┘
                   │                                  │
┌──────────────────▼──────────────────────────────────▼──────────────────┐
│                           CORE ENGINE                                  │
│  ┌──────────────────────────────────────────────────────────────────┐  │
│  │ 1. AppImage Inspector (ELF .upd_info parser, magic byte check)   │  │
│  │ 2. Extractor (SquashFS metadata, .DirIcon, desktop entry parse)  │  │
│  │ 3. Update Engine (zsync delta client + GitHub Releases API)      │  │
│  │ 4. Desktop Integrator (.desktop generator, icon cache update)    │  │
│  │ 5. Execution Wrapper (Wayland fallback, sandbox flags, env vars) │  │
│  └──────────────────────────────────────────────────────────────────┘  │
└──────────────────────────────────┬─────────────────────────────────────┘
                                   │
┌──────────────────────────────────▼─────────────────────────────────────┐
│                     STORAGE & SYSTEM INTEGRATION                       │
│  • Binaries:       `~/Applications/<slug>/<slug>-<version>.AppImage`   │
│  • Launchers:      `~/.local/bin/<slug>`                               │
│  • Desktop files:  `~/.local/share/applications/<slug>.desktop`        │
│  • Icons:          `~/.local/share/icons/hicolor/...`                  │
│  • State Registry: `~/.config/omarchy/appimages/registry.json`         │
└────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Technology Stack Comparison & Recommendation

### Recommendation: **Rust + Ratatui** (Alternative: **Go + Bubble Tea**)

| Dimension | **Rust (Ratatui + Tokio + Goblin)** | **Go (Bubble Tea + Lipgloss + debug/elf)** |
| :--- | :--- | :--- |
| **TUI Quality & FPS** | Silk-smooth 60 FPS, microsecond render time (like `yazi`/`gitui`) | Clean, beautiful Elm architecture (like `lazygit`) |
| **ELF Parsing** | `goblin` / `object` crate reads bytes directly in memory | Standard library `debug/elf` |
| **Delta `.zsync`** | Native streaming range requests via `reqwest` + rolling Adler32/MD5 | Direct byte range HTTP client |
| **Binary Output** | Single static, stripped binary (~4 MB), instant startup (<2ms) | Single binary (~12 MB), fast startup (<10ms) |
| **Memory Footprint**| ~8-15 MB during full UI scan | ~25-35 MB during full UI scan |

---

## 4. File Layout & Directories
```text
~/.config/omarchy/appimages/
├── registry.json             # Database of installed AppImages and configurations
└── settings.toml             # User preferences (download dir, sandbox defaults, etc.)

~/Applications/
└── <slug>/
    ├── current -> <slug>-v1.2.0.AppImage   # Symlink to active version
    ├── <slug>-v1.2.0.AppImage              # Current AppImage
    └── <slug>-v1.1.0.AppImage.bak          # Rollback version (optional)

~/.local/bin/
└── <slug>                                  # Intelligent executable wrapper

~/.local/share/applications/
└── <slug>.desktop                          # Integrated desktop entry
```
