# Phased Implementation Roadmap for Development Agent

## Phase 1: Core Engine & Data Structures
- [ ] Implement AppImage Inspector:
  - ELF header validation & magic byte check.
  - `.upd_info` extraction and format parser (`gh-releases-zsync`, `zsync`, `url`).
- [ ] Implement Metadata Extractor:
  - Extraction of internal `.desktop` and highest-resolution icon.
- [ ] Implement Registry DB:
  - Atomic read/write of `~/.config/omarchy/appimages/registry.json`.
- [ ] Implement Wrapper & Desktop Generator:
  - Creation of `~/.local/bin/<slug>` and `~/.local/share/applications/<slug>.desktop`.

## Phase 2: Update Engine
- [ ] GitHub Releases API Client:
  - Fetch latest releases and parse assets.
- [ ] `.zsync` Delta Client:
  - Parse control files and compute local block checksums.
  - Range request streaming and file reconstruction.
- [ ] Atomic updater with rollback backup (`.bak`).

## Phase 3: Interactive TUI
- [ ] Main Dashboard with installed list, details pane, and status log.
- [ ] Live fuzzy search (`/`).
- [ ] Installation modal (`a`) with metadata preview.
- [ ] Update progress modal (`u`/`U`) with live progress bars and delta statistics.
- [ ] Configuration modal (`c`) for sandbox and launch flags.

## Phase 4: CLI Interface & System Packaging
- [ ] Argument parsing (`clap` for Rust or `cobra` for Go).
- [ ] `--json` output for all query commands.
- [ ] Makefile / PKGBUILD for Omarchy packaging.
