mod app;
mod cli;
mod commands;
mod config;
mod error;
mod git;
mod safety;
mod ui;
mod workflows;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    match app::run(cli::Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            ui::output::failure(&failure);
            ExitCode::from(error::exit_code(&failure))
        }
    }
}
