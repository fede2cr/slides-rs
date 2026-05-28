//! Markdown loading and slide splitting.
//!
//! Mirrors the loader logic in `slides/internal/model/model.go`
//! (`Load`, `readFile`, `readStdin`).

use std::io::{self, IsTerminal, Read};
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::file;

/// The delimiter that separates slides in the source markdown.
///
/// Must match `delimiter` in `slides/internal/model/model.go`.
pub const DELIMITER: &str = "\n---\n";

/// Embedded tutorial shown when stdin is a TTY with no piped data.
const TUTORIAL: &str = include_str!("../assets/tutorial.md");

/// A loaded presentation source: raw front matter + slide bodies.
///
/// The `front_matter` is the first chunk before any `---` delimiter; the
/// caller decides whether to parse it as YAML and, if so, whether to drop
/// it from the slide list (matches the behavior in `Load`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// First chunk before the first delimiter — candidate front matter.
    pub front_matter: String,
    /// All chunks, including the front-matter chunk at index 0.
    pub slides: Vec<String>,
    /// Whether the source file had the executable bit set (only meaningful
    /// for file-backed input). Used later by the pre-processor.
    pub executable: bool,
}

/// Read a presentation from `path` or stdin (when `path` is `None`).
pub fn load(path: Option<&Path>) -> Result<Source> {
    let (content, executable) = match path {
        Some(p) => read_file(p)?,
        None => (read_stdin()?, false),
    };
    Ok(parse(&content, executable))
}

/// Split the raw markdown into the front-matter chunk and slide chunks.
///
/// Replicates the normalization steps in `Model.Load`:
/// 1. Strip carriage returns (CRLF -> LF).
/// 2. Trim a leading `---\n` so files that open with a delimiter still
///    work (matches `strings.TrimPrefix(content, "---\n")`).
/// 3. Split on `"\n---\n"`.
pub fn parse(content: &str, executable: bool) -> Source {
    let normalized = content.replace('\r', "");

    // Trim a leading delimiter (without the leading newline) — same as
    // `strings.TrimPrefix(content, strings.TrimPrefix(delimiter, "\n"))`.
    let trimmed = normalized
        .strip_prefix(DELIMITER.trim_start_matches('\n'))
        .unwrap_or(&normalized);

    let slides: Vec<String> = trimmed.split(DELIMITER).map(str::to_owned).collect();
    let front_matter = slides.first().cloned().unwrap_or_default();

    Source {
        front_matter,
        slides,
        executable,
    }
}

/// Read a file and return its contents along with its executable bit.
///
/// Errors mirror the Go version's two failure modes: cannot stat, and
/// "is a directory".
fn read_file(path: &Path) -> Result<(String, bool)> {
    let meta = std::fs::metadata(path).context("could not read file")?;
    if meta.is_dir() {
        bail!("can not read directory");
    }
    let content = std::fs::read_to_string(path).context("could not read file")?;
    Ok((content, file::is_executable(path)))
}

/// Read from stdin, falling back to the embedded tutorial when stdin is
/// a TTY with no piped data.
fn read_stdin() -> Result<String> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Ok(TUTORIAL.to_owned());
    }
    let mut buf = String::new();
    stdin
        .lock()
        .read_to_string(&mut buf)
        .context("failed to read stdin")?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_splits_on_delimiter() {
        let src = "# one\n\n---\n\n# two\n\n---\n\n# three\n";
        let out = parse(src, false);
        assert_eq!(out.slides.len(), 3);
        assert!(out.slides[0].starts_with("# one"));
        assert!(out.slides[1].contains("# two"));
        assert!(out.slides[2].contains("# three"));
    }

    #[test]
    fn parse_strips_carriage_returns() {
        let src = "# one\r\n\r\n---\r\n\r\n# two\r\n";
        let out = parse(src, false);
        assert_eq!(out.slides.len(), 2);
        assert!(!out.slides.iter().any(|s| s.contains('\r')));
    }

    #[test]
    fn parse_trims_leading_delimiter() {
        // Some authors open the file with a `---\n` to fence the front
        // matter visually. That should NOT produce an empty first slide.
        let src = "---\ntheme: dark\n---\n\n# slide one\n";
        let out = parse(src, false);
        assert_eq!(out.slides.len(), 2);
        assert!(out.slides[0].contains("theme: dark"));
        assert!(out.slides[1].contains("# slide one"));
    }

    #[test]
    fn parse_single_slide_no_delimiter() {
        let out = parse("# only\n", false);
        assert_eq!(out.slides.len(), 1);
        assert_eq!(out.slides[0], "# only\n");
        assert_eq!(out.front_matter, "# only\n");
    }

    #[test]
    fn parse_preserves_executable_flag() {
        assert!(parse("# x", true).executable);
        assert!(!parse("# x", false).executable);
    }

    #[test]
    fn load_reads_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.md");
        std::fs::write(&path, "# a\n\n---\n\n# b\n").unwrap();
        let src = load(Some(&path)).unwrap();
        assert_eq!(src.slides.len(), 2);
        assert!(!src.executable);
    }

    #[test]
    fn load_rejects_directories() {
        let dir = tempfile::tempdir().unwrap();
        let err = load(Some(dir.path())).unwrap_err();
        assert!(err.to_string().contains("can not read directory"));
    }

    #[test]
    fn load_errors_on_missing_file() {
        let err = load(Some(Path::new("/nonexistent/slides-rs/missing.md"))).unwrap_err();
        assert!(err.to_string().contains("could not read file"));
    }
}
