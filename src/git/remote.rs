use anyhow::Result;

use crate::error::ShipitError;
use crate::git::Git;
use crate::git::operations::failed;

pub struct PushRequest<'a> {
    pub remote: &'a str,
    pub local: &'a str,
    pub destination: &'a str,
    pub set_upstream: bool,
    pub force_with_lease: bool,
}

impl Git {
    pub fn remotes(&self) -> Result<Vec<String>> {
        Ok(self.read(&["remote"])?.lines().map(String::from).collect())
    }

    pub fn remote_url(&self, name: &str) -> Option<String> {
        self.probe(&["remote", "get-url", name])
    }

    pub fn add_remote(&self, name: &str, url: &str) -> Result<()> {
        self.run(&["remote", "add", "--", name, url])
    }

    pub fn set_remote_url(&self, name: &str, url: &str) -> Result<()> {
        self.run(&["remote", "set-url", "--", name, url])
    }

    pub fn fetch(&self, remote: Option<&str>, prune: bool) -> Result<()> {
        let mut args = vec!["fetch"];
        if prune {
            args.push("--prune");
        }
        args.push(remote.unwrap_or("--all"));
        self.run(&args)
    }

    pub fn remote_head(&self, remote: &str, branch: &str) -> Result<Option<String>> {
        let reference = format!("refs/heads/{branch}");
        let listing = self.read(&["ls-remote", "--", remote, &reference])?;
        Ok(listing
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(_, name)| *name == reference)
            .map(|(sha, _)| sha.to_string()))
    }

    pub fn remote_default_branch(&self, remote: &str) -> Result<Option<String>> {
        let listing = self.read(&["ls-remote", "--symref", "--", remote, "HEAD"])?;
        Ok(listing.lines().find_map(|line| {
            line.strip_prefix("ref: refs/heads/")?
                .split_once('\t')
                .map(|(branch, _)| branch.to_string())
        }))
    }

    pub fn delete_remote_branch(&self, remote: &str, branch: &str, expected: &str) -> Result<()> {
        let reference = format!("refs/heads/{branch}");
        let lease = format!("--force-with-lease={reference}:{expected}");
        let deletion = format!(":{reference}");
        self.run(&["push", &lease, "--", remote, &deletion])
    }

    pub fn push(&self, request: &PushRequest) -> Result<()> {
        let refspec = format!(
            "refs/heads/{}:refs/heads/{}",
            request.local, request.destination
        );
        let lease = format!("--force-with-lease=refs/heads/{}", request.destination);
        let mut args = vec!["push", "--porcelain"];
        if request.set_upstream {
            args.push("--set-upstream");
        }
        if request.force_with_lease {
            args.extend([lease.as_str(), "--force-if-includes"]);
        }
        args.extend(["--", request.remote, &refspec]);
        let Some(result) = self.attempt(&args)? else {
            return Ok(());
        };
        if result.status.success() {
            return Ok(());
        }
        let report = String::from_utf8_lossy(&result.stdout);
        Err(classify_rejection(&report, request).unwrap_or_else(|| failed(&args, &result)))?
    }
}

fn classify_rejection(report: &str, request: &PushRequest) -> Option<ShipitError> {
    let line = report.lines().find(|line| line.starts_with('!'))?;
    let target = format!("{}/{}", request.remote, request.destination);
    let (reason, hint) = if line.contains("[remote rejected]") {
        let detail = line.rsplit('\t').next().unwrap_or(line);
        (
            format!("the server refused the update to {target}: {detail}"),
            "Check the server's branch protection rules and hooks.".to_string(),
        )
    } else if line.contains("stale info") || line.contains("remote ref updated") {
        (
            format!("{target} has commits you have not integrated"),
            "Run `shipit fetch`, review the new commits, and integrate them first.".to_string(),
        )
    } else if line.contains("non-fast-forward") || line.contains("fetch first") {
        (
            format!("non-fast-forward; {target} has commits that your branch lacks"),
            format!(
                "Your commits are safe locally. Run `shipit fetch`, then choose \
                 `shipit rebase {target}` or `shipit merge {target}`, then `shipit push`."
            ),
        )
    } else {
        return None;
    };
    Some(ShipitError::Rejected { reason, hint })
}

pub fn validate_url(url: &str) -> Result<()> {
    if url.trim().is_empty() || url.starts_with('-') || url.contains(char::is_control) {
        return Err(ShipitError::invalid(
            "that is not a usable remote URL",
            "Use an SSH URL, an HTTPS URL, or a repository path.",
        )
        .into());
    }
    Ok(())
}

pub fn is_network_url(url: &str) -> bool {
    match url.split_once("://") {
        Some((scheme, _)) => scheme != "file",
        None => url
            .split_once(':')
            .is_some_and(|(host, _)| host.len() > 1 && !host.contains('/')),
    }
}

pub fn redact(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find("://") {
        let scheme_is_http = rest[..index].ends_with("http") || rest[..index].ends_with("https");
        let (head, tail) = rest.split_at(index + 3);
        clean.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(at) if scheme_is_http || tail[..at].contains(':') => {
                clean.push_str("***");
                &tail[at..]
            }
            _ => tail,
        };
    }
    clean.push_str(rest);
    clean
}

#[cfg(test)]
mod tests {
    use super::{is_network_url, redact};

    #[test]
    fn hides_credentials_in_urls() {
        assert_eq!(
            redact("https://me:token@host/a.git"),
            "https://***@host/a.git"
        );
        assert_eq!(redact("https://token@host/a"), "https://***@host/a");
        assert_eq!(redact("ssh://git@host/a"), "ssh://git@host/a");
        assert_eq!(redact("git@host:a/b.git"), "git@host:a/b.git");
    }

    #[test]
    fn recognizes_network_urls() {
        assert!(is_network_url("git@github.com:a/b.git"));
        assert!(is_network_url("https://example.com/a"));
        assert!(!is_network_url("/srv/git/a.git"));
        assert!(!is_network_url("file:///srv/a.git"));
    }
}
