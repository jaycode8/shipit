use std::collections::HashSet;

use anyhow::Result;

use crate::app::App;
use crate::error::ShipitError;
use crate::git::Git;
use crate::git::repository::Change;
use crate::ui::output::printable;

const SENSITIVE_NAMES: [&str; 22] = [
    ".env",
    ".env.*",
    "*.env",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.ppk",
    "*.jks",
    "*.keystore",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".htpasswd",
    "credentials",
    "credentials.json",
    "service-account*.json",
];
const SECRET_DOCUMENTS: [&str; 4] = [
    "secrets.json",
    "secrets.yml",
    "secrets.yaml",
    "secrets.toml",
];
const TEMPLATE_SUFFIXES: [&str; 4] = [".example", ".sample", ".template", ".dist"];
const PRIVATE_KEY_HEADER: &str = "^-----BEGIN ([A-Z0-9]+ )*PRIVATE KEY( BLOCK)?-----";

#[derive(Clone, Copy)]
pub enum ContentSource {
    Index,
    WorkingTree,
}

pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut backtrack = None;
    while t < text.len() {
        if pattern.get(p) == Some(&'*') {
            backtrack = Some((p, t));
            p += 1;
        } else if pattern.get(p).is_some_and(|&c| c == '?' || c == text[t]) {
            p += 1;
            t += 1;
        } else if let Some((star, matched)) = backtrack {
            p = star + 1;
            t = matched + 1;
            backtrack = Some((star, t));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

fn matches_path(pattern: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let candidate = if pattern.contains('/') { path } else { name };
    matches_pattern(
        &pattern.to_ascii_lowercase(),
        &candidate.to_ascii_lowercase(),
    )
}

fn has_sensitive_name(path: &str, extra: &[String]) -> bool {
    if extra.iter().any(|pattern| matches_path(pattern, path)) {
        return true;
    }
    let lower = path.to_ascii_lowercase();
    if TEMPLATE_SUFFIXES.iter().any(|end| lower.ends_with(end)) {
        return false;
    }
    SENSITIVE_NAMES
        .iter()
        .chain(&SECRET_DOCUMENTS)
        .any(|pattern| matches_path(pattern, path))
}

fn files_with_private_keys(git: &Git, source: ContentSource) -> Result<HashSet<String>> {
    let scope = match source {
        ContentSource::Index => "--cached",
        ContentSource::WorkingTree => "--untracked",
    };
    let args = [
        "grep",
        scope,
        "--files-with-matches",
        "--full-name",
        "-I",
        "-z",
        "-E",
        "-e",
        PRIVATE_KEY_HEADER,
        "--",
        ":/",
    ];
    let result = git.output(&args)?;
    match result.status.code() {
        Some(0 | 1) => Ok(result
            .stdout
            .split(|byte| *byte == 0)
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect()),
        _ => Err(crate::git::operations::failed(&args, &result).into()),
    }
}

pub fn find_sensitive(
    app: &App,
    git: &Git,
    changes: &[Change],
    source: ContentSource,
) -> Result<Vec<String>> {
    let with_keys = files_with_private_keys(git, source)?;
    Ok(changes
        .iter()
        .filter(|change| change.status != 'D')
        .map(|change| &change.path)
        .filter(|path| {
            with_keys.contains(*path) || has_sensitive_name(path, &app.settings.secret_patterns)
        })
        .filter(|path| {
            !app.settings
                .secret_allow
                .iter()
                .any(|pattern| matches_path(pattern, path))
        })
        .cloned()
        .collect())
}

pub fn guard_secrets(app: &App, found: &[String], allowed: bool) -> Result<()> {
    if found.is_empty() {
        return Ok(());
    }
    app.ui.warn("These files look sensitive:");
    for path in found {
        app.ui.warn(&format!("  {}", printable(path)));
    }
    app.ui
        .warn("This check is only a safety net, not a full secret scanner.");
    if allowed {
        return Ok(());
    }
    if app.ui.is_dry_run() {
        app.ui
            .warn("A real run would stop here without confirmation.");
        return Ok(());
    }
    if app.ui.is_interactive() && app.ui.ask("Commit these files anyway?", false)? {
        return Ok(());
    }
    Err(ShipitError::refused(
        "possible secrets would be committed",
        "Add them to .gitignore (use `git rm --cached <file>` if already tracked), \
         or pass --allow-secrets after checking them.",
    )
    .into())
}

pub fn is_protected(app: &App, branch: &str) -> bool {
    app.settings
        .protected_branches
        .iter()
        .any(|pattern| matches_pattern(pattern, branch))
}

pub fn guard_protected_push(app: &App, branch: &str) -> Result<()> {
    if !is_protected(app, branch) {
        return Ok(());
    }
    app.ui.warn(&format!("'{branch}' is a protected branch."));
    app.ui.approve(&format!("Push directly to '{branch}'?"))
}

#[cfg(test)]
mod tests {
    use super::{has_sensitive_name, matches_pattern};

    #[test]
    fn matches_wildcards() {
        assert!(matches_pattern("release/*", "release/1.0"));
        assert!(matches_pattern("*.p?m", "a.pem"));
        assert!(!matches_pattern("main", "maintenance"));
    }

    #[test]
    fn flags_common_secret_files() {
        for path in [
            ".env",
            "app/.env.local",
            "keys/id_rsa",
            "TLS.PEM",
            "prod.env",
        ] {
            assert!(has_sensitive_name(path, &[]), "{path}");
        }
        for path in [".env.example", "id_rsa.pub", "src/env.rs", "keyboard.rs"] {
            assert!(!has_sensitive_name(path, &[]), "{path}");
        }
        assert!(has_sensitive_name("a/token.txt", &["token.*".into()]));
    }
}
