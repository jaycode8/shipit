use std::fs::{self, File};
use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::{Context, Result};
use clap::ValueEnum;

use crate::error::ShipitError;
use crate::git::Git;
use crate::git::repository::Change;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CommitType {
    Feat,
    Fix,
    Refactor,
    Docs,
    Style,
    Test,
    Chore,
    Perf,
    Build,
    Ci,
    Revert,
}

impl CommitType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Feat => "feat",
            Self::Fix => "fix",
            Self::Refactor => "refactor",
            Self::Docs => "docs",
            Self::Style => "style",
            Self::Test => "test",
            Self::Chore => "chore",
            Self::Perf => "perf",
            Self::Build => "build",
            Self::Ci => "ci",
            Self::Revert => "revert",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Feat => "New functionality",
            Self::Fix => "Bug fixes",
            Self::Refactor => "Code restructuring",
            Self::Docs => "Documentation",
            Self::Style => "Formatting",
            Self::Test => "Testing",
            Self::Chore => "Maintenance",
            Self::Perf => "Performance",
            Self::Build => "Build system",
            Self::Ci => "CI/CD changes",
            Self::Revert => "Reverting changes",
        }
    }
}

pub fn is_conventional(message: &str) -> bool {
    let header = message.lines().next().unwrap_or_default();
    let Some((prefix, description)) = header.split_once(": ") else {
        return false;
    };
    let prefix = prefix.strip_suffix('!').unwrap_or(prefix);
    let name = match prefix.split_once('(') {
        Some((name, scope)) if scope.len() > 1 && scope.ends_with(')') => name,
        Some(_) => return false,
        None => prefix,
    };
    !description.trim().is_empty()
        && CommitType::value_variants()
            .iter()
            .any(|kind| kind.name() == name)
}

pub fn format_message(
    commit_type: Option<CommitType>,
    scope: Option<&str>,
    message: &str,
) -> Result<String> {
    let message = message.trim();
    if message.is_empty() {
        return Err(ShipitError::invalid(
            "the commit message is empty",
            "Describe the change with --message.",
        )
        .into());
    }
    let scope = scope.map(str::trim).filter(|scope| !scope.is_empty());
    let Some(kind) = commit_type else {
        return match scope {
            Some(_) => Err(ShipitError::invalid(
                "a scope needs a commit type",
                "Add --type, for example --type feat.",
            )
            .into()),
            None => Ok(message.to_string()),
        };
    };
    if is_conventional(message) {
        return Err(ShipitError::invalid(
            "the message already has a Conventional Commit prefix",
            "Drop --type and --scope, or remove the prefix from the message.",
        )
        .into());
    }
    match scope {
        Some(scope) if scope.contains(['(', ')', '\n', ':']) => Err(ShipitError::invalid(
            "the scope contains reserved characters",
            "Use a short name such as auth or api.",
        )
        .into()),
        Some(scope) => Ok(format!("{}({scope}): {message}", kind.name())),
        None => Ok(format!("{}: {message}", kind.name())),
    }
}

pub struct IndexSnapshot {
    path: PathBuf,
    contents: Option<(Vec<u8>, SystemTime)>,
    armed: bool,
}

impl IndexSnapshot {
    pub fn keep(mut self) {
        self.armed = false;
    }

    fn restore(&self) -> std::io::Result<()> {
        match &self.contents {
            Some((bytes, modified)) => {
                fs::write(&self.path, bytes)?;
                File::options()
                    .write(true)
                    .open(&self.path)?
                    .set_modified(*modified)
            }
            None if self.path.exists() => fs::remove_file(&self.path),
            None => Ok(()),
        }
    }
}

impl Drop for IndexSnapshot {
    fn drop(&mut self) {
        if self.armed && self.restore().is_err() {
            eprintln!("warning: could not restore the Git index");
        }
    }
}

impl Git {
    pub fn snapshot_index(&self) -> Result<IndexSnapshot> {
        let path = self.git_path("index")?;
        let contents = if path.exists() {
            let modified = fs::metadata(&path)?.modified()?;
            let bytes = fs::read(&path).context("cannot back up the Git index")?;
            Some((bytes, modified))
        } else {
            None
        };
        Ok(IndexSnapshot {
            path,
            contents,
            armed: true,
        })
    }

    pub fn stage(&self, paths: &[String]) -> Result<()> {
        let mut args = vec!["add", "--all"];
        if !paths.is_empty() {
            args.push("--");
            args.extend(paths.iter().map(String::as_str));
        }
        self.run(&args)
    }

    pub fn staged_changes(&self) -> Result<Vec<Change>> {
        let records =
            self.read_records(&["diff", "--cached", "--name-status", "--no-renames", "-z"])?;
        Ok(records
            .chunks_exact(2)
            .map(|pair| Change {
                status: pair[0].chars().next().unwrap_or('M'),
                path: pair[1].clone(),
            })
            .collect())
    }

    pub fn ensure_identity(&self) -> Result<()> {
        if self.succeeds(&["var", "GIT_AUTHOR_IDENT"])
            && self.succeeds(&["var", "GIT_COMMITTER_IDENT"])
        {
            return Ok(());
        }
        Err(ShipitError::invalid(
            "Git does not know who you are",
            "Run `git config --global user.name \"Your Name\"` and \
             `git config --global user.email you@example.com`.",
        )
        .into())
    }

    pub fn commit(&self, message: &str) -> Result<()> {
        self.run(&["commit", "--quiet", "--message", message])
    }

    pub fn short_head(&self) -> Result<String> {
        self.read(&["rev-parse", "--short", "HEAD"])
    }
}

#[cfg(test)]
mod tests {
    use super::{CommitType, format_message, is_conventional};

    #[test]
    fn formats_with_and_without_scope() {
        let scoped = format_message(Some(CommitType::Feat), Some("auth"), "add JWT");
        assert_eq!(scoped.unwrap(), "feat(auth): add JWT");
        let plain = format_message(Some(CommitType::Fix), Some("  "), "resolve expiry");
        assert_eq!(plain.unwrap(), "fix: resolve expiry");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(format_message(None, Some("api"), "text").is_err());
        assert!(format_message(Some(CommitType::Fix), None, " ").is_err());
        assert!(format_message(Some(CommitType::Fix), None, "feat: twice").is_err());
        assert!(format_message(Some(CommitType::Fix), Some("a)b"), "x").is_err());
    }

    #[test]
    fn recognizes_conventional_headers() {
        assert!(is_conventional("docs(api): update"));
        assert!(is_conventional("feat!: drop v1"));
        assert!(!is_conventional("update: things"));
        assert!(!is_conventional("feat(): empty"));
        assert!(!is_conventional("plain message"));
    }
}
