use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result};

use crate::error::ShipitError;
use crate::git::remote::redact;
use crate::ui::output;

const SAFE_DEFAULTS: [&str; 8] = [
    "-c",
    "core.quotepath=false",
    "-c",
    "rebase.autoStash=false",
    "-c",
    "merge.autoStash=false",
    "-c",
    "rebase.updateRefs=false",
];

pub struct Git {
    directory: PathBuf,
    dry_run: bool,
    environment: Vec<(String, String)>,
}

impl Git {
    pub fn new(directory: PathBuf, dry_run: bool) -> Self {
        Self {
            directory,
            dry_run,
            environment: vec![("LANGUAGE".into(), "C".into())],
        }
    }

    pub fn at(&self, directory: &Path) -> Self {
        Self {
            directory: directory.to_path_buf(),
            dry_run: self.dry_run,
            environment: self.environment.clone(),
        }
    }

    pub fn with_env(&self, key: &str, value: &Path) -> Self {
        let mut scoped = self.at(&self.directory);
        scoped
            .environment
            .push((key.into(), value.to_string_lossy().into_owned()));
        scoped
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn is_dry_run(&self) -> bool {
        self.dry_run
    }

    pub fn ensure_installed(&self) -> Result<()> {
        self.output(&["--version"]).map(drop)
    }

    pub fn disable_prompts(&mut self) {
        self.environment
            .push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
        let custom_ssh = std::env::var_os("GIT_SSH_COMMAND").is_some()
            || std::env::var_os("GIT_SSH").is_some()
            || self.probe(&["config", "core.sshCommand"]).is_some();
        if !custom_ssh {
            self.environment
                .push(("GIT_SSH_COMMAND".into(), "ssh -o BatchMode=yes".into()));
        }
    }

    pub fn output(&self, args: &[&str]) -> Result<Output> {
        Command::new("git")
            .args(SAFE_DEFAULTS)
            .args(args)
            .current_dir(&self.directory)
            .envs(self.environment.iter().cloned())
            .stdin(Stdio::null())
            .output()
            .context("could not run git; is it installed and on PATH?")
    }

    pub fn read_bytes(&self, args: &[&str]) -> Result<Vec<u8>> {
        let result = self.output(args)?;
        if !result.status.success() {
            return Err(failed(args, &result).into());
        }
        Ok(result.stdout)
    }

    pub fn read(&self, args: &[&str]) -> Result<String> {
        let bytes = self.read_bytes(args)?;
        Ok(String::from_utf8_lossy(&bytes).trim_end().to_string())
    }

    pub fn read_records(&self, args: &[&str]) -> Result<Vec<String>> {
        let bytes = self.read_bytes(args)?;
        Ok(bytes
            .split(|byte| *byte == 0)
            .filter(|record| !record.is_empty())
            .map(|record| String::from_utf8_lossy(record).into_owned())
            .collect())
    }

    pub fn probe(&self, args: &[&str]) -> Option<String> {
        self.read(args).ok().filter(|text| !text.is_empty())
    }

    pub fn succeeds(&self, args: &[&str]) -> bool {
        self.output(args)
            .is_ok_and(|result| result.status.success())
    }

    pub fn attempt(&self, args: &[&str]) -> Result<Option<Output>> {
        if self.dry_run {
            output::planned(&describe(args));
            return Ok(None);
        }
        self.output(args).map(Some)
    }

    pub fn run(&self, args: &[&str]) -> Result<()> {
        match self.attempt(args)? {
            Some(result) if !result.status.success() => Err(failed(args, &result).into()),
            _ => Ok(()),
        }
    }
}

fn describe(args: &[&str]) -> String {
    let quoted: Vec<String> = args
        .iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(char::is_whitespace) {
                format!("'{arg}'")
            } else {
                (*arg).to_string()
            }
        })
        .collect();
    redact(&quoted.join(" "))
}

pub fn failed(args: &[&str], result: &Output) -> ShipitError {
    let stderr = String::from_utf8_lossy(&result.stderr);
    let stdout = String::from_utf8_lossy(&result.stdout);
    let message = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    ShipitError::Git {
        command: describe(args),
        message: redact(message.trim()),
    }
}
