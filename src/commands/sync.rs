use anyhow::Result;

use crate::app::App;
use crate::cli::{FetchArgs, MergeArgs, PullArgs, RebaseArgs, SyncArgs};
use crate::error::ShipitError;
use crate::ui::output;
use crate::workflows::synchronize::{self, FetchScope};

pub fn sync(app: &App, args: SyncArgs) -> Result<()> {
    synchronize::update(
        app,
        args.branch.as_deref(),
        args.strategy,
        FetchScope::AllRemotes,
    )
}

pub fn pull(app: &App, args: PullArgs) -> Result<()> {
    synchronize::update(app, None, args.strategy, FetchScope::SourceRemote)
}

pub fn merge(app: &App, args: MergeArgs) -> Result<()> {
    synchronize::merge(app, &args.branch, args.no_ff, args.ff_only)
}

pub fn rebase(app: &App, args: RebaseArgs) -> Result<()> {
    synchronize::rebase(app, &args.branch)
}

pub fn fetch(app: &App, args: FetchArgs) -> Result<()> {
    app.git.require_repository()?;
    let remotes = app.git.remotes()?;
    if remotes.is_empty() {
        return Err(ShipitError::invalid(
            "no remote is configured",
            "Run `shipit init --remote <url>`.",
        )
        .into());
    }
    if let Some(name) = &args.remote
        && !remotes.contains(name)
    {
        return Err(ShipitError::invalid(
            format!("there is no remote named '{name}'"),
            "List remotes with `git remote -v`.",
        )
        .into());
    }
    app.git.fetch(args.remote.as_deref(), args.prune)?;
    if !app.ui.is_dry_run() {
        output::success("Fetched remote updates");
    }
    Ok(())
}
