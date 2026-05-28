//! `///` comment helpers — mirrors `slides/internal/code/comments.go`.
//!
//! Slides uses `///` as a "presenter-only" marker so authors can show one
//! version of a code block on screen while executing a different one.

use regex::Regex;
use std::sync::OnceLock;

const COMMENT: &str = "///";

fn comment_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Go uses (?m)[\r\n]+^///.*$ — anchor each comment-only line.
    RE.get_or_init(|| Regex::new(r"(?m)[\r\n]+^///.*$").unwrap())
}

/// Strip whole `///` lines from `content`. Used by the renderer so the
/// presenter-only lines never appear on the slide.
pub fn hide_comments(content: &str) -> String {
    comment_regex().replace_all(content, "").into_owned()
}

/// Remove the `///` markers but keep the line contents. Used before
/// executing a block so the comment text *becomes* the source.
pub fn remove_comments(content: &str) -> String {
    content.replace(COMMENT, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMENTED: &str = "\n///package main\n\
                             ///\n\
                             ///import \"fmt\"\n\
                             ///\n\
                             ///func main() {\n  \
                             fmt.Println(\"Hello, world!\")\n\
                             ///}";

    #[test]
    fn hides_triple_slash_lines() {
        let expected = "\n  fmt.Println(\"Hello, world!\")";
        assert_eq!(hide_comments(COMMENTED), expected);
    }

    #[test]
    fn no_comments_passes_through() {
        let content = "\npackage main\n\nimport \"fmt\"\n\nfunc main() {\n  fmt.Println(\"Hello, world!\")\n}";
        assert_eq!(hide_comments(content), content);
        assert_eq!(remove_comments(content), content);
    }

    #[test]
    fn remove_keeps_line_contents() {
        let expected = "\npackage main\n\nimport \"fmt\"\n\nfunc main() {\n  fmt.Println(\"Hello, world!\")\n}";
        assert_eq!(remove_comments(COMMENTED), expected);
    }
}
