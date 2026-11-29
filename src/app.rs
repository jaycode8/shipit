use std::env;

use anyhow::{Context, Result};

use crate::cli::{Cli, Command};
use crate::commands;
use crate::config::Settings;
use crate::git::Git;
use crate::ui::Ui;

pub struct App {
    pub git: Git,
    pub settings: Settings,
    pub ui: Ui,
}

impl App {
    fn new(cli: &Cli) -> Result<Self> {
        let directory = env::current_dir().context("cannot read the current directory")?;
        let mut git = Git::new(directory.clone(), cli.dry_run);
        git.ensure_installed()?;
        let root = git.worktree_root().unwrap_or(directory);
        let settings = Settings::load(&root)?;
        let ui = Ui::new(!cli.no_input && settings.interactive, cli.yes, cli.dry_run);
        if !ui.is_interactive() {
            git.disable_prompts();
        }
        Ok(Self { git, settings, ui })
    }
}

pub fn run(cli: Cli) -> Result<()> {
    let app = App::new(&cli)?;
    if cli.dry_run {
        app.ui.note("Dry run: nothing will be changed.");
    }
    match cli.command {
        Command::Init(args) => commands::init::execute(&app, args),
        Command::Push(args) => commands::push::execute(&app, args),
        Command::Status(args) => commands::status::execute(&app, args),
        Command::Branch(args) => commands::branch::execute(&app, args),
        Command::Sync(args) => commands::sync::sync(&app, args),
        Command::Merge(args) => commands::sync::merge(&app, args),
        Command::Rebase(args) => commands::sync::rebase(&app, args),
        Command::Fetch(args) => commands::sync::fetch(&app, args),
        Command::Pull(args) => commands::sync::pull(&app, args),
    }
}
