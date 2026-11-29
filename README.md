# Shipit

**Build. Commit. Collaborate. Ship.**

A Git workflow CLI written in Rust. Shipit runs your installed `git`, so Git stays
the source of truth, and you can mix Shipit and plain Git freely. Linux is the
supported platform.

## Contents

- [Installation](#installation)
- [Quick start](#quick-start)
- [Command reference](#command-reference)
- [Interactive and non-interactive use](#interactive-and-non-interactive-use)
- [Safety](#safety)
- [Configuration](#configuration)
- [Architecture](#architecture)
- [Development](#development)
- [Known limitations](#known-limitations)
- [Roadmap](#roadmap)

## Installation

Requirements: **Git 2.30+** and **Rust 1.88+** (developed and tested with Rust 1.97
and Git 2.43). Distribution Rust packages can be older than that, so these steps
use [rustup](https://rustup.rs).

### Fedora

```sh
sudo dnf install git gcc curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

### Ubuntu

```sh
sudo apt update
sudo apt install git build-essential curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

### Build and install (both)

Clone the repo and run below commands:

```sh
cargo build --release
mkdir -p ~/.local/bin
cp target/release/shipit ~/.local/bin/
shipit --help
```

The first build downloads dependencies, so it needs internet access.
If `shipit` is not found, add `~/.local/bin` to your `PATH`:

```sh
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
source ~/.bashrc
```

To uninstall: `rm ~/.local/bin/shipit`.

## Quick start

A new project (create the empty repository on your Git host first):

```sh
mkdir payment-gateway && cd payment-gateway
echo "# Payment gateway" > README.md
shipit init --remote git@github.com:you/payment-gateway.git
```

Any standard Git remote works: GitHub, GitLab, a self-hosted server, or a path.
Shipit does not create repositories on the host.

Everyday work:

```sh
shipit branch create feat/payment-api --publish
# edit files
shipit push -t feat -s api -m "add payment webhook"
shipit sync main --rebase
```

## Command reference

Global flags work with every command:

| Flag | Meaning |
|---|---|
| `-y`, `--yes` | Accept confirmations. Does **not** allow secrets or replace remotes |
| `--dry-run` | Show what would run, without changing anything |
| `--no-input` | Never prompt; fail with an explanation instead |

Run `shipit <command> --help` for every argument and more examples.

### `shipit init`

Initializes Git if needed, sets up the remote, creates the first commit, and pushes
with upstream tracking. Existing history is never recommitted or renamed.

| Flag | Meaning |
|---|---|
| `-r`, `--remote <URL>` | Remote URL or path |
| `--remote-name <NAME>` | Remote name (default `origin`) |
| `--replace-remote` | Allow changing an existing remote's URL |
| `-b`, `--branch <NAME>` | Initial branch (default `main`) |
| `-m`, `--message <TEXT>` | Initial commit message (default `chore: initial commit`) |
| `--files <PATH>...` | Commit only these paths |
| `--no-push` | Local setup only |
| `--nested` | Create a repository inside another one |
| `--allow-secrets` | Commit files flagged as sensitive |

### `shipit push`

```sh
shipit push                                          # guided
shipit push -t feat -s auth -m "add JWT authentication"
shipit push -t fix -m "resolve login issue" -y
shipit push -m "docs(api): update endpoint docs"     # already formatted
shipit push -t docs -m "explain setup" --files docs README.md
shipit push --staged -m "chore: release"
shipit push --dry-run
```

| Flag | Meaning |
|---|---|
| `-t`, `--type <TYPE>` | Commit type (table below) |
| `-s`, `--scope <SCOPE>` | Optional scope; never produces empty `()` |
| `-m`, `--message <TEXT>` | Description, or a complete message |
| `--raw` | Use the message exactly, ignoring any default type |
| `--files <PATH>...` | Commit only these files or directories |
| `--staged` | Commit only what you staged yourself |
| `--remote <NAME>` | Push to a specific remote |
| `--force-with-lease` | Safely overwrite a rewritten feature branch |
| `--allow-secrets` | Commit files flagged as sensitive |

By default **all** changes in the repository are staged, even when you run Shipit
from a subdirectory. Ignored files stay ignored. With a clean tree, Shipit pushes
any unpushed commits, and never creates an empty commit.

| Type | Purpose | Type | Purpose |
|---|---|---|---|
| `feat` | New functionality | `chore` | Maintenance |
| `fix` | Bug fixes | `perf` | Performance |
| `refactor` | Code restructuring | `build` | Build system |
| `docs` | Documentation | `ci` | CI/CD changes |
| `style` | Formatting | `revert` | Reverting changes |
| `test` | Testing | | |

### `shipit status`

Shows the repository, branch, remotes, upstream, ahead/behind counts, staged,
unstaged, untracked and conflicted files, and any operation in progress. Counts are
as of your last fetch; add `--fetch` to refresh them.

### `shipit branch`

| Command | Action |
|---|---|
| `shipit branch` or `branch list` | Local branches with tracking information |
| `branch list --remote` / `--all` | Remote branches, or both |
| `branch current` | Print the current branch |
| `branch create <name> [--base <ref>] [--no-switch] [--publish]` | Create a branch |
| `branch switch [name]` | Switch; creates a tracking branch for a remote-only name |
| `branch rename [old] <new>` | Rename locally |
| `branch delete [name] [--force]` | Delete a local branch |
| `branch delete [name] --remote` | Delete a branch on the remote only |
| `branch publish [name] [--remote <name>]` | Push and set the upstream |
| `branch track <remote>/<branch> [--name <local>]` | Fetch and track a remote branch |

`--base` uses your **local** branch when one exists, and warns if it is behind.
Pass `--base origin/develop` to start from the remote version.

### Synchronizing and integrating

| Command | Action |
|---|---|
| `shipit fetch [remote] [--prune]` | Download updates (all remotes by default) |
| `shipit pull [--rebase\|--merge\|--ff-only]` | Fetch the upstream remote and update |
| `shipit sync [--rebase\|--merge\|--ff-only]` | Same, but fetches all remotes |
| `shipit sync <branch> [...]` | Bring that branch's latest remote commits into yours |
| `shipit merge <branch> [--no-ff\|--ff-only]` | Merge explicitly |
| `shipit rebase <branch>` | Rebase explicitly |

`sync` and `pull` fast-forward when they can. If histories have diverged, they
stop (or ask, in a terminal) unless you pass `--rebase` or `--merge`, or configured
a `sync_strategy`. `merge` and `rebase` use what you have locally and do not fetch.

When conflicts occur, Shipit lists the files and the steps to continue or abort.
It never resolves them for you.

## Interactive and non-interactive use

In a terminal, Shipit prompts only for information it cannot work out. Without a
terminal, with `--no-input`, or with `interactive = false`, it fails with a hint
instead of waiting. In that mode Git and SSH password prompts are disabled too
(a custom SSH command you configured is left as is).

```sh
shipit push --type feat --scope auth --message "add JWT support" --yes
```

`--yes` is only needed for operations that ask for confirmation, such as pushing
to a protected branch.

| Exit code | Meaning |
|---|---|
| 0 | Success |
| 1 | Error |
| 2 | Invalid command usage |
| 3 | Stopped for safety, cancelled, or missing input |
| 4 | Merge or rebase conflicts |
| 5 | Push rejected |

## Safety

- **No plain force push.** Only `--force-with-lease` (with `--force-if-includes`),
  with confirmation, and never to a protected branch.
- **No automatic stash, reset, or conflict resolution.** Merge, rebase and sync
  require a tree without uncommitted tracked changes.
- **Protected branches** (`main`, `master`, `develop` by default) need
  confirmation for pushes. Shipit will not delete them on a remote.
- **Rewriting published commits** needs confirmation, and is refused on protected
  branches.
- **Deletion** needs confirmation. Unmerged branches also need `--force`. Remote
  deletion is refused for the default branch, and is leased to the commit you saw.
- **Remotes are never overwritten** without a prompt or `--replace-remote`.
- **Failed commits restore your staging area** (secret block, failing hook, or
  declined prompt). Your files are not touched by this.
- **Branches tracking a differently named upstream** are not pushed onto it.
- Credentials embedded in remote URLs are masked in Shipit's messages.
- A repository's `.shipit.toml` can add protections, but cannot remove them.

### Secret-file check

Before committing, Shipit inspects the staged file list for names such as `.env`,
`*.pem`, `*.key`, SSH private keys, `.npmrc`, `.netrc` and `credentials.json`, and
looks for private key headers in file contents. Templates such as `.env.example`
are allowed.

> **This is a safety net, not secret scanning.** It cannot detect every secret, such
> as an API token pasted into source code. Use a dedicated scanner as well. If a
> secret was ever pushed, rotate it.

### Dry runs

`--dry-run` makes no changes and does not fetch, so sync plans reflect your last
fetch. Some commands still read from the remote (for example, remote branch
deletion looks up the current commit). A dry run does not run hooks, and cannot
predict conflicts or push rejections.

## Configuration

Configuration is optional. Files are applied in this order:

1. Built-in defaults.
2. Global: `~/.config/shipit/config.toml` (or `$XDG_CONFIG_HOME/shipit/config.toml`,
   or the file named by `$SHIPIT_CONFIG`).
3. Repository: `.shipit.toml` in the repository root.

See [`shipit.example.toml`](shipit.example.toml).

| Key | Default | Repository file behavior |
|---|---|---|
| `default_branch` | `"main"` | Overrides |
| `default_remote` | `"origin"` | Overrides |
| `default_commit_type` | none | Overrides |
| `sync_strategy` | `"ff-only"` (`"merge"`, `"rebase"`) | Overrides |
| `protected_branches` | `main`, `master`, `develop` | Adds only (`*` and `?` allowed) |
| `secret_patterns` | `[]` (extra files to flag) | Adds only |
| `secret_allow` | `[]` (files to stop flagging) | Ignored; global only |
| `interactive` | `true` | Can only turn prompts off |

A global `protected_branches` list **replaces** the defaults. Patterns without `/`
match file names; patterns with `/` match paths from the repository root.
`default_commit_type` applies to `-m` messages that have no prefix; use `--raw` to
skip it. Unknown keys are reported as errors, so typos cannot silently disable a
setting.

## Architecture

```
src/
├── main.rs          parse arguments, run, set the exit code
├── app.rs           build the context and dispatch commands
├── cli.rs           Clap definitions and help text
├── error.rs         typed errors, hints, exit codes
├── safety.rs        secret check and protected branches
├── commands/        one thin handler per command; branch and status display
├── workflows/       multi-step logic
│   ├── initialize.rs      first-time setup (plan, then execute)
│   ├── publish.rs         stage, inspect, commit, push
│   ├── collaboration.rs   branch lifecycle and tracking
│   └── synchronize.rs     sync, merge, rebase, conflicts
├── git/             the only code that talks to Git
│   ├── operations.rs      single process runner and dry-run handling
│   ├── repository.rs      state detection (porcelain v2)
│   ├── branch.rs  commit.rs  remote.rs
├── config/          layered TOML settings
└── ui/              prompts and terminal output
```

Design decisions:

- **Git as an external executable**, using stable machine-readable output
  (`--porcelain`, `-z`, `for-each-ref`). Arguments are passed directly, never
  through a shell.
- **One runner.** Reads always execute; changes go through `run` or `attempt`,
  which honor `--dry-run`.
- **Check before changing.** `init` gathers inputs and checks safety before it
  modifies the project.
- **`init` and `push` stay separate.** `push` only offers to initialize, in a
  terminal, and defaults to no.

Dependencies: `clap` (arguments), `dialoguer` (prompts), `console` (styling),
`indicatif` (progress), `anyhow` and `thiserror` (errors), `serde` and `toml`
(configuration). `tempfile` is used by tests only.

### Implementation phases

The code covers these phases: CLI foundation; detection and status; first-time
initialization; commit and push; branch management; collaboration; safety and
configuration; tests, documentation and release profile.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo build --release
```

Integration tests run the real binary against temporary local repositories with an
isolated Git configuration. They need no network access or hosting account.

| Required scenario | Test (`tests/workflow_tests.rs`) |
|---|---|
| New project | `initializes_a_new_project_and_pushes` |
| Existing project to remote | `connects_existing_history_without_a_new_commit` |
| Initial push | `initializes_a_new_project_and_pushes` |
| Later commits | `commits_and_pushes_changes` |
| Feature branches, tracking | `creates_publishes_and_tracks_feature_branches` |
| Sync with base | `syncs_with_the_base_branch` |
| Clean tree | `clean_tree_creates_no_empty_commit` |
| Missing remote | `missing_remote_fails_before_committing` |
| Non-fast-forward | `detects_non_fast_forward_rejection` |
| Conflicts | `merge_and_rebase_conflicts_are_left_for_the_developer` |
| Unsafe operations | `guards_destructive_branch_operations` and others |

## Known limitations

- The secret check looks at what you are **about to commit**. It does not scan
  commits that already exist and are waiting to be pushed. (When `init` pushes
  existing history, it checks the currently tracked files, not past commits.)
- Pressing Ctrl+C at a prompt can leave files staged, because the process ends
  before cleanup. No work is lost; `git restore --staged .` unstages. If the cursor
  stays hidden, run `tput cnorm`.
- Hooks that add files during `git commit` run after Shipit's inspection.
- Remote URLs saved with embedded passwords are stored by Git as given. Prefer SSH
  keys or a credential helper.
- Tags, stashes, submodule workflows and pull requests are left to Git and your
  host.

## Roadmap

Not implemented yet: pull request integration, commit message suggestions from
diffs, an interactive branch manager, workflow profiles, Shipit-managed hooks
(normal Git hooks already run), repository templates, and other platforms.
