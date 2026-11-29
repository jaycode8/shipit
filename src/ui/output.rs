use std::time::Duration;

use console::{Style, style};
use indicatif::{ProgressBar, ProgressStyle};

use crate::error::ShipitError;

pub fn printable(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

pub fn title(text: &str) {
    println!("{}\n", style(text).bold().cyan());
}

pub fn banner() {
    title("🚀 Shipit");
}

pub fn heading(text: &str) {
    println!("{}", style(text).bold());
}

pub fn field(label: &str, value: &str) {
    println!("{} {}", style(format!("{label}:")).dim(), printable(value));
}

pub fn line(text: &str) {
    println!("{text}");
}

pub fn blank() {
    println!();
}

pub fn success(text: &str) {
    println!("{} {text}", style("✓").green().bold());
}

pub fn note(text: &str) {
    println!("{}", style(text).dim());
}

pub fn warning(text: &str) {
    eprintln!("{} {text}", style("!").yellow().bold().for_stderr());
}

pub fn planned(command: &str) {
    println!("  {} git {command}", style("would run:").yellow());
}

pub fn planned_note(text: &str) {
    println!("  {}", style(text).yellow());
}

pub fn files<'a>(entries: impl ExactSizeIterator<Item = (char, &'a str)>, color: Style) {
    const LIMIT: usize = 20;
    let total = entries.len();
    for (code, path) in entries.take(LIMIT) {
        println!("  {} {}", color.apply_to(code), printable(path));
    }
    if total > LIMIT {
        note(&format!("  … and {} more", total - LIMIT));
    }
}

pub fn spinner(message: &str, visible: bool) -> ProgressBar {
    if !visible {
        return ProgressBar::hidden();
    }
    let bar = ProgressBar::new_spinner();
    if let Ok(template) = ProgressStyle::with_template("{spinner:.cyan} {msg}") {
        bar.set_style(template);
    }
    bar.set_message(message.to_string());
    bar.enable_steady_tick(Duration::from_millis(90));
    bar
}

pub fn failure(error: &anyhow::Error) {
    eprintln!("{} {error:#}", style("error:").red().bold().for_stderr());
    if let Some(hint) = error
        .downcast_ref::<ShipitError>()
        .and_then(ShipitError::hint)
    {
        eprintln!("{} {hint}", style("hint:").cyan().bold().for_stderr());
    }
}
