mod common;

use common::{Sandbox, write};

#[test]
fn help_and_version_work() {
    let sandbox = Sandbox::new();
    let here = sandbox.directory("empty");
    sandbox.shipit(&here, &["--help"]).ok().says("branch");
    sandbox.shipit(&here, &["--version"]).ok().says("shipit");
    for command in [
        "init", "push", "branch", "status", "sync", "merge", "rebase",
    ] {
        sandbox
            .shipit(&here, &[command, "--help"])
            .ok()
            .says("Examples:");
    }
}

#[test]
fn rejects_unknown_commit_type_and_bare_force() {
    let sandbox = Sandbox::new();
    let here = sandbox.directory("empty");
    sandbox
        .shipit(&here, &["push", "-t", "feature", "-m", "x"])
        .fails_with(2, "invalid value");
    sandbox
        .shipit(&here, &["push", "--force"])
        .fails_with(2, "unexpected argument");
}

#[test]
fn explains_when_not_a_repository() {
    let sandbox = Sandbox::new();
    let here = sandbox.directory("empty");
    for command in ["status", "push", "branch", "sync", "fetch"] {
        sandbox
            .shipit(&here, &[command])
            .fails_with(1, "shipit init");
    }
    assert!(!here.join(".git").exists());
}

#[test]
fn status_reports_each_kind_of_change() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    sandbox
        .shipit(&project, &["status"])
        .ok()
        .says("Working tree: clean")
        .says("Upstream: origin/main")
        .says("↑0 ↓0");
    write(&project, "README.md", "changed\n");
    write(&project, "staged.txt", "s\n");
    sandbox.git(&project, &["add", "staged.txt"]);
    write(&project, "new dir/untracked file.txt", "u\n");
    sandbox
        .shipit(&project, &["status"])
        .ok()
        .says("Staged (1)")
        .says("Unstaged (1)")
        .says("Untracked (1)")
        .says("new dir/untracked file.txt");
}

#[test]
fn invalid_configuration_is_reported() {
    let sandbox = Sandbox::new();
    let (project, _) = sandbox.published_project();
    write(&project, ".shipit.toml", "protectd_branches = []\n");
    sandbox
        .shipit(&project, &["status"])
        .fails_with(1, "invalid configuration");
}

#[test]
fn configuration_sets_defaults() {
    let sandbox = Sandbox::new();
    write(
        &sandbox.path(""),
        "shipit.toml",
        "default_branch = \"trunk\"\ndefault_commit_type = \"chore\"\n",
    );
    let project = sandbox.directory("configured");
    write(&project, "a", "a");
    sandbox.shipit(&project, &["init", "--no-push"]).ok();
    assert_eq!(
        sandbox.git(&project, &["branch", "--show-current"]),
        "trunk"
    );
    write(&project, "b", "b");
    let remote = sandbox.bare_remote("r.git");
    sandbox.git(&project, &["remote", "add", "origin", &remote]);
    sandbox.shipit(&project, &["push", "-m", "tidy"]).ok();
    assert_eq!(
        sandbox.git(&project, &["log", "-1", "--format=%s"]),
        "chore: tidy"
    );
}
