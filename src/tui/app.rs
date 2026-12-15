use crate::config::AppPaths;
use crate::engine::registry::RegistryStorage;
use crate::engine::scanner::{AppImageScanner, DiscoveredAppImage};
use crate::models::{AppEntry, Registry};
use anyhow::Result;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveModal {
    None,
    Help,
    Install {
        discovered_files: Vec<DiscoveredAppImage>,
        selected_file_index: usize,
        search_or_manual_path: String,
        is_manual_mode: bool,
        preview_loading: bool,
        preview_error: Option<String>,
        preview_data: Option<crate::models::AppImageMetadata>,
        selected_path: Option<PathBuf>,
        repository_mode: bool,
        repository_input: String,
        repository: Option<String>,
        repo_candidates: Vec<crate::engine::updater::RepoAppImage>,
        repo_selected_index: usize,
        repo_loading: bool,
        repo_downloaded: Option<PathBuf>,
        repo_temp_dir: Option<PathBuf>,
        repo_asset: Option<String>,
        repo_version: Option<String>,
        repo_channel: crate::models::ReleaseChannel,
        repo_filter_channel: crate::models::ReleaseChannel,
        repo_active_request: u64,
    },
    UpdateProgress {
        title: String,
        progress_pct: u16,
        status_msg: String,
        downloaded_bytes: u64,
        total_bytes: u64,
        is_done: bool,
        error: Option<String>,
    },
    Config {
        app_slug: String,
        source_type_idx: usize, // 0: GitHub Release, 1: Direct URL, 2: Embedded / Default, 3: None (Manual)
        github_repo: String,
        channel: crate::models::ReleaseChannel,
        asset_pattern: String,
        direct_url: String,
        extra_args: String,
        selected_field: usize, // 0: Source Type, 1: Repo / URL, 2: Release Channel, 3: Asset Pattern, 4: Extra Args
    },
    ConfirmDelete {
        app_slug: String,
        app_name: String,
    },
}

use crate::tui::theme::Theme;

pub struct AppState {
    pub paths: AppPaths,
    pub registry: Registry,
    pub theme: Theme,
    pub selected_index: usize,
    pub filter_query: String,
    pub is_filtering: bool,
    pub active_modal: ActiveModal,
    pub logs: Vec<(String, Instant)>,
    pub should_quit: bool,
    #[allow(dead_code)]
    pub is_checking_updates: bool,
    pub repo_request_serial: u64,
}

impl AppState {
    pub fn new(paths: AppPaths) -> Result<Self> {
        let registry = RegistryStorage::load(&paths.settings.registry_path).unwrap_or_default();
        let theme = Theme::load_system_theme();
        let mut app = Self {
            paths,
            registry,
            theme,
            selected_index: 0,
            filter_query: String::new(),
            is_filtering: false,
            active_modal: ActiveModal::None,
            logs: Vec::new(),
            should_quit: false,
            is_checking_updates: false,
            repo_request_serial: 0,
        };
        // Automatically sweep dead desktop orphans (e.g. from past uninstalled apps)
        crate::engine::desktop::DesktopIntegrator::clean_all_dead_orphans(
            &app.paths.settings.desktop_dir,
            &app.paths.settings.applications_dir,
        );

        // Ensure all registered apps have no duplicate rogue desktop entries
        for app_entry in &app.registry.apps {
            let app_dir = app.paths.app_dir(&app_entry.slug);
            crate::engine::desktop::DesktopIntegrator::clean_stray_desktop_entries(
                &app.paths.settings.desktop_dir,
                &app_entry.slug,
                &app_dir,
                &app_entry.wrapper_path,
                Some(&app_entry.desktop_path),
            );
        }

        app.log("appimgr ready.");
        Ok(app)
    }

    pub fn open_install_modal(&mut self) {
        let discovered = AppImageScanner::scan_common_locations(&self.registry);
        self.active_modal = ActiveModal::Install {
            discovered_files: discovered,
            selected_file_index: 0,
            search_or_manual_path: String::new(),
            is_manual_mode: false,
            preview_loading: false,
            preview_error: None,
            preview_data: None,
            selected_path: None,
            repository_mode: false,
            repository_input: String::new(),
            repository: None,
            repo_candidates: Vec::new(),
            repo_selected_index: 0,
            repo_loading: false,
            repo_downloaded: None,
            repo_temp_dir: None,
            repo_asset: None,
            repo_version: None,
            repo_channel: crate::models::ReleaseChannel::Any,
            repo_filter_channel: crate::models::ReleaseChannel::Any,
            repo_active_request: 0,
        };
    }

    pub fn reload_theme(&mut self) {
        self.theme = Theme::load_system_theme();
    }

    pub fn reload_registry(&mut self) {
        if let Ok(reg) = RegistryStorage::load(&self.paths.settings.registry_path) {
            self.registry = reg;
            if self.selected_index >= self.filtered_apps().len() && !self.filtered_apps().is_empty()
            {
                self.selected_index = self.filtered_apps().len() - 1;
            }
        }
        self.reload_theme();
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        self.logs.push((msg.into(), Instant::now()));
        if self.logs.len() > 100 {
            self.logs.remove(0);
        }
    }

    pub fn filtered_apps(&self) -> Vec<&AppEntry> {
        if self.filter_query.is_empty() {
            self.registry.apps.iter().collect()
        } else {
            let q = self.filter_query.to_lowercase();
            self.registry
                .apps
                .iter()
                .filter(|a| {
                    a.name.to_lowercase().contains(&q) || a.slug.to_lowercase().contains(&q)
                })
                .collect()
        }
    }

    pub fn selected_app(&self) -> Option<&AppEntry> {
        let apps = self.filtered_apps();
        apps.get(self.selected_index).copied()
    }

    pub fn select_next(&mut self) {
        let count = self.filtered_apps().len();
        if count > 0 {
            self.selected_index = (self.selected_index + 1) % count;
        }
    }

    pub fn select_prev(&mut self) {
        let count = self.filtered_apps().len();
        if count > 0 {
            if self.selected_index == 0 {
                self.selected_index = count - 1;
            } else {
                self.selected_index -= 1;
            }
        }
    }
}
