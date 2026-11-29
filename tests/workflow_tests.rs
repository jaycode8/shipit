mod common;

use std::fs;

use common::{Sandbox, write};

#[test]
fn initializes_a_new_project_and_pushes() {
    let sandbox = Sandbox::new();
    let remote = sandbox.bare_remote("origin.git");
    let project = sandbox.directory("payment-gateway");
    write(&project, "src/main.rs", "fn main() {}\n");
    write(&project, ".gitignore", "target/\n");
    write(&project, "target/junk", "x");
    sandbox
        .shipit(&project, &["init", "--remote", &remote])
        .ok()
        .says("Repository ready!");
    assert_eq!(sandbox.head(&project), sandbox.remote_ref(&remote, "main"));
    assert_eq!(
        sandbox.git(&project, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/main"
    );
    assert_eq!(
        sandbox.git(&project, &["ls-files"]),
        ".gitignore\nsrc/main.rs"
    );
}

#[test]
fn init_without_a_remote_changes_nothing() {
    let sandbox = Sandbox::new();
    let project = sandbox.directory("p");
    write(&project, "a", "a");
    sandbox
        .shipit(&project, &["init"])
        .fails_with(3, "remote URL");
    assert!(!project.join(".git").exists());
}

#[test]
fn init_refuses_secrets_and_empty_projects_without_side_effects() {
    let sandbox = Sandbox::new();
    let project = sandbox.directory("p");
    sandbox
        .shipit(&project, &["init", "--no-push"])
        .fails_with(1, "no files to commit");
    write(&project, ".env", "TOKEN=1");
    write(&project, "app", "a");
    sandbox
        .shipit(&project, &["init", "--no-push", "--yes"])
        .fails_with(3, ".env");
    assert!(!project.join(".git").exists());
    sandbox
        .shipit(&project, &["init", "--no-push", "--files", "app"])
        .ok();
    assert_eq!(sandbox.git(&project, &["ls-files"]), "app");
}

#[test]
fn init_dry_run_creates_nothing() {
    let sandbox = Sandbox::new();
    let project = sandbox.directory("p");
    write(&project, "a", "a");
    sandbox
        .shipit(&project, &["init", "--remote", "/nowhere.git", "--dry-run"])
        .ok()
        .says("would run: git init");
    assert_eq!(fs::read_dir(&project).unwrap().count(), 1);
}

#[test]
fn connects_existing_history_without_a_new_commit() {
    let sandbox = Sandbox::new();
    let remote = sandbox.bare_remote("origin.git");
    let project = sandbox.directory("existing");
    sandbox.git(&project, &["init", "--quiet"]);
    write(&project, "a", "a");
    sandbox.git(&project, &["add", "a"]);
    sandbox.git(&project, &["commit", "--quiet", "-m", "original"]);
    let before = sandbox.head(&project);
    sandbox
        .shipit(&project, &["init", "--remote", &remote])
        .ok()
        .says("Existing history");
    assert_eq!(sandbox.head(&project), before);
    assert_eq!(sandbox.remote_ref(&remote, "main"), before);
}

#[test]
fn never_overwrites_a_remote_implicitly() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    let other = sandbox.bare_remote("other.git");
    sandbox
        .shipit(&project, &["init", "--remote", &other, "--yes"])
        .fails_with(3, "--replace-remote");
    assert_eq!(
        sandbox.git(&project, &["remote", "get-url", "origin"]),
        remote
    );
}

#[test]
fn refuses_to_init_inside_another_repository() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    let inner = project.join("inner");
    fs::create_dir(&inner).unwrap();
    sandbox
        .shipit(&inner, &["init", "--no-push"])
        .fails_with(3, "--nested");
}

#[test]
fn commits_and_pushes_changes() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    sandbox.git(&project, &["switch", "--quiet", "-c", "feat/x"]);
    write(&project, "auth.rs", "x");
    sandbox
        .shipit(
            &project,
            &["push", "-t", "feat", "-s", "auth", "-m", "add JWT"],
        )
        .ok()
        .says("Successfully shipped!");
    assert_eq!(
        sandbox.git(&project, &["log", "-1", "--format=%s"]),
        "feat(auth): add JWT"
    );
    assert_eq!(
        sandbox.head(&project),
        sandbox.remote_ref(&remote, "feat/x")
    );
    assert_eq!(
        sandbox.git(&project, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/feat/x"
    );
}

#[test]
fn protected_branch_needs_confirmation() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    let before = sandbox.head(&project);
    write(&project, "a", "a");
    sandbox
        .shipit(&project, &["push", "-t", "fix", "-m", "x"])
        .fails_with(3, "protected branch");
    assert_eq!(sandbox.head(&project), before);
    assert_eq!(
        sandbox.git(&project, &["diff", "--cached", "--name-only"]),
        ""
    );
    sandbox
        .shipit(&project, &["push", "-t", "fix", "-m", "x", "-y"])
        .ok();
    assert_eq!(sandbox.head(&project), sandbox.remote_ref(&remote, "main"));
}

#[test]
fn clean_tree_creates_no_empty_commit() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    let before = sandbox.head(&project);
    sandbox
        .shipit(&project, &["push", "-m", "nothing"])
        .ok()
        .says("Nothing to ship");
    assert_eq!(sandbox.head(&project), before);
}

#[test]
fn missing_message_fails_instead_of_hanging() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    write(&project, "a", "a");
    sandbox
        .shipit(&project, &["push", "-y"])
        .fails_with(3, "--message");
}

#[test]
fn missing_remote_fails_before_committing() {
    let sandbox = Sandbox::new();
    let project = sandbox.directory("p");
    write(&project, "a", "a");
    sandbox.shipit(&project, &["init", "--no-push"]).ok();
    let before = sandbox.head(&project);
    write(&project, "b", "b");
    sandbox
        .shipit(&project, &["push", "-m", "x", "-y"])
        .fails_with(3, "shipit init --remote");
    assert_eq!(sandbox.head(&project), before);
}

#[test]
fn pushes_selected_paths_from_a_subdirectory() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    write(&project, "src/auth/a.rs", "a");
    write(&project, "src/other.rs", "o");
    sandbox
        .shipit(
            &project.join("src"),
            &["push", "-y", "-m", "feat: auth", "--files", "auth"],
        )
        .ok();
    assert_eq!(
        sandbox.git(&project, &["show", "--name-only", "--format=", "HEAD"]),
        "src/auth/a.rs"
    );
    assert_eq!(
        sandbox.git(&project, &["status", "--porcelain"]),
        "?? src/other.rs"
    );
}

#[test]
fn pushing_everything_from_a_subdirectory_includes_the_whole_tree() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    write(&project, "sub/a", "a");
    write(&project, "top", "t");
    sandbox
        .shipit(&project.join("sub"), &["push", "-y", "-m", "both"])
        .ok()
        .says("sub/a");
    assert_eq!(sandbox.git(&project, &["status", "--porcelain"]), "");
}

#[test]
fn selection_refuses_other_staged_files() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    write(&project, "a", "a");
    write(&project, "b", "b");
    sandbox.git(&project, &["add", "b"]);
    sandbox
        .shipit(&project, &["push", "-y", "-m", "a", "--files", "a"])
        .fails_with(3, "already staged");
    sandbox
        .shipit(&project, &["push", "-y", "-m", "b", "--staged"])
        .ok();
    assert_eq!(sandbox.git(&project, &["status", "--porcelain"]), "?? a");
}

#[test]
fn secrets_block_push_and_restore_the_index() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    let before = sandbox.head(&project);
    write(&project, "ok.txt", "ok");
    let header = format!("-----BEGIN RSA {} KEY-----\nabc\n", "PRIVATE");
    write(&project, "innocent.txt", &header);
    sandbox
        .shipit(&project, &["push", "-y", "-m", "x"])
        .fails_with(3, "innocent.txt");
    assert_eq!(sandbox.head(&project), before);
    assert_eq!(
        sandbox.git(&project, &["diff", "--cached", "--name-only"]),
        ""
    );
    sandbox
        .shipit(&project, &["push", "-y", "-m", "x", "--allow-secrets"])
        .ok();
}

#[test]
fn failing_hook_restores_the_index() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    write(
        &project,
        ".git/hooks/pre-commit",
        "#!/bin/sh\necho nope >&2\nexit 1\n",
    );
    let hook = project.join(".git/hooks/pre-commit");
    fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
    write(&project, "a", "a");
    sandbox
        .shipit(&project, &["push", "-y", "-m", "x"])
        .fails_with(1, "nope");
    assert_eq!(sandbox.git(&project, &["status", "--porcelain"]), "?? a");
}

#[test]
fn push_dry_run_changes_nothing() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    let before = sandbox.head(&project);
    write(&project, "a", "a");
    sandbox
        .shipit(&project, &["push", "--dry-run"])
        .ok()
        .says("would run: git commit")
        .says("would run: git push");
    assert_eq!(sandbox.head(&project), before);
    assert_eq!(sandbox.git(&project, &["status", "--porcelain"]), "?? a");
}

#[test]
fn creates_publishes_and_tracks_feature_branches() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    sandbox
        .shipit(&project, &["branch", "create", "develop"])
        .ok();
    sandbox.shipit(&project, &["branch", "publish", "-y"]).ok();
    sandbox
        .shipit(
            &project,
            &[
                "branch",
                "create",
                "feat/pay",
                "--base",
                "develop",
                "--publish",
            ],
        )
        .ok();
    assert_eq!(
        sandbox.remote_ref(&remote, "feat/pay"),
        sandbox.head(&project)
    );

    let teammate = sandbox.clone_of(&remote, "teammate");
    sandbox
        .shipit(&teammate, &["branch", "track", "origin/feat/pay"])
        .ok();
    assert_eq!(
        sandbox.git(&teammate, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/feat/pay"
    );
    sandbox
        .shipit(&teammate, &["branch", "switch", "main"])
        .ok();
    sandbox
        .shipit(&teammate, &["branch", "switch", "develop"])
        .ok();
    sandbox
        .shipit(&teammate, &["branch", "list", "--all"])
        .ok()
        .says("origin/feat/pay")
        .says("→ origin/develop");
}

#[test]
fn will_not_push_onto_a_differently_named_upstream() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    let before = sandbox.remote_ref(&remote, "main");
    sandbox.git(
        &project,
        &[
            "switch",
            "--quiet",
            "-c",
            "feat/y",
            "--track",
            "origin/main",
        ],
    );
    write(&project, "y", "y");
    sandbox
        .shipit(&project, &["push", "-y", "-m", "y"])
        .fails_with(3, "different name");
    assert_eq!(sandbox.remote_ref(&remote, "main"), before);
}

#[test]
fn syncs_with_the_base_branch() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    sandbox
        .shipit(&project, &["branch", "create", "feat/a"])
        .ok();
    let teammate = sandbox.clone_of(&remote, "teammate");
    sandbox.commit_and_push(&teammate, "theirs", "1");
    sandbox
        .shipit(&project, &["sync", "main"])
        .ok()
        .says("Fast-forwarded 1");
    assert!(project.join("theirs").exists());
}

#[test]
fn sync_never_chooses_a_strategy_silently() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    let teammate = sandbox.clone_of(&remote, "teammate");
    sandbox.commit_and_push(&teammate, "theirs", "1");
    write(&project, "mine", "m");
    sandbox.git(&project, &["add", "mine"]);
    sandbox.git(&project, &["commit", "--quiet", "-m", "mine"]);
    let before = sandbox.head(&project);
    sandbox
        .shipit(&project, &["sync"])
        .fails_with(3, "--rebase or --merge");
    assert_eq!(sandbox.head(&project), before);
    sandbox
        .shipit(&project, &["pull", "--rebase"])
        .ok()
        .says("Rebased");
    sandbox.shipit(&project, &["push", "-y"]).ok();
}

#[test]
fn rebasing_published_commits_needs_confirmation_then_lease() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    sandbox.git(&project, &["switch", "--quiet", "-c", "feat/r"]);
    write(&project, "f", "f");
    sandbox.shipit(&project, &["push", "-m", "f"]).ok();
    let teammate = sandbox.clone_of(&remote, "teammate");
    sandbox.commit_and_push(&teammate, "base", "b");
    sandbox.shipit(&project, &["fetch"]).ok();
    let before = sandbox.head(&project);
    sandbox
        .shipit(&project, &["rebase", "origin/main"])
        .fails_with(3, "--yes");
    assert_eq!(sandbox.head(&project), before);
    sandbox
        .shipit(&project, &["rebase", "origin/main", "-y"])
        .ok();
    sandbox
        .shipit(&project, &["push"])
        .fails_with(5, "non-fast-forward");
    sandbox
        .shipit(&project, &["push", "--force-with-lease"])
        .fails_with(3, "--yes");
    sandbox
        .shipit(&project, &["push", "--force-with-lease", "-y"])
        .ok();
    assert_eq!(
        sandbox.head(&project),
        sandbox.remote_ref(&remote, "feat/r")
    );
}

#[test]
fn lease_protects_a_collaborators_commits() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    sandbox.git(&project, &["switch", "--quiet", "-c", "feat/s"]);
    write(&project, "f", "f");
    sandbox.shipit(&project, &["push", "-m", "f"]).ok();
    let teammate = sandbox.clone_of(&remote, "teammate");
    sandbox.git(&teammate, &["switch", "--quiet", "feat/s"]);
    sandbox.commit_and_push(&teammate, "theirs", "t");
    sandbox.git(
        &project,
        &["commit", "--quiet", "--amend", "-m", "rewritten"],
    );
    sandbox.git(&project, &["fetch", "--quiet"]);
    sandbox
        .shipit(&project, &["push", "--force-with-lease", "-y"])
        .fails_with(5, "rejected");
    assert_eq!(
        sandbox.head(&teammate),
        sandbox.remote_ref(&remote, "feat/s")
    );
}

#[test]
fn detects_non_fast_forward_rejection() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    let teammate = sandbox.clone_of(&remote, "teammate");
    sandbox.commit_and_push(&teammate, "theirs", "1");
    write(&project, "mine", "m");
    sandbox
        .shipit(&project, &["push", "-y", "-m", "mine"])
        .fails_with(5, "non-fast-forward")
        .says("created locally");
    assert_eq!(sandbox.head(&teammate), sandbox.remote_ref(&remote, "main"));
}

#[test]
fn merge_and_rebase_conflicts_are_left_for_the_developer() {
    for operation in ["merge", "rebase"] {
        let sandbox = Sandbox::new();
        let (project, _) = sandbox.published_project();
        sandbox
            .shipit(&project, &["branch", "create", "other"])
            .ok();
        write(&project, "README.md", "other side\n");
        sandbox.git(&project, &["commit", "--quiet", "-am", "other"]);
        sandbox.shipit(&project, &["branch", "switch", "main"]).ok();
        sandbox.shipit(&project, &["branch", "create", "mine"]).ok();
        write(&project, "README.md", "my side\n");
        sandbox.git(&project, &["commit", "--quiet", "-am", "mine"]);
        sandbox
            .shipit(&project, &[operation, "other"])
            .fails_with(4, "README.md")
            .says(&format!("git {operation} --abort"));
        let text = fs::read_to_string(project.join("README.md")).unwrap();
        assert!(text.contains("<<<<<<<"));
        sandbox
            .shipit(&project, &["push", "-y", "-m", "x"])
            .fails_with(3, "in progress");
        sandbox
            .shipit(&project, &["status"])
            .ok()
            .says(&format!("{operation} in progress"));
        sandbox.git(&project, &[operation, "--abort"]);
    }
}

#[test]
fn integration_refuses_uncommitted_work() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    sandbox.git(&project, &["branch", "other"]);
    write(&project, "README.md", "precious\n");
    for args in [["merge", "other"], ["rebase", "other"], ["sync", "other"]] {
        sandbox
            .shipit(&project, &args)
            .fails_with(3, "uncommitted changes");
    }
    let text = fs::read_to_string(project.join("README.md")).unwrap();
    assert_eq!(text, "precious\n");
}

#[test]
fn guards_destructive_branch_operations() {
    let sandbox = Sandbox::new();
    let (project, remote) = sandbox.published_project();
    sandbox
        .shipit(&project, &["branch", "delete", "main", "-y"])
        .fails_with(3, "checked out");
    sandbox
        .shipit(&project, &["branch", "create", "feat/z", "--publish"])
        .ok();
    write(&project, "z", "z");
    sandbox.git(&project, &["add", "z"]);
    sandbox.git(&project, &["commit", "--quiet", "-m", "z"]);
    sandbox.shipit(&project, &["branch", "switch", "main"]).ok();
    sandbox
        .shipit(&project, &["branch", "delete", "feat/z", "-y"])
        .fails_with(3, "not merged");
    sandbox
        .shipit(&project, &["branch", "delete", "feat/z", "--force"])
        .fails_with(3, "--yes");
    sandbox
        .shipit(&project, &["branch", "delete", "main", "--remote", "-y"])
        .fails_with(3, "protected");
    sandbox
        .shipit(&project, &["branch", "delete", "origin/feat/z", "--remote"])
        .fails_with(3, "--yes");
    sandbox.remote_ref(&remote, "feat/z");
    sandbox
        .shipit(&project, &["branch", "delete", "feat/z", "--remote", "-y"])
        .ok();
    assert_eq!(
        sandbox.git(
            std::path::Path::new(&remote),
            &["branch", "--list", "feat/z"]
        ),
        ""
    );
    sandbox
        .shipit(&project, &["branch", "delete", "feat/z", "--force", "-y"])
        .ok()
        .says("To restore it");
}

#[test]
fn renames_branches() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    sandbox.shipit(&project, &["branch", "create", "one"]).ok();
    sandbox.shipit(&project, &["branch", "rename", "two"]).ok();
    sandbox
        .shipit(&project, &["branch", "current"])
        .ok()
        .says("two");
    sandbox
        .shipit(&project, &["branch", "rename", "main", "primary"])
        .fails_with(3, "--yes");
    sandbox
        .shipit(&project, &["branch", "create", "-bad"])
        .fails_with(2, "Usage:");
    sandbox
        .shipit(&project, &["branch", "create", "bad..name"])
        .fails_with(1, "not a valid branch name");
}

#[test]
fn remote_deletion_without_remotes_is_explained() {
    let sandbox = Sandbox::new();
    let project = sandbox.directory("local");
    write(&project, "a", "a");
    sandbox.shipit(&project, &["init", "--no-push"]).ok();
    sandbox
        .shipit(&project, &["branch", "delete", "x", "--remote", "-y"])
        .fails_with(1, "no remote is configured");
}
