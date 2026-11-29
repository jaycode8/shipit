use std::path::PathBuf;

use anyhow::Result;

use crate::error::ShipitError;
use crate::git::Git;

#[derive(Debug, Default, Clone)]
pub struct Change {
    pub path: String,
    pub status: char,
}

#[derive(Debug, Default)]
pub struct Status {
    pub branch: Option<String>,
    pub has_commits: bool,
    pub upstream: Option<String>,
    pub ahead_behind: Option<(usize, usize)>,
    pub staged: Vec<Change>,
    pub unstaged: Vec<Change>,
    pub untracked: Vec<String>,
    pub conflicted: Vec<String>,
}

impl Status {
    pub fn is_clean(&self) -> bool {
        !self.has_tracked_changes() && self.untracked.is_empty()
    }

    pub fn has_tracked_changes(&self) -> bool {
        !(self.staged.is_empty() && self.unstaged.is_empty() && self.conflicted.is_empty())
    }

    pub fn is_diverged(&self) -> bool {
        matches!(self.ahead_behind, Some((ahead, behind)) if ahead > 0 && behind > 0)
    }

    pub fn changed_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = self
            .staged
            .iter()
            .chain(&self.unstaged)
            .map(|change| change.path.clone())
            .chain(self.untracked.iter().cloned())
            .chain(self.conflicted.iter().cloned())
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }

    fn parse(records: &[String]) -> Self {
        let mut status = Self::default();
        let mut records = records.iter();
        while let Some(record) = records.next() {
            let Some((kind, rest)) = record.split_once(' ') else {
                continue;
            };
            match kind {
                "#" => status.parse_header(rest),
                "1" => status.parse_entry(rest, 8),
                "2" => {
                    status.parse_entry(rest, 9);
                    records.next();
                }
                "u" => {
                    if let Some(path) = rest.splitn(10, ' ').nth(9) {
                        status.conflicted.push(path.to_string());
                    }
                }
                "?" => status.untracked.push(rest.to_string()),
                _ => {}
            }
        }
        status
    }

    fn parse_header(&mut self, header: &str) {
        let Some((key, value)) = header.split_once(' ') else {
            return;
        };
        match key {
            "branch.oid" => self.has_commits = value != "(initial)",
            "branch.head" if value != "(detached)" => self.branch = Some(value.to_string()),
            "branch.upstream" => self.upstream = Some(value.to_string()),
            "branch.ab" => {
                let mut counts = value
                    .split(' ')
                    .filter_map(|count| count.get(1..)?.parse().ok());
                self.ahead_behind = counts.next().zip(counts.next());
            }
            _ => {}
        }
    }

    fn parse_entry(&mut self, rest: &str, fields: usize) {
        let parts: Vec<&str> = rest.splitn(fields, ' ').collect();
        let (Some(codes), Some(path)) = (parts.first(), parts.get(fields - 1)) else {
            return;
        };
        let mut codes = codes.chars();
        let change = |status| Change {
            path: (*path).to_string(),
            status,
        };
        if let Some(code) = codes.next().filter(|code| *code != '.') {
            self.staged.push(change(code));
        }
        if let Some(code) = codes.next().filter(|code| *code != '.') {
            self.unstaged.push(change(code));
        }
    }
}

impl Git {
    pub fn worktree_root(&self) -> Option<PathBuf> {
        self.probe(&["rev-parse", "--show-toplevel"])
            .map(PathBuf::from)
    }

    pub fn require_repository(&self) -> Result<PathBuf> {
        self.worktree_root()
            .ok_or_else(|| ShipitError::NotARepository.into())
    }

    pub fn status(&self) -> Result<Status> {
        self.status_for(&[])
    }

    pub fn status_for(&self, paths: &[String]) -> Result<Status> {
        let mut args = vec![
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
            "--no-renames",
            "-z",
            "--",
        ];
        args.extend(paths.iter().map(String::as_str));
        Ok(Status::parse(&self.read_records(&args)?))
    }

    pub fn git_path(&self, name: &str) -> Result<PathBuf> {
        let path = self.read(&["rev-parse", "--git-path", name])?;
        Ok(self.directory().join(path))
    }

    pub fn operation_in_progress(&self) -> Option<&'static str> {
        [
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
            ("MERGE_HEAD", "merge"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
        ]
        .into_iter()
        .find(|(marker, _)| self.git_path(marker).is_ok_and(|path| path.exists()))
        .map(|(_, operation)| operation)
    }

    pub fn ensure_idle(&self) -> Result<()> {
        match self.operation_in_progress() {
            Some(operation) => Err(ShipitError::refused(
                format!("a {operation} is already in progress"),
                format!(
                    "Resolve any conflicts, then run `git {operation} --continue`, \
                     or cancel with `git {operation} --abort`."
                ),
            )
            .into()),
            None => Ok(()),
        }
    }

    pub fn current_branch(&self) -> Option<String> {
        self.probe(&["symbolic-ref", "--quiet", "--short", "HEAD"])
    }

    pub fn require_branch(&self) -> Result<String> {
        self.current_branch().ok_or_else(|| {
            ShipitError::refused(
                "HEAD is detached; there is no current branch",
                "Keep your work with `shipit branch create <name>`.",
            )
            .into()
        })
    }

    pub fn has_commits(&self) -> bool {
        self.succeeds(&["rev-parse", "--verify", "--quiet", "HEAD"])
    }
}

#[cfg(test)]
mod tests {
    use super::Status;

    #[test]
    fn parses_porcelain_records() {
        let records = [
            "# branch.oid abc",
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -1",
            "1 MM N... 100644 100644 100644 a b src/a file.rs",
            "u UU N... 100644 100644 100644 100644 a b c clash.txt",
            "? new.txt",
        ]
        .map(String::from);
        let status = Status::parse(&records);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.ahead_behind, Some((2, 1)));
        assert!(status.is_diverged());
        assert_eq!(status.staged[0].path, "src/a file.rs");
        assert_eq!(status.unstaged.len(), 1);
        assert_eq!(status.conflicted, ["clash.txt"]);
        assert_eq!(status.untracked, ["new.txt"]);
    }
}
