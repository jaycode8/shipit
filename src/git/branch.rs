use anyhow::Result;

use crate::error::ShipitError;
use crate::git::Git;

#[derive(Debug)]
pub struct LocalBranch {
    pub name: String,
    pub is_current: bool,
    pub upstream: Option<String>,
    pub tracking: String,
}

#[derive(Debug)]
pub struct Upstream {
    pub remote: String,
    pub branch: String,
}

impl Upstream {
    pub fn tracking_name(&self) -> String {
        format!("{}/{}", self.remote, self.branch)
    }
}

#[derive(Debug, Clone)]
pub struct RemoteBranch {
    pub remote: String,
    pub branch: String,
}

impl RemoteBranch {
    pub fn short_name(&self) -> String {
        format!("{}/{}", self.remote, self.branch)
    }

    pub fn reference(&self) -> String {
        format!("refs/remotes/{}/{}", self.remote, self.branch)
    }
}

impl Git {
    pub fn validate_branch_name(&self, name: &str) -> Result<()> {
        let reference = format!("refs/heads/{name}");
        if name.starts_with('-')
            || name == "HEAD"
            || !self.succeeds(&["check-ref-format", &reference])
        {
            return Err(ShipitError::invalid(
                format!("'{name}' is not a valid branch name"),
                "Use a name such as feat/payment-api.",
            )
            .into());
        }
        Ok(())
    }

    pub fn ref_exists(&self, reference: &str) -> bool {
        self.succeeds(&["show-ref", "--verify", "--quiet", reference])
    }

    pub fn local_branch_exists(&self, name: &str) -> bool {
        self.ref_exists(&format!("refs/heads/{name}"))
    }

    pub fn local_branches(&self) -> Result<Vec<LocalBranch>> {
        let listing = self.read(&[
            "for-each-ref",
            "--format=%(HEAD)%09%(refname:strip=2)%09%(upstream:short)%09%(upstream:track)",
            "refs/heads",
        ])?;
        Ok(listing.lines().filter_map(parse_local_branch).collect())
    }

    pub fn remote_branches(&self) -> Result<Vec<RemoteBranch>> {
        let remotes = self.remotes()?;
        let listing = self.read(&["for-each-ref", "--format=%(refname)", "refs/remotes"])?;
        Ok(listing
            .lines()
            .filter_map(|line| line.strip_prefix("refs/remotes/"))
            .filter_map(|name| split_remote_name(name, &remotes))
            .filter(|found| found.branch != "HEAD")
            .collect())
    }

    pub fn upstream_of(&self, branch: &str) -> Option<Upstream> {
        let remote = self.probe(&["config", &format!("branch.{branch}.remote")])?;
        let merge = self.probe(&["config", &format!("branch.{branch}.merge")])?;
        let branch = merge.strip_prefix("refs/heads/")?.to_string();
        Some(Upstream { remote, branch })
    }

    pub fn commit_count(&self, range: &str) -> Result<usize> {
        let count = self.read(&["rev-list", "--count", range, "--"])?;
        Ok(count.trim().parse()?)
    }

    pub fn ahead_behind(&self, local: &str, other: &str) -> Result<(usize, usize)> {
        Ok((
            self.commit_count(&format!("{other}..{local}"))?,
            self.commit_count(&format!("{local}..{other}"))?,
        ))
    }
}

pub fn split_remote_name(name: &str, remotes: &[String]) -> Option<RemoteBranch> {
    remotes
        .iter()
        .filter_map(|remote| {
            let branch = name.strip_prefix(remote)?.strip_prefix('/')?;
            Some(RemoteBranch {
                remote: remote.clone(),
                branch: branch.to_string(),
            })
        })
        .max_by_key(|found| found.remote.len())
}

fn parse_local_branch(line: &str) -> Option<LocalBranch> {
    let mut fields = line.split('\t');
    let is_current = fields.next()? == "*";
    let name = fields.next()?.to_string();
    let upstream = fields.next().filter(|s| !s.is_empty()).map(String::from);
    let tracking = fields.next().unwrap_or_default().to_string();
    Some(LocalBranch {
        name,
        is_current,
        upstream,
        tracking,
    })
}
