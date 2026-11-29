# Headless CLI & JSON IPC Specification

## 1. CLI Commands & Flags

```bash
# Launch interactive TUI
appimgr

# Headless installation
appimgr install ~/Downloads/Obsidian.AppImage [OPTIONS]
  --name "Obsidian"
  --github-repo "obsidianmd/obsidian-releases"
  --exec-args "--ozone-platform-hint=auto"
  --sandbox (enable bwrap)
  --silent

# Check & update
appimgr update [SLUG]                 # Update single app
appimgr update --all                  # Update all apps
appimgr check                         # Check for updates without downloading

# List & info
appimgr list                          # Human-readable table
appimgr list --json                   # Machine-readable JSON output
appimgr info <SLUG>                   # Detailed metadata and update source
appimgr inspect <FILE>                # Inspect an AppImage without installing (ELF, .upd_info, desktop)

# Removal & Maintenance
appimgr remove <SLUG>                 # Clean uninstallation
appimgr rollback <SLUG>               # Switch to .bak version
```

---

## 2. JSON IPC Schema (for scripts)

### `appimgr list --json` Output:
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
