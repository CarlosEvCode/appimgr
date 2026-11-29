# omarchy-appimage

> A modern, blazing-fast native AppImage Manager & Updater for Omarchy and Linux.

## Highlights
- **Modern TUI**: Built with rich aesthetics, smooth keyboard navigation, and themes that match Omarchy.
- **Delta Updates**: Full support for `.zsync` embedded in AppImage `.upd_info` ELF sections.
- **GitHub Releases Integration**: Automatic version checking and updates directly from GitHub.
- **Desktop Integration**: Automatic icon extraction, category assignment, and `.desktop` registration.
- **Launch Presets**: Wayland native flags, Bubblewrap sandboxing, and Chromium isolation tweaks.

## Uso rápido

```bash
make release install
omarchy-appimage                 # abre la interfaz TUI
omarchy-appimage scan            # encuentra AppImages sin gestionar
omarchy-appimage install ~/Downloads/App.AppImage
omarchy-appimage list
omarchy-appimage check
omarchy-appimage update --all
```

Cada aplicación se guarda en `~/Applications/<slug>/`, se expone mediante un
wrapper en `~/.local/bin/` y recibe una entrada en el menú de escritorio. La
actualización conserva una copia `.bak` para `omarchy-appimage rollback <slug>`.

`cargo` debe estar en el `PATH` para usar el Makefile; en una instalación Rust
estándar de Omarchy basta con abrir una nueva terminal o añadir `~/.cargo/bin`.
