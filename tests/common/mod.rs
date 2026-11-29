#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

pub struct Sandbox {
    root: TempDir,
}

pub struct Run {
    pub code: i32,
    pub text: String,
}

impl Run {
    fn from(output: Output) -> Self {
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Self {
            code: output.status.code().unwrap_or(-1),
            text,
        }
    }

    #[track_caller]
    pub fn ok(self) -> Self {
        assert_eq!(self.code, 0, "expected success:\n{}", self.text);
        self
    }

    #[track_caller]
    pub fn fails_with(self, code: i32, needle: &str) -> Self {
        assert_eq!(self.code, code, "unexpected exit code:\n{}", self.text);
        self.says(needle)
    }

    #[track_caller]
    pub fn says(self, needle: &str) -> Self {
        assert!(
            self.text.contains(needle),
            "missing '{needle}':\n{}",
            self.text
        );
        self
    }
}

impl Sandbox {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("gitconfig"),
            "[user]\nname = Test\nemail = test@example.com\n\
             [init]\ndefaultBranch = main\n[commit]\ngpgsign = false\n",
        )
        .unwrap();
        fs::create_dir(root.path().join("home")).unwrap();
        Self { root }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn command(&self, program: &str, directory: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(directory)
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("home/.config"))
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("SHIPIT_CONFIG", self.path("shipit.toml"))
            .env("NO_COLOR", "1")
            .stdin(Stdio::null());
        command
    }

    pub fn shipit(&self, directory: &Path, args: &[&str]) -> Run {
        let mut command = self.command(env!("CARGO_BIN_EXE_shipit"), directory);
        Run::from(command.args(args).output().unwrap())
    }

    #[track_caller]
    pub fn git(&self, directory: &Path, args: &[&str]) -> String {
        let output = self.command("git", directory).args(args).output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    pub fn directory(&self, name: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    pub fn bare_remote(&self, name: &str) -> String {
        let path = self.directory(name);
        self.git(
            &path,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        path.to_string_lossy().into_owned()
    }

    pub fn published_project(&self) -> (PathBuf, String) {
        let remote = self.bare_remote("origin.git");
        let project = self.directory("project");
        write(&project, "README.md", "hello\n");
        self.shipit(&project, &["init", "--remote", &remote]).ok();
        (project, remote)
    }

    pub fn clone_of(&self, remote: &str, name: &str) -> PathBuf {
        self.git(self.root.path(), &["clone", "--quiet", remote, name]);
        self.path(name)
    }

    pub fn commit_and_push(&self, repo: &Path, file: &str, contents: &str) {
        write(repo, file, contents);
        self.git(repo, &["add", "--all"]);
        self.git(
            repo,
            &["commit", "--quiet", "-m", &format!("chore: {file}")],
        );
        self.git(repo, &["push", "--quiet", "origin", "HEAD"]);
    }

    pub fn head(&self, repo: &Path) -> String {
        self.git(repo, &["rev-parse", "HEAD"])
    }

    pub fn remote_ref(&self, remote: &str, branch: &str) -> String {
        self.git(
            Path::new(remote),
            &["rev-parse", &format!("refs/heads/{branch}")],
        )
    }
}

pub fn write(directory: &Path, file: &str, contents: &str) {
    let path = directory.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}
