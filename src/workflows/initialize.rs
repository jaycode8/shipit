use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

use crate::app::App;
use crate::cli::InitArgs;
use crate::error::ShipitError;
use crate::git::Git;
use crate::git::commit::format_message;
use crate::git::remote::{PushRequest, redact, validate_url};
use crate::git::repository::{Change, Status};
use crate::safety::{self, ContentSource};
use crate::ui::output;
use crate::workflows::publish::{CommitPlan, Selection, commit_selection, push_branch};

const INITIAL_MESSAGE: &str = "chore: initial commit";

enum RemotePlan {
    Keep,
    Add(String),
    Replace(String),
    Skip,
}

struct FirstCommit {
    selection: Selection,
    message: String,
    approved_secrets: Vec<String>,
}

struct Plan {
    is_new: bool,
    has_commits: bool,
    branch: String,
    remote_name: String,
    remote: RemotePlan,
    commit: Option<FirstCommit>,
    push: bool,
}

struct ScratchDirectory(PathBuf);

impl ScratchDirectory {
    fn create() -> Result<Self> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = env::temp_dir().join(format!("shipit-{}-{nanos}", std::process::id()));
        fs::create_dir(&path).context("cannot create a temporary directory")?;
        Ok(Self(path))
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(app: &App, args: &InitArgs) -> Result<()> {
    let plan = prepare(app, args)?;
    output::banner();
    describe(app, &plan);
    if app.ui.is_interactive()
        && !app.ui.assumes_yes()
        && !app.ui.is_dry_run()
        && !app.ui.ask("Proceed?", true)?
    {
        return Err(ShipitError::Cancelled.into());
    }
    execute(app, args, &plan)
}

fn prepare(app: &App, args: &InitArgs) -> Result<Plan> {
    let is_new = detect_new_repository(app, args.nested)?;
    let has_commits = !is_new && app.git.has_commits();
    if !is_new {
        app.git.ensure_idle()?;
    }
    let branch = choose_branch(app, args, has_commits)?;
    let remote_name = args
        .remote_name
        .clone()
        .unwrap_or_else(|| app.settings.default_remote.clone());
    if remote_name.starts_with('-') {
        return Err(ShipitError::invalid("invalid remote name", "Try origin.").into());
    }
    let remote = plan_remote(app, args, is_new, &remote_name)?;
    let push = !args.no_push && !matches!(remote, RemotePlan::Skip);
    let commit = match has_commits {
        true => {
            review_history(app, args, push)?;
            None
        }
        false => Some(plan_first_commit(app, args, is_new)?),
    };
    let plan = Plan {
        is_new,
        has_commits,
        branch,
        remote_name,
        remote,
        commit,
        push,
    };
    guard_existing_remote_branch(app, &plan)?;
    Ok(plan)
}

fn detect_new_repository(app: &App, nested: bool) -> Result<bool> {
    let inside_git_directory = app
        .git
        .probe(&["rev-parse", "--is-inside-git-dir"])
        .is_some_and(|answer| answer == "true");
    if inside_git_directory {
        return Err(ShipitError::refused(
            "this is a bare repository or a .git directory",
            "Run Shipit from a project directory.",
        )
        .into());
    }
    let current = fs::canonicalize(app.git.directory())?;
    if let Some(root) = app.git.worktree_root() {
        if fs::canonicalize(&root)? == current {
            return Ok(false);
        }
        if !nested {
            return Err(ShipitError::refused(
                format!(
                    "this directory is inside the repository at {}",
                    root.display()
                ),
                "Run Shipit from that root, or pass --nested for a separate repository.",
            )
            .into());
        }
        if current.join(".git").exists() {
            return Ok(false);
        }
    }
    let is_home = env::var_os("HOME")
        .and_then(|home| fs::canonicalize(home).ok())
        .is_some_and(|home| home == current);
    if is_home || current.parent().is_none() {
        return Err(ShipitError::refused(
            "refusing to turn your home or root directory into a repository",
            "Create a project directory and run `shipit init` inside it.",
        )
        .into());
    }
    Ok(true)
}

fn choose_branch(app: &App, args: &InitArgs, has_commits: bool) -> Result<String> {
    if !has_commits {
        let branch = args
            .branch
            .clone()
            .unwrap_or_else(|| app.settings.default_branch.clone());
        app.git.validate_branch_name(&branch)?;
        return Ok(branch);
    }
    let current = app.git.require_branch()?;
    match &args.branch {
        Some(wanted) if *wanted != current => Err(ShipitError::refused(
            format!("history already exists on '{current}'; init will not rename it"),
            format!("Use `shipit branch rename {current} {wanted}` if you mean to."),
        )
        .into()),
        _ => Ok(current),
    }
}

fn plan_remote(app: &App, args: &InitArgs, is_new: bool, name: &str) -> Result<RemotePlan> {
    if let Some(url) = &args.remote {
        validate_url(url)?;
    }
    let current = match is_new {
        true => None,
        false => app.git.remote_url(name),
    };
    match (current, &args.remote) {
        (Some(old), Some(new)) if old != *new => {
            confirm_replacement(app, args, name, &old, new)?;
            Ok(RemotePlan::Replace(new.clone()))
        }
        (Some(_), _) => Ok(RemotePlan::Keep),
        (None, Some(url)) => Ok(RemotePlan::Add(url.clone())),
        (None, None) if args.no_push => Ok(RemotePlan::Skip),
        (None, None) => {
            let hint = "Pass --remote <url>, or --no-push to stay local.";
            if app.ui.is_dry_run() {
                return Err(ShipitError::invalid("a remote URL is required", hint).into());
            }
            let url = app.ui.input("a remote URL", hint, None)?;
            validate_url(&url)?;
            Ok(RemotePlan::Add(url))
        }
    }
}

fn confirm_replacement(app: &App, args: &InitArgs, name: &str, old: &str, new: &str) -> Result<()> {
    if args.replace_remote {
        return Ok(());
    }
    app.ui.warn(&format!(
        "Remote '{name}' already points to {}",
        redact(old)
    ));
    let question = format!("Replace it with {}?", redact(new));
    if app.ui.is_interactive() && !app.ui.is_dry_run() && app.ui.ask(&question, false)? {
        return Ok(());
    }
    Err(ShipitError::refused(
        format!("remote '{name}' already exists and was not changed"),
        "Pass --replace-remote to overwrite it, or use --remote-name for another remote.",
    )
    .into())
}

fn plan_first_commit(app: &App, args: &InitArgs, is_new: bool) -> Result<FirstCommit> {
    let scratch;
    let (selection, preview) = if is_new {
        scratch = ScratchDirectory::create()?;
        let preview = app
            .git
            .with_env("GIT_DIR", &scratch.0.join("preview.git"))
            .with_env("GIT_WORK_TREE", app.git.directory());
        let created = preview.output(&["init", "--quiet"])?;
        anyhow::ensure!(created.status.success(), "cannot preview project files");
        let selection = select_new_files(&preview, &args.files)?;
        preview.ensure_identity()?;
        let secrets = scan_working_tree(app, &preview, &selection)?;
        (selection, secrets)
    } else {
        let status: Status = app.git.status()?;
        let selection = crate::workflows::publish::select_changes(app, &status, &args.files)?;
        ensure_not_empty(&selection)?;
        app.git.ensure_identity()?;
        let secrets = scan_working_tree(app, &app.git, &selection)?;
        (selection, secrets)
    };
    safety::guard_secrets(app, &preview, args.allow_secrets)?;
    let message = match &args.message {
        Some(message) => message.clone(),
        None if app.ui.is_interactive() && !app.ui.is_dry_run() => app.ui.input(
            "Initial commit message",
            "Pass --message.",
            Some(INITIAL_MESSAGE),
        )?,
        None => INITIAL_MESSAGE.to_string(),
    };
    Ok(FirstCommit {
        selection,
        message: format_message(None, None, &message)?,
        approved_secrets: preview,
    })
}

fn select_new_files(preview: &Git, files: &[String]) -> Result<Selection> {
    let candidates = preview.status_for(files)?.changed_paths();
    let to_stage = match files.is_empty() {
        true => Vec::new(),
        false => candidates
            .iter()
            .map(|path| format!(":(top,literal){path}"))
            .collect(),
    };
    let selection = Selection {
        candidates,
        to_stage: Some(to_stage),
        restricted: !files.is_empty(),
    };
    ensure_not_empty(&selection)?;
    Ok(selection)
}

fn ensure_not_empty(selection: &Selection) -> Result<()> {
    if selection.candidates.is_empty() {
        return Err(ShipitError::invalid(
            "there are no files to commit",
            "Add a file such as README.md (check .gitignore), then run `shipit init` again.",
        )
        .into());
    }
    Ok(())
}

fn scan_working_tree(app: &App, git: &Git, selection: &Selection) -> Result<Vec<String>> {
    let root: &Path = app.git.directory();
    let changes: Vec<Change> = selection
        .candidates
        .iter()
        .map(|path| Change {
            path: path.clone(),
            status: if root.join(path).exists() { 'A' } else { 'D' },
        })
        .collect();
    safety::find_sensitive(app, git, &changes, ContentSource::WorkingTree)
}

fn review_history(app: &App, args: &InitArgs, push: bool) -> Result<()> {
    app.ui
        .note("Existing history found; no initial commit will be created.");
    if args.message.is_some() || !args.files.is_empty() {
        app.ui.warn("--message and --files are ignored here.");
    }
    if !app.git.status()?.is_clean() {
        app.ui
            .warn("Uncommitted changes stay local. Ship them later with `shipit push`.");
    }
    if !push {
        return Ok(());
    }
    let tracked: Vec<Change> = app
        .git
        .read_records(&["ls-files", "--full-name", "-z", "--", ":/"])?
        .into_iter()
        .map(|path| Change { path, status: 'A' })
        .collect();
    let found = safety::find_sensitive(app, &app.git, &tracked, ContentSource::Index)?;
    safety::guard_secrets(app, &found, args.allow_secrets)
}

fn guard_existing_remote_branch(app: &App, plan: &Plan) -> Result<()> {
    if !plan.push || !plan.has_commits || app.ui.is_dry_run() {
        return Ok(());
    }
    let target = match &plan.remote {
        RemotePlan::Add(url) | RemotePlan::Replace(url) => url,
        _ => &plan.remote_name,
    };
    if app.git.remote_head(target, &plan.branch)?.is_some() {
        safety::guard_protected_push(app, &plan.branch)?;
    }
    Ok(())
}

fn describe(app: &App, plan: &Plan) {
    let directory = app.git.directory();
    let name = directory.file_name().unwrap_or_default().to_string_lossy();
    output::field("Repository", &name);
    output::field("Branch", &plan.branch);
    match &plan.remote {
        RemotePlan::Add(url) | RemotePlan::Replace(url) => {
            output::field("Remote", &format!("{} → {}", plan.remote_name, redact(url)));
        }
        RemotePlan::Keep => output::field("Remote", &plan.remote_name),
        RemotePlan::Skip => output::field("Remote", "none"),
    }
    if let Some(commit) = &plan.commit {
        output::field("Files", &commit.selection.candidates.len().to_string());
        output::files(
            commit
                .selection
                .candidates
                .iter()
                .map(|path| ('•', path.as_str())),
            console::Style::new().dim(),
        );
        output::field("Commit", &commit.message);
    }
    output::blank();
}

fn execute(app: &App, args: &InitArgs, plan: &Plan) -> Result<()> {
    let dry_run = app.ui.is_dry_run();
    if plan.is_new {
        app.git.run(&["init", "--quiet"])?;
        if !dry_run {
            output::success("Repository initialized");
        }
    }
    if !plan.has_commits {
        let head = format!("refs/heads/{}", plan.branch);
        app.git.run(&["symbolic-ref", "HEAD", &head])?;
    }
    match &plan.remote {
        RemotePlan::Add(url) => app.git.add_remote(&plan.remote_name, url)?,
        RemotePlan::Replace(url) => app.git.set_remote_url(&plan.remote_name, url)?,
        RemotePlan::Keep | RemotePlan::Skip => {}
    }
    if let Some(commit) = &plan.commit {
        commit_selection(
            app,
            &CommitPlan {
                selection: &commit.selection,
                message: &commit.message,
                allow_secrets: args.allow_secrets,
                approved_secrets: &commit.approved_secrets,
                confirm: None,
            },
        )?;
    }
    if plan.push {
        let upstream = app.git.upstream_of(&plan.branch);
        push_branch(
            app,
            &PushRequest {
                remote: &plan.remote_name,
                local: &plan.branch,
                destination: &plan.branch,
                set_upstream: upstream.is_none_or(|u| u.remote == plan.remote_name),
                force_with_lease: false,
            },
        )?;
        if !dry_run {
            output::success(&format!("Pushed to {}/{}", plan.remote_name, plan.branch));
        }
    }
    output::blank();
    match dry_run {
        true => app.ui.note("Dry run complete. Nothing was changed."),
        false => output::heading("Repository ready!"),
    }
    Ok(())
}
