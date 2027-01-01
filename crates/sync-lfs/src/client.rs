use crate::{
    object_path, read_local_object, store_local_object, BatchObjectSpec, BatchRequest,
    BatchResponse, LfsError, LfsPointer,
};
use base64::Engine;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::Client;
use std::path::Path;
use std::time::Duration;

const LFS_MEDIA_TYPE: &str = "application/vnd.git-lfs+json";

/// Pure-Rust HTTPS Git LFS client implementing the Git LFS Batch API.
#[derive(Debug, Clone)]
pub struct LfsHttpClient {
    http: Client,
}

impl LfsHttpClient {
    pub fn new() -> Result<Self, LfsError> {
        let http = Client::builder()
            .user_agent("SafeFold-LFS/0.1")
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| LfsError::Network(e.to_string()))?;
        Ok(Self { http })
    }

    /// Uploads any local LFS objects missing on the remote via the Batch API.
    pub async fn upload_objects(
        &self,
        remote_url: &str,
        basic_auth: Option<(&str, &str)>,
        git_dir: &Path,
        pointers: &[LfsPointer],
    ) -> Result<usize, LfsError> {
        if pointers.is_empty() {
            return Ok(0);
        }
        let batch_resp = self
            .post_batch(remote_url, basic_auth, "upload", pointers)
            .await?;

        let mut uploaded = 0usize;
        for obj in batch_resp.objects {
            if let Some(err) = obj.error {
                return Err(LfsError::Network(format!(
                    "LFS upload rejected for {} (HTTP {}): {}",
                    obj.oid, err.code, err.message
                )));
            }
            let Some(actions) = obj.actions else {
                // Server already has this object.
                continue;
            };
            let Some(upload_action) = actions.upload else {
                continue;
            };

            let bytes = read_local_object(git_dir, &obj.oid)?.ok_or_else(|| {
                LfsError::InvalidPointer(format!("missing local LFS object {}", obj.oid))
            })?;

            let mut req = self.http.put(&upload_action.href).body(bytes);
            for (k, v) in &upload_action.header {
                req = req.header(k.as_str(), v.as_str());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| LfsError::Network(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(LfsError::Network(format!(
                    "LFS object upload failed with HTTP {}",
                    resp.status()
                )));
            }

            if let Some(verify_action) = actions.verify {
                let mut vreq = self.http.post(&verify_action.href).json(&BatchObjectSpec {
                    oid: obj.oid.clone(),
                    size: obj.size,
                });
                for (k, v) in &verify_action.header {
                    vreq = vreq.header(k.as_str(), v.as_str());
                }
                let vresp = vreq
                    .send()
                    .await
                    .map_err(|e| LfsError::Network(e.to_string()))?;
                if !vresp.status().is_success() {
                    return Err(LfsError::Network(format!(
                        "LFS verify failed with HTTP {}",
                        vresp.status()
                    )));
                }
            }
            uploaded += 1;
        }
        Ok(uploaded)
    }

    /// Downloads missing LFS objects from the remote into `.git/lfs/objects`.
    pub async fn download_objects(
        &self,
        remote_url: &str,
        basic_auth: Option<(&str, &str)>,
        git_dir: &Path,
        pointers: &[LfsPointer],
    ) -> Result<usize, LfsError> {
        let mut missing = Vec::new();
        for ptr in pointers {
            if !object_path(git_dir, &ptr.oid)?.exists() {
                missing.push(ptr.clone());
            }
        }
        if missing.is_empty() {
            return Ok(0);
        }

        let batch_resp = self
            .post_batch(remote_url, basic_auth, "download", &missing)
            .await?;

        let mut downloaded = 0usize;
        for obj in batch_resp.objects {
            if let Some(err) = obj.error {
                return Err(LfsError::Network(format!(
                    "LFS download error for {} (HTTP {}): {}",
                    obj.oid, err.code, err.message
                )));
            }
            let Some(dl_action) = obj.actions.and_then(|a| a.download) else {
                continue;
            };
            let mut req = self.http.get(&dl_action.href);
            for (k, v) in &dl_action.header {
                req = req.header(k.as_str(), v.as_str());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| LfsError::Network(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(LfsError::Network(format!(
                    "LFS object download failed with HTTP {}",
                    resp.status()
                )));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| LfsError::Network(e.to_string()))?;
            let stored = store_local_object(git_dir, &bytes)?;
            if stored.oid != obj.oid {
                return Err(LfsError::InvalidPointer(format!(
                    "downloaded LFS hash mismatch: expected {}, got {}",
                    obj.oid, stored.oid
                )));
            }
            downloaded += 1;
        }
        Ok(downloaded)
    }

    async fn post_batch(
        &self,
        remote_url: &str,
        basic_auth: Option<(&str, &str)>,
        operation: &str,
        pointers: &[LfsPointer],
    ) -> Result<BatchResponse, LfsError> {
        let endpoint = lfs_batch_endpoint(remote_url)?;
        let body = BatchRequest {
            operation: operation.to_string(),
            transfers: vec!["basic".to_string()],
            objects: pointers
                .iter()
                .map(|p| BatchObjectSpec {
                    oid: p.oid.clone(),
                    size: p.size,
                })
                .collect(),
            hash_algo: Some("sha256".to_string()),
        };

        let mut req = self
            .http
            .post(endpoint)
            .header(ACCEPT, LFS_MEDIA_TYPE)
            .header(CONTENT_TYPE, LFS_MEDIA_TYPE)
            .json(&body);

        if let Some((user, token)) = basic_auth {
            let encoded =
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:{token}"));
            req = req.header(AUTHORIZATION, format!("Basic {encoded}"));
        }

        let resp = req
            .send()
            .await
            .map_err(|e| LfsError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(LfsError::Network(format!(
                "LFS batch endpoint returned HTTP {}",
                resp.status()
            )));
        }
        resp.json::<BatchResponse>()
            .await
            .map_err(|e| LfsError::Network(e.to_string()))
    }
}

/// Derives `<remote>.git/info/lfs/objects/batch` from an HTTPS Git remote URL.
pub fn lfs_batch_endpoint(remote_url: &str) -> Result<String, LfsError> {
    let trimmed = remote_url.trim().trim_end_matches('/');
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err(LfsError::Network(
            "LFS HTTP batch API requires an HTTPS/HTTP remote URL".to_string(),
        ));
    }
    let with_git = if trimmed.ends_with(".git") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.git")
    };
    Ok(format!("{with_git}/info/lfs/objects/batch"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_canonical_lfs_batch_endpoint() {
        assert_eq!(
            lfs_batch_endpoint("https://github.com/alex/books").unwrap(),
            "https://github.com/alex/books.git/info/lfs/objects/batch"
        );
        assert_eq!(
            lfs_batch_endpoint("https://github.com/alex/books.git/").unwrap(),
            "https://github.com/alex/books.git/info/lfs/objects/batch"
        );
        assert!(lfs_batch_endpoint("git@github.com:alex/books.git").is_err());
    }
}
