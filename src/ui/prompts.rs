use std::io::{IsTerminal, stderr, stdin};

use anyhow::Result;
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, Input, Select};

use crate::error::ShipitError;
use crate::ui::output;

pub struct Ui {
    interactive: bool,
    assume_yes: bool,
    dry_run: bool,
}

impl Ui {
    pub fn new(wants_interaction: bool, assume_yes: bool, dry_run: bool) -> Self {
        let has_terminal = stdin().is_terminal() && stderr().is_terminal();
        Self {
            interactive: wants_interaction && has_terminal,
            assume_yes,
            dry_run,
        }
    }

    pub fn is_interactive(&self) -> bool {
        self.interactive
    }

    pub fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    pub fn assumes_yes(&self) -> bool {
        self.assume_yes
    }

    pub fn note(&self, message: &str) {
        output::note(message);
    }

    pub fn warn(&self, message: &str) {
        output::warning(message);
    }

    pub fn ask(&self, question: &str, default: bool) -> Result<bool> {
        let answer = Confirm::with_theme(&ColorfulTheme::default())
            .with_prompt(question)
            .default(default)
            .interact_opt()?;
        answer.ok_or_else(|| ShipitError::Cancelled.into())
    }

    pub fn approve(&self, question: &str) -> Result<()> {
        if self.dry_run {
            output::planned_note(&format!("would ask: {question}"));
            return Ok(());
        }
        if self.assume_yes {
            return Ok(());
        }
        if !self.interactive {
            return Err(ShipitError::MissingInput {
                what: format!("confirmation ({question})"),
                hint: "Review the operation, then pass --yes to confirm it.".into(),
            }
            .into());
        }
        if self.ask(question, false)? {
            Ok(())
        } else {
            Err(ShipitError::Cancelled.into())
        }
    }

    fn require_terminal(&self, what: &str, hint: &str) -> Result<()> {
        if self.interactive {
            return Ok(());
        }
        Err(ShipitError::MissingInput {
            what: what.into(),
            hint: hint.into(),
        }
        .into())
    }

    pub fn input(&self, what: &str, hint: &str, default: Option<&str>) -> Result<String> {
        self.require_terminal(what, hint)?;
        let theme = ColorfulTheme::default();
        let mut prompt = Input::<String>::with_theme(&theme).with_prompt(what);
        if let Some(default) = default {
            prompt = prompt.default(default.to_string());
        }
        Ok(prompt.interact_text()?.trim().to_string())
    }

    pub fn optional_input(&self, what: &str) -> Result<Option<String>> {
        self.require_terminal(what, "Provide it with a flag.")?;
        let value: String = Input::with_theme(&ColorfulTheme::default())
            .with_prompt(what)
            .allow_empty(true)
            .interact_text()?;
        Ok(Some(value.trim().to_string()).filter(|text| !text.is_empty()))
    }

    pub fn select(
        &self,
        what: &str,
        hint: &str,
        items: &[String],
        default: usize,
    ) -> Result<usize> {
        self.require_terminal(what, hint)?;
        let choice = Select::with_theme(&ColorfulTheme::default())
            .with_prompt(what)
            .items(items)
            .default(default)
            .max_length(15)
            .interact_opt()?;
        choice.ok_or_else(|| ShipitError::Cancelled.into())
    }
}
