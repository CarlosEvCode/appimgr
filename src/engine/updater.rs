use crate::engine::zsync::ZsyncClient;
use crate::models::{AppEntry, UpdateSource};
use anyhow::{Context, Result, anyhow};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct GithubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    pub name: Option<String>,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub assets: Vec<GithubReleaseAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepoAppImage {
    pub name: String,
    pub tag: String,
    pub release_name: String,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub size: u64,
    pub download_url: String,
    pub architecture_hint: String,
    pub compatible_architecture: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub update_available: bool,
    pub current_version: String,
    pub latest_version: String,
    pub download_url: Option<String>,
    pub zsync_url: Option<String>,
}

pub struct DownloadedAppImage {
    pub path: PathBuf,
    pub directory: tempfile::TempDir,
}

impl DownloadedAppImage {
    pub fn keep(self) -> (PathBuf, PathBuf) {
        let directory = self.directory.keep();
        (self.path, directory)
    }
}

pub struct UpdateEngine;

impl UpdateEngine {
    pub async fn list_repo_appimages(
        repo_input: &str,
        channel: crate::models::ReleaseChannel,
        requested_tag: Option<&str>,
    ) -> Result<Vec<RepoAppImage>> {
        let (host, owner, repo) = Self::parse_git_repo(repo_input).ok_or_else(|| {
            anyhow!("Expected a repository URL or owner/repo, got '{repo_input}'")
        })?;
        let custom = host
            .as_deref()
            .filter(|h| *h != "github.com" && *h != "api.github.com");
        let url = if let Some(host) = custom {
            format!("https://{host}/api/v1/repos/{owner}/{repo}/releases?limit=50")
        } else {
            format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page=50")
        };
        let client = reqwest::Client::builder()
            .user_agent("appimgr/0.1.0")
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let response = client
            .get(&url)
            .header("Accept", "application/vnd.github.v3+json")
            .send()
            .await
            .with_context(|| format!("Failed to query repository releases at {url}"))?;
        if !response.status().is_success() {
            anyhow::bail!(
                "Release API returned status {} for {owner}/{repo}",
                response.status()
            );
        }
        let mut releases = response
            .json::<Vec<GithubRelease>>()
            .await
            .context("Could not parse repository releases")?;
        releases.sort_by(|left, right| right.published_at.cmp(&left.published_at));
        let selected_release_tags = selected_release_tags(&releases, channel, requested_tag);
        let mut catalog = Vec::new();
        for release in releases.into_iter().take(50) {
            if requested_tag.is_some_and(|tag| release.tag_name != tag) {
                continue;
            }
            if !matches_channel(&release, channel) {
                continue;
            }
            let Some((_, fallback_notice)) = selected_release_tags
                .iter()
                .find(|(tag, _)| tag == &release.tag_name)
            else {
                continue;
            };
            let assets: Vec<&GithubReleaseAsset> = release
                .assets
                .iter()
                .filter(|asset| {
                    asset.name.to_ascii_lowercase().ends_with(".appimage")
                        && architecture_compatible(&asset.name)
                })
                .collect();
            if assets.is_empty() {
                continue;
            }
            for asset in assets {
                let lower = asset.name.to_ascii_lowercase();
                let (architecture_hint, compatible_architecture) = architecture_info(&lower);
                catalog.push(RepoAppImage {
                    name: asset.name.clone(),
                    tag: release.tag_name.clone(),
                    release_name: release
                        .name
                        .clone()
                        .unwrap_or_else(|| release.tag_name.clone()),
                    prerelease: release.prerelease,
                    published_at: release.published_at.clone(),
                    size: asset.size,
                    download_url: asset.browser_download_url.clone(),
                    architecture_hint: architecture_hint.to_string(),
                    compatible_architecture,
                    fallback_notice: fallback_notice.clone(),
                });
            }
        }
        if catalog.is_empty() {
            let tags = selected_release_tags
                .iter()
                .map(|(tag, _)| tag.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if tags.is_empty() {
                anyhow::bail!("No matching releases found for {owner}/{repo}");
            }
            anyhow::bail!(
                "Latest matching release(s) {tags} of {owner}/{repo} have no AppImage assets compatible with this system"
            );
        }
        Ok(latest_release_variants(catalog, channel, requested_tag))
    }

    pub async fn download_repo_appimage(candidate: &RepoAppImage) -> Result<DownloadedAppImage> {
        if !candidate.name.to_ascii_lowercase().ends_with(".appimage")
            || candidate.name.contains('/')
            || candidate.name.contains('\\')
        {
            anyhow::bail!("Unsafe AppImage asset name");
        }
        const MAX_SIZE: u64 = 4 * 1024 * 1024 * 1024;
        if candidate.size > MAX_SIZE {
            anyhow::bail!("Asset is larger than the 4 GiB safety limit");
        }
        let asset_url = url::Url::parse(&candidate.download_url)
            .context("Release API returned an invalid asset URL")?;
        if asset_url.scheme() != "https" || asset_url.host_str().is_none() {
            anyhow::bail!("AppImage download URL must use HTTPS");
        }
        let response = reqwest::Client::builder()
            .user_agent("appimgr/0.1.0")
            .timeout(std::time::Duration::from_secs(300))
            .build()?
            .get(&candidate.download_url)
            .send()
            .await
            .context("Failed to download AppImage asset")?;
        if response.url().scheme() != "https" {
            anyhow::bail!("AppImage download redirected away from HTTPS");
        }
        if !response.status().is_success() {
            anyhow::bail!("Asset download returned HTTP {}", response.status());
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_SIZE)
        {
            anyhow::bail!("Asset is larger than the 4 GiB safety limit");
        }
        let directory = tempfile::Builder::new()
            .prefix("appimgr-download-")
            .tempdir()?;
        let path = directory.path().join(&candidate.name);
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        use std::io::Write;
        let mut response = response;
        let mut downloaded = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .context("Failed while downloading AppImage asset")?
        {
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_SIZE {
                anyhow::bail!("Asset is larger than the 4 GiB safety limit");
            }
            file.write_all(&chunk)?;
        }
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        file.sync_all()?;
        Ok(DownloadedAppImage { path, directory })
    }

    pub async fn check_update(entry: &AppEntry) -> Result<UpdateCheckResult> {
        let current_version = entry.version.clone();

        match &entry.update_source {
            UpdateSource::GithubZsync {
                owner,
                repo,
                tag,
                zsync_asset,
            } => {
                let (release, fallback_ver) = Self::fetch_best_github_release(
                    None,
                    owner,
                    repo,
                    Some(tag),
                    Some(zsync_asset),
                    crate::models::ReleaseChannel::Rolling,
                )
                .await?;

                let (best_appimage, best_zsync) =
                    Self::find_best_appimage_asset(&release.assets, Some(zsync_asset), &entry.slug);

                let matched_asset_name = best_zsync
                    .map(|a| a.name.clone())
                    .or_else(|| best_appimage.map(|a| a.name.clone()))
                    .unwrap_or_default();

                let mut latest_version =
                    Self::extract_version_from_release(&release.tag_name, &matched_asset_name);
                if (latest_version.is_empty()
                    || latest_version == "latest"
                    || latest_version == "continuous"
                    || latest_version == "rolling")
                    && fallback_ver.is_some()
                {
                    latest_version = fallback_ver.unwrap();
                }

                let has_download_target = best_zsync.is_some() || best_appimage.is_some();
                let is_newer = Self::is_newer_version(&current_version, &latest_version);

                Ok(UpdateCheckResult {
                    update_available: is_newer && has_download_target,
                    current_version,
                    latest_version,
                    download_url: best_appimage.map(|a| a.browser_download_url.clone()),
                    zsync_url: best_zsync.map(|a| a.browser_download_url.clone()),
                })
            }
            UpdateSource::GithubRelease {
                host,
                owner,
                repo,
                asset_pattern,
                channel,
            } => {
                let (release, fallback_ver) = Self::fetch_best_github_release(
                    host.as_deref(),
                    owner,
                    repo,
                    None,
                    asset_pattern.as_deref(),
                    *channel,
                )
                .await?;

                let (best_appimage, best_zsync) = Self::find_best_appimage_asset(
                    &release.assets,
                    asset_pattern.as_deref(),
                    &entry.slug,
                );

                let matched_asset_name = best_appimage
                    .map(|a| a.name.clone())
                    .or_else(|| best_zsync.map(|a| a.name.clone()))
                    .unwrap_or_default();

                let mut latest_version =
                    Self::extract_version_from_release(&release.tag_name, &matched_asset_name);
                if (latest_version.is_empty()
                    || latest_version == "latest"
                    || latest_version == "continuous"
                    || latest_version == "rolling")
                    && fallback_ver.is_some()
                {
                    latest_version = fallback_ver.unwrap();
                }

                let has_download_target = best_appimage.is_some() || best_zsync.is_some();
                let is_newer = Self::is_newer_version(&current_version, &latest_version);

                Ok(UpdateCheckResult {
                    update_available: is_newer && has_download_target,
                    current_version,
                    latest_version,
                    download_url: best_appimage.map(|a| a.browser_download_url.clone()),
                    zsync_url: best_zsync.map(|a| a.browser_download_url.clone()),
                })
            }
            UpdateSource::Zsync { url } => {
                let client = reqwest::Client::builder()
                    .user_agent("appimgr/0.1.0")
                    .timeout(std::time::Duration::from_secs(10))
                    .build()?;
                let resp = client.get(url).send().await?;
                if resp.status().is_success() {
                    let bytes = resp.bytes().await?;
                    let (header, _) =
                        crate::engine::zsync::ZsyncClient::parse_control_file(&bytes)?;

                    let mut latest_version = Self::normalize_version(&header.filename);
                    if latest_version.is_empty() {
                        if let Some(ref u) = header.url {
                            latest_version = Self::normalize_version(u);
                        }
                    }
                    if latest_version.is_empty() {
                        latest_version = "latest".to_string();
                    }

                    // Resolve target download URL
                    let download_url = if let Some(ref target) = header.url {
                        if target.starts_with("http://") || target.starts_with("https://") {
                            target.clone()
                        } else {
                            let base = url::Url::parse(url)?;
                            base.join(target)?.to_string()
                        }
                    } else if !header.filename.is_empty() {
                        let base = url::Url::parse(url)?;
                        base.join(&header.filename)?.to_string()
                    } else {
                        url.strip_suffix(".zsync").unwrap_or(url).to_string()
                    };

                    let is_newer = if !current_version.is_empty()
                        && current_version.to_lowercase() != "unknown"
                    {
                        Self::is_newer_version(&current_version, &latest_version)
                    } else {
                        true
                    };

                    Ok(UpdateCheckResult {
                        update_available: is_newer,
                        current_version,
                        latest_version,
                        download_url: Some(download_url),
                        zsync_url: Some(url.clone()),
                    })
                } else {
                    Err(anyhow!(
                        "Failed to fetch zsync control file from {}: HTTP {}",
                        url,
                        resp.status()
                    ))
                }
            }
            UpdateSource::Url { url } => {
                let client = reqwest::Client::builder()
                    .user_agent("appimgr/0.1.0")
                    .timeout(std::time::Duration::from_secs(10))
                    .build()?;
                let mut latest_version = "Direct URL".to_string();
                let mut download_url = url.clone();
                let mut is_newer = false;

                if let Ok(resp) = client.head(url).send().await {
                    let final_url = resp.url().to_string();
                    let norm = Self::normalize_version(&final_url);
                    if !norm.is_empty() {
                        latest_version = norm.clone();
                        is_newer = Self::is_newer_version(&current_version, &latest_version);
                    }
                    download_url = final_url;
                }

                Ok(UpdateCheckResult {
                    update_available: is_newer,
                    current_version,
                    latest_version,
                    download_url: Some(download_url),
                    zsync_url: None,
                })
            }
            UpdateSource::None => Ok(UpdateCheckResult {
                update_available: false,
                current_version,
                latest_version: "None".to_string(),
                download_url: None,
                zsync_url: None,
            }),
        }
    }

    pub fn find_best_appimage_asset<'a>(
        assets: &'a [GithubReleaseAsset],
        custom_pattern: Option<&str>,
        slug: &str,
    ) -> (
        Option<&'a GithubReleaseAsset>,
        Option<&'a GithubReleaseAsset>,
    ) {
        let mut matched_appimage = None;
        let mut matched_zsync = None;

        // 1. Try matching with custom pattern if provided (case-insensitive & architecture-flexible)
        if let Some(pat) = custom_pattern {
            let pat_trimmed = pat.trim();
            if !pat_trimmed.is_empty() {
                let arch_flexible = pat_trimmed
                    .replace("x86_64", "@@ARCH@@")
                    .replace("x86-64", "@@ARCH@@")
                    .replace("x64", "@@ARCH@@")
                    .replace("amd64", "@@ARCH@@")
                    .replace('*', ".*")
                    .replace("@@ARCH@@", "(x86_64|x86-64|x64|amd64)");

                let regex_str = format!("(?i){}", arch_flexible);
                if let Ok(re) = Regex::new(&regex_str) {
                    for asset in assets {
                        if re.is_match(&asset.name) {
                            if asset.name.ends_with(".zsync") {
                                matched_zsync = Some(asset);
                            } else if asset.name.ends_with(".AppImage")
                                || asset.name.ends_with(".appimage")
                            {
                                matched_appimage = Some(asset);
                            }
                        }
                    }
                }
            }
        }

        // 2. Fallback: search all assets with scoring (x86_64, x64, non-arm, matching slug)
        if matched_appimage.is_none() {
            let mut candidates: Vec<(&GithubReleaseAsset, usize)> = Vec::new();
            for asset in assets {
                let name = asset.name.to_lowercase();
                if name.ends_with(".zsync") && matched_zsync.is_none() {
                    if name.contains("x86_64")
                        || name.contains("x64")
                        || name.contains(&slug.to_lowercase())
                    {
                        matched_zsync = Some(asset);
                    }
                }
                if name.ends_with(".appimage") {
                    let mut score = 100usize;
                    if name.contains(&slug.to_lowercase()) {
                        score += 500;
                    }
                    if name.contains("x86_64")
                        || name.contains("x86-64")
                        || name.contains("x64")
                        || name.contains("amd64")
                    {
                        score += 300;
                    }
                    if name.contains("arm") || name.contains("aarch64") {
                        score = score.saturating_sub(400);
                    }
                    candidates.push((asset, score));
                }
            }
            candidates.sort_by(|a, b| b.1.cmp(&a.1));
            if let Some((best, _)) = candidates.first() {
                matched_appimage = Some(*best);
            }
        }

        (matched_appimage, matched_zsync)
    }

    pub fn normalize_version(v: &str) -> String {
        let mut v = v.trim().to_string();
        if v.is_empty() {
            return String::new();
        }

        // 1. Check for nightly pattern like nightly-38e110fa4 or citron_nightly-260867bbb
        if let Some(pos) = v.to_lowercase().find("nightly") {
            let sub = &v[pos..];
            let parts: Vec<&str> = sub.split(|c| c == '_' || c == '-').collect();
            if parts.len() >= 2 {
                return format!("{}-{}", parts[0].to_lowercase(), parts[1]);
            }
        }

        // Clean known platform and packaging suffixes
        let platform_tags = [
            "-anylinux-x86_64",
            "-linux-x86_64",
            "-linux-aarch64",
            "-linux-arm64",
            "-linux-amd64",
            "-anylinux",
            "-x86_64",
            "-x86-64",
            "-x64",
            "-amd64",
            "-aarch64",
            "-arm64",
            "-clang-pgo",
            "-gcc-standard",
            "-clang",
            "-gcc",
            "-pgo",
            "-standard",
            "-use-nopgo",
            ".AppImage",
            ".appimage",
            ".zsync",
        ];
        for tag in platform_tags {
            if let Some(idx) = v.to_lowercase().find(tag) {
                v.replace_range(idx..idx + tag.len(), "");
            }
        }

        // 2. Match semver and build tags e.g. 0.1-11580 or 1.20.4 or 0.1-11894-gc66b2694d
        let re = Regex::new(r"(?i)v?([0-9]+\.[0-9]+(\.[0-9]+)*(-[0-9a-zA-Z\._]+)?)").unwrap();
        if let Some(caps) = re.captures(&v) {
            if let Some(m) = caps.get(1) {
                return m
                    .as_str()
                    .trim_start_matches('v')
                    .trim_start_matches('V')
                    .to_string();
            }
        }

        String::new()
    }

    pub fn extract_version_from_release(tag: &str, asset_name: &str) -> String {
        let norm_asset = Self::normalize_version(asset_name);
        let norm_tag = Self::normalize_version(tag);

        if !norm_asset.is_empty() && norm_asset.chars().any(|c| c.is_ascii_digit()) {
            if norm_tag == "nightly-linux" || norm_tag == "nightly-windows" || norm_tag.is_empty() {
                return norm_asset;
            }
        }

        if !norm_tag.is_empty() && norm_tag.chars().any(|c| c.is_ascii_digit()) {
            return norm_tag;
        }

        if !norm_asset.is_empty() && norm_asset.chars().any(|c| c.is_ascii_digit()) {
            return norm_asset;
        }

        tag.trim_start_matches('v').to_string()
    }

    pub fn safe_release_version(tag: &str, asset_name: &str) -> Option<String> {
        let version = Self::extract_version_from_release(tag, asset_name);
        (!version.is_empty()
            && version.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-')
            }))
        .then_some(version)
    }

    pub fn downloaded_app_name(repo_name: &str, asset_name: &str, inspected_name: &str) -> String {
        let asset_stem = asset_name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(asset_name);
        let inspected = inspected_name.trim();
        if !inspected.is_empty()
            && !inspected.eq_ignore_ascii_case(asset_stem)
            && !inspected.to_ascii_lowercase().starts_with("appimgr-")
        {
            return inspected.to_string();
        }

        let words = repo_name
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(|word| {
                let mut chars = word.chars();
                chars
                    .next()
                    .map(|first| {
                        first.to_uppercase().collect::<String>()
                            + &chars.as_str().to_ascii_lowercase()
                    })
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        if words.is_empty() {
            "AppImage".to_string()
        } else {
            words.join(" ")
        }
    }

    pub fn infer_release_channel(tag: &str, prerelease: bool) -> crate::models::ReleaseChannel {
        let tag = tag.to_ascii_lowercase();
        let tokens: Vec<&str> = tag
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|token| !token.is_empty())
            .collect();
        if [
            "latest",
            "continuous",
            "rolling",
            "nightly",
            "master",
            "main",
            "dev",
        ]
        .iter()
        .any(|name| tokens.contains(name))
        {
            crate::models::ReleaseChannel::Rolling
        } else if prerelease
            || ["-rc", "-beta", "-alpha", "-preview"]
                .iter()
                .any(|marker| tag.contains(marker))
            || ["rc", "beta", "alpha", "preview"]
                .iter()
                .any(|name| tokens.contains(name))
        {
            crate::models::ReleaseChannel::PreRelease
        } else {
            crate::models::ReleaseChannel::Stable
        }
    }

    pub fn parse_git_repo(input: &str) -> Option<(Option<String>, String, String)> {
        let clean = input
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .trim_end_matches(".git");

        let parts: Vec<&str> = clean
            .split('/')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() == 2 {
            Some((None, parts[0].to_string(), parts[1].to_string()))
        } else if parts.len() >= 3 {
            let first = parts[0].to_lowercase();
            if first == "github.com" || first == "api.github.com" {
                Some((None, parts[1].to_string(), parts[2].to_string()))
            } else {
                let host = parts[0].to_string();
                let owner = parts[1].to_string();
                let repo = parts[2].to_string();
                Some((Some(host), owner, repo))
            }
        } else {
            None
        }
    }

    pub fn format_git_repo(host: Option<&str>, owner: &str, repo: &str) -> String {
        match host {
            Some(h) if !h.is_empty() && h != "github.com" => format!("{}/{}/{}", h, owner, repo),
            _ => format!("{}/{}", owner, repo),
        }
    }

    pub async fn fetch_best_github_release(
        host: Option<&str>,
        owner: &str,
        repo: &str,
        preferred_tag: Option<&str>,
        asset_pattern: Option<&str>,
        channel: crate::models::ReleaseChannel,
    ) -> Result<(GithubRelease, Option<String>)> {
        let client = reqwest::Client::builder()
            .user_agent("appimgr/0.1.0")
            .build()?;

        let is_custom_forge = host
            .map(|h| !h.is_empty() && h != "github.com" && h != "api.github.com")
            .unwrap_or(false);

        if let Some(tag) = preferred_tag {
            if tag != "latest" && tag != "continuous" && tag != "rolling" {
                let url = if is_custom_forge {
                    format!(
                        "https://{}/api/v1/repos/{}/{}/releases/tags/{}",
                        host.unwrap(),
                        owner,
                        repo,
                        tag
                    )
                } else {
                    format!(
                        "https://api.github.com/repos/{}/{}/releases/tags/{}",
                        owner, repo, tag
                    )
                };
                if let Ok(resp) = client
                    .get(&url)
                    .header("Accept", "application/vnd.github.v3+json")
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(release) = resp.json::<GithubRelease>().await {
                            return Ok((release, None));
                        }
                    }
                }
            }
        }

        let list_url = if is_custom_forge {
            format!(
                "https://{}/api/v1/repos/{}/{}/releases",
                host.unwrap(),
                owner,
                repo
            )
        } else {
            format!("https://api.github.com/repos/{}/{}/releases", owner, repo)
        };
        let resp = client
            .get(&list_url)
            .header("Accept", "application/vnd.github.v3+json")
            .send()
            .await
            .with_context(|| format!("Failed to query API at {}", list_url))?;

        if !resp.status().is_success() {
            return Err(anyhow!(
                "Release API returned status {}: {}",
                resp.status(),
                list_url
            ));
        }

        let releases = resp
            .json::<Vec<GithubRelease>>()
            .await
            .with_context(|| "Failed to parse GitHub releases list JSON")?;

        if releases.is_empty() {
            return Err(anyhow!("No releases found for {}/{}", owner, repo));
        }

        let filtered_releases: Vec<&GithubRelease> = match channel {
            crate::models::ReleaseChannel::Stable => {
                let stable: Vec<&GithubRelease> = releases
                    .iter()
                    .filter(|r| {
                        if r.prerelease {
                            return false;
                        }
                        let t = r.tag_name.to_lowercase();
                        if t == "latest"
                            || t == "continuous"
                            || t == "preview"
                            || t == "rolling"
                            || t == "nightly"
                            || t == "master"
                            || t == "dev"
                        {
                            return false;
                        }
                        if t.contains("-rc")
                            || t.contains("-beta")
                            || t.contains("-alpha")
                            || t.contains("-preview")
                            || t.contains("-nightly")
                        {
                            return false;
                        }
                        let norm = Self::normalize_version(&r.tag_name);
                        !norm.is_empty() && norm.chars().any(|c| c.is_ascii_digit())
                    })
                    .collect();

                if stable.is_empty() {
                    releases.iter().collect()
                } else {
                    stable
                }
            }
            crate::models::ReleaseChannel::PreRelease => {
                let prereleases: Vec<&GithubRelease> = releases
                    .iter()
                    .filter(|r| {
                        if r.prerelease {
                            return true;
                        }
                        let t = r.tag_name.to_lowercase();
                        t.contains("-rc")
                            || t.contains("-beta")
                            || t.contains("-alpha")
                            || t.contains("-preview")
                            || t.contains("v2.")
                    })
                    .collect();

                if prereleases.is_empty() {
                    releases.iter().collect()
                } else {
                    prereleases
                }
            }
            crate::models::ReleaseChannel::Rolling => {
                let rolling: Vec<&GithubRelease> = releases
                    .iter()
                    .filter(|r| {
                        let t = r.tag_name.to_lowercase();
                        t == "latest"
                            || t == "continuous"
                            || t == "rolling"
                            || t == "nightly"
                            || t == "master"
                            || t.contains("rolling")
                            || t.contains("nightly")
                    })
                    .collect();

                if rolling.is_empty() {
                    releases.iter().collect()
                } else {
                    rolling
                }
            }
            crate::models::ReleaseChannel::Any => releases.iter().collect(),
        };

        let mut matched_release: Option<GithubRelease> = None;

        for release in &filtered_releases {
            let has_matching_asset = release.assets.iter().any(|asset| {
                if let Some(pattern) = asset_pattern {
                    let pat_trimmed = pattern.trim();
                    if !pat_trimmed.is_empty() {
                        let arch_flexible = pat_trimmed
                            .replace("x86_64", "@@ARCH@@")
                            .replace("x86-64", "@@ARCH@@")
                            .replace("x64", "@@ARCH@@")
                            .replace("amd64", "@@ARCH@@")
                            .replace('*', ".*")
                            .replace("@@ARCH@@", "(x86_64|x86-64|x64|amd64)");

                        let regex_str = format!("(?i){}", arch_flexible);
                        if let Ok(re) = Regex::new(&regex_str) {
                            if re.is_match(&asset.name) {
                                return true;
                            }
                        }
                    }
                }
                let name = asset.name.to_lowercase();
                name.ends_with(".appimage") || name.ends_with(".zsync")
            });

            if has_matching_asset {
                matched_release = Some((*release).clone());
                break;
            }
        }

        let release = matched_release.unwrap_or_else(|| (*filtered_releases[0]).clone());

        // Discover fallback version if release tag is generic (latest, rolling, continuous)
        let mut fallback_version = None;
        let norm_tag = Self::normalize_version(&release.tag_name);
        if norm_tag.is_empty()
            || release.tag_name == "latest"
            || release.tag_name == "continuous"
            || release.tag_name == "rolling"
            || release.tag_name == "preview"
            || release.tag_name == "nightly"
        {
            if channel == crate::models::ReleaseChannel::Rolling
                || channel == crate::models::ReleaseChannel::Any
            {
                if let Some(ref pub_at) = release.published_at {
                    if pub_at.len() >= 10 {
                        let date_str = pub_at[0..10].replace('-', ".");
                        fallback_version = Some(format!("rolling-{}", date_str));
                    }
                }
            }

            if fallback_version.is_none() {
                // Check other releases in repo for the most recent versioned release tag
                for r in &releases {
                    let v = Self::normalize_version(&r.tag_name);
                    if !v.is_empty()
                        && v != "latest"
                        && v != "continuous"
                        && v != "rolling"
                        && v != "preview"
                        && v != "nightly"
                        && v.chars().any(|c| c.is_ascii_digit())
                    {
                        fallback_version = Some(v);
                        break;
                    }
                    if let Some(ref rname) = r.name {
                        let vn = Self::normalize_version(rname);
                        if !vn.is_empty() && vn.chars().any(|c| c.is_ascii_digit()) {
                            fallback_version = Some(vn);
                            break;
                        }
                    }
                }
            }
        }

        Ok((release, fallback_version))
    }

    pub fn is_newer_version(current: &str, latest: &str) -> bool {
        let cur_norm = Self::normalize_version(current);
        let lat_norm = Self::normalize_version(latest);

        if cur_norm.is_empty() || lat_norm.is_empty() {
            return false;
        }

        if cur_norm.eq_ignore_ascii_case(&lat_norm) {
            return false;
        }

        let cur_semver_str = Self::expand_to_semver(&cur_norm);
        let lat_semver_str = Self::expand_to_semver(&lat_norm);

        if let (Ok(cur_v), Ok(lat_v)) = (
            semver::Version::parse(&cur_semver_str),
            semver::Version::parse(&lat_semver_str),
        ) {
            return lat_v > cur_v;
        }

        let cur_parts = Self::version_segments(&cur_norm);
        let lat_parts = Self::version_segments(&lat_norm);

        for (c, l) in cur_parts.iter().zip(lat_parts.iter()) {
            if c != l {
                if let (Ok(c_num), Ok(l_num)) = (c.parse::<u64>(), l.parse::<u64>()) {
                    return l_num > c_num;
                }
                return l > c;
            }
        }

        lat_parts.len() > cur_parts.len()
    }

    fn expand_to_semver(v: &str) -> String {
        let parts: Vec<&str> = v.splitn(2, '-').collect();
        let dots: Vec<&str> = parts[0].split('.').collect();
        if dots.len() == 2 {
            let base = format!("{}.{}.0", dots[0], dots[1]);
            if parts.len() == 2 {
                format!("{}-{}", base, parts[1])
            } else {
                base
            }
        } else {
            v.to_string()
        }
    }

    fn version_segments(v: &str) -> Vec<String> {
        v.split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect()
    }

    pub async fn perform_update<F>(
        app: &mut AppEntry,
        check: &UpdateCheckResult,
        mut progress_cb: F,
    ) -> Result<PathBuf>
    where
        F: FnMut(u64, u64, &str),
    {
        let app_dir = app
            .appimage_path
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        if check.latest_version.is_empty()
            || !check.latest_version.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-')
            })
        {
            return Err(anyhow!(
                "Refusing unsafe update version '{}'",
                check.latest_version
            ));
        }
        let new_filename = format!("{}-{}.AppImage", app.slug, check.latest_version);
        let new_appimage_path = app_dir.join(&new_filename);

        if let Some(ref zsync_url) = check.zsync_url {
            let existing_file = if app.appimage_path.exists() {
                Some(app.appimage_path.as_path())
            } else {
                None
            };
            ZsyncClient::delta_update(
                zsync_url,
                existing_file,
                &new_appimage_path,
                &mut progress_cb,
            )
            .await?;
        } else if let Some(ref direct_url) = check.download_url {
            let client = reqwest::Client::builder()
                .user_agent("appimgr/0.1.0")
                .build()?;
            ZsyncClient::full_download(
                &client,
                direct_url,
                &new_appimage_path,
                0,
                &mut progress_cb,
            )
            .await?;
        } else {
            return Err(anyhow!("No valid download URL available for update"));
        }

        // A successful HTTP response can still be a login/error HTML page. Do not
        // replace a working application until the downloaded file is an ELF AppImage.
        let inspection =
            crate::engine::inspector::AppImageInspector::inspect_file(&new_appimage_path)?;
        if inspection.appimage_type == crate::models::AppImageType::Unknown {
            let _ = fs::remove_file(&new_appimage_path);
            return Err(anyhow!(
                "Downloaded update is not an ELF AppImage; existing version was kept"
            ));
        }

        // ELF magic alone is not enough: a partially reconstructed AppImage
        // still looks like an ELF but can contain an unreadable SquashFS.
        if let Err(error) =
            crate::engine::extractor::AppImageExtractor::extract_metadata(&new_appimage_path)
        {
            let _ = fs::remove_file(&new_appimage_path);
            return Err(anyhow!(
                "Downloaded update has an invalid AppImage filesystem; existing version was kept ({error})"
            ));
        }

        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&new_appimage_path) {
            let mut perm = meta.permissions();
            perm.set_mode(0o755);
            fs::set_permissions(&new_appimage_path, perm).ok();
        }

        if app.appimage_path.exists() && app.appimage_path != new_appimage_path {
            let bak_path = app_dir.join(format!(
                "{}.bak",
                app.appimage_path.file_name().unwrap().to_string_lossy()
            ));
            fs::rename(&app.appimage_path, &bak_path).ok();
            app.backup_path = Some(bak_path);
        }

        let symlink_path = app_dir.join("current");
        let _ = fs::remove_file(&symlink_path);
        symlink(&new_filename, &symlink_path)
            .with_context(|| format!("Failed to create symlink at {:?}", symlink_path))?;

        app.version = check.latest_version.clone();
        app.appimage_path = new_appimage_path.clone();
        app.update_available = false;
        app.updated_at = chrono::Utc::now();
        if let Ok(meta) = fs::metadata(&new_appimage_path) {
            app.size_bytes = meta.len();
        }

        // Regenerate wrapper script to ensure latest integration-blocking flags are active
        let _ = crate::engine::wrapper::WrapperGenerator::generate(app, &app.wrapper_path);

        // Clean any stray desktop entries and ensure primary desktop file is updated
        let desktop_dir = app.desktop_path.parent().unwrap_or(Path::new("."));
        crate::engine::desktop::DesktopIntegrator::clean_stray_desktop_entries(
            desktop_dir,
            &app.slug,
            &app_dir,
            &app.wrapper_path,
            Some(&app.desktop_path),
        );
        let _ = crate::engine::desktop::DesktopIntegrator::generate_desktop_entry(
            app,
            &app.desktop_path,
        );

        progress_cb(100, 100, "Update successfully applied!");
        Ok(new_appimage_path)
    }
}

fn matches_channel(release: &GithubRelease, channel: crate::models::ReleaseChannel) -> bool {
    match channel {
        crate::models::ReleaseChannel::Any => true,
        requested => {
            UpdateEngine::infer_release_channel(&release.tag_name, release.prerelease) == requested
        }
    }
}

fn architecture_info(filename: &str) -> (&'static str, Option<bool>) {
    if filename.contains("aarch64") || filename.contains("arm64") {
        ("aarch64", Some(cfg!(target_arch = "aarch64")))
    } else if filename.contains("armv7") {
        ("armv7", Some(cfg!(target_arch = "arm")))
    } else if filename.contains("x86_64")
        || filename.contains("x86-64")
        || filename.contains("amd64")
        || filename.contains("x64")
    {
        ("x86_64", Some(cfg!(target_arch = "x86_64")))
    } else {
        ("unspecified", None)
    }
}

fn architecture_compatible(filename: &str) -> bool {
    architecture_info(&filename.to_ascii_lowercase()).1 != Some(false)
}

fn selected_release_tags(
    releases: &[GithubRelease],
    channel: crate::models::ReleaseChannel,
    requested_tag: Option<&str>,
) -> Vec<(String, Option<String>)> {
    if let Some(tag) = requested_tag {
        return releases
            .iter()
            .find(|release| release.tag_name == tag)
            .map(|release| vec![(release.tag_name.clone(), None)])
            .unwrap_or_default();
    }

    let mut latest_by_channel: Vec<(crate::models::ReleaseChannel, &GithubRelease)> = Vec::new();
    for release in releases.iter().take(50) {
        let release_channel =
            UpdateEngine::infer_release_channel(&release.tag_name, release.prerelease);
        if channel != crate::models::ReleaseChannel::Any && release_channel != channel {
            continue;
        }
        if !latest_by_channel
            .iter()
            .any(|(selected_channel, _)| *selected_channel == release_channel)
        {
            latest_by_channel.push((release_channel, release));
        }
    }

    let has_compatible_appimage = |release: &GithubRelease| {
        release.assets.iter().any(|asset| {
            asset.name.to_ascii_lowercase().ends_with(".appimage")
                && architecture_compatible(&asset.name)
        })
    };
    let mut selected = Vec::new();
    for (release_channel, latest) in latest_by_channel {
        if has_compatible_appimage(latest) {
            selected.push((latest.tag_name.clone(), None));
            continue;
        }

        let fallback = releases.iter().take(50).find(|release| {
            UpdateEngine::infer_release_channel(&release.tag_name, release.prerelease)
                == release_channel
                && release.tag_name != latest.tag_name
                && has_compatible_appimage(release)
        });
        if let Some(fallback) = fallback {
            let channel_name = match release_channel {
                crate::models::ReleaseChannel::Stable => "stable",
                crate::models::ReleaseChannel::PreRelease => "prerelease",
                crate::models::ReleaseChannel::Rolling => "rolling/nightly",
                crate::models::ReleaseChannel::Any => "release",
            };
            selected.push((
                fallback.tag_name.clone(),
                Some(format!(
                    "Latest {channel_name} release {} has no compatible AppImage; showing {} instead.",
                    latest.tag_name, fallback.tag_name
                )),
            ));
        } else {
            selected.push((latest.tag_name.clone(), None));
        }
    }
    selected
}

fn latest_release_variants(
    mut candidates: Vec<RepoAppImage>,
    channel: crate::models::ReleaseChannel,
    requested_tag: Option<&str>,
) -> Vec<RepoAppImage> {
    candidates.sort_by(|left, right| right.published_at.cmp(&left.published_at));
    if let Some(tag) = requested_tag {
        return candidates
            .into_iter()
            .filter(|candidate| candidate.tag == tag)
            .collect();
    }

    let mut selected_releases: Vec<(crate::models::ReleaseChannel, String)> = Vec::new();
    candidates
        .into_iter()
        .filter(|candidate| {
            let candidate_channel =
                UpdateEngine::infer_release_channel(&candidate.tag, candidate.prerelease);
            if channel != crate::models::ReleaseChannel::Any && candidate_channel != channel {
                return false;
            }
            if let Some((_, selected_tag)) = selected_releases
                .iter()
                .find(|(selected_channel, _)| *selected_channel == candidate_channel)
            {
                selected_tag == &candidate.tag
            } else {
                selected_releases.push((candidate_channel, candidate.tag.clone()));
                true
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(tag: &str, name: &str, date: &str, prerelease: bool) -> RepoAppImage {
        RepoAppImage {
            name: name.to_string(),
            tag: tag.to_string(),
            release_name: tag.to_string(),
            prerelease,
            published_at: Some(date.to_string()),
            size: 100,
            download_url: format!("https://example.test/{name}"),
            architecture_hint: "x86_64".to_string(),
            compatible_architecture: Some(true),
            fallback_notice: None,
        }
    }

    #[test]
    fn catalog_keeps_only_latest_release_per_channel_and_all_its_assets() {
        let candidates = vec![
            candidate("v0.8.0", "stable-old.AppImage", "2026-01-01", false),
            candidate("v0.9.0", "stable-x86_64.AppImage", "2026-02-01", false),
            candidate(
                "v0.9.0",
                "stable-portable-x86_64.AppImage",
                "2026-02-01",
                false,
            ),
            candidate("v0.9.0-rc1", "preview.AppImage", "2026-02-02", false),
            candidate(
                "v0.9.0-nightly.2",
                "nightly-x86_64.AppImage",
                "2026-02-04",
                true,
            ),
            candidate(
                "v0.9.0-nightly.2",
                "nightly-portable-x86_64.AppImage",
                "2026-02-04",
                true,
            ),
            candidate(
                "v0.9.0-nightly.1",
                "nightly-old.AppImage",
                "2026-02-03",
                true,
            ),
        ];

        let latest =
            latest_release_variants(candidates.clone(), crate::models::ReleaseChannel::Any, None);
        assert_eq!(latest.len(), 5);
        assert!(!latest.iter().any(|item| item.tag == "v0.8.0"));
        assert!(!latest.iter().any(|item| item.tag == "v0.9.0-nightly.1"));
        assert_eq!(
            latest
                .iter()
                .filter(|item| item.tag == "v0.9.0-nightly.2")
                .count(),
            2
        );

        let rolling = latest_release_variants(
            candidates.clone(),
            crate::models::ReleaseChannel::Rolling,
            None,
        );
        assert_eq!(rolling.len(), 2);
        let historical = latest_release_variants(
            candidates,
            crate::models::ReleaseChannel::Any,
            Some("v0.8.0"),
        );
        assert_eq!(historical.len(), 1);
    }

    #[test]
    fn latest_release_is_selected_before_checking_for_appimage_assets() {
        let mut releases = vec![
            GithubRelease {
                tag_name: "v0.10.0".into(),
                name: None,
                prerelease: false,
                published_at: Some("2026-12-15".into()),
                assets: vec![],
            },
            GithubRelease {
                tag_name: "v0.9.0".into(),
                name: None,
                prerelease: false,
                published_at: Some("2026-12-14".into()),
                assets: vec![GithubReleaseAsset {
                    name: "rusty-teams-0.9.0-linux-x86_64.AppImage".into(),
                    browser_download_url: "https://example.test/app.AppImage".into(),
                    size: 100,
                }],
            },
            GithubRelease {
                tag_name: "v0.10.0-nightly.20261214".into(),
                name: None,
                prerelease: true,
                published_at: Some("2026-12-14".into()),
                assets: vec![GithubReleaseAsset {
                    name: "rusty-teams-nightly-x86_64.AppImage".into(),
                    browser_download_url: "https://example.test/nightly.AppImage".into(),
                    size: 100,
                }],
            },
        ];
        let selected = selected_release_tags(&releases, crate::models::ReleaseChannel::Any, None);
        assert!(selected.iter().any(|(tag, notice)| {
            tag == "v0.9.0"
                && notice
                    .as_deref()
                    .is_some_and(|notice| notice.contains("v0.10.0"))
        }));
        assert!(
            selected
                .iter()
                .any(|(tag, _)| tag == "v0.10.0-nightly.20261214")
        );
        assert!(!selected.iter().any(|(tag, _)| tag == "v0.10.0"));

        releases[0].assets.push(GithubReleaseAsset {
            name: "rusty-teams-0.10.0-linux-x86_64.AppImage".into(),
            browser_download_url: "https://example.test/stable.AppImage".into(),
            size: 100,
        });
        let selected = selected_release_tags(&releases, crate::models::ReleaseChannel::Any, None);
        assert!(
            selected
                .iter()
                .any(|(tag, notice)| tag == "v0.10.0" && notice.is_none())
        );
        assert!(!selected.iter().any(|(tag, _)| tag == "v0.9.0"));
    }

    #[test]
    fn architecture_filter_excludes_known_foreign_builds_but_keeps_generic_assets() {
        #[cfg(target_arch = "x86_64")]
        {
            assert!(architecture_compatible("app-linux-x86_64.AppImage"));
            assert!(!architecture_compatible("app-linux-aarch64.AppImage"));
            assert!(architecture_compatible("app.AppImage"));
        }
    }

    #[test]
    fn repository_fallback_name_does_not_use_temporary_or_asset_filename() {
        assert_eq!(
            UpdateEngine::downloaded_app_name(
                "rusty-teams",
                "rusty-teams-0.10.0-linux-x86_64.AppImage",
                "rusty-teams-0.10.0-linux-x86_64"
            ),
            "Rusty Teams"
        );
        assert_eq!(
            UpdateEngine::downloaded_app_name("rusty-teams", "app.AppImage", "Rusty Teams"),
            "Rusty Teams"
        );
    }

    #[test]
    fn release_channels_filter_stable_preview_and_rolling() {
        let make_release = |tag: &str, prerelease| GithubRelease {
            tag_name: tag.to_string(),
            name: None,
            prerelease,
            published_at: None,
            assets: Vec::new(),
        };
        let stable = make_release("v1.2.3", false);
        let beta = make_release("v1.3.0-beta.1", false);
        let nightly = make_release("nightly-linux", false);
        let flagged_preview = make_release("build-42", true);

        assert!(matches_channel(
            &stable,
            crate::models::ReleaseChannel::Stable
        ));
        assert!(!matches_channel(
            &beta,
            crate::models::ReleaseChannel::Stable
        ));
        assert!(matches_channel(
            &beta,
            crate::models::ReleaseChannel::PreRelease
        ));
        assert!(matches_channel(
            &nightly,
            crate::models::ReleaseChannel::Rolling
        ));
        assert!(matches_channel(
            &flagged_preview,
            crate::models::ReleaseChannel::PreRelease
        ));
        assert!(!matches_channel(
            &make_release("device-v1", false),
            crate::models::ReleaseChannel::Rolling
        ));
    }

    #[test]
    fn safe_release_version_uses_tag_or_asset_and_rejects_paths() {
        assert_eq!(
            UpdateEngine::safe_release_version("v1.2.3", "app.AppImage"),
            Some("1.2.3".to_string())
        );
        assert_eq!(
            UpdateEngine::safe_release_version("continuous", "app-2.4.0-x86_64.AppImage"),
            Some("2.4.0".to_string())
        );
        assert_eq!(
            UpdateEngine::safe_release_version("refs/heads/main", "app.AppImage"),
            None
        );
    }

    #[test]
    fn test_is_newer_version() {
        assert!(UpdateEngine::is_newer_version("1.0.0", "1.1.0"));
        assert!(UpdateEngine::is_newer_version("v1.2.3", "v1.2.4"));
        assert!(UpdateEngine::is_newer_version("0.1.2", "0.1.5"));
        assert!(!UpdateEngine::is_newer_version("1.2.0", "1.2.0"));
        assert!(!UpdateEngine::is_newer_version("2.0.0", "1.9.9"));
        assert!(!UpdateEngine::is_newer_version(
            "PPSSPP-v1.20.4-anylinux-x86_64",
            "1.20.4"
        ));
        assert!(!UpdateEngine::is_newer_version(
            "PPSSPP-v1.20.4-anylinux-x86_64",
            "v1.20.4"
        ));
        assert!(UpdateEngine::is_newer_version("0.1-11580", "0.1-11894"));
    }

    #[ignore = "live release APIs are external integration checks, not deterministic unit tests"]
    #[tokio::test]
    async fn test_duckstation_check() {
        // 1. Test Rolling Release Channel (gets latest continuous build with date)
        let mut entry = AppEntry {
            id: "duckstation".to_string(),
            slug: "duckstation".to_string(),
            name: "DuckStation".to_string(),
            version: "0.1-11752".to_string(),
            latest_version: None,
            update_available: false,
            update_source: UpdateSource::GithubRelease {
                host: None,
                owner: "stenzek".to_string(),
                repo: "duckstation".to_string(),
                asset_pattern: Some("*duckstation*x86_64*.AppImage".to_string()),
                channel: crate::models::ReleaseChannel::Rolling,
            },
            appimage_path: PathBuf::from("/tmp/duckstation.AppImage"),
            backup_path: None,
            wrapper_path: PathBuf::from("/tmp/duckstation"),
            desktop_path: PathBuf::from("/tmp/duckstation.desktop"),
            startup_wm_class: None,
            icon_path: Some(PathBuf::from("/tmp/duckstation.png")),
            categories: vec![],
            exec_args: vec![],
            env_vars: vec![],
            sandboxed: false,
            bwrap_profile: None,
            installed_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            size_bytes: 1000,
        };

        let res_rolling = UpdateEngine::check_update(&entry).await.unwrap();
        println!("DuckStation rolling check result: {:?}", res_rolling);
        assert!(res_rolling.update_available);
        assert!(res_rolling.latest_version.starts_with("rolling-"));

        // 2. Test Stable Channel Only (gets tagged stable release v0.1-11894)
        entry.update_source = UpdateSource::GithubRelease {
            host: None,
            owner: "stenzek".to_string(),
            repo: "duckstation".to_string(),
            asset_pattern: Some("*duckstation*.AppImage".to_string()),
            channel: crate::models::ReleaseChannel::Stable,
        };
        let res_stable = UpdateEngine::check_update(&entry).await.unwrap();
        println!("DuckStation stable check result: {:?}", res_stable);
        assert!(res_stable.update_available);
        assert_eq!(res_stable.latest_version, "0.1-11894");

        // 3. Test PCSX2 with PreRelease channel
        let pcsx2_entry = AppEntry {
            id: "pcsx2".to_string(),
            slug: "pcsx2".to_string(),
            name: "PCSX2".to_string(),
            version: "2.0.0".to_string(),
            latest_version: None,
            update_available: false,
            update_source: UpdateSource::GithubRelease {
                host: None,
                owner: "PCSX2".to_string(),
                repo: "pcsx2".to_string(),
                asset_pattern: Some("*pcsx2*x64*.AppImage".to_string()),
                channel: crate::models::ReleaseChannel::PreRelease,
            },
            appimage_path: PathBuf::from("/tmp/pcsx2.AppImage"),
            backup_path: None,
            wrapper_path: PathBuf::from("/tmp/pcsx2"),
            desktop_path: PathBuf::from("/tmp/pcsx2.desktop"),
            startup_wm_class: None,
            icon_path: None,
            categories: vec![],
            exec_args: vec![],
            env_vars: vec![],
            sandboxed: false,
            bwrap_profile: None,
            installed_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            size_bytes: 1000,
        };
        let res_pcsx2 = UpdateEngine::check_update(&pcsx2_entry).await.unwrap();
        println!("PCSX2 pre-release check result: {:?}", res_pcsx2);

        // 4. Test Custom Forge (Gitea/Forgejo: git.eden-emu.dev)
        let eden_entry = AppEntry {
            id: "eden".to_string(),
            slug: "eden".to_string(),
            name: "Eden".to_string(),
            version: "0.1.0".to_string(),
            latest_version: None,
            update_available: false,
            update_source: UpdateSource::GithubRelease {
                host: Some("git.eden-emu.dev".to_string()),
                owner: "eden-emu".to_string(),
                repo: "eden".to_string(),
                asset_pattern: Some("*Eden*amd64*.AppImage".to_string()),
                channel: crate::models::ReleaseChannel::Stable,
            },
            appimage_path: PathBuf::from("/tmp/eden.AppImage"),
            backup_path: None,
            wrapper_path: PathBuf::from("/tmp/eden"),
            desktop_path: PathBuf::from("/tmp/eden.desktop"),
            startup_wm_class: None,
            icon_path: None,
            categories: vec![],
            exec_args: vec![],
            env_vars: vec![],
            sandboxed: false,
            bwrap_profile: None,
            installed_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            size_bytes: 1000,
        };
        let res_eden = UpdateEngine::check_update(&eden_entry).await.unwrap();
        println!("Eden custom forge check result: {:?}", res_eden);
        assert!(res_eden.update_available);
        assert_eq!(res_eden.latest_version, "0.2.1");
        assert!(res_eden.download_url.is_some());

        // 5. Test Direct Zsync (e.g. Eden direct zsync from stable.eden-emu.dev)
        let eden_zsync_entry = AppEntry {
            id: "eden".to_string(),
            slug: "eden".to_string(),
            name: "Eden".to_string(),
            version: "0.2.0".to_string(),
            latest_version: None,
            update_available: false,
            update_source: UpdateSource::Zsync {
                url: "https://stable.eden-emu.dev/latest/Eden-Linux-amd64-clang-pgo.AppImage.zsync"
                    .to_string(),
            },
            appimage_path: PathBuf::from("/tmp/eden.AppImage"),
            backup_path: None,
            wrapper_path: PathBuf::from("/tmp/eden"),
            desktop_path: PathBuf::from("/tmp/eden.desktop"),
            startup_wm_class: None,
            icon_path: None,
            categories: vec![],
            exec_args: vec![],
            env_vars: vec![],
            sandboxed: false,
            bwrap_profile: None,
            installed_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            size_bytes: 1000,
        };
        let res_zsync = UpdateEngine::check_update(&eden_zsync_entry).await.unwrap();
        println!("Eden direct zsync check result: {:?}", res_zsync);
        assert!(res_zsync.update_available);
        assert_eq!(res_zsync.latest_version, "0.2.1");
        assert!(res_zsync.download_url.unwrap().contains("v0.2.1"));
    }
}
