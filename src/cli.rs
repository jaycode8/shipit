use clap::{Args, Parser, Subcommand};

use crate::git::commit::CommitType;

#[derive(Debug, Parser)]
#[command(
    name = "shipit",
    version,
    about = "Build. Commit. Collaborate. Ship.",
    long_about = "Shipit automates everyday Git workflows. It runs your installed git, \
                  never force-pushes unless asked, and never discards uncommitted work.",
    after_help = "Examples:\n  shipit init --remote git@github.com:me/app.git\n  \
                  shipit push -t feat -s auth -m \"add JWT authentication\"\n  \
                  shipit branch create feat/payment-api --base develop\n  \
                  shipit sync main --rebase\n\n\
                  Exit codes: 0 success, 1 error, 2 invalid usage, 3 stopped for safety, \
                  4 conflicts, 5 push rejected"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    #[arg(help = "Answer yes to confirmations")]
    #[arg(short, long, global = true)]
    pub yes: bool,

    #[arg(help = "Preview without changing anything")]
    #[arg(long, global = true)]
    pub dry_run: bool,

    #[arg(help = "Never prompt; fail instead")]
    #[arg(long, global = true)]
    pub no_input: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Set up a repository and make the first push")]
    #[command(after_help = "Examples:\n  shipit init\n  \
        shipit init --remote git@gitlab.com:team/app.git -m \"chore: initial commit\"\n  \
        shipit init --no-push\n  shipit init --dry-run --remote /srv/git/app.git\n\n\
        No arguments are required in a terminal. Without one, --remote is required \
        unless a remote already exists or --no-push is given.")]
    Init(InitArgs),

    #[command(about = "Stage, commit, and push")]
    #[command(after_help = "Examples:\n  shipit push\n  \
        shipit push -t feat -s auth -m \"add JWT authentication\"\n  \
        shipit push -t fix -m \"resolve login issue\" -y\n  \
        shipit push -t docs -m \"update guide\" --files docs README.md\n  \
        shipit push --staged -m \"chore: release\"\n  \
        shipit push --dry-run\n\n\
        Without a terminal, --message is required when there are changes to commit. \
        Pushing to a protected branch also needs --yes.")]
    Push(PushArgs),

    #[command(about = "Show a repository overview")]
    #[command(after_help = "Examples:\n  shipit status\n  shipit status --fetch")]
    Status(StatusArgs),

    #[command(about = "List and manage branches")]
    #[command(
        after_help = "Examples:\n  shipit branch\n  shipit branch list --all\n  \
        shipit branch create feat/payment-api --base develop\n  \
        shipit branch switch develop\n  shipit branch rename feat/old feat/new\n  \
        shipit branch publish feat/payment-api\n  \
        shipit branch track origin/feat/payment-api\n  \
        shipit branch delete feat/old-feature\n  \
        shipit branch delete feat/old-feature --remote"
    )]
    Branch(BranchArgs),

    #[command(about = "Fetch, then update the current branch")]
    #[command(after_help = "Examples:\n  shipit sync\n  shipit sync main\n  \
        shipit sync main --rebase\n  shipit sync --merge\n\n\
        With no branch, updates from the upstream. With a branch, brings that branch's \
        latest remote commits into the current branch. Only fast-forwards by default.")]
    Sync(SyncArgs),

    #[command(about = "Merge a branch into the current one")]
    #[command(after_help = "Examples:\n  shipit merge feat/payment-api\n  \
        shipit merge origin/develop --no-ff")]
    Merge(MergeArgs),

    #[command(about = "Rebase the current branch onto another")]
    #[command(
        after_help = "Examples:\n  shipit rebase main\n  shipit rebase origin/develop\n\n\
        Asks for confirmation when published commits would be rewritten."
    )]
    Rebase(RebaseArgs),

    #[command(about = "Download remote updates")]
    #[command(after_help = "Examples:\n  shipit fetch\n  shipit fetch upstream --prune")]
    Fetch(FetchArgs),

    #[command(about = "Update the current branch from its upstream")]
    #[command(
        after_help = "Examples:\n  shipit pull\n  shipit pull --rebase\n  shipit pull --merge\n\n\
        Like 'shipit sync' with no branch, but fetches only the upstream remote."
    )]
    Pull(PullArgs),
}

#[derive(Debug, Args)]
pub struct InitArgs {
    #[arg(help = "Remote URL or path")]
    #[arg(short, long, value_name = "URL")]
    pub remote: Option<String>,

    #[arg(help = "Remote name [default: origin]")]
    #[arg(long, value_name = "NAME")]
    pub remote_name: Option<String>,

    #[arg(help = "Allow changing an existing remote URL")]
    #[arg(long, requires = "remote")]
    pub replace_remote: bool,

    #[arg(help = "Initial branch name [default: main]")]
    #[arg(short, long)]
    pub branch: Option<String>,

    #[arg(help = "Initial commit message")]
    #[arg(short, long)]
    pub message: Option<String>,

    #[arg(help = "Files or directories to commit")]
    #[arg(long, num_args = 1.., value_name = "PATH")]
    pub files: Vec<String>,

    #[arg(help = "Set up locally without pushing")]
    #[arg(long)]
    pub no_push: bool,

    #[arg(help = "Create a repository inside another one")]
    #[arg(long)]
    pub nested: bool,

    #[arg(help = "Commit files that look sensitive")]
    #[arg(long)]
    pub allow_secrets: bool,
}

#[derive(Debug, Args)]
pub struct PushArgs {
    #[arg(help = "Conventional Commit type")]
    #[arg(short = 't', long = "type", value_enum)]
    pub commit_type: Option<CommitType>,

    #[arg(help = "Scope or module name")]
    #[arg(short, long)]
    pub scope: Option<String>,

    #[arg(help = "Commit description or full message")]
    #[arg(short, long)]
    pub message: Option<String>,

    #[arg(help = "Use the message exactly as written")]
    #[arg(long, conflicts_with_all = ["commit_type", "scope"])]
    pub raw: bool,

    #[arg(help = "Commit only these files or directories")]
    #[arg(long, num_args = 1.., value_name = "PATH", conflicts_with = "staged")]
    pub files: Vec<String>,

    #[arg(help = "Commit only what is already staged")]
    #[arg(long)]
    pub staged: bool,

    #[arg(help = "Remote to push to")]
    #[arg(long, value_name = "NAME")]
    pub remote: Option<String>,

    #[arg(help = "Overwrite the remote branch, with lease")]
    #[arg(long)]
    pub force_with_lease: bool,

    #[arg(help = "Commit files that look sensitive")]
    #[arg(long)]
    pub allow_secrets: bool,
}

#[derive(Debug, Args)]
pub struct StatusArgs {
    #[arg(help = "Fetch first for fresh counts")]
    #[arg(long)]
    pub fetch: bool,
}

#[derive(Debug, Args)]
pub struct BranchArgs {
    #[command(subcommand)]
    pub action: Option<BranchAction>,
}

#[derive(Debug, Subcommand)]
pub enum BranchAction {
    #[command(about = "List branches with tracking information")]
    List {
        #[arg(help = "Show remote branches")]
        #[arg(short, long, conflicts_with = "all")]
        remote: bool,
        #[arg(help = "Show local and remote branches")]
        #[arg(short, long)]
        all: bool,
    },
    #[command(about = "Print the current branch")]
    Current,
    #[command(about = "Create a branch and switch to it")]
    Create {
        #[arg(help = "New branch name")]
        name: String,
        #[arg(help = "Branch or commit to start from")]
        #[arg(short, long)]
        base: Option<String>,
        #[arg(help = "Stay on the current branch")]
        #[arg(long)]
        no_switch: bool,
        #[arg(help = "Push and track after creating")]
        #[arg(long)]
        publish: bool,
    },
    #[command(about = "Switch to a local or remote branch")]
    Switch {
        #[arg(help = "Branch name; prompted if omitted")]
        name: Option<String>,
    },
    #[command(about = "Rename a branch")]
    Rename {
        #[arg(help = "New name, or old then new")]
        #[arg(required = true, num_args = 1..=2, value_name = "NAME")]
        names: Vec<String>,
    },
    #[command(about = "Delete a local or remote branch")]
    Delete {
        #[arg(help = "Branch name; prompted if omitted")]
        name: Option<String>,
        #[arg(help = "Delete on the remote instead")]
        #[arg(short, long)]
        remote: bool,
        #[arg(help = "Delete even if unmerged locally")]
        #[arg(short, long, conflicts_with = "remote")]
        force: bool,
    },
    #[command(about = "Push a branch and set its upstream")]
    Publish {
        #[arg(help = "Branch name [default: current]")]
        name: Option<String>,
        #[arg(help = "Remote to publish to")]
        #[arg(long, value_name = "NAME")]
        remote: Option<String>,
    },
    #[command(about = "Create a local branch tracking a remote one")]
    Track {
        #[arg(help = "For example origin/feat/payment-api")]
        remote_branch: String,
        #[arg(help = "Local branch name")]
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Debug, Args, Clone, Copy)]
#[group(multiple = false)]
pub struct StrategyArgs {
    #[arg(help = "Rebase when histories diverge")]
    #[arg(long)]
    pub rebase: bool,
    #[arg(help = "Merge when histories diverge")]
    #[arg(long)]
    pub merge: bool,
    #[arg(help = "Only fast-forward")]
    #[arg(long)]
    pub ff_only: bool,
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    #[arg(help = "Branch to synchronize from")]
    pub branch: Option<String>,
    #[command(flatten)]
    pub strategy: StrategyArgs,
}

#[derive(Debug, Args)]
pub struct PullArgs {
    #[command(flatten)]
    pub strategy: StrategyArgs,
}

#[derive(Debug, Args)]
pub struct MergeArgs {
    #[arg(help = "Branch to merge")]
    pub branch: String,
    #[arg(help = "Always create a merge commit")]
    #[arg(long, conflicts_with = "ff_only")]
    pub no_ff: bool,
    #[arg(help = "Only fast-forward")]
    #[arg(long)]
    pub ff_only: bool,
}

#[derive(Debug, Args)]
pub struct RebaseArgs {
    #[arg(help = "Branch to rebase onto")]
    pub branch: String,
}

#[derive(Debug, Args)]
pub struct FetchArgs {
    #[arg(help = "Remote name [default: all]")]
    pub remote: Option<String>,
    #[arg(help = "Drop refs deleted on remote")]
    #[arg(short, long)]
    pub prune: bool,
}
