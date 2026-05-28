//! Pre-processable `~~~cmd ... ~~~` blocks.
//!
//! Mirrors `slides/internal/process/process.go`. A block looks like:
//!
//! ```text
//! ~~~sd Replace Process
//! Replace
//! ~~~
//! ```
//!
//! [`pre`] runs the command for each block (piping the block body as
//! stdin) and substitutes the captured stdout into the markdown stream.

#![allow(dead_code)] // wired by the renderer in Step 8.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use regex::Regex;

/// A pre-processable block extracted from a slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub command: String,
    pub input: String,
    pub output: String,
    /// The original block text (matching what [`parse`] saw), used so
    /// [`pre`] can splice the output back into the source markdown.
    pub raw: String,
}

fn block_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Mirrors Go: (?s)~~~(.+?)\n(.*?)\n~~~\s?
    RE.get_or_init(|| Regex::new(r"(?s)~~~(.+?)\n(.*?)\n~~~\s?").unwrap())
}

/// Extract every preprocessor block from `markdown`.
pub fn parse(markdown: &str) -> Vec<Block> {
    let re = block_regex();
    let mut out = Vec::new();
    for caps in re.captures_iter(markdown) {
        let raw_match = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        // Go does strings.TrimSuffix(m[0], "\n") — strip a single trailing newline.
        let raw = raw_match.strip_suffix('\n').unwrap_or(raw_match);
        out.push(Block {
            command: caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string(),
            input: caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string(),
            output: String::new(),
            raw: raw.to_string(),
        });
    }
    out
}

impl Block {
    /// Run the block's command, feeding `self.input` as stdin and
    /// capturing stdout into `self.output`. Any error leaves
    /// `self.output` untouched, matching the Go implementation.
    pub fn execute(&mut self) {
        let parts: Vec<&str> = self.command.split(' ').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return;
        }
        let mut child = match Command::new(parts[0])
            .args(&parts[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return,
        };

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(self.input.as_bytes());
            // dropping stdin closes it, signalling EOF to the child
        }

        let output = match child.wait_with_output() {
            Ok(o) => o,
            Err(_) => return,
        };

        if !output.status.success() {
            return;
        }

        self.output = String::from_utf8_lossy(&output.stdout).into_owned();
    }
}

/// Pre-process `content` by executing every embedded `~~~cmd ... ~~~`
/// block and substituting the captured output. Blocks that fail to run
/// are replaced with the empty string (Go behaviour: `block.Output`
/// defaults to `""`).
pub fn pre(content: &str) -> String {
    let mut blocks = parse(content);
    if blocks.is_empty() {
        return content.to_string();
    }
    let mut out = content.to_string();
    for block in blocks.iter_mut() {
        block.execute();
        // Replace the first remaining occurrence — matches strings.Replace(..., 1).
        out = out.replacen(&block.raw, &block.output, 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_matches_go_test() {
        let md = "\n\
            # Slide\n\
            \n\
            ~~~sd Replace Process\n\
            Replace\n\
            ~~~\n\
            \n\
            Hello\n\
            \n\
            ~~~sd Replace Process\n\
            Replace\n\
            Multi-line input\n\
            ~~~\n\
            \n\
            ~~~echo -n World\n\
            Hello\n\
            ~~~\n\
            \n\
            ---\n\
            \n\
            # Next Slide\n\
            \n\
            GraphViz Test\n\
            \n\
            ~~~graph-easy --as=boxart\n\
            digraph {\n  A -> B\n}\n\
            ~~~\n";

        let got = parse(md);
        let want = vec![
            Block {
                command: "sd Replace Process".into(),
                input: "Replace".into(),
                output: String::new(),
                raw: "~~~sd Replace Process\nReplace\n~~~".into(),
            },
            Block {
                command: "sd Replace Process".into(),
                input: "Replace\nMulti-line input".into(),
                output: String::new(),
                raw: "~~~sd Replace Process\nReplace\nMulti-line input\n~~~".into(),
            },
            Block {
                command: "echo -n World".into(),
                input: "Hello".into(),
                output: String::new(),
                raw: "~~~echo -n World\nHello\n~~~".into(),
            },
            Block {
                command: "graph-easy --as=boxart".into(),
                input: "digraph {\n  A -> B\n}".into(),
                output: String::new(),
                raw: "~~~graph-easy --as=boxart\ndigraph {\n  A -> B\n}\n~~~".into(),
            },
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn parse_returns_empty_when_no_blocks() {
        assert!(parse("# slide\nno fences here\n").is_empty());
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

    #[test]
    fn execute_cat_passes_input_through() {
        if which("cat").is_none() {
            eprintln!("skipping: cat not on PATH");
            return;
        }
        let mut b = Block {
            command: "cat".into(),
            input: "Hello, world!".into(),
            output: String::new(),
            raw: String::new(),
        };
        b.execute();
        assert_eq!(b.output, "Hello, world!");
    }

    #[test]
    fn execute_sed_substitutes() {
        if which("sed").is_none() {
            eprintln!("skipping: sed not on PATH");
            return;
        }
        let mut b = Block {
            command: "sed -e s/Find/Replace/g".into(),
            input: "Find".into(),
            output: String::new(),
            raw: String::new(),
        };
        b.execute();
        assert_eq!(b.output.trim_end_matches('\n'), "Replace");
    }

    #[test]
    fn execute_unknown_command_leaves_output_empty() {
        let mut b = Block {
            command: "this-binary-does-not-exist-slides-rs".into(),
            input: "anything".into(),
            output: String::new(),
            raw: String::new(),
        };
        b.execute();
        assert_eq!(b.output, "");
    }

    #[test]
    fn pre_substitutes_block_output() {
        if which("cat").is_none() {
            eprintln!("skipping: cat not on PATH");
            return;
        }
        let md = "before\n~~~cat\nHELLO\n~~~\nafter\n";
        let result = pre(md);
        assert!(result.contains("HELLO"), "result: {result:?}");
        assert!(!result.contains("~~~"), "result: {result:?}");
    }

    #[test]
    fn pre_returns_content_unchanged_when_no_blocks() {
        let md = "# slide\nplain markdown\n";
        assert_eq!(pre(md), md);
    }
}
