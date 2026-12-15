pub mod app;
pub mod events;
pub mod theme;
pub mod ui;

use crate::config::AppPaths;
use crate::engine::desktop::DesktopIntegrator;
use crate::engine::installer::{InstallOptions, Installer};
use crate::engine::registry::RegistryStorage;
use crate::engine::updater::UpdateEngine;
use crate::engine::wrapper::WrapperGenerator;
use crate::models::UpdateSource;
use app::{ActiveModal, AppState};
use crossterm::{
    event::{KeyCode, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use events::{AppEvent, EventHandler};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tokio::sync::mpsc;

pub async fn run_tui(paths: AppPaths) -> anyhow::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut state = AppState::new(paths)?;
    let mut events = EventHandler::new(Duration::from_millis(50));
    let event_tx = events.sender();

    // Run background update check on startup
    trigger_background_update_check(&state, event_tx.clone());

    while !state.should_quit {
        terminal.draw(|f| ui::draw(f, &state))?;

        if let Some(event) = events.rx.recv().await {
            match event {
                AppEvent::Input(key) => {
                    handle_key_event(&mut state, key.code, key.modifiers, event_tx.clone()).await;
                }
                AppEvent::Tick => {}
                AppEvent::UpdateProgress {
                    downloaded,
                    total,
                    msg,
                    pct,
                } => {
                    if let ActiveModal::UpdateProgress {
                        progress_pct,
                        status_msg,
                        downloaded_bytes,
                        total_bytes,
                        ..
                    } = &mut state.active_modal
                    {
                        *progress_pct = pct;
                        *status_msg = msg;
                        *downloaded_bytes = downloaded;
                        *total_bytes = total;
                    }
                }
                AppEvent::UpdateFinished { success, message } => {
                    if let ActiveModal::UpdateProgress {
                        is_done,
                        error,
                        status_msg,
                        progress_pct,
                        ..
                    } = &mut state.active_modal
                    {
                        *is_done = true;
                        if success {
                            *status_msg = message.clone();
                            *progress_pct = 100;
                            state.log(format!("✔ {}", message));
                            state.reload_registry();
                        } else {
                            *error = Some(message.clone());
                            state.log(format!("❌ Update error: {}", message));
                        }
                    }
                }
                AppEvent::UpdateCheckResult {
                    slug,
                    update_available,
                    latest_version,
                } => {
                    let mut log_msg = None;
                    if let Some(app) = state.registry.find_by_slug_mut(&slug) {
                        app.update_available = update_available;
                        app.latest_version = Some(latest_version.clone());
                        if update_available {
                            log_msg = Some(format!(
                                "Update found for {}: v{} -> v{}",
                                app.name, app.version, latest_version
                            ));
                        }
                    }
                    let _ =
                        RegistryStorage::save(&state.paths.settings.registry_path, &state.registry);
                    if let Some(msg) = log_msg {
                        state.log(msg);
                    }
                }
                AppEvent::RepositoryCatalog { request_id, result } => {
                    if let ActiveModal::Install {
                        repo_loading,
                        repo_candidates,
                        repo_selected_index,
                        preview_error,
                        repo_active_request,
                        ..
                    } = &mut state.active_modal
                    {
                        if *repo_active_request == request_id {
                            *repo_loading = false;
                            match result {
                                Ok(items) => {
                                    *repo_candidates = items;
                                    *repo_selected_index = 0;
                                    *preview_error = None;
                                }
                                Err(error) => *preview_error = Some(error),
                            }
                        }
                    }
                }
                AppEvent::RepositoryDownloaded { request_id, result } => {
                    if let ActiveModal::Install {
                        repo_loading,
                        repo_downloaded,
                        repo_temp_dir,
                        repo_asset,
                        repo_version,
                        repo_channel,
                        repository,
                        preview_error,
                        preview_data,
                        selected_path,
                        repo_active_request,
                        ..
                    } = &mut state.active_modal
                    {
                        if *repo_active_request == request_id {
                            *repo_loading = false;
                            match result {
                                Ok((file, temp_dir, repo, asset, tag, prerelease)) => {
                                    match Installer::inspect_only(&file) {
                                        Ok(mut meta) => {
                                            let repo_name =
                                                repo.rsplit('/').next().unwrap_or(&repo);
                                            meta.name = UpdateEngine::downloaded_app_name(
                                                repo_name, &asset, &meta.name,
                                            );
                                            meta.slug =
                                                crate::models::compact_identifier(&meta.name);
                                            *repo_version =
                                                UpdateEngine::safe_release_version(&tag, &asset);
                                            if repo_version.is_some() {
                                                meta.version = repo_version.clone();
                                            }
                                            *preview_data = Some(meta);
                                            *selected_path = Some(file.clone());
                                            *repo_downloaded = Some(file);
                                            *repo_temp_dir = Some(temp_dir);
                                            *repository = Some(repo);
                                            *repo_asset = Some(asset);
                                            *repo_channel = UpdateEngine::infer_release_channel(
                                                &tag, prerelease,
                                            );
                                            *preview_error = None;
                                        }
                                        Err(error) => {
                                            let _ = std::fs::remove_file(&file);
                                            let _ = std::fs::remove_dir(&temp_dir);
                                            *preview_error = Some(format!(
                                                "Downloaded asset is not a valid AppImage: {error}"
                                            ));
                                        }
                                    }
                                }
                                Err(error) => *preview_error = Some(error),
                            }
                        } else if let Ok((path, temp_dir, _, _, _, _)) = result {
                            let _ = std::fs::remove_file(path);
                            let _ = std::fs::remove_dir(temp_dir);
                        }
                    } else if let Ok((path, temp_dir, _, _, _, _)) = result {
                        let _ = std::fs::remove_file(path);
                        let _ = std::fs::remove_dir(temp_dir);
                    }
                }
            }
        }
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(())
}

fn trigger_background_update_check(state: &AppState, tx: mpsc::UnboundedSender<AppEvent>) {
    let apps_to_check = state.registry.apps.clone();
    for app in apps_to_check {
        let sender = tx.clone();
        tokio::spawn(async move {
            if let Ok(res) = UpdateEngine::check_update(&app).await {
                let _ = sender.send(AppEvent::UpdateCheckResult {
                    slug: app.slug,
                    update_available: res.update_available,
                    latest_version: res.latest_version,
                });
            }
        });
    }
}

async fn handle_key_event(
    state: &mut AppState,
    code: KeyCode,
    _modifiers: KeyModifiers,
    event_tx: mpsc::UnboundedSender<AppEvent>,
) {
    match &mut state.active_modal {
        ActiveModal::None => match code {
            KeyCode::Char('q') => state.should_quit = true,
            KeyCode::Char('?') => state.active_modal = ActiveModal::Help,
            KeyCode::Char('/') => {
                state.is_filtering = true;
                state.filter_query.clear();
            }
            KeyCode::Char('j') | KeyCode::Down => state.select_next(),
            KeyCode::Char('k') | KeyCode::Up => state.select_prev(),
            KeyCode::Char('r') => {
                state.reload_registry();
                state.log("Registry reloaded. Checking online for updates...");
                trigger_background_update_check(state, event_tx.clone());
            }
            KeyCode::Enter => {
                if let Some(app) = state.selected_app() {
                    let wrapper = app.wrapper_path.clone();
                    let name = app.name.clone();
                    state.log(format!("Launching {}...", name));
                    tokio::spawn(async move {
                        let _ = Command::new(&wrapper)
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .spawn();
                    });
                }
            }
            KeyCode::Char('a') => {
                state.open_install_modal();
            }
            KeyCode::Char('u') => {
                if let Some(app) = state.selected_app() {
                    let mut app_clone = app.clone();
                    let app_name = app_clone.name.clone();
                    state.log(format!("Checking update for {}...", app_name));

                    match UpdateEngine::check_update(&app_clone).await {
                        Ok(res) => {
                            if res.update_available {
                                if res.download_url.is_none() && res.zsync_url.is_none() {
                                    state.log(format!("{} has an update (v{}), but no downloadable AppImage asset was found online.", app_name, res.latest_version));
                                } else {
                                    state.log(format!(
                                        "Update available for {}: v{} -> v{}",
                                        app_name, app_clone.version, res.latest_version
                                    ));
                                    state.active_modal = ActiveModal::UpdateProgress {
                                        title: format!("Updating {}", app_name),
                                        progress_pct: 0,
                                        status_msg: "Connecting to server...".to_string(),
                                        downloaded_bytes: 0,
                                        total_bytes: 0,
                                        is_done: false,
                                        error: None,
                                    };

                                    let tx = event_tx.clone();
                                    let reg_path = state.paths.settings.registry_path.clone();

                                    tokio::spawn(async move {
                                        let update_res = UpdateEngine::perform_update(
                                            &mut app_clone,
                                            &res,
                                            |down, total, msg| {
                                                let pct = if total > 0 {
                                                    ((down * 100) / total) as u16
                                                } else {
                                                    0
                                                };
                                                let _ = tx.send(AppEvent::UpdateProgress {
                                                    downloaded: down,
                                                    total,
                                                    msg: msg.to_string(),
                                                    pct,
                                                });
                                            },
                                        )
                                        .await;

                                        match update_res {
                                            Ok(_) => {
                                                if let Ok(mut reg) =
                                                    RegistryStorage::load(&reg_path)
                                                {
                                                    reg.upsert(app_clone.clone());
                                                    let _ = RegistryStorage::save(&reg_path, &reg);
                                                }
                                                let _ = tx.send(AppEvent::UpdateFinished {
                                                    success: true,
                                                    message: format!(
                                                        "Successfully updated {} to v{}",
                                                        app_clone.name, app_clone.version
                                                    ),
                                                });
                                            }
                                            Err(e) => {
                                                let _ = tx.send(AppEvent::UpdateFinished {
                                                    success: false,
                                                    message: e.to_string(),
                                                });
                                            }
                                        }
                                    });
                                }
                            } else {
                                state.log(format!(
                                    "✔ {} is already up to date (v{} is the latest version).",
                                    app_name, app_clone.version
                                ));
                            }
                        }
                        Err(e) => {
                            state.log(format!("Update check failed for {}: {}", app_name, e));
                        }
                    }
                }
            }
            KeyCode::Char('c') => {
                if let Some(app) = state.selected_app() {
                    let args = app.exec_args.join(" ");

                    let (source_type_idx, github_repo, channel, asset_pattern, direct_url) =
                        match &app.update_source {
                            UpdateSource::GithubRelease {
                                host,
                                owner,
                                repo,
                                asset_pattern,
                                channel,
                            } => (
                                0,
                                UpdateEngine::format_git_repo(host.as_deref(), owner, repo),
                                *channel,
                                asset_pattern.clone().unwrap_or_default(),
                                String::new(),
                            ),
                            UpdateSource::Zsync { url } | UpdateSource::Url { url } => (
                                1,
                                String::new(),
                                crate::models::ReleaseChannel::Stable,
                                String::new(),
                                url.clone(),
                            ),
                            UpdateSource::GithubZsync {
                                owner,
                                repo,
                                zsync_asset,
                                ..
                            } => (
                                0,
                                format!("{}/{}", owner, repo),
                                crate::models::ReleaseChannel::Rolling,
                                zsync_asset.clone(),
                                String::new(),
                            ),
                            UpdateSource::None => (
                                3,
                                String::new(),
                                crate::models::ReleaseChannel::Stable,
                                String::new(),
                                String::new(),
                            ),
                        };

                    state.active_modal = ActiveModal::Config {
                        app_slug: app.slug.clone(),
                        source_type_idx,
                        github_repo,
                        channel,
                        asset_pattern,
                        direct_url,
                        extra_args: args,
                        selected_field: 0,
                    };
                }
            }
            KeyCode::Char('d') => {
                if let Some(app) = state.selected_app() {
                    let slug = app.slug.clone();
                    match Installer::rollback(&slug, &state.paths) {
                        Ok(restored) => {
                            state.reload_registry();
                            state.log(format!(
                                "Successfully rolled back {} to v{}",
                                restored.name, restored.version
                            ));
                        }
                        Err(e) => {
                            state.log(format!("Rollback failed: {}", e));
                        }
                    }
                }
            }
            KeyCode::Char('x') => {
                if let Some(app) = state.selected_app() {
                    state.active_modal = ActiveModal::ConfirmDelete {
                        app_slug: app.slug.clone(),
                        app_name: app.name.clone(),
                    };
                }
            }
            _ => {
                if state.is_filtering {
                    match code {
                        KeyCode::Esc | KeyCode::Enter => {
                            state.is_filtering = false;
                        }
                        KeyCode::Backspace => {
                            state.filter_query.pop();
                        }
                        KeyCode::Char(c) => {
                            state.filter_query.push(c);
                        }
                        _ => {}
                    }
                }
            }
        },
        ActiveModal::Help => match code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {
                state.active_modal = ActiveModal::None;
            }
            _ => {}
        },
        ActiveModal::Install {
            discovered_files,
            selected_file_index,
            search_or_manual_path,
            is_manual_mode,
            preview_loading,
            preview_error,
            preview_data,
            selected_path,
            repository_mode,
            repository_input,
            repository,
            repo_candidates,
            repo_selected_index,
            repo_loading,
            repo_downloaded,
            repo_temp_dir,
            repo_asset,
            repo_version,
            repo_channel,
            repo_filter_channel,
            repo_active_request,
        } => match code {
            KeyCode::Esc => {
                if preview_data.is_some() {
                    if let Some(path) = repo_downloaded.as_ref() {
                        let _ = std::fs::remove_file(path);
                    }
                    if let Some(path) = repo_temp_dir.as_ref() {
                        let _ = std::fs::remove_dir(path);
                    }
                    *preview_data = None;
                    *selected_path = None;
                    *repo_downloaded = None;
                    *preview_error = None;
                } else if *repository_mode && !repo_candidates.is_empty() {
                    repo_candidates.clear();
                    *repository = None;
                    *repo_active_request = 0;
                    *repo_loading = false;
                } else if *is_manual_mode {
                    *is_manual_mode = false;
                } else {
                    state.active_modal = ActiveModal::None;
                }
            }
            _ if preview_data.is_some() => match code {
                KeyCode::Enter => {
                    if let Some(target) = selected_path {
                        let options = InstallOptions {
                            custom_name: Some(preview_data.as_ref().unwrap().name.clone()),
                            custom_slug: Some(preview_data.as_ref().unwrap().slug.clone()),
                            custom_version: repo_version.clone(),
                            custom_desktop_file_name: preview_data
                                .as_ref()
                                .unwrap()
                                .desktop_file_name
                                .clone(),
                            custom_startup_wm_class: preview_data
                                .as_ref()
                                .unwrap()
                                .startup_wm_class
                                .clone(),
                            custom_categories: Some(
                                preview_data.as_ref().unwrap().categories.clone(),
                            ),
                            github_repo: repository.clone(),
                            exec_args: Vec::new(),
                            env_vars: Vec::new(),
                            sandboxed: false,
                        };
                        match Installer::install(target, options, &state.paths) {
                            Ok(mut entry) => {
                                if let Some(path) = repo_downloaded.as_ref() {
                                    let _ = std::fs::remove_file(path);
                                }
                                if let Some(path) = repo_temp_dir.as_ref() {
                                    let _ = std::fs::remove_dir(path);
                                }
                                if let (Some(repo_input), Some(asset_name)) =
                                    (repository.as_ref(), repo_asset.as_ref())
                                {
                                    if let Some((host, owner, repo)) =
                                        UpdateEngine::parse_git_repo(repo_input)
                                    {
                                        entry.update_source =
                                            crate::models::UpdateSource::GithubRelease {
                                                host,
                                                owner,
                                                repo,
                                                asset_pattern: Some(regex::escape(asset_name)),
                                                channel: *repo_channel,
                                            };
                                        match RegistryStorage::load(&state.paths.settings.registry_path) {
                                            Ok(mut registry) => {
                                                registry.upsert(entry.clone());
                                                if let Err(error) = RegistryStorage::save(
                                                    &state.paths.settings.registry_path,
                                                    &registry,
                                                ) {
                                                    state.log(format!("Installed, but could not save repository update settings: {error}"));
                                                }
                                            }
                                            Err(error) => state.log(format!("Installed, but could not load registry to save repository update settings: {error}")),
                                        }
                                    }
                                }
                                state.log(format!("Successfully integrated {}!", entry.name));
                                state.reload_registry();
                                state.active_modal = ActiveModal::None;
                            }
                            Err(e) => {
                                *preview_error = Some(e.to_string());
                            }
                        }
                    }
                }
                KeyCode::Backspace => {
                    if let Some(path) = repo_downloaded.as_ref() {
                        let _ = std::fs::remove_file(path);
                    }
                    if let Some(path) = repo_temp_dir.as_ref() {
                        let _ = std::fs::remove_dir(path);
                    }
                    *preview_data = None;
                    *selected_path = None;
                    *repo_downloaded = None;
                    *preview_error = None;
                }
                _ => {}
            },
            _ if !*is_manual_mode => match code {
                KeyCode::Char('g') if !*repository_mode => {
                    *repository_mode = true;
                    *repo_candidates = Vec::new();
                    *repository = None;
                    *preview_error = None;
                }
                KeyCode::Char('j') | KeyCode::Down
                    if *repository_mode && !repo_candidates.is_empty() =>
                {
                    *repo_selected_index = (*repo_selected_index + 1) % repo_candidates.len();
                }
                KeyCode::Char('k') | KeyCode::Up
                    if *repository_mode && !repo_candidates.is_empty() =>
                {
                    *repo_selected_index = if *repo_selected_index == 0 {
                        repo_candidates.len() - 1
                    } else {
                        *repo_selected_index - 1
                    };
                }
                KeyCode::Enter if *repository_mode && repo_candidates.is_empty() => {
                    let input = repository_input.trim().to_string();
                    if input.is_empty() {
                        *preview_error = Some("Enter a repository URL or owner/repo".to_string());
                    } else {
                        *repo_loading = true;
                        *preview_error = None;
                        state.repo_request_serial = state.repo_request_serial.wrapping_add(1);
                        let request_id = state.repo_request_serial;
                        *repo_active_request = request_id;
                        let tx = event_tx.clone();
                        let channel = *repo_filter_channel;
                        tokio::spawn(async move {
                            let result = UpdateEngine::list_repo_appimages(&input, channel, None)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(AppEvent::RepositoryCatalog { request_id, result });
                        });
                    }
                }
                KeyCode::F(2) if *repository_mode => {
                    *repo_filter_channel = repo_filter_channel.next();
                    repo_candidates.clear();
                    *repo_selected_index = 0;
                    *preview_error = None;
                    let input = repository_input.trim().to_string();
                    if !input.is_empty() {
                        *repo_loading = true;
                        state.repo_request_serial = state.repo_request_serial.wrapping_add(1);
                        let request_id = state.repo_request_serial;
                        *repo_active_request = request_id;
                        let channel = *repo_filter_channel;
                        let tx = event_tx.clone();
                        tokio::spawn(async move {
                            let result = UpdateEngine::list_repo_appimages(&input, channel, None)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(AppEvent::RepositoryCatalog { request_id, result });
                        });
                    }
                }
                KeyCode::Enter if *repository_mode && !repo_candidates.is_empty() => {
                    if let Some(candidate) = repo_candidates.get(*repo_selected_index).cloned() {
                        let repo_input = repository_input.clone();
                        *repo_loading = true;
                        state.repo_request_serial = state.repo_request_serial.wrapping_add(1);
                        let request_id = state.repo_request_serial;
                        *repo_active_request = request_id;
                        let tx = event_tx.clone();
                        tokio::spawn(async move {
                            let result = async {
                                let downloaded = UpdateEngine::download_repo_appimage(&candidate)
                                    .await
                                    .map_err(|e| e.to_string())?;
                                let (path, temp_dir) = downloaded.keep();
                                let (host, owner, repo) = UpdateEngine::parse_git_repo(&repo_input)
                                    .ok_or_else(|| "Invalid repository URL".to_string())?;
                                Ok((
                                    path,
                                    temp_dir,
                                    UpdateEngine::format_git_repo(host.as_deref(), &owner, &repo),
                                    candidate.name,
                                    candidate.tag,
                                    candidate.prerelease,
                                ))
                            }
                            .await;
                            let _ = tx.send(AppEvent::RepositoryDownloaded { request_id, result });
                        });
                    }
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    if !discovered_files.is_empty() {
                        *selected_file_index = (*selected_file_index + 1) % discovered_files.len();
                    }
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    if !discovered_files.is_empty() {
                        if *selected_file_index == 0 {
                            *selected_file_index = discovered_files.len() - 1;
                        } else {
                            *selected_file_index -= 1;
                        }
                    }
                }
                KeyCode::Char('m') | KeyCode::Tab | KeyCode::Char('/') => {
                    *is_manual_mode = true;
                }
                KeyCode::Backspace if *repository_mode => {
                    repository_input.pop();
                    *preview_error = None;
                }
                KeyCode::Char(c) if *repository_mode && repo_candidates.is_empty() => {
                    repository_input.push(c);
                    *preview_error = None;
                }
                KeyCode::Enter => {
                    if let Some(item) = discovered_files.get(*selected_file_index) {
                        let path = item.path.clone();
                        *preview_loading = true;
                        match Installer::inspect_only(&path) {
                            Ok(meta) => {
                                *preview_data = Some(meta);
                                *selected_path = Some(path);
                                *preview_error = None;
                            }
                            Err(e) => {
                                *preview_error =
                                    Some(format!("Could not inspect {}: {}", item.filename, e));
                            }
                        }
                        *preview_loading = false;
                    }
                }
                _ => {}
            },
            _ => match code {
                KeyCode::Tab | KeyCode::Esc => {
                    *is_manual_mode = false;
                }
                KeyCode::Backspace => {
                    search_or_manual_path.pop();
                    *preview_error = None;
                }
                KeyCode::Char(c) => {
                    search_or_manual_path.push(c);
                    *preview_error = None;
                }
                KeyCode::Enter => {
                    let path_str = search_or_manual_path.trim();
                    let path = PathBuf::from(path_str);
                    if path.exists() {
                        *preview_loading = true;
                        match Installer::inspect_only(&path) {
                            Ok(meta) => {
                                *preview_data = Some(meta);
                                *selected_path = Some(path);
                                *preview_error = None;
                            }
                            Err(e) => {
                                *preview_error = Some(format!("Failed to inspect: {}", e));
                            }
                        }
                        *preview_loading = false;
                    } else {
                        *preview_error = Some(format!("File '{}' not found", path_str));
                    }
                }
                _ => {}
            },
        },
        ActiveModal::UpdateProgress { is_done, .. } => match code {
            KeyCode::Esc | KeyCode::Enter => {
                if *is_done {
                    state.active_modal = ActiveModal::None;
                    state.reload_registry();
                }
            }
            _ => {}
        },
        ActiveModal::Config {
            app_slug,
            source_type_idx,
            github_repo,
            channel,
            asset_pattern,
            direct_url,
            extra_args,
            selected_field,
        } => match code {
            KeyCode::Esc => {
                state.active_modal = ActiveModal::None;
            }
            KeyCode::Tab | KeyCode::Down => {
                let max_fields = if *source_type_idx == 0 {
                    5
                } else if *source_type_idx == 1 {
                    3
                } else {
                    2
                };
                *selected_field = (*selected_field + 1) % max_fields;
            }
            KeyCode::Up => {
                let max_fields = if *source_type_idx == 0 {
                    5
                } else if *source_type_idx == 1 {
                    3
                } else {
                    2
                };
                *selected_field = if *selected_field == 0 {
                    max_fields - 1
                } else {
                    *selected_field - 1
                };
            }
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right => {
                if *selected_field == 0 {
                    if code == KeyCode::Left {
                        *source_type_idx = if *source_type_idx == 0 {
                            3
                        } else {
                            *source_type_idx - 1
                        };
                    } else {
                        *source_type_idx = (*source_type_idx + 1) % 4;
                    }
                } else if *selected_field == 2 && *source_type_idx == 0 {
                    if code == KeyCode::Left {
                        *channel = channel.prev();
                    } else {
                        *channel = channel.next();
                    }
                }
            }
            KeyCode::Backspace => match *selected_field {
                1 => {
                    if *source_type_idx == 0 {
                        github_repo.pop();
                    } else if *source_type_idx == 1 {
                        direct_url.pop();
                    }
                }
                3 => {
                    if *source_type_idx == 0 {
                        asset_pattern.pop();
                    }
                }
                _ => {
                    let flag_field = if *source_type_idx == 0 {
                        4
                    } else if *source_type_idx == 1 {
                        2
                    } else {
                        1
                    };
                    if *selected_field == flag_field {
                        extra_args.pop();
                    }
                }
            },
            KeyCode::Char(c) => match *selected_field {
                1 => {
                    if *source_type_idx == 0 {
                        github_repo.push(c);
                    } else if *source_type_idx == 1 {
                        direct_url.push(c);
                    }
                }
                3 => {
                    if *source_type_idx == 0 {
                        asset_pattern.push(c);
                    }
                }
                _ => {
                    let flag_field = if *source_type_idx == 0 {
                        4
                    } else if *source_type_idx == 1 {
                        2
                    } else {
                        1
                    };
                    if *selected_field == flag_field {
                        extra_args.push(c);
                    }
                }
            },
            KeyCode::Enter => {
                let slug = app_slug.clone();
                let args_str = extra_args.clone();
                let s_type = *source_type_idx;
                let gh = github_repo.clone();
                let chan = *channel;
                let pattern = asset_pattern.clone();
                let url = direct_url.clone();

                let mut updated_entry = None;

                if let Some(entry) = state.registry.find_by_slug_mut(&slug) {
                    entry.exec_args = args_str.split_whitespace().map(|s| s.to_string()).collect();

                    // Update source mapping
                    match s_type {
                        0 => {
                            // Git / GitHub Release
                            if let Some((host, owner, repo)) = UpdateEngine::parse_git_repo(&gh) {
                                entry.update_source = UpdateSource::GithubRelease {
                                    host,
                                    owner,
                                    repo,
                                    asset_pattern: if pattern.trim().is_empty() {
                                        None
                                    } else {
                                        Some(pattern.trim().to_string())
                                    },
                                    channel: chan,
                                };
                            }
                        }
                        1 => {
                            // Direct URL
                            if !url.trim().is_empty() {
                                if url.ends_with(".zsync") {
                                    entry.update_source = UpdateSource::Zsync {
                                        url: url.trim().to_string(),
                                    };
                                } else {
                                    entry.update_source = UpdateSource::Url {
                                        url: url.trim().to_string(),
                                    };
                                }
                            }
                        }
                        2 => {
                            // Default / Embedded
                        }
                        3 => {
                            // Manual only
                            entry.update_source = UpdateSource::None;
                        }
                        _ => {}
                    }

                    // Regenerate wrapper script and desktop entry
                    let wrapper_path = entry.wrapper_path.clone();
                    let desktop_path = entry.desktop_path.clone();
                    let _ = WrapperGenerator::generate(entry, &wrapper_path);
                    let _ = DesktopIntegrator::generate_desktop_entry(entry, &desktop_path);
                    updated_entry = Some(entry.clone());
                }

                if let Some(entry) = updated_entry {
                    let _ =
                        RegistryStorage::save(&state.paths.settings.registry_path, &state.registry);
                    state.log(format!("Saved configuration for {}", slug));

                    let tx_clone = event_tx.clone();
                    tokio::spawn(async move {
                        if let Ok(res) = UpdateEngine::check_update(&entry).await {
                            let _ = tx_clone.send(AppEvent::UpdateCheckResult {
                                slug: entry.slug,
                                update_available: res.update_available,
                                latest_version: res.latest_version,
                            });
                        }
                    });
                }

                state.active_modal = ActiveModal::None;
            }
            _ => {}
        },
        ActiveModal::ConfirmDelete { app_slug, app_name } => match code {
            KeyCode::Char('y') | KeyCode::Enter => {
                let slug = app_slug.clone();
                let name = app_name.clone();
                match Installer::uninstall(&slug, &state.paths) {
                    Ok(_) => {
                        state.log(format!("Uninstalled {}", name));
                        state.reload_registry();
                    }
                    Err(e) => {
                        state.log(format!("Failed to uninstall {}: {}", name, e));
                    }
                }
                state.active_modal = ActiveModal::None;
            }
            KeyCode::Char('n') | KeyCode::Esc => {
                state.active_modal = ActiveModal::None;
            }
            _ => {}
        },
    }
}
