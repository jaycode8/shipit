use anyhow::Result;
use console::style;

use crate::app::App;
use crate::cli::{BranchAction, BranchArgs};
use crate::ui::output;
use crate::workflows::collaboration;

#[derive(Clone, Copy)]
enum Listing {
    Local,
    Remote,
    All,
}

pub fn execute(app: &App, args: BranchArgs) -> Result<()> {
    app.git.require_repository()?;
    let Some(action) = args.action else {
        return list(app, Listing::Local);
    };
    match action {
        BranchAction::List { remote, all } => {
            let listing = match (remote, all) {
                (true, _) => Listing::Remote,
                (_, true) => Listing::All,
                _ => Listing::Local,
            };
            list(app, listing)
        }
        BranchAction::Current => {
            output::line(&app.git.require_branch()?);
            Ok(())
        }
        BranchAction::Create {
            name,
            base,
            no_switch,
            publish,
        } => {
            collaboration::create(app, &name, base.as_deref(), !no_switch)?;
            match publish {
                true if app.ui.is_dry_run() => {
                    app.ui.note(&format!("Then '{name}' would be published."));
                    Ok(())
                }
                true => collaboration::publish(app, Some(&name), None),
                false => Ok(()),
            }
        }
        BranchAction::Switch { name } => collaboration::switch(app, name.as_deref()),
        BranchAction::Rename { names } => collaboration::rename(app, &names),
        BranchAction::Delete {
            name, remote: true, ..
        } => collaboration::delete_remote(app, name.as_deref()),
        BranchAction::Delete { name, force, .. } => {
            collaboration::delete_local(app, name.as_deref(), force)
        }
        BranchAction::Publish { name, remote } => {
            collaboration::publish(app, name.as_deref(), remote.as_deref())
        }
        BranchAction::Track {
            remote_branch,
            name,
        } => collaboration::track(app, &remote_branch, name.as_deref()),
    }
}

fn list(app: &App, listing: Listing) -> Result<()> {
    if matches!(listing, Listing::Local | Listing::All) {
        list_local(app)?;
    }
    if matches!(listing, Listing::All) {
        output::blank();
    }
    if matches!(listing, Listing::Remote | Listing::All) {
        output::heading("Remote branches");
        let branches = app.git.remote_branches()?;
        if branches.is_empty() {
            app.ui.note("  none known; try `shipit fetch`");
        }
        for branch in branches {
            output::line(&format!("  {}", branch.short_name()));
        }
    }
    Ok(())
}

fn list_local(app: &App) -> Result<()> {
    output::heading("Local branches");
    let branches = app.git.local_branches()?;
    if branches.is_empty() {
        app.ui.note("  none yet; create the first commit");
    }
    let width = branches.iter().map(|b| b.name.len()).max().unwrap_or(0);
    for branch in branches {
        let marker = if branch.is_current { "*" } else { " " };
        let padded = format!("{:<width$}", branch.name);
        let name = match branch.is_current {
            true => style(padded).green().bold(),
            false => style(padded),
        };
        let tracking = match &branch.upstream {
            Some(upstream) => format!("→ {upstream} {}", branch.tracking),
            None => "(no upstream)".to_string(),
        };
        output::line(&format!("{marker} {name}  {}", style(tracking).dim()));
    }
    Ok(())
}
