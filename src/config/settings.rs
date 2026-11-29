use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::ValueEnum;
use serde::Deserialize;

use crate::git::commit::CommitType;

pub const REPOSITORY_FILE: &str = ".shipit.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncStrategy {
    FfOnly,
    Merge,
    Rebase,
}

#[derive(Debug)]
pub struct Settings {
    pub default_branch: String,
    pub default_remote: String,
    pub default_commit_type: Option<CommitType>,
    pub protected_branches: Vec<String>,
    pub sync_strategy: SyncStrategy,
    pub interactive: bool,
    pub secret_patterns: Vec<String>,
    pub secret_allow: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_branch: "main".into(),
            default_remote: "origin".into(),
            default_commit_type: None,
            protected_branches: ["main", "master", "develop"].map(String::from).into(),
            sync_strategy: SyncStrategy::FfOnly,
            interactive: true,
            secret_patterns: Vec::new(),
            secret_allow: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    default_branch: Option<String>,
    default_remote: Option<String>,
    default_commit_type: Option<String>,
    protected_branches: Option<Vec<String>>,
    sync_strategy: Option<SyncStrategy>,
    interactive: Option<bool>,
    secret_patterns: Option<Vec<String>>,
    secret_allow: Option<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Global,
    Repository,
}

impl Settings {
    pub fn load(repository_root: &Path) -> Result<Self> {
        let mut settings = Self::default();
        if let Some(path) = global_path() {
            settings.apply_file(&path, Scope::Global)?;
        }
        settings.apply_file(&repository_root.join(REPOSITORY_FILE), Scope::Repository)?;
        Ok(settings)
    }

    fn apply_file(&mut self, path: &Path, scope: Scope) -> Result<()> {
        if !path.is_file() {
            return Ok(());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        self.apply_text(&text, scope)
            .with_context(|| format!("invalid configuration in {}", path.display()))
    }

    fn apply_text(&mut self, text: &str, scope: Scope) -> Result<()> {
        let layer: Layer = toml::from_str(text)?;
        if let Some(value) = layer.default_branch {
            self.default_branch = value;
        }
        if let Some(value) = layer.default_remote {
            anyhow::ensure!(
                !value.is_empty() && !value.starts_with('-'),
                "default_remote must be a remote name"
            );
            self.default_remote = value;
        }
        if let Some(value) = layer.default_commit_type {
            let parsed = CommitType::from_str(&value, true)
                .map_err(|_| anyhow::anyhow!("unknown commit type '{value}'"))?;
            self.default_commit_type = Some(parsed);
        }
        if let Some(value) = layer.sync_strategy {
            self.sync_strategy = value;
        }
        self.apply_safety(
            scope,
            layer.protected_branches,
            layer.secret_patterns,
            layer.secret_allow,
        );
        if let Some(value) = layer.interactive {
            self.interactive = match scope {
                Scope::Global => value,
                Scope::Repository => self.interactive && value,
            };
        }
        Ok(())
    }

    fn apply_safety(
        &mut self,
        scope: Scope,
        protected: Option<Vec<String>>,
        patterns: Option<Vec<String>>,
        allow: Option<Vec<String>>,
    ) {
        match scope {
            Scope::Global => {
                if let Some(value) = protected {
                    self.protected_branches = value;
                }
                self.secret_allow = allow.unwrap_or_default();
            }
            Scope::Repository => {
                self.protected_branches
                    .extend(protected.unwrap_or_default());
                if allow.is_some() {
                    eprintln!("warning: secret_allow is only honored in the global config");
                }
            }
        }
        self.secret_patterns.extend(patterns.unwrap_or_default());
    }
}

fn global_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("SHIPIT_CONFIG") {
        return Some(path.into());
    }
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".config")))?;
    Some(base.join("shipit/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::{Scope, Settings};

    #[test]
    fn repository_cannot_weaken_safety() {
        let mut settings = Settings::default();
        let text = "protected_branches = [\"release/*\"]\n\
                    secret_allow = [\"*\"]\ninteractive = true";
        settings.interactive = false;
        settings.apply_text(text, Scope::Repository).unwrap();
        assert!(settings.protected_branches.contains(&"main".to_string()));
        assert!(
            settings
                .protected_branches
                .contains(&"release/*".to_string())
        );
        assert!(settings.secret_allow.is_empty());
        assert!(!settings.interactive);
    }

    #[test]
    fn rejects_unknown_keys() {
        let result = Settings::default().apply_text("protected = []", Scope::Global);
        assert!(result.is_err());
    }
}
