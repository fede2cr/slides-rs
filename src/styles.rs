//! Theme selection, slide rendering, and small text layout helpers.
//!
//! Mirrors `slides/styles/styles.go` plus the `tabSpaces` constant from
//! `slides/internal/model/model.go`. Glamour does not exist on the Rust
//! side; we use [`termimad`] to render markdown and provide a thin
//! mapper from the Glamour JSON theme schema onto [`MadSkin`] so the
//! existing example themes keep working.
//!
//! The mapping is intentionally minimal — headings, code, list bullets,
//! block quote, link, strong/emph. Unsupported keys are ignored.

#![allow(dead_code)] // wired up by Steps 9–10.

use regex::Regex;
use serde::Deserialize;
use std::path::Path;
use std::sync::OnceLock;
use termimad::MadSkin;
use termimad::crossterm::style::{Attribute, Color};

/// Tab expansion width, mirrors `tabSpaces` in
/// `slides/internal/model/model.go`.
pub const TAB_SPACES: &str = "    ";

/// Salmon palette used for the author/page text in the status bar.
/// Mirrors the `salmon` constant from `slides/styles/styles.go`.
pub const SALMON: (u8, u8, u8) = (0xE8, 0xB4, 0xBC);

/// Embedded default Glamour theme — copied verbatim from
/// `slides/styles/theme.json`.
pub const DEFAULT_THEME_JSON: &[u8] = include_bytes!("../assets/theme.json");

/// Select a [`MadSkin`] based on the theme identifier from the
/// front-matter. Mirrors `SelectTheme` in the Go source.
///
/// * `ascii`, `light`, `dark`, `notty` → termimad presets
/// * `http(s)://...` → not yet supported, falls back to default
/// * any other string → treated as a path to a Glamour-style JSON file
/// * anything else, or load failure → embedded default theme
pub fn select_theme(theme: &str) -> MadSkin {
    match theme {
        "ascii" => ascii_skin(),
        "light" => MadSkin::default_light(),
        "dark" => MadSkin::default_dark(),
        "notty" => MadSkin::no_style(),
        path if path.starts_with("http://") || path.starts_with("https://") => {
            // TODO(step-11): fetch remote themes via ureq.
            default_skin()
        }
        path => match std::fs::read(Path::new(path)) {
            Ok(bytes) => skin_from_glamour_json(&bytes).unwrap_or_else(default_skin),
            Err(_) => default_skin(),
        },
    }
}

/// Embedded default theme parsed into a [`MadSkin`].
pub fn default_skin() -> MadSkin {
    skin_from_glamour_json(DEFAULT_THEME_JSON).unwrap_or_default()
}

fn ascii_skin() -> MadSkin {
    let mut s = MadSkin::no_style();
    s.bullet = termimad::StyledChar::from_fg_char(Color::White, '-');
    s
}

/// Parse a Glamour-style theme JSON and apply a subset of its fields to
/// a fresh [`MadSkin`]. Returns `None` if the JSON cannot be parsed at
/// all (malformed input); unknown fields are silently ignored.
pub fn skin_from_glamour_json(bytes: &[u8]) -> Option<MadSkin> {
    let theme: GlamourTheme = serde_json::from_slice(bytes).ok()?;
    let mut skin = MadSkin::default();
    theme.apply(&mut skin);
    Some(skin)
}

/// Render a markdown slide to a styled string (ANSI escapes). `width`
/// is the target column count for word wrapping.
pub fn render_slide(markdown: &str, skin: &MadSkin, width: usize) -> String {
    let expanded = expand_tabs(markdown);
    let normalized = normalize_html_breaks(&expanded);
    let text = skin.text(&normalized, Some(width));
    text.to_string()
}

/// Replace HTML `<br>` / `<br/>` / `<br />` tags with blank-line
/// separators so termimad renders them as visible vertical spacers
/// — matching how the Go version (glamour) treats raw HTML breaks.
fn normalize_html_breaks(input: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    re.replace_all(input, "\n\n").into_owned()
}

/// Expand `\t` to four spaces, matching Go's tabSpaces handling.
pub fn expand_tabs(input: &str) -> String {
    input.replace('\t', TAB_SPACES)
}

/// Pad `left` with spaces so that `left + right` is exactly `width`
/// columns wide on each line of `left`. Mirrors `JoinHorizontal` in
/// `slides/styles/styles.go`.
pub fn join_horizontal(left: &str, right: &str, width: usize) -> String {
    let right_width = display_width(right);
    let target = width.saturating_sub(right_width);
    let mut out = String::new();
    let mut first = true;
    for line in left.lines() {
        if !first {
            out.push('\n');
        }
        first = false;
        let pad = target.saturating_sub(display_width(line));
        out.push_str(line);
        for _ in 0..pad {
            out.push(' ');
        }
    }
    out.push_str(right);
    out
}

/// Pad `top` with blank lines so that `top` followed by `bottom`
/// occupies exactly `height` lines. Mirrors `JoinVertical` in
/// `slides/styles/styles.go`.
pub fn join_vertical(top: &str, bottom: &str, height: usize) -> String {
    let top_lines: Vec<&str> = top.split('\n').collect();
    let bottom_lines: Vec<&str> = bottom.split('\n').collect();
    let target_top = height.saturating_sub(bottom_lines.len());
    let mut out = String::new();
    for (i, line) in top_lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    let current = top_lines.len();
    for _ in current..target_top {
        out.push('\n');
    }
    // Separator between the padded top region and the bottom block.
    out.push('\n');
    out.push_str(bottom);
    out
}

/// Approximate the display width of a string, ignoring ANSI escapes.
pub(crate) fn display_width(s: &str) -> usize {
    use unicode_width::UnicodeWidthStr;
    strip_ansi(s).width()
}

fn strip_ansi(s: &str) -> String {
    // Minimal CSI stripper — adequate for our padding math.
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next(); // consume '['
            for end in chars.by_ref() {
                if end.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Glamour JSON schema (subset)
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct GlamourTheme {
    document: Block,
    block_quote: Block,
    paragraph: Block,
    list: Block,
    heading: Block,
    h1: Block,
    h2: Block,
    h3: Block,
    h4: Block,
    h5: Block,
    h6: Block,
    emph: Block,
    strong: Block,
    item: Block,
    link: Block,
    code: Block,
    code_block: Block,
    hr: Block,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Block {
    color: Option<String>,
    background_color: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    crossed_out: Option<bool>,
    prefix: Option<String>,
    suffix: Option<String>,
}

impl Block {
    fn fg(&self) -> Option<Color> {
        self.color.as_deref().and_then(parse_color)
    }
    fn bg(&self) -> Option<Color> {
        self.background_color.as_deref().and_then(parse_color)
    }
}

impl GlamourTheme {
    fn apply(&self, skin: &mut MadSkin) {
        // Headings — Glamour schema is 1-indexed; MadSkin.headers is 0-indexed.
        for (i, h) in [&self.h1, &self.h2, &self.h3, &self.h4, &self.h5, &self.h6]
            .iter()
            .enumerate()
        {
            apply_line(&mut skin.headers[i].compound_style, h);
            // Heading defaults inherit from the generic `heading` entry.
            apply_line(&mut skin.headers[i].compound_style, &self.heading);
        }

        // Bold / italic.
        apply_line(&mut skin.bold, &self.strong);
        apply_line(&mut skin.italic, &self.emph);

        // Inline code and code blocks.
        apply_line(&mut skin.inline_code, &self.code);
        apply_line(&mut skin.code_block.compound_style, &self.code_block);

        // Block quote — mark colour comes from block_quote color (if any).
        if let Some(c) = self.block_quote.fg() {
            skin.quote_mark.set_fg(c);
        }

        // List bullet — Glamour stores the prefix as `block_prefix` on
        // `item`; we approximate by lifting the first non-space char.
        if let Some(prefix) = self.item.prefix.as_deref() {
            if let Some(ch) = prefix.chars().next() {
                skin.bullet = termimad::StyledChar::from_fg_char(Color::White, ch);
            }
        }

        // Horizontal rule colour.
        if let Some(c) = self.hr.fg() {
            skin.horizontal_rule.set_fg(c);
        }
    }
}

fn apply_line(compound: &mut termimad::CompoundStyle, block: &Block) {
    if let Some(c) = block.fg() {
        compound.set_fg(c);
    }
    if let Some(c) = block.bg() {
        compound.set_bg(c);
    }
    if block.bold.unwrap_or(false) {
        compound.add_attr(Attribute::Bold);
    }
    if block.italic.unwrap_or(false) {
        compound.add_attr(Attribute::Italic);
    }
    if block.underline.unwrap_or(false) {
        compound.add_attr(Attribute::Underlined);
    }
    if block.crossed_out.unwrap_or(false) {
        compound.add_attr(Attribute::CrossedOut);
    }
}

/// Parse a Glamour colour spec into a crossterm [`Color`].
///
/// Accepts:
/// * `#rgb`   — short hex, each digit doubled
/// * `#rrggbb` — long hex
/// * `0..=255` — ANSI 256-color index
fn parse_color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let (r, g, b) = match hex.len() {
            3 => {
                let bytes = hex.as_bytes();
                let r = double_hex(bytes[0])?;
                let g = double_hex(bytes[1])?;
                let b = double_hex(bytes[2])?;
                (r, g, b)
            }
            6 => (
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
            ),
            _ => return None,
        };
        Some(Color::Rgb { r, g, b })
    } else {
        s.parse::<u8>().ok().map(Color::AnsiValue)
    }
}

fn double_hex(b: u8) -> Option<u8> {
    let d = (b as char).to_digit(16)? as u8;
    Some(d * 16 + d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tabs_replaces_tabs() {
        assert_eq!(expand_tabs("a\tb"), "a    b");
        assert_eq!(expand_tabs("no tabs"), "no tabs");
    }

    #[test]
    fn join_horizontal_pads_to_width() {
        let out = join_horizontal("left", "right", 20);
        assert_eq!(strip_ansi(&out).len(), 20);
        assert!(out.starts_with("left"));
        assert!(out.ends_with("right"));
    }

    #[test]
    fn join_horizontal_multiline_pads_last_line() {
        // Mirrors lipgloss.PlaceHorizontal: every line of the left block
        // is padded to width-right_width; `right` is then appended to the
        // final line of the block.
        let out = join_horizontal("hello\nworld", "end", 10);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 2);
        // target_left_width = 10 - len("end") = 7.
        assert_eq!(lines[0], "hello  ");
        assert_eq!(lines[1], "world  end");
        assert_eq!(lines[1].len(), 10);
    }

    #[test]
    fn join_vertical_pads_to_height() {
        // Mirrors lipgloss.PlaceVertical: the top block is padded with
        // blank rows so that top_rows + bottom_rows == height.
        let out = join_vertical("top", "bottom", 5);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 5, "expected 5 rows, got: {out:?}");
        assert_eq!(lines[0], "top");
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "bottom");
    }

    #[test]
    fn parse_color_long_hex() {
        assert_eq!(
            parse_color("#E8B4BC"),
            Some(Color::Rgb { r: 0xE8, g: 0xB4, b: 0xBC })
        );
    }

    #[test]
    fn parse_color_short_hex() {
        assert_eq!(
            parse_color("#9fc"),
            Some(Color::Rgb { r: 0x99, g: 0xFF, b: 0xCC })
        );
    }

    #[test]
    fn parse_color_ansi_index() {
        assert_eq!(parse_color("203"), Some(Color::AnsiValue(203)));
    }

    #[test]
    fn parse_color_rejects_garbage() {
        assert_eq!(parse_color("not-a-color"), None);
        assert_eq!(parse_color("#zzz"), None);
        assert_eq!(parse_color("999"), None); // > 255
    }

    #[test]
    fn select_theme_known_names_succeed() {
        // Smoke test — verify each named preset returns a usable skin.
        for name in ["ascii", "light", "dark", "notty"] {
            let skin = select_theme(name);
            let out = render_slide("# hi\n", &skin, 40);
            assert!(!out.is_empty(), "theme {name} rendered empty");
        }
    }

    #[test]
    fn select_theme_unknown_path_falls_back_to_default() {
        let skin = select_theme("/nonexistent/path/theme.json");
        let out = render_slide("# hi\n", &skin, 40);
        assert!(!out.is_empty());
    }

    #[test]
    fn default_theme_json_parses() {
        let skin = skin_from_glamour_json(DEFAULT_THEME_JSON);
        assert!(skin.is_some(), "embedded default theme failed to parse");
    }

    #[test]
    fn select_theme_loads_file() {
        let skin = select_theme("assets/theme.json");
        let out = render_slide("# hi\n", &skin, 40);
        assert!(!out.is_empty());
    }

    #[test]
    fn render_slide_word_wraps_at_width() {
        let skin = MadSkin::no_style();
        let long = "word ".repeat(40);
        let out = render_slide(&long, &skin, 20);
        // Should contain multiple lines.
        assert!(out.contains('\n'), "expected word wrap, got: {out:?}");
    }

    #[test]
    fn render_slide_treats_html_br_as_break() {
        let skin = MadSkin::no_style();
        let out = render_slide("alpha<br>beta<br/>gamma<br />delta", &skin, 40);
        assert!(!out.contains("<br"), "raw <br> leaked: {out:?}");
        // Each <br> should produce a visible vertical separator, so the
        // four words end up on at least four distinct lines.
        let lines: Vec<&str> = out
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        assert!(lines.len() >= 4, "expected 4+ non-empty lines, got {lines:?}");
        assert_eq!(lines[0], "alpha");
        assert_eq!(lines[1], "beta");
        assert_eq!(lines[2], "gamma");
        assert_eq!(lines[3], "delta");
    }
}
