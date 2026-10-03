# Engine Specification & Update Mechanisms

## 1. AppImage Inspection & Validation

### 1.1 Header & Magic Check
An AppImage Type 2 file begins with standard ELF header (`0x7F 0x45 0x4C 0x46`), followed by magic bytes `0x41 0x49 0x02` at offset `0x08` (AI\x02).
- Type 1 (Legacy ISO 9660) vs Type 2 (SquashFS embedded).
- The inspector checks these offsets in the first 16 bytes.

### 1.2 ELF `.upd_info` Section Extraction
Type 2 AppImages embed update information directly in the ELF section `.upd_info`.
Parsing is done in-memory without spawning external subprocesses.

#### Standard update string formats:
1. **GitHub Releases (`gh-releases-zsync`)**:
   `gh-releases-zsync|owner|repo|latest|AppName-*x86_64.AppImage.zsync`
2. **Direct zsync URL (`zsync`)**:
   `zsync|https://domain.com/downloads/AppName.AppImage.zsync`
3. **Generic URL (`url`)**:
   `url|https://domain.com/downloads/AppName.AppImage`

---

## 2. Update Mechanisms

```
                        Is AppImage Updatable?
                                  │
                 ┌────────────────┴────────────────┐
                 ▼                                 ▼
      ELF `.upd_info` exists?             Manual GitHub Repo Configured?
                 │                                 │
         ┌───────┴───────┐                         ▼
         │ `zsync` info  │                Query GitHub API:
         ▼               ▼                `/repos/{owner}/{repo}/releases/latest`
    Fetch .zsync    Fetch direct                   │
    control file       stream                      ▼
         │               │                Compare version tag / SHA
         ▼               ▼                         │
   Delta update     Full download         Download newest asset
   via HTTP Range   with progress                  │
         │               │                         │
         └───────────────┬─────────────────────────┘
                         ▼
             Validate downloaded file
                         ▼
        Atomic symlink update: `current`
                         ▼
         Retain previous version as .bak
```

### 2.1 Delta Updates (`zsync`)
- Parses the `.zsync` control file (header, block size, SHA-1/MD5 block checksums).
- Compares existing local AppImage blocks against target blocks using rolling checksum (Adler32/MD5).
- Sends `Range: bytes=start-end` HTTP requests only for changed chunks.
- Assembles the new target AppImage with minimal bandwidth usage.

### 2.2 GitHub Releases Fallback
If `.upd_info` is missing, the application configuration allows binding `github_repo: "owner/repo"` and `asset_filter: "*linux*x86_64*.AppImage"`.
- Queries GitHub API: `https://api.github.com/repos/{owner}/{repo}/releases/latest`
- Parses tag name (semver comparison: `v1.2.3` > `v1.2.2`).
- Downloads new release asset with live chunked progress.

---

## 3. Extraction & Desktop Integration

### 3.1 Metadata Extraction
- Reads the bundled `.desktop` file (Name, Comment, Categories, MimeType, StartupWMClass).
- Extracts `.DirIcon` or highest-resolution icon from `usr/share/icons/hicolor/` (SVG > 512x512 PNG > 256x256 PNG).
- Places icons in `~/.local/share/icons/hicolor/<size>/apps/<slug>.<ext>`.

### 3.2 Intelligent Wrapper Generation (`~/.local/bin/<slug>`)
The wrapper generated for each application provides runtime hardening:
```bash
#!/usr/bin/env bash
set -e

APPIMAGE="$HOME/Applications/<slug>/current"

# 1. Environment overrides from config
export APPIMAGE_SILENT=1

# 2. Wayland / Sandbox auto-flags (if configured)
EXTRA_FLAGS=(@EXTRA_FLAGS@)

# 3. Fallback for libfuse2 missing systems
if ! ldconfig -p | grep -q "libfuse\.so\.2"; then
  export APPIMAGE_EXTRACT_AND_RUN=1
fi

exec "$APPIMAGE" "${EXTRA_FLAGS[@]}" "$@"
```

### 3.3 Sandboxing Options
- **Bubblewrap (`bwrap`) Profile**: Configurable isolated rootfs with ro-binds on `/usr`, `/lib`, and restricted access to `~/`.
- **Chromium / Electron flags**: Quick toggles for `--no-sandbox`, `--ozone-platform-hint=auto`, `--disable-gpu`.
