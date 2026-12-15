# appimgr

> A fast, native terminal AppImage manager and updater for Linux.

## Highlights
- **Modern TUI**: Rich keyboard navigation and a terminal-friendly adaptive theme.
- **Safe zsync Updates**: Reads embedded `.zsync` metadata and validates the downloaded AppImage filesystem before activation.
- **GitHub Releases Integration**: Automatic version checking and updates directly from GitHub.
- **Desktop Integration**: Automatic icon extraction, category assignment, and `.desktop` registration.
- **Launch Presets**: Wayland native flags, Bubblewrap sandboxing, and Chromium isolation tweaks.

## Uso rápido

```bash
make release install
appimgr                           # abre la interfaz TUI
appimgr scan                      # encuentra AppImages sin gestionar
appimgr install ~/Downloads/App.AppImage
appimgr ./App.AppImage             # atajo: equivale a `install`
appimgr https://github.com/owner/repo # elige un AppImage de sus releases
appimgr browse owner/repo --channel stable
appimgr browse owner/repo --channel rolling
appimgr browse owner/repo --tag v1.2.3 --asset App.AppImage --yes
appimgr browse owner/repo --channel any --json # últimas variantes disponibles
appimgr repair <slug>              # reconstruye icono y metadatos de una app ya instalada
appimgr list
appimgr --list                    # atajo para listar rápidamente
appimgr --update <id>             # actualiza una app por su ID
appimgr --update-all              # actualiza todas las apps disponibles
appimgr check
appimgr update --all
```

Al abrir `appimgr`, pulsa `a` y luego `g` para instalar desde un repositorio.
Pega una URL de GitHub, Gitea o Forgejo, pulsa Enter y selecciona el release y
el asset. `F2` cambia entre canales stable, prerelease, rolling y todos. Los
El catálogo muestra solo la release más reciente de cada canal (estable,
prerelease y rolling/nightly) y conserva todos sus AppImages compatibles con la
arquitectura del sistema. Si la release más reciente de un canal no incluye un
AppImage compatible, appimgr avisa y ofrece la release anterior más reciente que
sí tenga uno.
Los assets de otras arquitecturas se filtran; `?`
indica que el nombre del asset no identifica una arquitectura y por eso se
mantiene disponible. Usa `--tag` para consultar una release histórica. La TUI
descarga el asset, lo inspecciona y pide confirmación antes de integrarlo.

La CLI acepta la URL como atajo y muestra un selector numerado si encuentra
varios AppImages. `--tag` y `--asset` restringen la selección; `--yes` permite
instalar solo cuando queda un único candidato. `--json` muestra los candidatos
sin descargar. Si una release ofrece varios AppImages para la arquitectura,
cada uno aparece como una opción separada. El repo y el asset elegido se guardan
como fuente de actualización para que las siguientes comprobaciones busquen el
mismo proyecto y build.

Cada aplicación se guarda en `~/Applications/<slug>/`, se expone mediante un
wrapper en `~/.local/bin/` y recibe una entrada en el menú de escritorio. La
actualización conserva una copia `.bak` para `appimgr rollback <slug>`.

El listado muestra un ID compacto: por ejemplo, `Crash Team Racing:
Turbocharged` usa `ctr-t`. Los comandos `info`, `update`, `remove`, `rollback`
y `repair` aceptan ese ID; los slugs antiguos siguen funcionando por compatibilidad.

Los datos se guardan en `~/.config/appimgr/registry.json`. Al ejecutarse por
primera vez, appimgr migra automáticamente el registro de versiones anteriores.

## Instalación y desinstalación

```bash
make install                     # instala ~/.local/bin/appimgr
make uninstall                   # elimina solo el ejecutable
appimgr uninstall                # igual: conserva tus AppImages
appimgr uninstall --purge --yes  # elimina ejecutable, datos y AppImages gestionados
appimgr --uninstall --purge --yes # atajo para la desinstalación completa
```

`cargo` debe estar en el `PATH` para usar el Makefile. En una instalación Rust
estándar normalmente basta con abrir una nueva terminal o añadir `~/.cargo/bin`.

### Instalar desde GitHub Releases

```bash
curl -fsSL https://raw.githubusercontent.com/CarlosEvCode/appimgr/master/install.sh | bash
```

Para instalar una versión concreta, pasa el tag, por ejemplo `v0.1.0` al
script. También puedes descargar `install.sh` y ejecutarlo localmente.

### Actualizar appimgr

```bash
appimgr self-update
# o
appimgr --self-update
```

El comando consulta la última release, descarga el binario para Linux x86_64 y
lo sustituye de forma atómica. El instalador comparte ese binario y valida
SHA-256 antes de instalar. Para compilar localmente, `make install` sigue
disponible. `make dist` prepara el binario, checksum y tarball para publicar.
