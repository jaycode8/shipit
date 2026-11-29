use anyhow::Result;
use console::Style;

use crate::app::App;
use crate::cli::StatusArgs;
use crate::git::remote::redact;
use crate::git::repository::{Change, Status};
use crate::ui::output;

pub fn execute(app: &App, args: StatusArgs) -> Result<()> {
    let root = app.git.require_repository()?;
    if args.fetch && !app.git.remotes()?.is_empty() {
        app.git.fetch(None, false)?;
    }
    let status = app.git.status()?;
    output::title("🚀 Shipit status");
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    output::field("Repository", &name);
    output::field(
        "Branch",
        status.branch.as_deref().unwrap_or("(detached HEAD)"),
    );
    show_remotes(app)?;
    show_tracking(&status);
    output::field("Working tree", working_tree_state(app, &status));
    show_changes("Staged", &status.staged, Style::new().green());
    show_changes("Unstaged", &status.unstaged, Style::new().yellow());
    show_paths("Untracked", &status.untracked, '?', Style::new().red());
    show_paths("Conflicts", &status.conflicted, '!', Style::new().red());
    show_advice(app, &status);
    Ok(())
}

fn show_remotes(app: &App) -> Result<()> {
    let remotes = app.git.remotes()?;
    if remotes.is_empty() {
        output::field("Remote", "none configured");
    } else if !remotes.contains(&app.settings.default_remote) {
        app.ui.warn(&format!(
            "No '{}' remote is configured.",
            app.settings.default_remote
        ));
    }
    for remote in remotes {
        let url = app.git.remote_url(&remote).unwrap_or_default();
        output::field("Remote", &format!("{remote} → {}", redact(&url)));
    }
    Ok(())
}

fn show_tracking(status: &Status) {
    let Some(upstream) = &status.upstream else {
        output::field("Upstream", "none");
        return;
    };
    output::field("Upstream", upstream);
    match status.ahead_behind {
        Some((ahead, behind)) => output::field(
            "Ahead/behind",
            &format!("↑{ahead} ↓{behind} (as of last fetch)"),
        ),
        None => output::field("Ahead/behind", "unknown; the upstream ref is missing"),
    }
}

fn working_tree_state(app: &App, status: &Status) -> &'static str {
    match app.git.operation_in_progress() {
        Some("merge") => "merge in progress",
        Some("rebase") => "rebase in progress",
        Some("cherry-pick") => "cherry-pick in progress",
        Some("revert") => "revert in progress",
        _ if !status.conflicted.is_empty() => "conflicted",
        _ if status.is_clean() => "clean",
        _ => "has changes",
    }
}

fn show_changes(label: &str, changes: &[Change], color: Style) {
    if changes.is_empty() {
        return;
    }
    output::blank();
    output::heading(&format!("{label} ({})", changes.len()));
    output::files(changes.iter().map(|c| (c.status, c.path.as_str())), color);
}

fn show_paths(label: &str, paths: &[String], code: char, color: Style) {
    if paths.is_empty() {
        return;
    }
    output::blank();
    output::heading(&format!("{label} ({})", paths.len()));
    output::files(paths.iter().map(|path| (code, path.as_str())), color);
}

fn show_advice(app: &App, status: &Status) {
    if status.is_diverged() {
        output::blank();
        app.ui
            .warn("Diverged from upstream. Use `shipit sync --rebase` or `--merge`.");
    } else if matches!(status.ahead_behind, Some((0, behind)) if behind > 0) {
        output::blank();
        app.ui.note("Behind upstream: run `shipit sync`.");
    }
}
