# Modern TUI Specification & UX Guidelines

## 1. Design Aesthetics & Visual Goals
The TUI must look as polished and modern as `lazygit`, `yazi`, and `btop`:
- High contrast, crisp borders with rounded corners (using Unicode box-drawing characters: `╭─╮`, `│ │`, `╰─╯`).
- Theme auto-sync: detects whether the terminal / Omarchy environment is dark or light, using Omarchy accent colors (e.g. Cyan/Purple/Blue accents).
- Smooth keyboard navigation (Vim keybindings `j/k`, `h/l`, `/` filter, `Tab` switching panels).
- Responsive layout adapting to compact (80x24) and wide terminals.

---

## 2. Views & Screen Layouts

### 2.1 Dashboard View (Main Window)
```
╭─ Omarchy AppImage Manager v0.1.0 ────────────────────── [?] Help ── [q] Quit ─╮
│                                                                               │
│ ╭── Installed AppImages (6) ────────────╮ ╭── App Details: Obsidian ────────╮ │
│ │  ● Obsidian        v1.6.7    [Up to date]│ │ Version:      1.6.7             │ │
│ │  ↑ Citron          v0.1.2 → v0.1.5       │ │ Type:         Type 2 (SquashFS) │ │
│ │  ● FreeCAD         v0.21.2   [Up to date]│ │ Update Source: GitHub (zsync)   │ │
│ │  ● SuperSlicer     v2.5.59   [Up to date]│ │ Path:         ~/Applications/...│ │
│ │  ! CustomApp       v1.0      [No upstream]│ │ Executable:   ~/.local/bin/obsi │ │
│ │  ● Krita           v5.2.2    [Up to date]│ │ Categories:   Office;Utility;   │ │
│ │                                       │ │ Launch Args:    --ozone-platform  │ │
│ │                                       │ ├─────────────────────────────────┤ │
│ │                                       │ │ [Enter] Run    [u] Update       │ │
│ │                                       │ │ [c] Config     [d] Rollback     │ │
│ │                                       │ │ [x] Uninstall  [i] Inspect ELF  │ │
│ ╰───────────────────────────────────────╯ ╰─────────────────────────────────╯ │
│                                                                               │
│ ╭── Status / Activity Log ──────────────────────────────────────────────────╮ │
│ │ [23:30:12] Checked 6 applications for updates. 1 update available (Citron)│ │
│ ╰───────────────────────────────────────────────────────────────────────────╯ │
│  [j/k] Navigate  •  [a] Add New  •  [U] Update All  •  [/] Filter  •  [q] Quit │
╰───────────────────────────────────────────────────────────────────────────────╯
```

---

## 3. Interactive Modals & Panels

### 3.1 Install Modal (`[a]` key)
- File picker or path input (with tab-completion).
- Preview of extracted metadata:
  - App Name, Version, Icon preview, Categories.
- Update source detection (`.upd_info` found / GitHub repo input).
- Launch presets selector (Wayland auto, disable sandbox, etc.).
- `[Enter]` to Confirm & Integrate.

### 3.2 Update Queue Modal (`[u]` or `[U]` key)
- Multi-threaded or async downloader.
- Live progress bar per asset (Speed, ETA, % done, Delta vs Full).
- Visual indicator showing `zsync` bytes saved (e.g. `Downloaded 14 MB / 180 MB saved via delta`).

### 3.3 Launch Arguments & Sandbox Editor (`[c]` key)
- Interactive toggles:
  - `[x] Wayland Native (--ozone-platform-hint=auto)`
  - `[ ] No Sandbox (--no-sandbox)`
  - `[x] Bubblewrap Sandbox isolation`
  - `[ ] High Performance GPU (--enable-gpu-rasterization)`
  - Custom environment variables list.

---

## 4. Keybinding Matrix

| Key | Action | Scope |
| :--- | :--- | :--- |
| `j` / `↓` | Move selection down | Main List |
| `k` / `↑` | Move selection up | Main List |
| `Enter` | Launch application | Main List |
| `a` | Add / Install new AppImage | Global |
| `u` | Check & Update selected app | Main List |
| `U` | Update all outdated apps | Global |
| `c` | Configure launch flags & sandbox | Main List |
| `d` | Rollback to previous version (`.bak`) | Main List |
| `x` | Uninstall & clean integration | Main List |
| `/` | Live fuzzy filter / search | Global |
| `r` | Reload registry & refresh check | Global |
| `?` | Toggle Help dialog | Global |
| `q` / `Esc` | Quit / Close modal | Global |
