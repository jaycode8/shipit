use anyhow::Result;

use crate::app::App;
use crate::error::ShipitError;
use crate::git::branch::{RemoteBranch, split_remote_name};
use crate::git::remote::PushRequest;
use crate::safety;
use crate::ui::output;
use crate::workflows::publish::{push_branch, resolve_remote};

pub struct Target {
    pub reference: String,
    pub label: String,
}

pub fn resolve_target(app: &App, name: &str) -> Result<Target> {
    let target = |reference: String, label: &str| Target {
        reference,
        label: label.to_string(),
    };
    if app.git.local_branch_exists(name) {
        warn_if_behind(app, name)?;
        return Ok(target(format!("refs/heads/{name}"), name));
    }
    if app.git.ref_exists(&format!("refs/remotes/{name}")) {
        return Ok(target(format!("refs/remotes/{name}"), name));
    }
    if let Some(found) = find_remote_branch(app, name)? {
        app.ui
            .note(&format!("Using remote branch {}.", found.short_name()));
        return Ok(target(found.reference(), &found.short_name()));
    }
    let commit = format!("{name}^{{commit}}");
    if !name.starts_with('-')
        && app
            .git
            .succeeds(&["rev-parse", "--verify", "--quiet", &commit])
    {
        return Ok(target(name.to_string(), name));
    }
    Err(unknown_branch(name).into())
}

fn unknown_branch(name: &str) -> ShipitError {
    ShipitError::invalid(
        format!("no branch named '{name}' was found"),
        "Run `shipit fetch`, then check `shipit branch list --all`.",
    )
}

fn warn_if_behind(app: &App, branch: &str) -> Result<()> {
    let Some(upstream) = app.git.upstream_of(branch) else {
        return Ok(());
    };
    let tracking = format!("refs/remotes/{}", upstream.tracking_name());
    if app.git.ref_exists(&tracking) {
        let behind = app.git.commit_count(&format!("{branch}..{tracking}"))?;
        if behind > 0 {
            app.ui.warn(&format!(
                "Local '{branch}' is {behind} commit(s) behind {}.",
                upstream.tracking_name()
            ));
        }
    }
    Ok(())
}

pub fn find_remote_branch(app: &App, name: &str) -> Result<Option<RemoteBranch>> {
    let mut matches: Vec<RemoteBranch> = app
        .git
        .remote_branches()?
        .into_iter()
        .filter(|found| found.branch == name || found.short_name() == name)
        .collect();
    if matches.len() > 1 {
        let preferred = matches
            .iter()
            .position(|found| found.remote == app.settings.default_remote);
        let index = match preferred {
            Some(index) => index,
            None => {
                let names: Vec<String> = matches.iter().map(RemoteBranch::short_name).collect();
                app.ui.select(
                    "a remote branch",
                    "Use the full name, such as origin/feature.",
                    &names,
                    0,
                )?
            }
        };
        return Ok(Some(matches.swap_remove(index)));
    }
    Ok(matches.pop())
}

pub fn create(app: &App, name: &str, base: Option<&str>, switch: bool) -> Result<()> {
    app.git.validate_branch_name(name)?;
    if app.git.local_branch_exists(name) {
        return Err(ShipitError::invalid(
            format!("branch '{name}' already exists"),
            format!("Use `shipit branch switch {name}`."),
        )
        .into());
    }
    if !app.git.has_commits() {
        return Err(ShipitError::invalid(
            "there are no commits to branch from",
            "Create the first commit with `shipit init` or `shipit push`.",
        )
        .into());
    }
    let start = match base {
        Some(base) => resolve_target(app, base)?,
        None => Target {
            reference: "HEAD".into(),
            label: "HEAD".into(),
        },
    };
    let command: &[&str] = match switch {
        true => &["switch", "--no-track", "--create", name, &start.reference],
        false => &["branch", "--no-track", name, &start.reference],
    };
    app.git.run(command)?;
    if !app.ui.is_dry_run() {
        output::success(&format!("Created '{name}' from {}", start.label));
    }
    Ok(())
}

pub fn switch(app: &App, requested: Option<&str>) -> Result<()> {
    let name = match requested {
        Some(name) => name.to_string(),
        None => choose_branch_to_switch(app)?,
    };
    if app.git.local_branch_exists(&name) {
        app.git.run(&["switch", "--no-guess", &name])?;
    } else {
        let found = find_remote_branch(app, &name)?.ok_or_else(|| unknown_branch(&name))?;
        if app.git.local_branch_exists(&found.branch) {
            app.git.run(&["switch", "--no-guess", &found.branch])?;
        } else {
            create_tracking(app, &found, &found.branch)?;
        }
    }
    if !app.ui.is_dry_run() {
        let current = app.git.current_branch().unwrap_or(name);
        output::success(&format!("On branch '{current}'"));
    }
    Ok(())
}

fn choose_branch_to_switch(app: &App) -> Result<String> {
    let local = app.git.local_branches()?;
    let mut names: Vec<String> = local
        .iter()
        .filter(|branch| !branch.is_current)
        .map(|branch| branch.name.clone())
        .collect();
    names.extend(
        app.git
            .remote_branches()?
            .iter()
            .filter(|remote| !local.iter().any(|b| b.name == remote.branch))
            .map(RemoteBranch::short_name),
    );
    pick(app, "a branch to switch to", names)
}

fn pick(app: &App, what: &str, mut names: Vec<String>) -> Result<String> {
    if names.is_empty() {
        return Err(ShipitError::invalid(
            "there are no other branches to choose",
            "Create one with `shipit branch create <name>`.",
        )
        .into());
    }
    let index = app
        .ui
        .select(what, "Pass the branch name as an argument.", &names, 0)?;
    Ok(names.swap_remove(index))
}

fn create_tracking(app: &App, remote: &RemoteBranch, local: &str) -> Result<()> {
    app.git
        .run(&["switch", "--create", local, "--track", &remote.reference()])
}

pub fn track(app: &App, requested: &str, local: Option<&str>) -> Result<()> {
    let name = requested.strip_prefix("refs/remotes/").unwrap_or(requested);
    let found = split_remote_name(name, &app.git.remotes()?).ok_or_else(|| {
        ShipitError::invalid(
            format!("'{name}' does not name a branch on a configured remote"),
            "Use the form <remote>/<branch>, such as origin/feat/payment-api.",
        )
    })?;
    let local = local.unwrap_or(&found.branch);
    app.git.validate_branch_name(local)?;
    if app.git.local_branch_exists(local) {
        return Err(ShipitError::invalid(
            format!("local branch '{local}' already exists"),
            format!("Use `shipit branch switch {local}`, or pass --name."),
        )
        .into());
    }
    app.git.fetch(Some(&found.remote), false)?;
    if !app.ui.is_dry_run() && !app.git.ref_exists(&found.reference()) {
        return Err(unknown_branch(name).into());
    }
    create_tracking(app, &found, local)?;
    if !app.ui.is_dry_run() {
        output::success(&format!("'{local}' now tracks {name}"));
    }
    Ok(())
}

pub fn rename(app: &App, names: &[String]) -> Result<()> {
    let (old, new) = match names {
        [new] => (app.git.require_branch()?, new.clone()),
        [old, new] => (old.clone(), new.clone()),
        _ => unreachable!("clap limits the count"),
    };
    app.git.validate_branch_name(&new)?;
    if !app.git.local_branch_exists(&old) {
        return Err(unknown_branch(&old).into());
    }
    if app.git.local_branch_exists(&new) {
        return Err(ShipitError::invalid(
            format!("branch '{new}' already exists"),
            "Choose another name.",
        )
        .into());
    }
    if safety::is_protected(app, &old) {
        app.ui
            .approve(&format!("Rename the protected branch '{old}'?"))?;
    }
    let upstream = app.git.upstream_of(&old);
    app.git.run(&["branch", "--move", &old, &new])?;
    if !app.ui.is_dry_run() {
        output::success(&format!("Renamed '{old}' to '{new}'"));
        if let Some(upstream) = upstream.filter(|u| u.remote != ".") {
            app.ui.note(&format!(
                "The remote still has {}. Run `shipit branch publish {new}`; \
                 delete the old one only when nobody needs it.",
                upstream.tracking_name()
            ));
        }
    }
    Ok(())
}

pub fn delete_local(app: &App, requested: Option<&str>, force: bool) -> Result<()> {
    let name = match requested {
        Some(name) => name.to_string(),
        None => choose_branch_to_delete(app)?,
    };
    if app.git.current_branch().as_deref() == Some(name.as_str()) {
        return Err(ShipitError::refused(
            format!("'{name}' is checked out and cannot be deleted"),
            "Switch to another branch first.",
        )
        .into());
    }
    if !app.git.local_branch_exists(&name) {
        return Err(ShipitError::invalid(
            format!("there is no local branch '{name}'"),
            "To delete a branch on the remote, add --remote.",
        )
        .into());
    }
    if !force && !is_merged(app, &name) {
        return Err(ShipitError::refused(
            format!("'{name}' has commits that are not merged"),
            "Merge it first, or pass --force if you are willing to lose them.",
        )
        .into());
    }
    if safety::is_protected(app, &name) {
        app.ui.warn(&format!("'{name}' is a protected branch."));
    }
    app.ui.approve(&format!("Delete local branch '{name}'?"))?;
    let tip = app
        .git
        .read(&["rev-parse", "--short", &format!("refs/heads/{name}")])?;
    let flag = if force { "-D" } else { "-d" };
    app.git.run(&["branch", flag, &name])?;
    if !app.ui.is_dry_run() {
        output::success(&format!("Deleted '{name}'"));
        app.ui
            .note(&format!("To restore it: git branch {name} {tip}"));
    }
    Ok(())
}

fn is_merged(app: &App, name: &str) -> bool {
    let upstream = app
        .git
        .upstream_of(name)
        .filter(|u| u.remote != ".")
        .map(|u| format!("refs/remotes/{}", u.tracking_name()))
        .filter(|reference| app.git.ref_exists(reference));
    let base = upstream.as_deref().unwrap_or("HEAD");
    app.git.succeeds(&[
        "merge-base",
        "--is-ancestor",
        &format!("refs/heads/{name}"),
        base,
    ])
}

fn choose_branch_to_delete(app: &App) -> Result<String> {
    let names = app
        .git
        .local_branches()?
        .into_iter()
        .filter(|branch| !branch.is_current)
        .map(|branch| branch.name)
        .collect();
    pick(app, "a branch to delete", names)
}

pub fn delete_remote(app: &App, requested: Option<&str>) -> Result<()> {
    if app.git.remotes()?.is_empty() {
        return Err(ShipitError::invalid(
            "no remote is configured",
            "There is no remote branch to delete.",
        )
        .into());
    }
    let name = match requested {
        Some(name) => name.to_string(),
        None => {
            let names = app.git.remote_branches()?;
            pick(
                app,
                "a remote branch to delete",
                names.iter().map(RemoteBranch::short_name).collect(),
            )?
        }
    };
    let target = match split_remote_name(&name, &app.git.remotes()?) {
        Some(found) if !app.git.local_branch_exists(&name) => found,
        _ => RemoteBranch {
            remote: resolve_remote(app, &name, None)?.remote,
            branch: name,
        },
    };
    app.git.validate_branch_name(&target.branch)?;
    if safety::is_protected(app, &target.branch) {
        return Err(ShipitError::refused(
            format!(
                "Shipit will not delete the protected remote branch '{}'",
                target.branch
            ),
            "Use your Git host if this is really intended.",
        )
        .into());
    }
    let sha = app
        .git
        .remote_head(&target.remote, &target.branch)?
        .ok_or_else(|| unknown_branch(&target.short_name()))?;
    if app.git.remote_default_branch(&target.remote)?.as_deref() == Some(&target.branch) {
        return Err(ShipitError::refused(
            format!("'{}' is the remote's default branch", target.branch),
            "Change the default branch on the server first.",
        )
        .into());
    }
    let short = &sha[..sha.len().min(8)];
    app.ui.warn("Other people may be using this branch.");
    app.ui.approve(&format!(
        "Delete {} (at {short}) from the remote?",
        target.short_name()
    ))?;
    app.git
        .delete_remote_branch(&target.remote, &target.branch, &sha)?;
    if !app.ui.is_dry_run() {
        output::success(&format!("Deleted {} on the remote", target.short_name()));
    }
    Ok(())
}

pub fn publish(app: &App, requested: Option<&str>, remote: Option<&str>) -> Result<()> {
    let name = match requested {
        Some(name) => name.to_string(),
        None => app.git.require_branch()?,
    };
    if !app.git.local_branch_exists(&name) {
        return Err(unknown_branch(&name).into());
    }
    let destination = resolve_remote(app, &name, remote)?;
    safety::guard_protected_push(app, &name)?;
    if let Some(url) = &destination.new_url {
        app.git.add_remote(&destination.remote, url)?;
    }
    push_branch(
        app,
        &PushRequest {
            remote: &destination.remote,
            local: &name,
            destination: &name,
            set_upstream: true,
            force_with_lease: false,
        },
    )?;
    if !app.ui.is_dry_run() {
        output::success(&format!(
            "Published '{name}' to {}/{name}",
            destination.remote
        ));
    }
    Ok(())
}
