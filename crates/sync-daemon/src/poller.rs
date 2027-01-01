use git2::{Cred, CredentialType, Direction, RemoteCallbacks, Repository};
use std::path::Path;
use sync_auth::{parse_github_owner_repo, GitHubClient, RemoteTipCheck, StoredCredential};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemotePollDecision {
    Unchanged,
    Changed {
        next_sha: Option<String>,
        next_etag: Option<String>,
    },
}

/// Checks whether the remote branch tip has changed without downloading packfiles.
/// Uses GitHub conditional ETag (`304 Not Modified`) when possible, falling back to
/// lightweight Git ref advertisement (`ls-refs`) for other hosts.
pub async fn check_remote_tip(
    repo_path: &Path,
    remote_url: &str,
    branch: &str,
    last_etag: Option<&str>,
    last_known_sha: Option<&str>,
    cred: Option<&StoredCredential>,
    github: Option<&GitHubClient>,
) -> RemotePollDecision {
    if let (Some((owner, repo_name)), Some(gh)) = (parse_github_owner_repo(remote_url), github) {
        let token = cred.map(|c| c.access_token.as_str());
        match gh
            .check_branch_etag(token, &owner, &repo_name, branch, last_etag)
            .await
        {
            Ok(RemoteTipCheck::Unchanged) => return RemotePollDecision::Unchanged,
            Ok(RemoteTipCheck::Changed { sha, etag }) => {
                if last_known_sha == Some(sha.as_str()) {
                    return RemotePollDecision::Unchanged;
                }
                return RemotePollDecision::Changed {
                    next_sha: Some(sha),
                    next_etag: etag,
                };
            }
            Err(_) => {
                // Fall back cleanly to sync_once on transient API issues.
                return RemotePollDecision::Changed {
                    next_sha: None,
                    next_etag: None,
                };
            }
        }
    }

    let path_buf = repo_path.to_path_buf();
    let branch_str = branch.to_string();
    let cred_clone = cred.cloned();
    let last_sha_owned = last_known_sha.map(str::to_string);

    tokio::task::spawn_blocking(move || {
        check_git_ls_refs(&path_buf, &branch_str, last_sha_owned.as_deref(), cred_clone.as_ref())
    })
    .await
    .unwrap_or(RemotePollDecision::Changed {
        next_sha: None,
        next_etag: None,
    })
}

fn check_git_ls_refs(
    repo_path: &Path,
    branch: &str,
    last_known_sha: Option<&str>,
    cred: Option<&StoredCredential>,
) -> RemotePollDecision {
    let Ok(repo) = Repository::open(repo_path) else {
        return RemotePollDecision::Changed {
            next_sha: None,
            next_etag: None,
        };
    };
    let Ok(mut remote) = repo.find_remote("origin") else {
        return RemotePollDecision::Unchanged;
    };

    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _user, allowed| {
        if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if let Some(c) = cred {
                return Cred::userpass_plaintext(&c.username, &c.access_token);
            }
        }
        Err(git2::Error::from_str("non-interactive auth required"))
    });

    if remote
        .connect_auth(Direction::Fetch, Some(callbacks), None)
        .is_err()
    {
        return RemotePollDecision::Changed {
            next_sha: None,
            next_etag: None,
        };
    }

    let target_ref = format!("refs/heads/{branch}");
    let remote_sha = remote
        .list()
        .ok()
        .and_then(|heads| {
            heads
                .iter()
                .find(|h| h.name() == target_ref)
                .map(|h| h.oid().to_string())
        });
    let _ = remote.disconnect();

    match remote_sha {
        Some(sha) => {
            let local_remote_sha = repo
                .find_reference(&format!("refs/remotes/origin/{branch}"))
                .ok()
                .and_then(|r| r.target())
                .map(|oid| oid.to_string());

            if last_known_sha == Some(sha.as_str()) || local_remote_sha.as_deref() == Some(sha.as_str()) {
                RemotePollDecision::Unchanged
            } else {
                RemotePollDecision::Changed {
                    next_sha: Some(sha),
                    next_etag: None,
                }
            }
        }
        None => RemotePollDecision::Changed {
            next_sha: None,
            next_etag: None,
        },
    }
}
