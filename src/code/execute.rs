//! Execute a parsed [`Block`] using the registered [`Language`] command pipeline.
//!
//! Mirrors `slides/internal/code/code.go::Execute`. Output capture, error
//! formatting (`"exit status N"`), and placeholder substitution follow the
//! Go behaviour as closely as `std::process::Command` allows.

use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tempfile::Builder;

use super::Block;
use super::languages::languages;

/// Exit code reported when slides itself (not the user's program) failed —
/// e.g. could not create the temp file, unsupported language. Matches the
/// `ExitCodeInternalError` constant in Go.
pub const EXIT_CODE_INTERNAL_ERROR: i32 = -1;

/// Result of executing a code block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecResult {
    pub out: String,
    pub exit_code: i32,
    pub execution_time: Duration,
}

impl ExecResult {
    fn internal(message: &str) -> Self {
        Self {
            out: message.to_string(),
            exit_code: EXIT_CODE_INTERNAL_ERROR,
            execution_time: Duration::ZERO,
        }
    }
}

/// Execute a [`Block`]: write the source to a temp file, then run each
/// command in the language's pipeline, capturing stdout.
pub fn execute(block: &Block) -> ExecResult {
    let language = match languages().get(block.language.as_str()) {
        Some(lang) => lang,
        None => return ExecResult::internal("Error: unsupported language"),
    };

    let temp = match Builder::new()
        .prefix("slides-")
        .suffix(&format!(".{}", language.extension))
        .tempfile()
    {
        Ok(t) => t,
        Err(_) => return ExecResult::internal("Error: could not create file"),
    };

    {
        let (mut file, _) = temp.as_file().try_clone().map(|f| (f, ())).unwrap_or_else(|_| {
            // Fallback: write through the NamedTempFile handle directly.
            (temp.reopen().expect("reopen temp file"), ())
        });
        if file.write_all(block.code.as_bytes()).is_err() {
            return ExecResult::internal("Error: could not write to file");
        }
    }

    let file_path = temp.path().to_path_buf();
    let path = file_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let path_str = path.to_string_lossy().into_owned();
    let file_str = file_path.to_string_lossy().into_owned();

    let substitute = |arg: &str| -> String {
        arg.replace("<file>", &file_str)
            .replace("<name>", &stem)
            .replace("<path>", &path_str)
    };

    let mut output = String::new();
    let mut exit_code: i32 = 0;

    // Start timing as late as possible — mirrors the Go comment "we can't
    // put anything after recording the start time".
    let start = Instant::now();

    for raw_cmd in &language.commands {
        if raw_cmd.is_empty() {
            continue;
        }
        let cmd: Vec<String> = raw_cmd.iter().map(|a| substitute(a)).collect();
        let mut command = Command::new(&cmd[0]);
        command.args(&cmd[1..]);
        match command.output() {
            Ok(result) => {
                if result.status.success() {
                    output.push_str(&String::from_utf8_lossy(&result.stdout));
                } else {
                    let code = result.status.code().unwrap_or(1);
                    // Go's exec.ExitError.Error() formats as "exit status N".
                    output.push_str(&format!("exit status {code}"));
                    exit_code = code;
                }
            }
            Err(err) => {
                output.push_str(&err.to_string());
                exit_code = 1; // non-zero, matches Go fallback
            }
        }
    }

    let execution_time = start.elapsed();

    ExecResult {
        out: output,
        exit_code,
        execution_time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_language_returns_internal_error() {
        let block = Block {
            code: "Invalid Code".into(),
            language: "invalid".into(),
        };
        let r = execute(&block);
        assert_eq!(r.out, "Error: unsupported language");
        assert_eq!(r.exit_code, EXIT_CODE_INTERNAL_ERROR);
    }

    /// Requires `bash` on PATH. Mirrors the bash case from
    /// `slides/internal/code/execute_test.go`.
    #[test]
    fn bash_echo_runs() {
        if which("bash").is_none() {
            eprintln!("skipping: bash not on PATH");
            return;
        }
        let block = Block {
            code: r#"echo "Hello, bash!""#.into(),
            language: "bash".into(),
        };
        let r = execute(&block);
        assert_eq!(r.out, "Hello, bash!\n");
        assert_eq!(r.exit_code, 0);
    }

    /// Mirrors the "Invalid Code" bash case: non-existent command → 127.
    #[test]
    fn bash_invalid_command_reports_exit_status() {
        if which("bash").is_none() {
            eprintln!("skipping: bash not on PATH");
            return;
        }
        let block = Block {
            code: "Invalid Code".into(),
            language: "bash".into(),
        };
        let r = execute(&block);
        assert_eq!(r.out, "exit status 127");
        assert_eq!(r.exit_code, 127);
    }

    /// Requires the Go toolchain. Ignored by default; run with
    /// `cargo test -- --ignored` when `go` is installed.
    #[test]
    #[ignore]
    fn go_program_runs() {
        let block = Block {
            code: "package main\n\nimport \"fmt\"\n\nfunc main() {\n  fmt.Print(\"Hello, go!\")\n}\n".into(),
            language: "go".into(),
        };
        let r = execute(&block);
        assert_eq!(r.out, "Hello, go!");
        assert_eq!(r.exit_code, 0);
    }

    fn which(program: &str) -> Option<std::path::PathBuf> {
        let path = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(program);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }
}
