use anyhow::Result;

use crate::app::App;
use crate::cli::StrategyArgs;
use crate::config::SyncStrategy;
use crate::error::ShipitError;
use crate::git::branch::split_remote_name;
use crate::git::operations::failed;
use crate::safety;
use crate::ui::output;
use crate::workflows::collaboration::{Target, resolve_target};

#[derive(Clone, Copy, PartialEq)]
pub enum FetchScope {
    AllRemotes,
    SourceRemote,
}

fn requested_strategy(args: StrategyArgs) -> Option<SyncStrategy> {
    match (args.rebase, args.merge, args.ff_only) {
        (true, _, _) => Some(SyncStrategy::Rebase),
        (_, true, _) => Some(SyncStrategy::Merge),
        (_, _, true) => Some(SyncStrategy::FfOnly),
        _ => None,
    }
}

fn require_clean(app: &App) -> Result<()> {
    app.git.ensure_idle()?;
    if app.git.status()?.has_tracked_changes() {
        return Err(ShipitError::refused(
            "you have uncommitted changes",
            "Commit them with `shipit push`, or set them aside with `git stash`. \
             Shipit never stashes or discards work for you.",
        )
        .into());
    }
    Ok(())
}

pub fn update(
    app: &App,
    source: Option<&str>,
    strategy: StrategyArgs,
    scope: FetchScope,
) -> Result<()> {
    app.git.require_repository()?;
    let current = app.git.require_branch()?;
    require_clean(app)?;
    let source = source.filter(|name| *name != current);
    ensure_has_source(app, &current, source)?;
    fetch_updates(app, &current, source, scope)?;
    let target = match source {
        Some(name) => source_target(app, name)?,
        None => upstream_target(app, &current)?,
    };
    if !app
        .git
        .succeeds(&["rev-parse", "--verify", "--quiet", &target.reference])
    {
        return Err(ShipitError::invalid(
            format!("{} does not exist locally", target.label),
            "It may have been deleted. Check `shipit branch list --all`.",
        )
        .into());
    }
    if app.ui.is_dry_run() {
        app.ui
            .note("The plan below uses information from your last fetch.");
    }
    let (ahead, behind) = app.git.ahead_behind("HEAD", &target.reference)?;
    match (ahead, behind) {
        (_, 0) => {
            output::success(&format!("Already up to date with {}", target.label));
            if source.is_none() && ahead > 0 {
                app.ui
                    .note(&format!("{ahead} commit(s) to push: run `shipit push`."));
            }
            Ok(())
        }
        (0, _) => {
            app.git
                .run(&["merge", "--ff-only", "--quiet", &target.reference])?;
            if !app.ui.is_dry_run() {
                output::success(&format!(
                    "Fast-forwarded {behind} commit(s) from {}",
                    target.label
                ));
            }
            Ok(())
        }
        _ => integrate_diverged(app, &target, strategy, (ahead, behind)),
    }
}

fn ensure_has_source(app: &App, current: &str, source: Option<&str>) -> Result<()> {
    if source.is_none() && app.git.upstream_of(current).is_none() {
        return Err(ShipitError::invalid(
            format!("'{current}' has no upstream branch"),
            format!(
                "Publish it with `shipit branch publish {current}`, \
                 or name a branch: `shipit sync main`."
            ),
        )
        .into());
    }
    Ok(())
}

fn source_remote(app: &App, current: &str, source: Option<&str>) -> Result<Option<String>> {
    let remotes = app.git.remotes()?;
    let remote = match source {
        Some(name) => split_remote_name(name, &remotes)
            .map(|found| found.remote)
            .or_else(|| app.git.upstream_of(name).map(|u| u.remote))
            .or_else(|| Some(app.settings.default_remote.clone())),
        None => app.git.upstream_of(current).map(|u| u.remote),
    };
    Ok(remote.filter(|name| remotes.contains(name)))
}

fn fetch_updates(app: &App, current: &str, source: Option<&str>, scope: FetchScope) -> Result<()> {
    if app.git.remotes()?.is_empty() {
        return Ok(());
    }
    let remote = source_remote(app, current, source)?;
    let selected = match scope {
        FetchScope::AllRemotes => None,
        FetchScope::SourceRemote if remote.is_none() => return Ok(()),
        FetchScope::SourceRemote => remote.as_deref(),
    };
    app.git.fetch(selected, false)?;
    if !app.ui.is_dry_run() {
        output::success("Fetched remote updates");
    }
    Ok(())
}

fn upstream_target(app: &App, current: &str) -> Result<Target> {
    let upstream = app
        .git
        .upstream_of(current)
        .ok_or_else(|| ShipitError::invalid("no upstream", "Publish the branch first."))?;
    Ok(match upstream.remote.as_str() {
        "." => Target {
            reference: format!("refs/heads/{}", upstream.branch),
            label: upstream.branch,
        },
        _ => Target {
            reference: format!("refs/remotes/{}", upstream.tracking_name()),
            label: upstream.tracking_name(),
        },
    })
}

fn source_target(app: &App, name: &str) -> Result<Target> {
    if !app.git.local_branch_exists(name) {
        let preferred = format!("{}/{name}", app.settings.default_remote);
        if app.git.ref_exists(&format!("refs/remotes/{preferred}")) {
            return Ok(Target {
                reference: format!("refs/remotes/{preferred}"),
                label: preferred,
            });
        }
        return resolve_target(app, name);
    }
    let tracked = app
        .git
        .upstream_of(name)
        .filter(|u| u.remote != ".")
        .map(|u| u.tracking_name());
    let candidates = [
        tracked,
        Some(format!("{}/{name}", app.settings.default_remote)),
    ];
    for label in candidates.into_iter().flatten() {
        let reference = format!("refs/remotes/{label}");
        if app.git.ref_exists(&reference) {
            let unpushed = app
                .git
                .commit_count(&format!("{reference}..refs/heads/{name}"))?;
            if unpushed > 0 {
                app.ui.warn(&format!(
                    "Local '{name}' has {unpushed} commit(s) not in {label}; \
                     they are not included."
                ));
            }
            return Ok(Target { reference, label });
        }
    }
    Ok(Target {
        reference: format!("refs/heads/{name}"),
        label: name.to_string(),
    })
}

fn integrate_diverged(
    app: &App,
    target: &Target,
    args: StrategyArgs,
    (ahead, behind): (usize, usize),
) -> Result<()> {
    app.ui.warn(&format!(
        "Histories have diverged from {}: {ahead} ahead, {behind} behind.",
        target.label
    ));
    let requested = requested_strategy(args);
    let mut strategy = requested.unwrap_or(app.settings.sync_strategy);
    if strategy == SyncStrategy::FfOnly
        && requested.is_none()
        && app.ui.is_interactive()
        && !app.ui.is_dry_run()
    {
        let choices = ["Stop here", "Rebase my commits", "Merge their commits"].map(String::from);
        strategy = match app.ui.select("How to proceed", "", &choices, 0)? {
            1 => SyncStrategy::Rebase,
            2 => SyncStrategy::Merge,
            _ => return Err(ShipitError::Cancelled.into()),
        };
    }
    match strategy {
        SyncStrategy::Rebase => rebase_onto(app, target),
        SyncStrategy::Merge => run_merge(app, target, &[]),
        SyncStrategy::FfOnly => Err(ShipitError::refused(
            "a fast-forward is not possible, so nothing was merged or rebased",
            "Choose explicitly with --rebase or --merge.",
        )
        .into()),
    }
}

pub fn merge(app: &App, branch: &str, no_ff: bool, ff_only: bool) -> Result<()> {
    app.git.require_repository()?;
    let current = app.git.require_branch()?;
    require_clean(app)?;
    let target = distinct_target(app, branch, &current)?;
    let incoming = app
        .git
        .commit_count(&format!("HEAD..{}", target.reference))?;
    if incoming == 0 {
        output::success(&format!("{} is already merged", target.label));
        return Ok(());
    }
    let mut flags = Vec::new();
    if no_ff {
        flags.push("--no-ff");
    }
    if ff_only {
        flags.push("--ff-only");
    }
    run_merge(app, &target, &flags)
}

pub fn rebase(app: &App, branch: &str) -> Result<()> {
    app.git.require_repository()?;
    let current = app.git.require_branch()?;
    require_clean(app)?;
    let target = distinct_target(app, branch, &current)?;
    let incoming = app
        .git
        .commit_count(&format!("HEAD..{}", target.reference))?;
    if incoming == 0 {
        output::success(&format!("Already based on {}", target.label));
        return Ok(());
    }
    rebase_onto(app, &target)
}

fn distinct_target(app: &App, branch: &str, current: &str) -> Result<Target> {
    if branch == current {
        return Err(ShipitError::invalid(
            "source and current branch are the same",
            "Name a different branch.",
        )
        .into());
    }
    resolve_target(app, branch)
}

fn run_merge(app: &App, target: &Target, flags: &[&str]) -> Result<()> {
    let mut args = vec!["merge", "--no-edit"];
    args.extend(flags);
    args.push(&target.reference);
    integrate(app, "merge", &args)?;
    if !app.ui.is_dry_run() {
        output::success(&format!("Merged {}", target.label));
    }
    Ok(())
}

fn published_commits(app: &App, onto: &str) -> Result<usize> {
    let replayed = app.git.commit_count(&format!("{onto}..HEAD"))?;
    let local_only: usize = app
        .git
        .read(&["rev-list", "--count", "HEAD", "--not", onto, "--remotes"])?
        .trim()
        .parse()?;
    Ok(replayed.saturating_sub(local_only))
}

fn rebase_onto(app: &App, target: &Target) -> Result<()> {
    let published = published_commits(app, &target.reference)?;
    if published > 0 {
        let current = app.git.require_branch()?;
        if safety::is_protected(app, &current) {
            return Err(ShipitError::refused(
                format!("rebasing would rewrite published history on '{current}'"),
                "Merge instead.",
            )
            .into());
        }
        app.ui.warn(&format!(
            "{published} commit(s) are already on a remote. Rebasing rewrites them."
        ));
        app.ui.warn(
            "Coordinate with collaborators; pushing will need `shipit push --force-with-lease`.",
        );
        app.ui.approve("Rewrite published commits?")?;
    }
    integrate(app, "rebase", &["rebase", &target.reference])?;
    if !app.ui.is_dry_run() {
        output::success(&format!("Rebased onto {}", target.label));
    }
    Ok(())
}

fn integrate(app: &App, operation: &str, args: &[&str]) -> Result<()> {
    let Some(result) = app.git.attempt(args)? else {
        return Ok(());
    };
    if result.status.success() {
        return Ok(());
    }
    let conflicts = app.git.status()?.conflicted;
    if conflicts.is_empty() {
        return Err(failed(args, &result).into());
    }
    let files: Vec<String> = conflicts
        .iter()
        .map(|path| format!("  {}", output::printable(path)))
        .collect();
    Err(ShipitError::Conflict {
        operation: operation.to_string(),
        files: files.join("\n"),
        hint: format!(
            "Nothing was discarded.\n  1. Edit each file and remove the conflict markers.\n  \
             2. Run `git add <file>` for each one.\n  \
             3. Run `git {operation} --continue`.\n  \
             To back out instead: `git {operation} --abort`."
        ),
    }
    .into())
}
