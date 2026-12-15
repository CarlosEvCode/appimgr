mod cli;
mod config;
mod engine;
mod models;
mod tui;

use anyhow::{Result, anyhow};
use clap::Parser;
use cli::{Cli, Commands};
use config::AppPaths;
use engine::installer::{InstallOptions, Installer};
use engine::registry::RegistryStorage;
use engine::updater::UpdateEngine;
use models::{ReleaseChannel, UpdateSource};
use std::process;

fn cell(value: &str, width: usize) -> String {
    let mut chars = value.chars();
    let shortened: String = if value.chars().count() > width {
        let mut prefix: String = chars.by_ref().take(width.saturating_sub(3)).collect();
        prefix.push_str("...");
        prefix
    } else {
        value.to_string()
    };
    format!("{:<width$}", shortened, width = width)
}

fn print_app_table(registry: &crate::models::Registry) {
    const ID_WIDTH: usize = 12;
    const NAME_WIDTH: usize = 28;
    const VERSION_WIDTH: usize = 12;
    const STATUS_WIDTH: usize = 13;

    println!("┌──────────────┬──────────────────────────────┬──────────────┬───────────────┐");
    println!(
        "│ {} │ {} │ {} │ {} │",
        cell("ID", ID_WIDTH),
        cell("NAME", NAME_WIDTH),
        cell("VERSION", VERSION_WIDTH),
        cell("STATUS", STATUS_WIDTH)
    );
    println!("├──────────────┼──────────────────────────────┼──────────────┼───────────────┤");
    for app in &registry.apps {
        let version = if app.version.is_empty() {
            "—"
        } else {
            &app.version
        };
        let status = if app.update_available {
            "Update available"
        } else {
            "Up to date"
        };
        println!(
            "│ {} │ {} │ {} │ {} │",
            cell(&app.id, ID_WIDTH),
            cell(&app.name, NAME_WIDTH),
            cell(version, VERSION_WIDTH),
            cell(status, STATUS_WIDTH)
        );
    }
    println!("└──────────────┴──────────────────────────────┴──────────────┴───────────────┘");
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse_from(cli::normalize_args(std::env::args_os().collect()));
    let paths = AppPaths::new()?;

    match cli.command {
        None => {
            // Launch interactive TUI
            tui::run_tui(paths).await?;
        }
        Some(Commands::Install(args)) => {
            let exec_args = args
                .exec_args
                .map(|s| s.split_whitespace().map(|x| x.to_string()).collect())
                .unwrap_or_default();

            let options = InstallOptions {
                custom_name: args.name,
                custom_slug: args.slug,
                custom_version: None,
                custom_desktop_file_name: None,
                custom_startup_wm_class: None,
                custom_categories: None,
                github_repo: args.github_repo,
                exec_args,
                env_vars: Vec::new(),
                sandboxed: args.sandbox,
            };

            if !args.silent {
                println!("Integrating AppImage: {:?}", args.file);
            }

            match Installer::install(&args.file, options, &paths) {
                Ok(entry) => {
                    if !args.silent {
                        println!(
                            "✔ Successfully installed '{}' (v{})",
                            entry.name, entry.version
                        );
                        println!("  Launcher: {:?}", entry.wrapper_path);
                        println!("  Desktop:  {:?}", entry.desktop_path);
                    }
                }
                Err(e) => {
                    eprintln!("❌ Installation failed: {}", e);
                    process::exit(1);
                }
            }
        }
        Some(Commands::Browse(args)) => {
            let channel = match args.channel.to_ascii_lowercase().as_str() {
                "stable" => ReleaseChannel::Stable,
                "pre" | "prerelease" | "pre-release" => ReleaseChannel::PreRelease,
                "rolling" | "nightly" => ReleaseChannel::Rolling,
                "any" | "all" => ReleaseChannel::Any,
                other => anyhow::bail!(
                    "Unknown channel '{other}'. Use stable, prerelease, rolling, or any."
                ),
            };
            let (host, owner, repo) =
                UpdateEngine::parse_git_repo(&args.repository).ok_or_else(|| {
                    anyhow!("Invalid repository URL. Use https://host/owner/repo or owner/repo.")
                })?;
            let mut candidates =
                UpdateEngine::list_repo_appimages(&args.repository, channel, args.tag.as_deref())
                    .await?;
            if let Some(tag) = &args.tag {
                candidates.retain(|candidate| &candidate.tag == tag);
            }
            if let Some(asset) = &args.asset {
                candidates.retain(|candidate| &candidate.name == asset);
            }
            if candidates.is_empty() {
                anyhow::bail!("No AppImage candidates matched the requested release/asset.");
            }
            if args.json {
                println!("{}", serde_json::to_string_pretty(&candidates)?);
            } else {
                for notice in candidates
                    .iter()
                    .filter_map(|item| item.fallback_notice.as_deref())
                    .collect::<std::collections::BTreeSet<_>>()
                {
                    eprintln!("⚠ {notice}");
                }
                for (i, item) in candidates.iter().enumerate() {
                    println!(
                        "{:>2}. {} {:<30} {:<18} {:<12} {:>8.1} MiB  {}",
                        i + 1,
                        match item.compatible_architecture {
                            Some(true) => "✓",
                            Some(false) => "!",
                            None => "?",
                        },
                        cell(&item.tag, 24),
                        cell(&item.name, 38),
                        item.architecture_hint,
                        item.size as f64 / 1_048_576.0,
                        item.published_at.as_deref().unwrap_or("date unknown")
                    );
                }
                let selected = if candidates.len() == 1 {
                    0
                } else if args.yes {
                    anyhow::bail!(
                        "{} assets match; use --tag and/or --asset to select exactly one.",
                        candidates.len()
                    );
                } else {
                    use std::io::IsTerminal;
                    use std::io::{self, Write};
                    if !io::stdin().is_terminal() {
                        anyhow::bail!(
                            "Multiple candidates found but stdin is not interactive; select with --tag and --asset."
                        );
                    }
                    print!("Select AppImage (1-{}, or q to cancel): ", candidates.len());
                    io::stdout().flush()?;
                    let mut input = String::new();
                    io::stdin().read_line(&mut input)?;
                    let choice: usize = input
                        .trim()
                        .parse()
                        .map_err(|_| anyhow!("Installation cancelled or invalid selection"))?;
                    if choice == 0 || choice > candidates.len() {
                        anyhow::bail!("Selection out of range");
                    }
                    choice - 1
                };
                let candidate = &candidates[selected];
                let install_channel =
                    UpdateEngine::infer_release_channel(&candidate.tag, candidate.prerelease);
                println!("Downloading {} ({})...", candidate.name, candidate.tag);
                let file = UpdateEngine::download_repo_appimage(candidate).await?;
                let metadata = Installer::inspect_only(&file.path)?;
                let app_name =
                    UpdateEngine::downloaded_app_name(&repo, &candidate.name, &metadata.name);
                let app_slug = crate::models::compact_identifier(&app_name);
                let repo_source = UpdateEngine::format_git_repo(host.as_deref(), &owner, &repo);
                let options = InstallOptions {
                    custom_name: Some(app_name),
                    custom_slug: Some(app_slug),
                    custom_version: UpdateEngine::safe_release_version(
                        &candidate.tag,
                        &candidate.name,
                    ),
                    custom_desktop_file_name: metadata.desktop_file_name,
                    custom_startup_wm_class: metadata.startup_wm_class,
                    custom_categories: Some(metadata.categories),
                    github_repo: Some(repo_source),
                    exec_args: Vec::new(),
                    env_vars: Vec::new(),
                    sandboxed: paths.settings.default_sandbox,
                };
                let mut entry = Installer::install(&file.path, options, &paths)?;
                entry.update_source = UpdateSource::GithubRelease {
                    host: host.clone(),
                    owner: owner.clone(),
                    repo: repo.clone(),
                    asset_pattern: Some(regex::escape(&candidate.name)),
                    channel: install_channel,
                };
                let mut registry = RegistryStorage::load(&paths.settings.registry_path)?;
                registry.upsert(entry.clone());
                RegistryStorage::save(&paths.settings.registry_path, &registry)?;
                println!(
                    "✔ Successfully installed '{}' (v{})",
                    entry.name, entry.version
                );
                println!(
                    "  Launcher: {:?}\n  Desktop:  {:?}",
                    entry.wrapper_path, entry.desktop_path
                );
            }
        }
        Some(Commands::List(args)) => {
            let registry = RegistryStorage::load(&paths.settings.registry_path)?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&registry.apps)?);
            } else if registry.apps.is_empty() {
                println!("No AppImages currently managed by appimgr.");
            } else {
                print_app_table(&registry);
            }
        }
        Some(Commands::Scan(args)) => {
            let registry = RegistryStorage::load(&paths.settings.registry_path)?;
            let discovered = engine::scanner::AppImageScanner::scan_common_locations(&registry);
            if args.json {
                println!("{}", serde_json::to_string_pretty(&discovered)?);
            } else if discovered.is_empty() {
                println!("No AppImages found in ~/Downloads, ~/Applications, ~/Desktop, /tmp.");
            } else {
                println!("Found {} AppImage(s) on your system:", discovered.len());
                println!("{:-<95}", "");
                for item in &discovered {
                    let size_mb = item.size_bytes as f64 / 1_048_576.0;
                    println!(
                        "{:<36} {:>8.1} MB  {:<35} {}",
                        item.status_label,
                        size_mb,
                        item.filename,
                        item.path.to_string_lossy()
                    );
                }
            }
        }
        Some(Commands::Info(args)) => {
            let registry = RegistryStorage::load(&paths.settings.registry_path)?;
            let app = registry
                .find_by_identifier(&args.id)
                .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", args.id))?;

            if args.json {
                println!("{}", serde_json::to_string_pretty(app)?);
            } else {
                println!("AppImage Details: {}", app.name);
                println!("  ID:             {}", app.id);
                println!(
                    "  Version:        {}",
                    if app.version.is_empty() {
                        "—"
                    } else {
                        &app.version
                    }
                );
                println!("  AppImage Path:  {:?}", app.appimage_path);
                println!("  Launcher:       {:?}", app.wrapper_path);
                println!("  Desktop Entry:  {:?}", app.desktop_path);
                println!("  Icon:           {:?}", app.icon_path);
                println!("  Categories:     {}", app.categories.join(", "));
                println!(
                    "  Launch Flags:   {}",
                    if app.exec_args.is_empty() {
                        "(none)".to_string()
                    } else {
                        app.exec_args.join(" ")
                    }
                );
                println!("  Sandboxed:      {}", app.sandboxed);
                println!("  Update Source:  {:?}", app.update_source);
            }
        }
        Some(Commands::Inspect(args)) => {
            let meta = Installer::inspect_only(&args.file)?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&meta)?);
            } else {
                println!("AppImage Inspection: {:?}", args.file);
                println!("  Name:          {}", meta.name);
                println!("  Type:          {:?}", meta.appimage_type);
                println!("  Categories:    {}", meta.categories.join(", "));
                println!("  Update Source: {:?}", meta.update_source);
                if let Some(ref raw) = meta.raw_upd_info {
                    println!("  Raw .upd_info: {}", raw);
                }
            }
        }
        Some(Commands::Check(args)) => {
            let mut registry = RegistryStorage::load(&paths.settings.registry_path)?;
            let mut results = Vec::new();

            let apps_to_check: Vec<usize> = if let Some(ref id) = args.id {
                registry
                    .apps
                    .iter()
                    .position(|a| &a.id == id || &a.slug == id)
                    .into_iter()
                    .collect()
            } else {
                (0..registry.apps.len()).collect()
            };

            for idx in apps_to_check {
                let app = &mut registry.apps[idx];
                match UpdateEngine::check_update(app).await {
                    Ok(res) => {
                        app.update_available = res.update_available;
                        app.latest_version = Some(res.latest_version.clone());
                        if !args.json {
                            if res.update_available {
                                println!(
                                    "↑ {} : update available (v{} -> v{})",
                                    app.name, app.version, res.latest_version
                                );
                            } else {
                                println!("● {} : up to date (v{})", app.name, app.version);
                            }
                        }
                        results.push(res);
                    }
                    Err(e) => {
                        if !args.json {
                            eprintln!("! {} : check failed ({})", app.name, e);
                        }
                    }
                }
            }

            RegistryStorage::save(&paths.settings.registry_path, &registry)?;

            if args.json {
                println!("{}", serde_json::to_string_pretty(&results)?);
            }
        }
        Some(Commands::Update(args)) => {
            let mut registry = RegistryStorage::load(&paths.settings.registry_path)?;

            let slugs: Vec<String> = if let Some(identifier) = args.id {
                match registry.find_by_identifier(&identifier) {
                    Some(app) => vec![app.slug.clone()],
                    None => {
                        eprintln!("AppImage ID '{}' not found in registry", identifier);
                        process::exit(1);
                    }
                }
            } else if args.all {
                registry.apps.iter().map(|a| a.slug.clone()).collect()
            } else {
                eprintln!("Please specify an application ID or --all to update everything.");
                process::exit(1);
            };

            for slug in slugs {
                if let Some(pos) = registry.apps.iter().position(|a| a.slug == slug) {
                    let mut app = registry.apps[pos].clone();
                    println!("Checking update for {}...", app.name);
                    match UpdateEngine::check_update(&app).await {
                        Ok(check) => {
                            if check.update_available {
                                println!(
                                    "Applying update for {} (v{} -> v{})...",
                                    app.name, app.version, check.latest_version
                                );
                                match UpdateEngine::perform_update(
                                    &mut app,
                                    &check,
                                    |down, total, msg| {
                                        if total > 0 {
                                            print!("\r[{:>3}%] {}", (down * 100 / total), msg);
                                        } else {
                                            print!("\r{}", msg);
                                        }
                                        use std::io::Write;
                                        std::io::stdout().flush().ok();
                                    },
                                )
                                .await
                                {
                                    Ok(_) => {
                                        println!(
                                            "\n✔ Successfully updated {} to v{}",
                                            app.name, app.version
                                        );
                                        registry.apps[pos] = app;
                                    }
                                    Err(e) => {
                                        eprintln!("\n❌ Update failed for {}: {}", app.name, e);
                                    }
                                }
                            } else {
                                println!("● {} is already up to date.", app.name);
                            }
                        }
                        Err(e) => {
                            eprintln!("❌ Failed checking update for {}: {}", app.name, e);
                        }
                    }
                } else {
                    eprintln!("AppImage '{}' not found in registry", slug);
                }
            }

            RegistryStorage::save(&paths.settings.registry_path, &registry)?;
        }
        Some(Commands::Remove(args)) => {
            let registry = RegistryStorage::load(&paths.settings.registry_path)?;
            let slug = registry
                .find_by_identifier(&args.id)
                .map(|app| app.slug.clone())
                .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", args.id))?;
            match Installer::uninstall(&slug, &paths) {
                Ok(entry) => {
                    println!("✔ Successfully uninstalled and removed '{}'", entry.name);
                }
                Err(e) => {
                    eprintln!("❌ Uninstallation failed: {}", e);
                    process::exit(1);
                }
            }
        }
        Some(Commands::Rollback(args)) => {
            let registry = RegistryStorage::load(&paths.settings.registry_path)?;
            let slug = registry
                .find_by_identifier(&args.id)
                .map(|app| app.slug.clone())
                .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", args.id))?;
            match Installer::rollback(&slug, &paths) {
                Ok(entry) => {
                    println!(
                        "✔ Successfully rolled back '{}' to v{}",
                        entry.name, entry.version
                    );
                }
                Err(e) => {
                    eprintln!("❌ Rollback failed: {}", e);
                    process::exit(1);
                }
            }
        }
        Some(Commands::Repair(args)) => {
            let registry = RegistryStorage::load(&paths.settings.registry_path)?;
            let slug = registry
                .find_by_identifier(&args.id)
                .map(|app| app.slug.clone())
                .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", args.id))?;
            match Installer::repair(&slug, &paths) {
                Ok(entry) => {
                    println!("✔ Repaired integration for '{}'", entry.name);
                    if let Some(icon) = entry.icon_path {
                        println!("  Icon: {:?}", icon);
                    }
                }
                Err(e) => {
                    eprintln!("❌ Repair failed: {}", e);
                    process::exit(1);
                }
            }
        }
        Some(Commands::Uninstall(args)) => {
            if args.purge && !args.yes {
                return Err(anyhow!(
                    "Refusing to remove managed AppImages without confirmation. Re-run with --purge --yes."
                ));
            }

            if args.purge {
                let registry = RegistryStorage::load(&paths.settings.registry_path)?;
                for slug in registry
                    .apps
                    .iter()
                    .map(|app| app.slug.clone())
                    .collect::<Vec<_>>()
                {
                    Installer::uninstall(&slug, &paths)?;
                }
                if let Some(config_dir) = paths.settings.registry_path.parent() {
                    let _ = std::fs::remove_dir(config_dir);
                }
                println!("Removed appimgr and all managed AppImages.");
            } else {
                println!("Managed AppImages were preserved. Use --purge --yes to remove them too.");
            }

            let installed_binary = paths.settings.bin_dir.join("appimgr");
            if std::env::current_exe().ok().as_deref() == Some(installed_binary.as_path()) {
                std::fs::remove_file(&installed_binary)?;
                println!("Removed {:?}.", installed_binary);
            } else {
                println!(
                    "This executable is not installed at {:?}; remove it with `make uninstall` from the source tree.",
                    installed_binary
                );
            }
        }
        Some(Commands::SelfUpdate) => {
            let current_exe = std::env::current_exe()?;
            let current_version = env!("CARGO_PKG_VERSION");
            let api_url = "https://api.github.com/repos/CarlosEvCode/appimgr/releases/latest";
            let client = reqwest::Client::builder()
                .user_agent(format!("appimgr/{current_version}"))
                .build()?;
            let release: serde_json::Value = client
                .get(api_url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            let tag = release["tag_name"]
                .as_str()
                .ok_or_else(|| anyhow!("GitHub release has no tag_name"))?;
            let latest = tag.trim_start_matches('v');
            if semver::Version::parse(latest)? <= semver::Version::parse(current_version)? {
                println!("appimgr {current_version} is already current (latest: {tag}).");
            } else {
                let asset_name = "appimgr-x86_64-unknown-linux-gnu";
                let asset = release["assets"]
                    .as_array()
                    .and_then(|assets| assets.iter().find(|asset| asset["name"] == asset_name))
                    .ok_or_else(|| anyhow!("Release {tag} has no Linux x86_64 binary"))?;
                let url = asset["browser_download_url"]
                    .as_str()
                    .ok_or_else(|| anyhow!("Release asset has no download URL"))?;
                let bytes = client
                    .get(url)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?;
                if bytes.len() < 4 || &bytes[..4] != b"\x7fELF" {
                    return Err(anyhow!(
                        "Downloaded appimgr binary is not a valid ELF executable"
                    ));
                }
                let parent = current_exe.parent().unwrap_or(std::path::Path::new("."));
                let mut replacement = tempfile::NamedTempFile::new_in(parent)?;
                use std::io::Write;
                replacement.write_all(&bytes)?;
                replacement.as_file().sync_all()?;
                use std::os::unix::fs::PermissionsExt;
                replacement
                    .as_file()
                    .set_permissions(std::fs::Permissions::from_mode(0o755))?;
                replacement
                    .persist(&current_exe)
                    .map_err(|error| error.error)?;
                println!("Updated appimgr {current_version} → {latest}.");
            }
        }
    }

    Ok(())
}
