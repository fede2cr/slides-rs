//! YAML front-matter parsing for slide metadata.
//!
//! Mirrors `slides/internal/meta/meta.go`. Resolved values match the Go
//! version's defaults: `theme` from `$GLAMOUR_STYLE` (or `"default"`),
//! `author` from the current user's real name, `date` as today in
//! `YYYY-MM-DD`, and `paging` as `"Slide %d / %d"`.
//!
//! Date strings in front matter accept Go-style placeholders
//! (`YYYY`, `YY`, `MMMM`, `MMM`, `MM`, `mm`, `DD`, `dd`); see
//! [`parse_date_format`]. Literal strings with no placeholders pass
//! through verbatim.

use chrono::Local;
use serde::Deserialize;
/// Resolved presentation metadata (all fields filled with defaults when
/// absent from the front matter).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    pub theme: String,
    pub author: String,
    pub date: String,
    pub paging: String,
}

/// Intermediate type for `serde_yaml`. `Option` lets us distinguish
/// "absent" from "explicitly empty" (matches the Go `*string` trick).
#[derive(Debug, Deserialize, Default)]
struct ParsedMeta {
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    paging: Option<String>,
}

impl Meta {
    /// Create an empty `Meta` (matches `meta.New()` in the Go version).
    #[allow(dead_code)] // kept for parity with slides/internal/meta
    pub fn new() -> Self {
        Self::default()
    }

    /// Parse a slide's body as front matter.
    ///
    /// Returns `(meta, true)` if the body parsed as a YAML mapping
    /// (even one with no recognized keys), or `(defaults, false)` if
    /// YAML parsing failed. In both cases, missing fields are filled
    /// with the same defaults as the Go version.
    pub fn parse(header: &str) -> (Self, bool) {
        let fallback = Self::defaults();

        // Only inspect the first YAML document; a trailing `---\n`
        // (closing the front-matter fence) introduces a second empty
        // document that the single-doc `from_str` rejects.
        let first_doc = serde_yaml::Deserializer::from_str(header).next();
        let parsed = match first_doc {
            Some(doc) => match Option::<ParsedMeta>::deserialize(doc) {
                Ok(p) => p.unwrap_or_default(),
                Err(_) => return (fallback, false),
            },
            None => return (fallback, false),
        };

        let meta = Meta {
            theme: parsed.theme.unwrap_or(fallback.theme),
            author: parsed.author.unwrap_or(fallback.author),
            date: parsed.date.map_or(fallback.date, resolve_date),
            paging: parsed.paging.unwrap_or(fallback.paging),
        };
        (meta, true)
    }

    /// Return a `Meta` with all default values applied.
    pub fn defaults() -> Self {
        Self {
            theme: default_theme(),
            author: default_author(),
            date: default_date(),
            paging: default_paging(),
        }
    }
}

fn default_theme() -> String {
    match std::env::var("GLAMOUR_STYLE") {
        Ok(v) if !v.is_empty() => v,
        _ => "default".to_owned(),
    }
}

fn default_author() -> String {
    // `whoami::realname()` returns the GECOS / display name on Unix,
    // matching `os/user.Current().Name` from Go. Returns the empty
    // string when unavailable (mirrors the Go fallback).
    whoami::realname()
}

fn default_date() -> String {
    Local::now()
        .format(&parse_date_format("YYYY-MM-DD"))
        .to_string()
}

fn default_paging() -> String {
    "Slide %d / %d".to_owned()
}

/// Apply a date string from front matter, returning either the literal
/// value (when it contains no recognized placeholders) or today's date
/// formatted with the placeholder expansion.
///
/// Matches the Go logic:
/// ```text
/// parsedDate := parseDate(*tmp.Date)
/// if parsedDate == *tmp.Date { m.Date = *tmp.Date }
/// else { m.Date = time.Now().Format(parsedDate) }
/// ```
fn resolve_date(input: String) -> String {
    let formatted = parse_date_format(&input);
    if formatted == input {
        input
    } else {
        Local::now().format(&formatted).to_string()
    }
}

/// Translate Go-style date placeholders into a `chrono` format string.
///
/// Substitution order matches Go (`MMMM` before `MMM`, `MM` before `mm`),
/// so longer tokens win.
fn parse_date_format(value: &str) -> String {
    // (go_token, chrono_spec)
    const PAIRS: &[(&str, &str)] = &[
        ("YYYY", "%Y"),
        ("YY", "%y"),
        ("MMMM", "%B"),
        ("MMM", "%b"),
        ("MM", "%m"),
        ("mm", "%-m"),
        ("DD", "%d"),
        ("dd", "%-d"),
    ];

    let mut out = value.to_owned();
    for (from, to) in PAIRS {
        out = out.replace(from, to);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    fn today_iso() -> String {
        Local::now().format("%Y-%m-%d").to_string()
    }

    #[test]
    fn new_returns_empty_meta() {
        assert_eq!(Meta::new(), Meta::default());
    }

    #[test]
    fn parse_theme_from_header() {
        let (m, ok) = Meta::parse("---\ntheme: \"dark\"\n");
        assert!(ok);
        assert_eq!(m.theme, "dark");
        assert_eq!(m.date, today_iso());
        assert_eq!(m.paging, "Slide %d / %d");
    }

    #[test]
    fn parse_author_from_header() {
        let (m, _) = Meta::parse("---\nauthor: \"gopher\"\n");
        assert_eq!(m.author, "gopher");
        assert_eq!(m.theme, "default");
    }

    #[test]
    fn parse_paging_from_header() {
        let (m, _) = Meta::parse("---\npaging: \"%d of %d\"\n");
        assert_eq!(m.paging, "%d of %d");
    }

    #[test]
    fn parse_static_date_is_literal() {
        let (m, _) = Meta::parse("---\ndate: \"31/01/1970\"\n");
        assert_eq!(m.date, "31/01/1970");
    }

    #[test]
    fn parse_go_styled_date_formats_today() {
        let (m, _) = Meta::parse("---\ndate: \"MMM dd, YYYY\"\n");
        let expected = Local::now().format("%b %-d, %Y").to_string();
        assert_eq!(m.date, expected);
    }

    #[test]
    fn parse_yyyy_mm_dd() {
        let (m, _) = Meta::parse("---\ndate: \"YYYY-MM-DD\"\n");
        assert_eq!(m.date, today_iso());
    }

    #[test]
    fn parse_dd_mm_yy() {
        let (m, _) = Meta::parse("---\ndate: \"dd/mm/YY\"\n");
        let n = Local::now();
        let expected = format!("{}/{}/{:02}", n.day(), n.month(), n.year() % 100);
        assert_eq!(m.date, expected);
    }

    #[test]
    fn parse_mmmm_dd_yyyy() {
        let (m, _) = Meta::parse("---\ndate: \"MMMM DD, YYYY\"\n");
        let expected = Local::now().format("%B %d, %Y").to_string();
        assert_eq!(m.date, expected);
    }

    #[test]
    fn fallback_when_no_front_matter() {
        // Not a YAML mapping (starts with markdown) → defaults.
        let (m, _) = Meta::parse("\n# Header Slide\n > Subtitle\n");
        assert_eq!(m.theme, "default");
        assert_eq!(m.paging, "Slide %d / %d");
        assert_eq!(m.date, today_iso());
    }

    #[test]
    fn fallback_when_first_slide_is_only_comments() {
        // YAML accepts this (everything is a comment / scalar) but no
        // recognized keys exist → all defaults applied.
        let (m, _) = Meta::parse("---\n# Header Slide---\nContent\n");
        assert_eq!(m.theme, "default");
        assert_eq!(m.paging, "Slide %d / %d");
        assert_eq!(m.date, today_iso());
    }

    #[test]
    fn parse_full_header_example() {
        let header = "---\ntheme: \"dark\"\nauthor: \"Gopher\"\ndate: \"Apr. 4, 2021\"\npaging: \"%d\"\n---\n";
        let (m, ok) = Meta::parse(header);
        assert!(ok);
        assert_eq!(m.theme, "dark");
        assert_eq!(m.author, "Gopher");
        assert_eq!(m.date, "Apr. 4, 2021"); // no placeholders → literal
        assert_eq!(m.paging, "%d");
    }

    #[test]
    fn theme_env_var_overrides_default() {
        // SAFETY: tests sharing process env can race; we restore after.
        let prev = std::env::var("GLAMOUR_STYLE").ok();
        unsafe { std::env::set_var("GLAMOUR_STYLE", "ascii") };
        let theme = default_theme();
        match prev {
            Some(v) => unsafe { std::env::set_var("GLAMOUR_STYLE", v) },
            None => unsafe { std::env::remove_var("GLAMOUR_STYLE") },
        }
        assert_eq!(theme, "ascii");
    }

    #[test]
    fn parse_date_format_known_tokens() {
        assert_eq!(parse_date_format("YYYY-MM-DD"), "%Y-%m-%d");
        assert_eq!(parse_date_format("MMM dd, YYYY"), "%b %-d, %Y");
        assert_eq!(parse_date_format("MMMM DD, YYYY"), "%B %d, %Y");
        assert_eq!(parse_date_format("dd/mm/YY"), "%-d/%-m/%y");
        // Pass-through for unrecognized strings.
        assert_eq!(parse_date_format("31/01/1970"), "31/01/1970");
    }
}
