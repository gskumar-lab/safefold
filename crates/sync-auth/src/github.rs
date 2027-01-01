use crate::{
    filter_safefold_repos, AuthError, DeviceCodePrompt, RemoteSyncedFolder, StoredCredential,
    SAFEFOLD_REPO_TOPIC,
};
use reqwest::header::{ACCEPT, AUTHORIZATION, ETAG, IF_NONE_MATCH, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use std::time::Duration;

const USER_AGENT_VALUE: &str = "SafeFold/0.1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteTipCheck {
    Unchanged,
    Changed { sha: String, etag: Option<String> },
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubUserResp {
    id: u64,
    login: String,
    name: Option<String>,
    email: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct TokenPollResp {
    access_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRepoResp {
    name: String,
    clone_url: String,
    private: bool,
    size: u64,
    #[serde(default)]
    topics: Vec<String>,
    updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRefResp {
    object: GitHubRefObject,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRefObject {
    sha: String,
}

/// Asynchronous GitHub REST & Device Flow client backed by `rustls`.
#[derive(Debug, Clone)]
pub struct GitHubClient {
    http: Client,
    api_base: String,
    oauth_base: String,
}

impl GitHubClient {
    pub fn new() -> Result<Self, AuthError> {
        let http = Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| AuthError::Http(e.to_string()))?;

        Ok(Self {
            http,
            api_base: "https://api.github.com".to_string(),
            oauth_base: "https://github.com".to_string(),
        })
    }

    pub async fn start_device_flow(&self, client_id: &str) -> Result<DeviceCodePrompt, AuthError> {
        let url = format!("{}/login/device/code", self.oauth_base);
        // GitHub Apps (client IDs starting with Iv/Ov) reject the OAuth `scope` parameter
        // with HTTP 400 because permissions are configured on the GitHub App itself.
        let is_github_app = client_id.starts_with("Iv") || client_id.starts_with("Ov");
        let mut req = self.http.post(url).header(ACCEPT, "application/json");
        req = if is_github_app {
            req.form(&[("client_id", client_id)])
        } else {
            req.form(&[("client_id", client_id), ("scope", "repo")])
        };
        let resp = req.send().await.map_err(|e| AuthError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(AuthError::OAuth(format!(
                "device flow start failed with HTTP {status}: {body}"
            )));
        }

        resp.json::<DeviceCodePrompt>()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))
    }

    /// Polls GitHub until the user completes authorization in their browser or the code expires.
    pub async fn poll_device_token(
        &self,
        client_id: &str,
        prompt: &DeviceCodePrompt,
    ) -> Result<StoredCredential, AuthError> {
        let url = format!("{}/login/oauth/access_token", self.oauth_base);
        let mut interval_secs = prompt.interval.max(5);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(prompt.expires_in);

        loop {
            if tokio::time::Instant::now() >= deadline {
                return Err(AuthError::OAuth(
                    "login timed out before browser approval".to_string(),
                ));
            }
            tokio::time::sleep(Duration::from_secs(interval_secs)).await;

            let resp = self
                .http
                .post(&url)
                .header(ACCEPT, "application/json")
                .form(&[
                    ("client_id", client_id),
                    ("device_code", prompt.device_code.as_str()),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ])
                .send()
                .await
                .map_err(|e| AuthError::Http(e.to_string()))?;

            let parsed: TokenPollResp = resp
                .json()
                .await
                .map_err(|e| AuthError::Http(e.to_string()))?;

            if let Some(token) = parsed.access_token {
                let user = self.fetch_user_profile(&token).await?;
                let display_name = user.name.unwrap_or_else(|| user.login.clone());
                let email = user.email.unwrap_or_else(|| {
                    format!("{}+{}@users.noreply.github.com", user.id, user.login)
                });
                return Ok(StoredCredential {
                    account_id: "github:default".to_string(),
                    username: display_name,
                    email,
                    access_token: token,
                    refresh_token: parsed.refresh_token,
                });
            }

            match parsed.error.as_deref() {
                Some("authorization_pending") => continue,
                Some("slow_down") => {
                    interval_secs += 5;
                    continue;
                }
                Some(other) => {
                    return Err(AuthError::OAuth(format!(
                        "GitHub sign-in stopped ({other})"
                    )));
                }
                None => {
                    return Err(AuthError::OAuth(
                        "unexpected empty response from GitHub".to_string(),
                    ));
                }
            }
        }
    }

    async fn fetch_user_profile(&self, token: &str) -> Result<GitHubUserResp, AuthError> {
        let url = format!("{}/user", self.api_base);
        let resp = self
            .http
            .get(url)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(ACCEPT, "application/vnd.github+json")
            .header(USER_AGENT, USER_AGENT_VALUE)
            .send()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(AuthError::OAuth(format!(
                "failed to fetch user profile (HTTP {})",
                resp.status()
            )));
        }

        resp.json::<GitHubUserResp>()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))
    }

    /// Creates a new private GitHub repository and tags it for 2nd-device discovery.
    pub async fn create_private_repo(
        &self,
        token: &str,
        repo_name: &str,
        description: &str,
    ) -> Result<RemoteSyncedFolder, AuthError> {
        let url = format!("{}/user/repos", self.api_base);
        let resp = self
            .http
            .post(url)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(ACCEPT, "application/vnd.github+json")
            .json(&serde_json::json!({
                "name": repo_name,
                "description": description,
                "private": true,
                "auto_init": false
            }))
            .send()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AuthError::Http(format!(
                "could not create cloud folder ({status}): {text}"
            )));
        }

        let created: GitHubRepoResp = resp
            .json()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        let user = self.fetch_user_profile(token).await?;
        let topics_url = format!("{}/repos/{}/{}/topics", self.api_base, user.login, created.name);
        let _ = self
            .http
            .put(topics_url)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(ACCEPT, "application/vnd.github+json")
            .json(&serde_json::json!({ "names": [SAFEFOLD_REPO_TOPIC] }))
            .send()
            .await;

        Ok(RemoteSyncedFolder {
            display_name: created.name.clone(),
            repo_name: created.name,
            clone_url: created.clone_url,
            private: created.private,
            size_kb: created.size,
            topics: vec![SAFEFOLD_REPO_TOPIC.to_string()],
            updated_at: created.updated_at.unwrap_or_default(),
        })
    }

    /// Lists all SafeFold-managed folders on the user's GitHub account for 2nd-device onboarding.
    pub async fn list_safefold_repos(&self, token: &str) -> Result<Vec<RemoteSyncedFolder>, AuthError> {
        let url = format!("{}/user/repos?affiliation=owner&per_page=100", self.api_base);
        let resp = self
            .http
            .get(url)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(AuthError::Http(format!(
                "failed to list cloud folders (HTTP {})",
                resp.status()
            )));
        }

        let raw: Vec<GitHubRepoResp> = resp
            .json()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        let mapped = raw
            .into_iter()
            .map(|r| RemoteSyncedFolder {
                display_name: r.name.clone(),
                repo_name: r.name,
                clone_url: r.clone_url,
                private: r.private,
                size_kb: r.size,
                topics: r.topics,
                updated_at: r.updated_at.unwrap_or_default(),
            })
            .collect();

        Ok(filter_safefold_repos(mapped))
    }

    /// Conditional ETag check (`If-None-Match`) returning `304 Not Modified` when unchanged.
    pub async fn check_branch_etag(
        &self,
        token: Option<&str>,
        owner: &str,
        repo: &str,
        branch: &str,
        last_etag: Option<&str>,
    ) -> Result<RemoteTipCheck, AuthError> {
        let url = format!(
            "{}/repos/{owner}/{repo}/git/ref/heads/{branch}",
            self.api_base
        );
        let mut req = self
            .http
            .get(url)
            .header(ACCEPT, "application/vnd.github+json");
        if let Some(t) = token {
            req = req.header(AUTHORIZATION, format!("Bearer {t}"));
        }
        if let Some(etag) = last_etag {
            req = req.header(IF_NONE_MATCH, etag);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        if resp.status() == StatusCode::NOT_MODIFIED {
            return Ok(RemoteTipCheck::Unchanged);
        }
        if resp.status() == StatusCode::UNAUTHORIZED || resp.status() == StatusCode::FORBIDDEN {
            return Err(AuthError::MissingCredentials(
                "GitHub authentication expired or unauthorized".to_string(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AuthError::Http(format!(
                "remote tip check failed (HTTP {})",
                resp.status()
            )));
        }

        let next_etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body: GitHubRefResp = resp
            .json()
            .await
            .map_err(|e| AuthError::Http(e.to_string()))?;

        Ok(RemoteTipCheck::Changed {
            sha: body.object.sha,
            etag: next_etag,
        })
    }
}

/// Extracts `(owner, repo)` from HTTPS or SSH GitHub URLs.
pub fn parse_github_owner_repo(remote_url: &str) -> Option<(String, String)> {
    let trimmed = remote_url.trim().trim_end_matches(".git");
    if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        let mut parts = rest.split('/');
        let owner = parts.next()?.to_string();
        let repo = parts.next()?.to_string();
        if !owner.is_empty() && !repo.is_empty() {
            return Some((owner, repo));
        }
    } else if let Some(rest) = trimmed.strip_prefix("git@github.com:") {
        let mut parts = rest.split('/');
        let owner = parts.next()?.to_string();
        let repo = parts.next()?.to_string();
        if !owner.is_empty() && !repo.is_empty() {
            return Some((owner, repo));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_https_and_ssh_urls() {
        assert_eq!(
            parse_github_owner_repo("https://github.com/alex/my-notes.git"),
            Some(("alex".into(), "my-notes".into()))
        );
        assert_eq!(
            parse_github_owner_repo("git@github.com:alex/ledger"),
            Some(("alex".into(), "ledger".into()))
        );
        assert_eq!(
            parse_github_owner_repo("https://gitlab.com/alex/notes.git"),
            None
        );
    }
}
