# Headless CLI & JSON IPC Specification

## 1. CLI Commands & Flags

```bash
# Launch interactive TUI
omarchy-appimage

# Headless installation
omarchy-appimage install ~/Downloads/Obsidian.AppImage [OPTIONS]
  --name "Obsidian"
  --github-repo "obsidianmd/obsidian-releases"
  --exec-args "--ozone-platform-hint=auto"
  --sandbox (enable bwrap)
  --silent

# Check & update
omarchy-appimage update [SLUG]        # Update single app
omarchy-appimage update --all         # Update all apps
omarchy-appimage check                # Check for updates without downloading

# List & info
omarchy-appimage list                 # Human-readable table
omarchy-appimage list --json          # Machine-readable JSON output
omarchy-appimage info <SLUG>          # Detailed metadata and update source
omarchy-appimage inspect <FILE>       # Inspect an AppImage without installing (ELF, .upd_info, desktop)

# Removal & Maintenance
omarchy-appimage remove <SLUG>        # Clean uninstallation
omarchy-appimage rollback <SLUG>      # Switch to .bak version
```

---

## 2. JSON IPC Schema (for Omarchy Shell / Scripts)

### `omarchy-appimage list --json` Output:
```json
[
  {
    "slug": "obsidian",
    "name": "Obsidian",
    "version": "1.6.7",
    "latest_version": "1.6.7",
    "update_available": false,
    "update_source": {
      "type": "github_zsync",
      "repo": "obsidianmd/obsidian-releases",
      "zsync_url": "https://github.com/obsidianmd/obsidian-releases/releases/download/v1.6.7/Obsidian-1.6.7.AppImage.zsync"
    },
    "appimage_path": "/home/evcode/Applications/obsidian/current",
    "wrapper_path": "/home/evcode/.local/bin/obsidian",
    "desktop_path": "/home/evcode/.local/share/applications/obsidian.desktop",
    "icon_path": "/home/evcode/.local/share/icons/hicolor/scalable/apps/obsidian.svg",
    "categories": ["Office", "Utility"],
    "exec_args": ["--ozone-platform-hint=auto"],
    "sandboxed": false
  }
]
```
