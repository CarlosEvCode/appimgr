use crate::models::UpdateSource;
use crate::tui::app::{ActiveModal, AppState};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Gauge, List, ListItem, Paragraph, Wrap},
};

pub fn draw(f: &mut Frame, state: &AppState) {
    let size = f.area();

    // Outer layout: Header (3), Main Body (Min), Activity Log (3), Footer (1)
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .split(size);

    draw_header(f, chunks[0], state);
    draw_main_content(f, chunks[1], state);
    draw_activity_log(f, chunks[2], state);
    draw_footer(f, chunks[3], state);

    // Render modal overlays if any
    match &state.active_modal {
        ActiveModal::Help => draw_help_modal(f, size, state),
        ActiveModal::Install {
            discovered_files,
            selected_file_index,
            search_or_manual_path,
            is_manual_mode,
            preview_loading,
            preview_error,
            preview_data,
            repository_mode,
            repository_input,
            repo_candidates,
            repo_selected_index,
            repo_loading,
            repo_filter_channel,
            ..
        } => {
            draw_install_modal(
                f,
                size,
                discovered_files,
                *selected_file_index,
                search_or_manual_path,
                *is_manual_mode,
                *preview_loading,
                preview_error.as_deref(),
                preview_data.as_ref(),
                *repository_mode,
                repository_input,
                repo_candidates,
                *repo_selected_index,
                *repo_loading,
                *repo_filter_channel,
                state,
            );
        }
        ActiveModal::UpdateProgress {
            title,
            progress_pct,
            status_msg,
            downloaded_bytes,
            total_bytes,
            is_done,
            error,
        } => {
            draw_update_modal(
                f,
                size,
                title,
                *progress_pct,
                status_msg,
                *downloaded_bytes,
                *total_bytes,
                *is_done,
                error.as_deref(),
                state,
            );
        }
        ActiveModal::Config {
            app_slug,
            source_type_idx,
            github_repo,
            channel,
            asset_pattern,
            direct_url,
            extra_args,
            selected_field,
        } => {
            draw_config_modal(
                f,
                size,
                app_slug,
                *source_type_idx,
                github_repo,
                *channel,
                asset_pattern,
                direct_url,
                extra_args,
                *selected_field,
                state,
            );
        }
        ActiveModal::ConfirmDelete {
            app_slug: _,
            app_name,
        } => {
            draw_confirm_delete_modal(f, size, app_name, state);
        }
        ActiveModal::None => {}
    }
}

fn draw_header(f: &mut Frame, area: Rect, state: &AppState) {
    let t = &state.theme;
    let title_spans = vec![
        Span::styled(
            " appimgr — AppImage Manager ",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled("v0.1.0", Style::default().fg(t.muted)),
    ];

    let filter_text = if state.is_filtering {
        format!(" [Search: {}_] ", state.filter_query)
    } else if !state.filter_query.is_empty() {
        format!(" [Filter: {}] ", state.filter_query)
    } else {
        "".to_string()
    };

    let right_spans = vec![
        Span::styled(
            filter_text,
            Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" [?] Help ", Style::default().fg(t.magenta)),
        Span::styled(" [q] Quit ", Style::default().fg(t.red)),
    ];

    let header_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.accent));

    let line = Line::from(title_spans);
    let right_line = Line::from(right_spans);

    f.render_widget(header_block, area);

    let inner = area.inner(ratatui::layout::Margin {
        horizontal: 1,
        vertical: 0,
    });
    f.render_widget(Paragraph::new(line).alignment(Alignment::Left), inner);
    f.render_widget(
        Paragraph::new(right_line).alignment(Alignment::Right),
        inner,
    );
}

fn draw_main_content(f: &mut Frame, area: Rect, state: &AppState) {
    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    draw_app_list(f, main_chunks[0], state);
    draw_app_details(f, main_chunks[1], state);
}

fn draw_app_list(f: &mut Frame, area: Rect, state: &AppState) {
    let t = &state.theme;
    let apps = state.filtered_apps();
    let title = format!(" Installed AppImages ({}) ", apps.len());

    let items: Vec<ListItem> = apps
        .iter()
        .enumerate()
        .map(|(i, app)| {
            let is_selected = i == state.selected_index;
            let bullet = if app.update_available {
                Span::styled(
                    " ↑ ",
                    Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled(" ● ", Style::default().fg(t.green))
            };

            let name_span = Span::styled(
                format!("{:<16}", app.name),
                if is_selected {
                    Style::default().fg(t.accent).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(t.foreground)
                },
            );

            let ver_text =
                if app.version.trim().is_empty() || app.version.to_lowercase() == "unknown" {
                    "-".to_string()
                } else if app.version.starts_with('v') || app.version.starts_with('V') {
                    app.version.clone()
                } else if app
                    .version
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
                {
                    format!("v{}", app.version)
                } else {
                    app.version.clone()
                };

            let ver_span =
                Span::styled(format!("{:<10}", ver_text), Style::default().fg(t.dark_fg));

            let status_badge = if app.update_available {
                if let Some(ref lat) = app.latest_version {
                    let lat_str = if lat.starts_with('v') || lat.starts_with('V') {
                        lat.clone()
                    } else if lat
                        .chars()
                        .next()
                        .map(|c| c.is_ascii_digit())
                        .unwrap_or(false)
                    {
                        format!("v{}", lat)
                    } else {
                        lat.clone()
                    };
                    Span::styled(
                        format!(" → {}", lat_str),
                        Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
                    )
                } else {
                    Span::styled(
                        " [Update]",
                        Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
                    )
                }
            } else {
                Span::raw("")
            };

            let line = Line::from(vec![bullet, name_span, ver_span, status_badge]);
            let mut list_item = ListItem::new(line);

            if is_selected {
                list_item = list_item.style(
                    Style::default()
                        .bg(t.selection_bg)
                        .add_modifier(Modifier::BOLD),
                );
            }

            list_item
        })
        .collect();

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.accent));

    let list = List::new(items).block(block);
    f.render_widget(list, area);
}

fn draw_app_details(f: &mut Frame, area: Rect, state: &AppState) {
    let t = &state.theme;
    let selected = state.selected_app();

    let (title, content) = if let Some(app) = selected {
        let size_mb = app.size_bytes as f64 / 1_048_576.0;
        let update_src_str = match &app.update_source {
            UpdateSource::GithubZsync { owner, repo, .. } => {
                format!("GitHub zsync ({}/{})", owner, repo)
            }
            UpdateSource::GithubRelease {
                host, owner, repo, ..
            } => {
                if let Some(h) = host {
                    format!("{} ({}/{})", h, owner, repo)
                } else {
                    format!("GitHub Release ({}/{})", owner, repo)
                }
            }
            UpdateSource::Zsync { url } => format!("Direct zsync ({})", url),
            UpdateSource::Url { url } => format!("Direct URL ({})", url),
            UpdateSource::None => "None (Manual / Static)".to_string(),
        };

        let clean_ver = if app.version.trim().is_empty() || app.version.to_lowercase() == "unknown"
        {
            "latest".to_string()
        } else if app.version.starts_with('v') || app.version.starts_with('V') {
            app.version.clone()
        } else if app
            .version
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
        {
            format!("v{}", app.version)
        } else {
            app.version.clone()
        };

        let (status_style, status_text) = if app.update_available {
            let lat = app.latest_version.as_deref().unwrap_or("Newer");
            let lat_clean = if lat.starts_with('v') || lat.starts_with('V') {
                lat.to_string()
            } else if lat
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
            {
                format!("v{}", lat)
            } else {
                lat.to_string()
            };
            (
                Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
                format!("Update Available (→ {})", lat_clean),
            )
        } else {
            (Style::default().fg(t.green), "✔ Up to date".to_string())
        };

        let lines = vec![
            Line::from(vec![
                Span::styled(
                    "Name:           ",
                    Style::default().fg(t.cyan).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    &app.name,
                    Style::default()
                        .fg(t.bright_fg)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("Version:        ", Style::default().fg(t.cyan)),
                Span::styled(clean_ver, Style::default().fg(t.foreground)),
            ]),
            Line::from(vec![
                Span::styled("Status:         ", Style::default().fg(t.cyan)),
                Span::styled(status_text, status_style),
            ]),
            Line::from(vec![
                Span::styled("Size:           ", Style::default().fg(t.cyan)),
                Span::styled(
                    format!("{:.1} MB", size_mb),
                    Style::default().fg(t.foreground),
                ),
            ]),
            Line::from(vec![
                Span::styled("Update Source:  ", Style::default().fg(t.cyan)),
                Span::styled(update_src_str, Style::default().fg(t.yellow)),
            ]),
            Line::from(vec![
                Span::styled("AppImage:       ", Style::default().fg(t.cyan)),
                Span::styled(
                    app.appimage_path.to_string_lossy(),
                    Style::default().fg(t.dark_fg),
                ),
            ]),
            Line::from(vec![
                Span::styled("Binary Wrapper: ", Style::default().fg(t.cyan)),
                Span::styled(
                    app.wrapper_path.to_string_lossy(),
                    Style::default().fg(t.dark_fg),
                ),
            ]),
            Line::from(vec![
                Span::styled("Desktop Entry:  ", Style::default().fg(t.cyan)),
                Span::styled(
                    app.desktop_path.to_string_lossy(),
                    Style::default().fg(t.dark_fg),
                ),
            ]),
            Line::from(vec![
                Span::styled("Categories:     ", Style::default().fg(t.cyan)),
                Span::styled(app.categories.join(", "), Style::default().fg(t.foreground)),
            ]),
            Line::from(vec![
                Span::styled("Launch Flags:   ", Style::default().fg(t.cyan)),
                Span::styled(
                    if app.exec_args.is_empty() {
                        "(none)".to_string()
                    } else {
                        app.exec_args.join(" ")
                    },
                    if app.exec_args.is_empty() {
                        Style::default().fg(t.dark_fg)
                    } else {
                        Style::default().fg(t.magenta)
                    },
                ),
            ]),
            Line::from(""),
            Line::from(vec![Span::styled(
                "─ Quick Actions ─────────────────────────",
                Style::default().fg(t.muted),
            )]),
            Line::from(vec![
                Span::styled(
                    " [Enter] ",
                    Style::default().fg(t.green).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Run Application       ", Style::default().fg(t.foreground)),
                Span::styled(
                    " [u] ",
                    Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Check / Update App", Style::default().fg(t.foreground)),
            ]),
            Line::from(vec![
                Span::styled(
                    " [c]     ",
                    Style::default().fg(t.cyan).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Config & Source       ", Style::default().fg(t.foreground)),
                Span::styled(
                    " [d] ",
                    Style::default().fg(t.magenta).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Rollback (.bak)", Style::default().fg(t.foreground)),
            ]),
            Line::from(vec![
                Span::styled(
                    " [x]     ",
                    Style::default().fg(t.red).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Uninstall             ", Style::default().fg(t.foreground)),
                Span::styled(
                    " [r] ",
                    Style::default().fg(t.blue).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Reload State", Style::default().fg(t.foreground)),
            ]),
        ];

        (format!(" App Details: {} ", app.name), lines)
    } else {
        (
            " App Details ".to_string(),
            vec![
                Line::from("No AppImage selected or installed."),
                Line::from("Press [a] to integrate a new AppImage!"),
            ],
        )
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.accent));

    let paragraph = Paragraph::new(content)
        .block(block)
        .wrap(Wrap { trim: true });
    f.render_widget(paragraph, area);
}

fn draw_activity_log(f: &mut Frame, area: Rect, state: &AppState) {
    let t = &state.theme;
    let block = Block::default()
        .title(" Activity Log ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.muted));

    let log_lines: Vec<Line> = state
        .logs
        .iter()
        .rev()
        .take(2)
        .map(|(msg, _)| {
            Line::from(vec![
                Span::styled("» ", Style::default().fg(t.accent)),
                Span::styled(msg, Style::default().fg(t.foreground)),
            ])
        })
        .collect();

    let p = Paragraph::new(log_lines).block(block);
    f.render_widget(p, area);
}

fn draw_footer(f: &mut Frame, area: Rect, state: &AppState) {
    let t = &state.theme;
    let text = Line::from(vec![
        Span::styled(" [j/k] ", Style::default().fg(t.cyan)),
        Span::styled("Navigate  • ", Style::default().fg(t.dark_fg)),
        Span::styled(" [a] ", Style::default().fg(t.green)),
        Span::styled("Add New  • ", Style::default().fg(t.dark_fg)),
        Span::styled(" [U] ", Style::default().fg(t.yellow)),
        Span::styled("Update All  • ", Style::default().fg(t.dark_fg)),
        Span::styled(" [/] ", Style::default().fg(t.magenta)),
        Span::styled("Filter  • ", Style::default().fg(t.dark_fg)),
        Span::styled(" [q] ", Style::default().fg(t.red)),
        Span::styled("Quit", Style::default().fg(t.dark_fg)),
    ]);

    let p = Paragraph::new(text).alignment(Alignment::Center);
    f.render_widget(p, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn draw_help_modal(f: &mut Frame, area: Rect, state: &AppState) {
    let t = &state.theme;
    let modal_area = centered_rect(65, 60, area);
    f.render_widget(Clear, modal_area);

    let block = Block::default()
        .title(" Keybindings & Shortcuts ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.accent));

    let content = vec![
        Line::from(vec![Span::styled(
            "Navigation & Selection:",
            Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
        )]),
        Line::from("  j / ↓       Move selection down"),
        Line::from("  k / ↑       Move selection up"),
        Line::from("  /           Fuzzy search filter"),
        Line::from("  Enter       Launch selected AppImage"),
        Line::from(""),
        Line::from(vec![Span::styled(
            "Management & Operations:",
            Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
        )]),
        Line::from("  a           Add / Integrate new AppImage (auto-scanner)"),
        Line::from("  u           Check & update selected application"),
        Line::from("  U           Check & update all outdated applications"),
        Line::from("  c           Configure update stream & launch flags"),
        Line::from("  d           Rollback to previous version (.bak)"),
        Line::from("  x           Uninstall and clean desktop/binary links"),
        Line::from("  r           Reload registry database & theme"),
        Line::from("  Esc / q     Close dialog or quit"),
    ];

    let p = Paragraph::new(content)
        .block(block)
        .wrap(Wrap { trim: true });
    f.render_widget(p, modal_area);
}

fn draw_install_modal(
    f: &mut Frame,
    area: Rect,
    discovered_files: &[crate::engine::scanner::DiscoveredAppImage],
    selected_file_index: usize,
    search_or_manual_path: &str,
    is_manual_mode: bool,
    preview_loading: bool,
    preview_error: Option<&str>,
    preview_data: Option<&crate::models::AppImageMetadata>,
    repository_mode: bool,
    repository_input: &str,
    repo_candidates: &[crate::engine::updater::RepoAppImage],
    repo_selected_index: usize,
    repo_loading: bool,
    repo_filter_channel: crate::models::ReleaseChannel,
    state: &AppState,
) {
    let t = &state.theme;
    let modal_area = centered_rect(88, 82, area);
    f.render_widget(Clear, modal_area);

    let block = Block::default()
        .title(" Add / Integrate AppImage ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.green));

    if let Some(meta) = preview_data {
        // Confirmation / Inspection Preview Screen
        let mut lines = vec![
            Line::from(vec![Span::styled(
                "AppImage Details & Integration Plan",
                Style::default().fg(t.green).add_modifier(Modifier::BOLD),
            )]),
            Line::from(""),
            Line::from(vec![
                Span::styled(
                    "  Application:    ",
                    Style::default().fg(t.cyan).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    &meta.name,
                    Style::default()
                        .fg(t.bright_fg)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("  Version:        ", Style::default().fg(t.cyan)),
                Span::styled(
                    meta.version.as_deref().unwrap_or("1.0.0"),
                    Style::default().fg(t.green),
                ),
            ]),
            Line::from(vec![
                Span::styled("  Identifier:     ", Style::default().fg(t.cyan)),
                Span::styled(&meta.slug, Style::default().fg(t.yellow)),
            ]),
            Line::from(vec![
                Span::styled("  Categories:     ", Style::default().fg(t.cyan)),
                Span::styled(
                    meta.categories.join(", "),
                    Style::default().fg(t.foreground),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("  Target Folder:  ", Style::default().fg(t.cyan)),
                Span::styled(
                    format!("~/Applications/{}/", meta.slug),
                    Style::default().fg(t.dark_fg),
                ),
            ]),
            Line::from(vec![
                Span::styled("  Launcher (bin): ", Style::default().fg(t.cyan)),
                Span::styled(
                    format!("~/.local/bin/{}", meta.slug),
                    Style::default().fg(t.dark_fg),
                ),
            ]),
            Line::from(vec![
                Span::styled("  Desktop Entry:  ", Style::default().fg(t.cyan)),
                Span::styled(
                    format!("~/.local/share/applications/{}.desktop", meta.slug),
                    Style::default().fg(t.dark_fg),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled(
                    " [Enter] ",
                    Style::default().fg(t.green).add_modifier(Modifier::BOLD),
                ),
                Span::styled("Install & Integrate    ", Style::default().fg(t.foreground)),
                Span::styled(" [Esc / Backspace] ", Style::default().fg(t.red)),
                Span::styled("Back", Style::default().fg(t.foreground)),
            ]),
        ];

        if let Some(err) = preview_error {
            lines.insert(
                2,
                Line::from(vec![Span::styled(
                    format!("❌ Error: {}", err),
                    Style::default().fg(t.red),
                )]),
            );
        }

        let p = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
        f.render_widget(p, modal_area);
        return;
    }

    if repository_mode {
        let modal = Block::default()
            .title(" Latest AppImage variants by release channel ")
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(t.green));
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .margin(1)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(5),
                Constraint::Length(2),
            ])
            .split(modal_area);
        f.render_widget(modal, modal_area);
        f.render_widget(
            Paragraph::new(format!(
                "Repository: {}  •  Latest {:?} variants [F2 to change]",
                repository_input, repo_filter_channel
            ))
            .block(
                Block::default()
                    .title(" URL or owner/repo ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(t.yellow)),
            ),
            chunks[0],
        );
        let start = repo_selected_index.saturating_sub(5);
        let items: Vec<ListItem> = repo_candidates
            .iter()
            .enumerate()
            .skip(start)
            .take(10)
            .map(|(i, item)| {
                let line = Line::from(format!(
                    "{} {}  {}  [{}]  {:.1} MiB",
                    match item.compatible_architecture {
                        Some(true) => "✓",
                        Some(false) => "!",
                        None => "?",
                    },
                    item.tag,
                    item.name,
                    item.architecture_hint,
                    item.size as f64 / 1_048_576.0
                ));
                let row = ListItem::new(line);
                if i == repo_selected_index {
                    row.style(
                        Style::default()
                            .bg(t.selection_bg)
                            .fg(t.accent)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    row
                }
            })
            .collect();
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Releases / AppImage assets "),
            ),
            chunks[1],
        );
        let fallback_notice = repo_candidates
            .iter()
            .find_map(|candidate| candidate.fallback_notice.as_deref());
        let footer = if repo_loading {
            "⏳ Querying / downloading repository asset…".to_string()
        } else if let Some(err) = preview_error {
            err.to_string()
        } else if let Some(notice) = fallback_notice {
            format!("⚠ {notice}  •  [j/k] Select  •  [F2] Channel  •  [Enter] Download")
        } else if repo_candidates.is_empty() {
            "[Enter] Search latest variants  •  [F2] Channel  •  [Esc] Back".to_string()
        } else {
            "[j/k] Select asset  •  [F2] Channel  •  [Enter] Download & inspect  •  [Esc] Back"
                .to_string()
        };
        f.render_widget(
            Paragraph::new(footer).alignment(Alignment::Center),
            chunks[2],
        );
        return;
    }

    // Main Selection Screen: Discovered List + Manual Input
    let inner_chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(2), // Subtitle
            Constraint::Min(6),    // Discovered files list
            Constraint::Length(3), // Search / Manual path input
            Constraint::Length(1), // Footer shortcuts
        ])
        .split(modal_area);

    f.render_widget(block, modal_area);

    // Subtitle
    let subtitle = Line::from(vec![Span::styled(
        format!(
            "Auto-detected {} AppImage(s) on your system:",
            discovered_files.len()
        ),
        Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
    )]);
    f.render_widget(Paragraph::new(subtitle), inner_chunks[0]);

    // List of Discovered AppImages
    let items: Vec<ListItem> = if discovered_files.is_empty() {
        vec![ListItem::new(Line::from(vec![Span::styled(
            "  No AppImages found in ~/Downloads, ~/Applications, ~/Desktop, /tmp.",
            Style::default().fg(t.muted),
        )]))]
    } else {
        discovered_files
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let is_selected = !is_manual_mode && idx == selected_file_index;
                let size_mb = item.size_bytes as f64 / 1_048_576.0;

                let icon = if item.is_upgrade {
                    Span::styled(
                        "  ▲ ",
                        Style::default().fg(t.yellow).add_modifier(Modifier::BOLD),
                    )
                } else if item.is_installed {
                    Span::styled("  ● ", Style::default().fg(t.green))
                } else {
                    Span::styled(
                        "  ✦ ",
                        Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
                    )
                };

                let name_span = Span::styled(
                    format!("{:<28}", item.filename),
                    if is_selected {
                        Style::default().fg(t.accent).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(t.foreground)
                    },
                );

                let size_span = Span::styled(
                    format!("{:>7.1} MB ", size_mb),
                    Style::default().fg(t.dark_fg),
                );

                let status_style = if item.is_upgrade {
                    Style::default().fg(t.yellow).add_modifier(Modifier::BOLD)
                } else if item.is_installed {
                    Style::default().fg(t.green)
                } else if item.status_label.contains("Latest") {
                    Style::default().fg(t.green).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(t.cyan)
                };

                let status_badge = Span::styled(format!("{} ", item.status_label), status_style);

                let line = Line::from(vec![icon, name_span, size_span, status_badge]);
                let mut li = ListItem::new(line);
                if is_selected {
                    li = li.style(
                        Style::default()
                            .bg(t.selection_bg)
                            .add_modifier(Modifier::BOLD),
                    );
                }
                li
            })
            .collect()
    };

    let list_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if !is_manual_mode {
            Style::default().fg(t.accent)
        } else {
            Style::default().fg(t.muted)
        });

    let list_widget = List::new(items).block(list_block);
    f.render_widget(list_widget, inner_chunks[1]);

    // Manual path / search bar
    let input_title = if is_manual_mode {
        " Manual Path / Search (Active) "
    } else {
        " Manual Path / Search "
    };

    let input_block = Block::default()
        .title(input_title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if is_manual_mode {
            Style::default().fg(t.yellow)
        } else {
            Style::default().fg(t.muted)
        });

    let cursor = if is_manual_mode { "_" } else { "" };
    let input_text = Line::from(vec![Span::styled(
        format!(" > {}{}", search_or_manual_path, cursor),
        Style::default().fg(t.yellow),
    )]);
    f.render_widget(
        Paragraph::new(input_text).block(input_block),
        inner_chunks[2],
    );

    // Footer actions
    let footer = if preview_loading {
        Line::from(vec![Span::styled(
            "⏳ Inspecting ELF and extracting metadata...",
            Style::default().fg(t.yellow),
        )])
    } else if let Some(err) = preview_error {
        Line::from(vec![Span::styled(
            format!("❌ Error: {}", err),
            Style::default().fg(t.red),
        )])
    } else if is_manual_mode {
        Line::from(vec![Span::styled(
            "[Enter] Confirm Path  •  [Tab / Esc] Back to List",
            Style::default().fg(t.dark_fg),
        )])
    } else {
        Line::from(vec![Span::styled(
            "[j/k / ↑/↓] Select  •  [Enter] Inspect & Add  •  [m] Type Path  •  [Esc] Cancel",
            Style::default().fg(t.dark_fg),
        )])
    };
    f.render_widget(
        Paragraph::new(footer).alignment(Alignment::Center),
        inner_chunks[3],
    );
}

fn draw_update_modal(
    f: &mut Frame,
    area: Rect,
    title: &str,
    progress_pct: u16,
    status_msg: &str,
    downloaded_bytes: u64,
    total_bytes: u64,
    is_done: bool,
    error: Option<&str>,
    state: &AppState,
) {
    let t = &state.theme;
    let modal_area = centered_rect(60, 40, area);
    f.render_widget(Clear, modal_area);

    let block = Block::default()
        .title(format!(" {} ", title))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.yellow));

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(2),
            Constraint::Length(3),
            Constraint::Length(2),
            Constraint::Length(1),
        ])
        .split(modal_area);

    f.render_widget(block, modal_area);

    let status_line = if let Some(err) = error {
        Line::from(vec![Span::styled(
            format!("Error: {}", err),
            Style::default().fg(t.red),
        )])
    } else {
        Line::from(vec![Span::styled(
            status_msg,
            Style::default().fg(t.bright_fg),
        )])
    };
    f.render_widget(Paragraph::new(status_line), layout[0]);

    let gauge = Gauge::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(t.muted)),
        )
        .gauge_style(Style::default().fg(t.green).bg(t.selection_bg))
        .percent(progress_pct.min(100));
    f.render_widget(gauge, layout[1]);

    let stats_str = format!(
        "{:.1} MB / {:.1} MB ({})",
        downloaded_bytes as f64 / 1_048_576.0,
        total_bytes as f64 / 1_048_576.0,
        if is_done { "Finished" } else { "In Progress" }
    );
    f.render_widget(
        Paragraph::new(stats_str)
            .style(Style::default().fg(t.foreground))
            .alignment(Alignment::Center),
        layout[2],
    );

    let footer = if is_done || error.is_some() {
        Line::from(vec![Span::styled(
            "Press [Enter] or [Esc] to Close",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        )])
    } else {
        Line::from(vec![Span::styled(
            "Downloading update chunks...",
            Style::default().fg(t.dark_fg),
        )])
    };
    f.render_widget(
        Paragraph::new(footer).alignment(Alignment::Center),
        layout[3],
    );
}

fn draw_config_modal(
    f: &mut Frame,
    area: Rect,
    app_slug: &str,
    source_type_idx: usize,
    github_repo: &str,
    channel: crate::models::ReleaseChannel,
    asset_pattern: &str,
    direct_url: &str,
    extra_args: &str,
    selected_field: usize,
    state: &AppState,
) {
    let t = &state.theme;
    let modal_area = centered_rect(64, 52, area);
    f.render_widget(Clear, modal_area);

    let block = Block::default()
        .title(format!(" Configure: {} ", app_slug))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.accent));

    let source_types = [
        "GitHub Releases API (Auto / Custom)",
        "Direct zsync / HTTP Download URL",
        "Embedded .upd_info (ELF Header)",
        "Manual Updates Only",
    ];

    let current_source_name = source_types.get(source_type_idx).unwrap_or(&"Custom");

    let sel = |field: usize| -> Style {
        if selected_field == field {
            Style::default().fg(t.yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.foreground)
        }
    };

    let mut lines = vec![
        Line::from(vec![Span::styled(
            "─ Update Source ─────────────────────────────────────",
            Style::default().fg(t.muted),
        )]),
        Line::from(vec![
            Span::styled("  Update Mode:        ", sel(0)),
            Span::styled(
                format!("◄ {} ►", current_source_name),
                if selected_field == 0 {
                    Style::default().fg(t.yellow).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(t.accent)
                },
            ),
        ]),
    ];

    let arg_field_idx;

    if source_type_idx == 0 {
        // GitHub / Custom Forge Releases
        lines.push(Line::from(vec![
            Span::styled("  Git Repo / Forge:   ", sel(1)),
            Span::styled(
                if github_repo.is_empty() {
                    "owner/repo or host/owner/repo"
                } else {
                    github_repo
                },
                if github_repo.is_empty() {
                    Style::default().fg(t.dark_fg)
                } else {
                    Style::default().fg(t.yellow)
                },
            ),
            if selected_field == 1 {
                Span::styled("_", Style::default().fg(t.yellow))
            } else {
                Span::raw("")
            },
        ]));

        lines.push(Line::from(vec![
            Span::styled("  Release Channel:    ", sel(2)),
            Span::styled(
                channel.display_name(),
                if selected_field == 2 {
                    Style::default().fg(t.yellow).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(t.cyan)
                },
            ),
        ]));

        lines.push(Line::from(vec![
            Span::styled("  Asset Pattern:      ", sel(3)),
            Span::styled(
                if asset_pattern.is_empty() {
                    "Auto-detect"
                } else {
                    asset_pattern
                },
                if asset_pattern.is_empty() {
                    Style::default().fg(t.dark_fg)
                } else {
                    Style::default().fg(t.yellow)
                },
            ),
            if selected_field == 3 {
                Span::styled("_", Style::default().fg(t.yellow))
            } else {
                Span::raw("")
            },
        ]));

        arg_field_idx = 4;
    } else if source_type_idx == 1 {
        // Direct URL
        lines.push(Line::from(vec![
            Span::styled("  Download URL:       ", sel(1)),
            Span::styled(
                if direct_url.is_empty() {
                    "https://example.com/app.AppImage"
                } else {
                    direct_url
                },
                if direct_url.is_empty() {
                    Style::default().fg(t.dark_fg)
                } else {
                    Style::default().fg(t.yellow)
                },
            ),
            if selected_field == 1 {
                Span::styled("_", Style::default().fg(t.yellow))
            } else {
                Span::raw("")
            },
        ]));

        arg_field_idx = 2;
    } else {
        arg_field_idx = 1;
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![Span::styled(
        "─ Launch Configuration ───────────────────────────────",
        Style::default().fg(t.muted),
    )]));

    lines.push(Line::from(vec![
        Span::styled("  Launch Arguments:   ", sel(arg_field_idx)),
        Span::styled(
            if extra_args.is_empty() {
                "(none)"
            } else {
                extra_args
            },
            if extra_args.is_empty() {
                Style::default().fg(t.dark_fg)
            } else {
                Style::default().fg(t.magenta)
            },
        ),
        if selected_field == arg_field_idx {
            Span::styled("_", Style::default().fg(t.yellow))
        } else {
            Span::raw("")
        },
    ]));

    lines.push(Line::from(""));
    lines.push(Line::from(vec![Span::styled(
        "[Tab / ↓ / ↑] Switch Field  •  [Space / ◄ / ►] Change  •  [Enter] Save  •  [Esc] Cancel",
        Style::default().fg(t.dark_fg),
    )]));

    let p = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    f.render_widget(p, modal_area);
}

fn draw_confirm_delete_modal(f: &mut Frame, area: Rect, app_name: &str, state: &AppState) {
    let t = &state.theme;
    let modal_area = centered_rect(44, 20, area);
    f.render_widget(Clear, modal_area);

    let block = Block::default()
        .title(" Uninstall ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.red));

    let lines = vec![
        Line::from(Span::styled(
            format!("Uninstall '{}'?", app_name),
            Style::default()
                .fg(t.bright_fg)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                " [y / Enter] ",
                Style::default().fg(t.red).add_modifier(Modifier::BOLD),
            ),
            Span::styled("Uninstall    ", Style::default().fg(t.foreground)),
            Span::styled(" [n / Esc] ", Style::default().fg(t.green)),
            Span::styled("Cancel", Style::default().fg(t.foreground)),
        ]),
    ];

    let p = Paragraph::new(lines)
        .block(block)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
    f.render_widget(p, modal_area);
}
