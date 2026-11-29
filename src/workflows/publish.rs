use std::collections::HashSet;

use anyhow::Result;
use clap::ValueEnum;

use crate::app::App;
use crate::cli::{InitArgs, PushArgs};
use crate::error::ShipitError;
use crate::git::commit::{CommitType, format_message, is_conventional};
use crate::git::remote::{PushRequest, is_network_url, validate_url};
use crate::git::repository::{Change, Status};
use crate::safety::{self, ContentSource};
use crate::ui::output;

pub struct Destination {
    pub remote: String,
    pub new_url: Option<String>,
}

#[derive(Default)]
pub struct Selection {
    pub candidates: Vec<String>,
    pub to_stage: Option<Vec<String>>,
    pub restricted: bool,
}

pub struct CommitPlan<'a> {
    pub selection: &'a Selection,
    pub message: &'a str,
    pub allow_secrets: bool,
    pub approved_secrets: &'a [String],
    pub confirm: Option<&'a str>,
}

pub fn resolve_remote(app: &App, branch: &str, requested: Option<&str>) -> Result<Destination> {
    let remotes = app.git.remotes()?;
    let existing = |remote: String| Destination {
        remote,
        new_url: None,
    };
    if let Some(name) = requested {
        if remotes.iter().any(|remote| remote == name) {
            return Ok(existing(name.to_string()));
        }
        return Err(ShipitError::invalid(
            format!("there is no remote named '{name}'"),
            "List remotes with `git remote -v`.",
        )
        .into());
    }
    let configured = [
        app.git
            .probe(&["config", &format!("branch.{branch}.pushRemote")]),
        app.git.probe(&["config", "remote.pushDefault"]),
        app.git.upstream_of(branch).map(|upstream| upstream.remote),
        Some(app.settings.default_remote.clone()),
    ];
    if let Some(name) = configured
        .into_iter()
        .flatten()
        .find(|name| remotes.contains(name))
    {
        return Ok(existing(name));
    }
    match remotes.as_slice() {
        [] => request_new_remote(app),
        [only] => Ok(existing(only.clone())),
        several => {
            let choice = app.ui.select(
                "a remote",
                "Choose one with `shipit push --remote <name>`.",
                several,
                0,
            )?;
            Ok(existing(several[choice].clone()))
        }
    }
}

fn request_new_remote(app: &App) -> Result<Destination> {
    let hint = "Run `shipit init --remote <url>` to connect one.";
    if app.ui.is_dry_run() {
        return Err(ShipitError::invalid("no remote is configured", hint).into());
    }
    let url = app.ui.input("a remote URL", hint, None)?;
    validate_url(&url)?;
    Ok(Destination {
        remote: app.settings.default_remote.clone(),
        new_url: Some(url),
    })
}

pub fn push_branch(app: &App, request: &PushRequest) -> Result<()> {
    let url = app.git.remote_url(request.remote).unwrap_or_default();
    let may_prompt = app.ui.is_interactive() && is_network_url(&url);
    let message = format!("Pushing to {}…", request.remote);
    if may_prompt {
        app.ui.note(&message);
    }
    let progress = output::spinner(&message, !may_prompt && !app.ui.is_dry_run());
    let result = app.git.push(request);
    progress.finish_and_clear();
    result
}

pub fn select_changes(app: &App, status: &Status, files: &[String]) -> Result<Selection> {
    if files.is_empty() {
        return Ok(Selection {
            candidates: status.changed_paths(),
            to_stage: Some(Vec::new()),
            restricted: false,
        });
    }
    let selected = app.git.status_for(files)?;
    let candidates = selected.changed_paths();
    if candidates.is_empty() {
        return Err(ShipitError::invalid(
            "no changes match the paths given to --files",
            "Check the paths with `shipit status`. Ignored files are skipped.",
        )
        .into());
    }
    ensure_within(&candidates, &status.staged)?;
    let to_stage = selected
        .unstaged
        .iter()
        .map(|change| &change.path)
        .chain(&selected.untracked)
        .map(|path| format!(":(top,literal){path}"))
        .collect();
    Ok(Selection {
        candidates,
        to_stage: Some(to_stage),
        restricted: true,
    })
}

fn ensure_within(selected: &[String], staged: &[Change]) -> Result<()> {
    let selected: HashSet<&String> = selected.iter().collect();
    let outside: Vec<&str> = staged
        .iter()
        .filter(|change| !selected.contains(&change.path))
        .map(|change| change.path.as_str())
        .collect();
    if outside.is_empty() {
        return Ok(());
    }
    Err(ShipitError::refused(
        format!(
            "files outside your selection are already staged: {}",
            output::printable(&outside.join(", "))
        ),
        "Unstage them with `git restore --staged <path>` (or `git rm --cached <path>` \
         before the first commit), or include them in --files.",
    )
    .into())
}

pub fn commit_selection(app: &App, plan: &CommitPlan) -> Result<()> {
    let snapshot = match app.git.is_dry_run() {
        true => None,
        false => Some(app.git.snapshot_index()?),
    };
    match &plan.selection.to_stage {
        Some(paths) if plan.selection.restricted && paths.is_empty() => {}
        Some(paths) => app.git.stage(paths)?,
        None => {}
    }
    if snapshot.is_some() {
        inspect_staged(app, plan)?;
        output::success("Changes staged");
    }
    if let Some(question) = plan.confirm
        && app.ui.is_interactive()
        && !app.ui.assumes_yes()
        && !app.ui.is_dry_run()
        && !app.ui.ask(question, true)?
    {
        return Err(ShipitError::Cancelled.into());
    }
    app.git.commit(plan.message)?;
    if let Some(snapshot) = snapshot {
        snapshot.keep();
        output::success("Commit created");
    }
    Ok(())
}

fn inspect_staged(app: &App, plan: &CommitPlan) -> Result<()> {
    let staged = app.git.staged_changes()?;
    if staged.is_empty() {
        return Err(ShipitError::refused(
            "nothing was staged, so no empty commit was created",
            "Changes inside submodules must be committed there first.",
        )
        .into());
    }
    if plan.selection.restricted {
        ensure_within(&plan.selection.candidates, &staged)?;
    }
    let mut found = safety::find_sensitive(app, &app.git, &staged, ContentSource::Index)?;
    found.retain(|path| !plan.approved_secrets.contains(path));
    safety::guard_secrets(app, &found, plan.allow_secrets)
}

pub fn run(app: &App, args: &PushArgs) -> Result<()> {
    if app.git.worktree_root().is_none() {
        return offer_initialization(app, args);
    }
    let root = app.git.require_repository()?;
    app.git.ensure_idle()?;
    let branch = app.git.require_branch()?;
    let status = app.git.status()?;
    if !status.conflicted.is_empty() {
        return Err(ShipitError::refused(
            "there are unresolved conflicts",
            "Resolve them and `git add` the files before pushing.",
        )
        .into());
    }
    let destination = resolve_remote(app, &branch, args.remote.as_deref())?;
    let set_upstream = check_upstream(app, &branch, &destination.remote)?;
    let selection = choose_selection(app, &status, args)?;
    let committing = !selection.candidates.is_empty();
    if !committing
        && !has_unpushed_commits(app, &status, &destination, &branch)?
        && !args.force_with_lease
    {
        output::success("Nothing to ship. No empty commit was created.");
        return Ok(());
    }

    output::banner();
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    output::field("Repository", &name);
    output::field("Branch", &branch);
    output::field("Remote", &destination.remote);
    approve_destination(app, &branch, &destination.remote, args.force_with_lease)?;

    let message = match committing {
        true => {
            app.git.ensure_identity()?;
            Some(compose_message(app, args)?)
        }
        false => None,
    };
    if let Some(message) = &message {
        describe_commit(&selection, message);
        if app.ui.is_dry_run() {
            preview_secrets(app, &root, &selection, args.allow_secrets)?;
        }
    } else {
        app.ui
            .note("No changes to commit; pushing existing commits.");
    }
    output::blank();

    if let Some(url) = &destination.new_url {
        app.git.add_remote(&destination.remote, url)?;
    }
    if let Some(message) = &message {
        commit_selection(
            app,
            &CommitPlan {
                selection: &selection,
                message,
                allow_secrets: args.allow_secrets,
                approved_secrets: &[],
                confirm: Some("Commit and push?"),
            },
        )?;
    }
    let request = PushRequest {
        remote: &destination.remote,
        local: &branch,
        destination: &branch,
        set_upstream,
        force_with_lease: args.force_with_lease,
    };
    if let Err(failure) = push_branch(app, &request) {
        if message.is_some() {
            app.ui.warn(&format!(
                "Commit {} was created locally but was not pushed.",
                app.git.short_head()?
            ));
        }
        return Err(failure);
    }
    report_success(app, &destination.remote, &branch)
}

fn offer_initialization(app: &App, args: &PushArgs) -> Result<()> {
    if !app.ui.is_interactive()
        || app.ui.is_dry_run()
        || !app.ui.ask(
            "This is not a Git repository. Run `shipit init` now?",
            false,
        )?
    {
        return Err(ShipitError::NotARepository.into());
    }
    crate::workflows::initialize::run(
        app,
        &InitArgs {
            remote: None,
            remote_name: args.remote.clone(),
            replace_remote: false,
            branch: None,
            message: args.message.clone(),
            files: args.files.clone(),
            no_push: false,
            nested: false,
            allow_secrets: args.allow_secrets,
        },
    )
}

fn check_upstream(app: &App, branch: &str, remote: &str) -> Result<bool> {
    match app.git.upstream_of(branch) {
        None => Ok(true),
        Some(upstream) if upstream.remote == "." => Ok(true),
        Some(upstream) if upstream.remote == remote && upstream.branch != branch => {
            Err(ShipitError::refused(
                format!(
                    "'{branch}' tracks '{}', which has a different name",
                    upstream.tracking_name()
                ),
                format!("Run `shipit branch publish {branch}` to push it under its own name."),
            )
            .into())
        }
        Some(_) => Ok(false),
    }
}

fn choose_selection(app: &App, status: &Status, args: &PushArgs) -> Result<Selection> {
    if !args.staged {
        return select_changes(app, status, &args.files);
    }
    if status.staged.is_empty() && !status.is_clean() {
        return Err(ShipitError::invalid(
            "nothing is staged",
            "Stage files with `git add`, or drop --staged.",
        )
        .into());
    }
    Ok(Selection {
        candidates: status.staged.iter().map(|c| c.path.clone()).collect(),
        to_stage: None,
        restricted: false,
    })
}

fn has_unpushed_commits(
    app: &App,
    status: &Status,
    destination: &Destination,
    branch: &str,
) -> Result<bool> {
    if !status.has_commits {
        return Err(ShipitError::invalid(
            "there is nothing to commit or push",
            "Add some files first.",
        )
        .into());
    }
    let tracking = format!("refs/remotes/{}/{branch}", destination.remote);
    if !app.git.ref_exists(&tracking) {
        return Ok(true);
    }
    Ok(app.git.commit_count(&format!("{tracking}..HEAD"))? > 0)
}

fn approve_destination(app: &App, branch: &str, remote: &str, force: bool) -> Result<()> {
    if !force {
        return safety::guard_protected_push(app, branch);
    }
    if safety::is_protected(app, branch) {
        return Err(ShipitError::refused(
            format!("Shipit will not force-push the protected branch '{branch}'"),
            "Integrate the remote commits instead.",
        )
        .into());
    }
    app.ui.warn("A force push rewrites history on the remote.");
    app.ui
        .approve(&format!("Force-push (with lease) to {remote}/{branch}?"))
}

fn compose_message(app: &App, args: &PushArgs) -> Result<String> {
    let default_type = app.settings.default_commit_type;
    if let Some(message) = &args.message {
        if args.raw {
            return format_message(None, None, message);
        }
        let fallback = default_type.filter(|_| !is_conventional(message));
        return format_message(
            args.commit_type.or(fallback),
            args.scope.as_deref(),
            message,
        );
    }
    if app.ui.is_dry_run() {
        return format_message(args.commit_type, args.scope.as_deref(), "<message>");
    }
    prompt_message(app, args)
}

fn prompt_message(app: &App, args: &PushArgs) -> Result<String> {
    let hint = "Pass --message \"describe the change\".";
    if !app.ui.is_interactive() {
        return Err(ShipitError::MissingInput {
            what: "a commit message".into(),
            hint: hint.into(),
        }
        .into());
    }
    let mut kind = args.commit_type;
    let mut scope = args.scope.clone();
    if kind.is_none() && !args.raw {
        kind = prompt_type(app, hint)?;
        if kind.is_some() && scope.is_none() {
            scope = app.ui.optional_input("Scope (optional)")?;
        }
    }
    let message = app.ui.input("Commit message", hint, None)?;
    format_message(kind, scope.as_deref(), &message)
}

fn prompt_type(app: &App, hint: &str) -> Result<Option<CommitType>> {
    let kinds = CommitType::value_variants();
    let mut items: Vec<String> = kinds
        .iter()
        .map(|kind| format!("{:<9} {}", kind.name(), kind.description()))
        .collect();
    items.push("custom    Write the full message".into());
    let default = app
        .settings
        .default_commit_type
        .and_then(|wanted| kinds.iter().position(|kind| *kind == wanted))
        .unwrap_or(0);
    let choice = app.ui.select("Commit type", hint, &items, default)?;
    Ok(kinds.get(choice).copied())
}

fn describe_commit(selection: &Selection, message: &str) {
    let count = selection.candidates.len();
    let plural = if count == 1 { "file" } else { "files" };
    output::field("Changes", &format!("{count} {plural}"));
    output::files(
        selection.candidates.iter().map(|path| ('•', path.as_str())),
        console::Style::new().dim(),
    );
    output::blank();
    output::heading("Commit:");
    output::line(&output::printable(message));
}

fn preview_secrets(
    app: &App,
    root: &std::path::Path,
    selection: &Selection,
    allow: bool,
) -> Result<()> {
    let changes: Vec<Change> = selection
        .candidates
        .iter()
        .map(|path| Change {
            path: path.clone(),
            status: if root.join(path).exists() { 'M' } else { 'D' },
        })
        .collect();
    let found = safety::find_sensitive(app, &app.git, &changes, ContentSource::WorkingTree)?;
    safety::guard_secrets(app, &found, allow)
}

fn report_success(app: &App, remote: &str, branch: &str) -> Result<()> {
    if app.ui.is_dry_run() {
        output::blank();
        app.ui.note("Dry run complete. Nothing was changed.");
        return Ok(());
    }
    output::success("Changes pushed");
    output::blank();
    output::field("Commit SHA", &app.git.short_head()?);
    output::field("Remote", remote);
    output::field("Branch", branch);
    output::blank();
    output::heading("Successfully shipped!");
    Ok(())
}
