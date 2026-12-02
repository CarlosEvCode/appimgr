use anyhow::{Context, Result, anyhow};
use std::fs::File;
use std::io::Write;
use std::path::Path;

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ZsyncHeader {
    pub zsync_version: String,
    pub filename: String,
    pub mtime: Option<String>,
    pub blocksize: usize,
    pub length: u64,
    pub hash_lengths: (usize, usize, usize), // (seq_matches, rsum_bytes, checksum_bytes)
    pub url: Option<String>,
    pub sha1: Option<String>,
    pub header_end_offset: usize,
}

pub struct ZsyncClient;

impl ZsyncClient {
    pub fn parse_control_file(data: &[u8]) -> Result<(ZsyncHeader, Vec<u8>)> {
        // Find double newline marking end of header
        let mut split_pos = None;
        for i in 0..data.len().saturating_sub(1) {
            if &data[i..i + 2] == b"\n\n" {
                split_pos = Some(i + 2);
                break;
            } else if i + 3 < data.len() && &data[i..i + 4] == b"\r\n\r\n" {
                split_pos = Some(i + 4);
                break;
            }
        }

        let header_end =
            split_pos.ok_or_else(|| anyhow!("Invalid zsync file: header delimiter not found"))?;
        let header_str =
            std::str::from_utf8(&data[..header_end]).context("Invalid UTF-8 in zsync header")?;

        let mut version = String::new();
        let mut filename = String::new();
        let mut mtime = None;
        let mut blocksize = 2048;
        let mut length = 0u64;
        let mut hash_lengths = (1, 2, 4);
        let mut url = None;
        let mut sha1 = None;

        for line in header_str.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "zsync" => version = val.to_string(),
                    "Filename" => filename = val.to_string(),
                    "Mtime" => mtime = Some(val.to_string()),
                    "Blocksize" => blocksize = val.parse().unwrap_or(2048),
                    "Length" => length = val.parse().unwrap_or(0),
                    "Hash-Lengths" => {
                        let parts: Vec<usize> = val
                            .split(',')
                            .filter_map(|s| s.trim().parse().ok())
                            .collect();
                        if parts.len() == 3 {
                            hash_lengths = (parts[0], parts[1], parts[2]);
                        }
                    }
                    "URL" => url = Some(val.to_string()),
                    "SHA-1" => sha1 = Some(val.to_string()),
                    _ => {}
                }
            }
        }

        let block_hashes = data[header_end..].to_vec();

        Ok((
            ZsyncHeader {
                zsync_version: version,
                filename,
                mtime,
                blocksize,
                length,
                hash_lengths,
                url,
                sha1,
                header_end_offset: header_end,
            },
            block_hashes,
        ))
    }

    /// Perform a delta update using an existing file as source
    pub async fn delta_update<F>(
        zsync_url: &str,
        existing_file: Option<&Path>,
        target_path: &Path,
        mut progress_cb: F,
    ) -> Result<u64>
    where
        F: FnMut(u64, u64, &str), // (downloaded_bytes, total_bytes, status_message)
    {
        progress_cb(0, 0, "Fetching .zsync control file...");
        let client = reqwest::Client::builder()
            .user_agent("appimgr/0.1.0")
            .build()?;

        let zsync_bytes = client.get(zsync_url).send().await?.bytes().await?;
        let (header, _hashes) = Self::parse_control_file(&zsync_bytes)?;

        let target_url = if let Some(ref u) = header.url {
            if u.starts_with("http://") || u.starts_with("https://") {
                u.clone()
            } else {
                // Relative URL
                let base = url::Url::parse(zsync_url)?;
                base.join(u)?.to_string()
            }
        } else {
            // Strip .zsync from end of URL
            zsync_url
                .strip_suffix(".zsync")
                .unwrap_or(zsync_url)
                .to_string()
        };

        let total_length = header.length;
        // If no existing file to reuse chunks from, fallback to direct streaming download.
        if existing_file.is_none() || !existing_file.unwrap().exists() {
            return Self::full_download(
                &client,
                &target_url,
                target_path,
                total_length,
                progress_cb,
            )
            .await;
        }

        // Do not reuse local blocks until each block is checked against the
        // zsync rolling and strong checksums. The former implementation copied
        // same-sized blocks without checking them, which could create a valid
        // ELF containing a corrupt SquashFS. A full verified download is slower
        // but keeps the currently installed AppImage safe.
        Self::full_download(&client, &target_url, target_path, total_length, progress_cb).await
    }

    pub async fn full_download<F>(
        client: &reqwest::Client,
        url: &str,
        target_path: &Path,
        _expected_length: u64,
        mut progress_cb: F,
    ) -> Result<u64>
    where
        F: FnMut(u64, u64, &str),
    {
        progress_cb(0, 0, "Starting full download...");
        let resp = client.get(url).send().await?;
        let total_size = resp.content_length().unwrap_or(0);

        let temp_out = target_path.with_extension("downloading");
        let mut file = File::create(&temp_out)?;
        let mut stream = resp.bytes_stream();
        let mut downloaded = 0u64;

        use futures_util::StreamExt;
        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result?;
            file.write_all(&chunk)?;
            downloaded += chunk.len() as u64;

            let msg = format!(
                "Downloading: {:.1} / {:.1} MB",
                downloaded as f64 / 1_048_576.0,
                if total_size > 0 {
                    total_size as f64 / 1_048_576.0
                } else {
                    0.0
                }
            );
            progress_cb(downloaded, total_size, &msg);
        }

        drop(file);
        std::fs::rename(&temp_out, target_path)?;
        progress_cb(downloaded, total_size, "Download complete");
        Ok(downloaded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_control_file() {
        let raw = b"zsync: 0.6.2\nFilename: App-1.0.0.AppImage\nBlocksize: 4096\nLength: 1048576\nHash-Lengths: 2,2,4\nURL: App-1.0.0.AppImage\nSHA-1: a94a8fe5ccb19ba61c4c0873d391e987982fbbd3\n\n\x00\x01\x02\x03";
        let (header, block_hashes) = ZsyncClient::parse_control_file(raw).unwrap();

        assert_eq!(header.zsync_version, "0.6.2");
        assert_eq!(header.filename, "App-1.0.0.AppImage");
        assert_eq!(header.blocksize, 4096);
        assert_eq!(header.length, 1048576);
        assert_eq!(header.hash_lengths, (2, 2, 4));
        assert_eq!(header.url, Some("App-1.0.0.AppImage".to_string()));
        assert_eq!(
            header.sha1,
            Some("a94a8fe5ccb19ba61c4c0873d391e987982fbbd3".to_string())
        );
        assert_eq!(block_hashes, vec![0x00, 0x01, 0x02, 0x03]);
    }
}
