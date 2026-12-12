//! Which activity a tool call belongs to (03 §5.1, step 1). The rules live in
//! `shared/activity.toml`; the built-in copy is compiled in so the reader always works.

use regex::Regex;
use serde::Deserialize;
use tscope_model::{ToolCall, ToolKind};

/// What a call does, after the rule table. `Look` and `Debug` are the same calls; a call is
/// `Debug` when it comes after a failure and before the next edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Activity {
    Look,
    Debug,
    Edit,
    Verify,
    Subagent,
    /// Bookkeeping (TodoWrite …): never a segment of its own, never splits one.
    Bookkeeping,
}

/// Finer class of a shell command, used for titles and labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellClass {
    Test,
    Lint,
    Build,
    ReadOnly,
    Other,
}

/// The rule table's base class for a call, before the look → debug decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Look,
    Edit,
    Verify(ShellClass),
    Subagent,
    Bookkeeping,
    /// A command or tool that fits nothing else; shown under 查看 (03 §5.1, rule 5).
    Command,
}

pub const BUILTIN_RULES: &str = include_str!("../../../shared/activity.toml");

#[derive(Deserialize)]
struct File {
    claude_code: ToolSets,
    shell: ShellRaw,
}

#[derive(Deserialize, Clone)]
struct ToolSets {
    look_tools: Vec<String>,
    edit_tools: Vec<String>,
    subagent_tools: Vec<String>,
    bookkeeping_tools: Vec<String>,
    shell_tools: Vec<String>,
}

#[derive(Deserialize)]
struct ShellRaw {
    test: String,
    lint: String,
    lint_tsc: String,
    lint_tsc_build: String,
    build: String,
    readonly_first_words: Vec<String>,
    readonly_git: String,
    redirect: String,
}

pub struct Rules {
    tools: ToolSets,
    test: Regex,
    lint: Regex,
    lint_tsc: Regex,
    lint_tsc_build: Regex,
    build: Regex,
    ro_first: Vec<String>,
    ro_git: Regex,
    redirect: Regex,
    strip_cd: Regex,
    strip_env: Regex,
    strip_wrapper: Regex,
    sed_n: Regex,
}

impl Rules {
    pub fn builtin() -> Rules {
        Rules::parse(BUILTIN_RULES).expect("built-in shared/activity.toml is valid")
    }

    pub fn parse(text: &str) -> Result<Rules, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let re = |s: &str| Regex::new(s).map_err(|e| e.to_string());
        Ok(Rules {
            tools: f.claude_code,
            test: re(&f.shell.test)?,
            lint: re(&f.shell.lint)?,
            lint_tsc: re(&f.shell.lint_tsc)?,
            lint_tsc_build: re(&f.shell.lint_tsc_build)?,
            build: re(&f.shell.build)?,
            ro_first: f.shell.readonly_first_words,
            ro_git: re(&f.shell.readonly_git)?,
            redirect: re(&f.shell.redirect)?,
            strip_cd: re(r"^(cd\s+\S+\s*(&&|;)\s*)+")?,
            strip_env: re(r"^((\w+=\S*)\s+)+")?,
            strip_wrapper: re(r"^(timeout\s+\S+\s+|time\s+|env\s+)")?,
            sed_n: re(r"\s-n\b")?,
        })
    }

    pub fn base(&self, call: &ToolCall) -> Base {
        let has = |set: &[String]| set.iter().any(|t| t == &call.name);
        if has(&self.tools.look_tools) {
            Base::Look
        } else if has(&self.tools.edit_tools) {
            Base::Edit
        } else if has(&self.tools.subagent_tools) {
            Base::Subagent
        } else if has(&self.tools.bookkeeping_tools) {
            Base::Bookkeeping
        } else if self.is_shell(call) {
            match self.shell_class(call.command.as_deref().unwrap_or("")) {
                c @ (ShellClass::Test | ShellClass::Lint | ShellClass::Build) => Base::Verify(c),
                ShellClass::ReadOnly => Base::Look,
                ShellClass::Other => Base::Command,
            }
        } else {
            // A name the table does not list (another harness's tools): go by what the adapter
            // made of the call.
            match call.kind {
                ToolKind::Read | ToolKind::Search | ToolKind::Web => Base::Look,
                ToolKind::Edit | ToolKind::Write => Base::Edit,
                ToolKind::Subagent => Base::Subagent,
                ToolKind::Bookkeeping => Base::Bookkeeping,
                ToolKind::Shell | ToolKind::Other => Base::Command,
            }
        }
    }

    /// A shell tool by name, or a call the adapter found to run commands (pi `bash`, a Codex
    /// exec that ran commands).
    pub fn is_shell(&self, call: &ToolCall) -> bool {
        self.tools.shell_tools.iter().any(|t| t == &call.name) || call.kind == ToolKind::Shell
    }

    pub fn shell_class(&self, command: &str) -> ShellClass {
        let c = self.strip(command);
        if self.test.is_match(&c) {
            return ShellClass::Test;
        }
        if self.lint.is_match(&c) || self.tsc_lint(&c) {
            return ShellClass::Lint;
        }
        if self.build.is_match(&c) {
            return ShellClass::Build;
        }
        let first = c.split_whitespace().next().unwrap_or("");
        if self.ro_git.is_match(&c) {
            return ShellClass::ReadOnly;
        }
        if first == "sed" && self.sed_n.is_match(&c) && !c.contains(" -i") {
            return ShellClass::ReadOnly;
        }
        if self.ro_first.iter().any(|w| w == first) && !self.redirect.is_match(&c) {
            return ShellClass::ReadOnly;
        }
        ShellClass::Other
    }

    /// `tsc` that is not `tsc -b` (the Python rule's negative lookahead).
    fn tsc_lint(&self, c: &str) -> bool {
        self.lint_tsc
            .find_iter(c)
            .any(|m| !self.lint_tsc_build.find_at(c, m.start()).is_some_and(|b| b.start() == m.start()))
    }

    fn strip(&self, command: &str) -> String {
        let c = command.trim();
        let c = self.strip_cd.replace(c, "");
        let c = self.strip_env.replace(&c, "");
        self.strip_wrapper.replace(&c, "").into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_classes() {
        let r = Rules::builtin();
        let cases = [
            ("cargo test -p x", ShellClass::Test),
            ("cd /w && RUST_LOG=1 timeout 60 cargo nextest run", ShellClass::Test),
            ("python3 -m pytest -q", ShellClass::Test),
            ("cargo clippy --all", ShellClass::Lint),
            ("npx tsc --noEmit", ShellClass::Lint),
            ("tsc -b", ShellClass::Build),
            ("cargo build --release", ShellClass::Build),
            ("git -C repo log --oneline", ShellClass::ReadOnly),
            ("sed -n 1,20p a.rs", ShellClass::ReadOnly),
            ("sed -i s/a/b/ a.rs", ShellClass::Other),
            ("cat a.rs | head", ShellClass::ReadOnly),
            ("echo hi > out.txt", ShellClass::Other),
            ("ls 2>/dev/null", ShellClass::ReadOnly),
            ("python3 -c 'print(1)'", ShellClass::Other),
        ];
        for (cmd, want) in cases {
            assert_eq!(r.shell_class(cmd), want, "{cmd}");
        }
    }
}
