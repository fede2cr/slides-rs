//! Code block parsing & execution helpers.
//!
//! Mirrors `slides/internal/code/code.go`, `comments.go`, and `languages.go`.
//! `Execute` (running the extracted block) lives in Step 6; this module
//! currently exposes parsing and comment handling only.

#![allow(dead_code)] // wired up by the renderer in Steps 7–9.

pub mod comments;
pub mod execute;
pub mod languages;

use regex::Regex;
use std::sync::OnceLock;
use thiserror::Error;

#[allow(unused_imports)] // re-exported for Step 8 (renderer).
pub use comments::{hide_comments, remove_comments};
#[allow(unused_imports)]
pub use execute::{EXIT_CODE_INTERNAL_ERROR, ExecResult, execute};
#[allow(unused_imports)]
pub use languages::{Language, languages};

/// A single fenced code block extracted from a slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub code: String,
    pub language: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("Error: could not parse code block")]
    NoBlock,
}

fn block_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // Mirrors Go: (?s)(?:```|~~~)(\w+)\n(.*?)\n(?:```|~~~)\s?
        Regex::new(r"(?s)(?:```|~~~)(\w+)\n(.*?)\n(?:```|~~~)\s?").unwrap()
    })
}

/// Parse all fenced code blocks from a markdown slide.
///
/// Returns `ParseError::NoBlock` when the slide contains no recognised
/// fence. Comments (`///`) inside the block are stripped via
/// [`remove_comments`] so executed code matches the rendered output.
pub fn parse(markdown: &str) -> Result<Vec<Block>, ParseError> {
    let re = block_regex();
    let mut blocks = Vec::new();
    for caps in re.captures_iter(markdown) {
        let language = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
        let code = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
        blocks.push(Block {
            language,
            code: remove_comments(&code),
        });
    }
    if blocks.is_empty() {
        return Err(ParseError::NoBlock);
    }
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(lang: &str, code: &str) -> Block {
        Block {
            language: lang.to_string(),
            code: code.to_string(),
        }
    }

    #[test]
    fn parse_matches_go_tests() {
        // Verbatim from slides/internal/code/code_test.go.
        let cases: Vec<(&str, Vec<Block>)> = vec![
            (
                "\n~~~ruby\nputs \"Hello, world!\"\n~~~\n",
                vec![block("ruby", "puts \"Hello, world!\"")],
            ),
            (
                "\n~~~go\nfmt.Println(\"Hello, world!\")\n~~~\n",
                vec![block("go", "fmt.Println(\"Hello, world!\")")],
            ),
            (
                "\n~~~python\nprint(\"Hello, world!\")\n~~~",
                vec![block("python", "print(\"Hello, world!\")")],
            ),
            (
                "\n# Welcome to Slides\n\nA terminal based presentation tool\n\n~~~go\npackage main\n\nimport \"fmt\"\n\nfunc main() {\n  fmt.Println(\"Written in Go!\")\n}\n~~~\n",
                vec![block(
                    "go",
                    "package main\n\nimport \"fmt\"\n\nfunc main() {\n  fmt.Println(\"Written in Go!\")\n}",
                )],
            ),
            ("\n# Slide 1\nJust a regular slide, no code block\n", vec![]),
            ("", vec![]),
            (
                "\n~~~ruby\nputs \"Hello, world!\"\n~~~\n\n~~~go\nfmt.Println(\"Hello, world!\")\n~~~\n",
                vec![
                    block("ruby", "puts \"Hello, world!\""),
                    block("go", "fmt.Println(\"Hello, world!\")"),
                ],
            ),
        ];

        for (markdown, expected) in cases {
            let result = parse(markdown);
            if expected.is_empty() {
                assert_eq!(result, Err(ParseError::NoBlock), "input: {markdown:?}");
            } else {
                let blocks = result.expect("blocks");
                assert_eq!(blocks, expected, "input: {markdown:?}");
            }
        }
    }

    #[test]
    fn parse_accepts_backtick_fences() {
        let md = "```go\nfmt.Println(\"hi\")\n```\n";
        let blocks = parse(md).expect("blocks");
        assert_eq!(blocks, vec![block("go", "fmt.Println(\"hi\")")]);
    }

    #[test]
    fn parse_strips_triple_slash_comments() {
        let md = "```go\n///hidden\nfmt.Println(\"hi\")\n```\n";
        let blocks = parse(md).expect("blocks");
        assert_eq!(blocks[0].code, "hidden\nfmt.Println(\"hi\")");
    }
}
