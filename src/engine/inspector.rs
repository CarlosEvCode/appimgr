use crate::models::{AppImageType, UpdateSource};
use anyhow::{Context, Result};
use goblin::elf::Elf;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub struct InspectorResult {
    pub appimage_type: AppImageType,
    pub upd_info_raw: Option<String>,
    pub update_source: UpdateSource,
}

pub struct AppImageInspector;

impl AppImageInspector {
    pub fn inspect_file(path: &Path) -> Result<InspectorResult> {
        let mut file = File::open(path)
            .with_context(|| format!("Could not open file at {:?}", path))?;

        let mut header = [0u8; 16];
        let bytes_read = file.read(&mut header).unwrap_or(0);

        if bytes_read < 4 || &header[0..4] != b"\x7fELF" {
            return Ok(InspectorResult {
                appimage_type: AppImageType::Unknown,
                upd_info_raw: None,
                update_source: UpdateSource::None,
            });
        }

        // Check AppImage magic at 0x08: 'A' 'I' 0x02 for Type 2, 0x01 for Type 1
        let appimage_type = if bytes_read >= 11 && &header[8..11] == b"AI\x02" {
            AppImageType::Type2
        } else if bytes_read >= 11 && &header[8..11] == b"AI\x01" {
            AppImageType::Type1
        } else {
            // Some Type 2 images might have different offset or legacy flag
            AppImageType::Type2
        };

        // Read entire or partial ELF to inspect sections
        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer).ok(); // read remainder if needed

        // Combine header + buffer
        let mut full_bytes = header[..bytes_read].to_vec();
        full_bytes.extend_from_slice(&buffer);

        let (upd_info_raw, update_source) = match Elf::parse(&full_bytes) {
            Ok(elf) => {
                let mut found_upd = None;
                for sh in elf.section_headers {
                    if let Some(name) = elf.shdr_strtab.get_at(sh.sh_name) {
                        if name == ".upd_info" {
                            let start = sh.sh_offset as usize;
                            let end = (sh.sh_offset + sh.sh_size) as usize;
                            if end <= full_bytes.len() {
                                let slice = &full_bytes[start..end];
                                // Trim null bytes and whitespace
                                let clean = slice
                                    .iter()
                                    .take_while(|&&b| b != 0)
                                    .copied()
                                    .collect::<Vec<u8>>();
                                if let Ok(s) = String::from_utf8(clean) {
                                    let trimmed = s.trim().to_string();
                                    if !trimmed.is_empty() {
                                        found_upd = Some(trimmed);
                                    }
                                }
                            }
                            break;
                        }
                    }
                }
                
                let source = if let Some(ref raw) = found_upd {
                    Self::parse_upd_info(raw)
                } else {
                    UpdateSource::None
                };
                (found_upd, source)
            }
            Err(_) => (None, UpdateSource::None),
        };

        Ok(InspectorResult {
            appimage_type,
            upd_info_raw,
            update_source,
        })
    }

    pub fn parse_upd_info(raw: &str) -> UpdateSource {
        let parts: Vec<&str> = raw.split('|').map(|s| s.trim()).collect();
        if parts.is_empty() {
            return UpdateSource::None;
        }

        match parts[0] {
            "gh-releases-zsync" => {
                if parts.len() >= 5 {
                    UpdateSource::GithubZsync {
                        owner: parts[1].to_string(),
                        repo: parts[2].to_string(),
                        tag: parts[3].to_string(),
                        zsync_asset: parts[4].to_string(),
                    }
                } else {
                    UpdateSource::None
                }
            }
            "zsync" => {
                if parts.len() >= 2 {
                    UpdateSource::Zsync {
                        url: parts[1].to_string(),
                    }
                } else {
                    UpdateSource::None
                }
            }
            "url" => {
                if parts.len() >= 2 {
                    UpdateSource::Url {
                        url: parts[1].to_string(),
                    }
                } else {
                    UpdateSource::None
                }
            }
            _ => UpdateSource::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_gh_releases_zsync() {
        let raw = "gh-releases-zsync|obsidianmd|obsidian-releases|latest|Obsidian-*x86_64.AppImage.zsync";
        let src = AppImageInspector::parse_upd_info(raw);
        assert_eq!(
            src,
            UpdateSource::GithubZsync {
                owner: "obsidianmd".to_string(),
                repo: "obsidian-releases".to_string(),
                tag: "latest".to_string(),
                zsync_asset: "Obsidian-*x86_64.AppImage.zsync".to_string(),
            }
        );
    }

    #[test]
    fn test_parse_direct_zsync() {
        let raw = "zsync|https://example.com/downloads/App.AppImage.zsync";
        let src = AppImageInspector::parse_upd_info(raw);
        assert_eq!(
            src,
            UpdateSource::Zsync {
                url: "https://example.com/downloads/App.AppImage.zsync".to_string(),
            }
        );
    }
}
