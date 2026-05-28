//! Vim-style navigation state machine plus regex slide search.
//!
//! Mirrors `slides/internal/navigation/navigation.go` and `search.go`.
//! The textinput widget owned by the Go `Search` struct lives in the UI
//! layer; this module exposes a plain query string so the logic is
//! testable without a TUI.

// Wired up in Step 9 (Ratatui app); silence until then.
#![allow(dead_code)]

use regex::Regex;

/// Tracks the running keystroke buffer and current page within a
/// presentation of `total_slides` slides.
///
/// Mirrors `navigation.State` field-for-field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub buffer: String,
    pub page: usize,
    pub total_slides: usize,
}

/// Apply a single key press to `state`, returning the new state.
///
/// Recognized keys:
/// - digits `0`–`9` accumulate into `buffer`
/// - `g` then `g` jumps to slide 0
/// - `G` jumps to the last slide (or `<n>G` to slide `n`, 1-indexed)
/// - next: `space`, `down`, `j`, `right`, `l`, `enter`, `n`, `pgdown`
/// - prev: `up`, `k`, `left`, `h`, `p`, `pgup`, `N`
///
/// Any other key clears the buffer and leaves the page unchanged
/// (matches the Go default branch).
pub fn navigate(state: State, key: &str) -> State {
    let State {
        buffer,
        page,
        total_slides,
    } = state;

    match key {
        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
            let new_buffer = if buffer_is_numeric(&buffer) {
                let mut b = buffer;
                b.push_str(key);
                b
            } else {
                key.to_owned()
            };
            State {
                buffer: new_buffer,
                page,
                total_slides,
            }
        }
        "g" => {
            if buffer == "g" {
                State {
                    buffer: String::new(),
                    page: 0,
                    total_slides,
                }
            } else {
                State {
                    buffer: "g".to_owned(),
                    page,
                    total_slides,
                }
            }
        }
        "G" => {
            let target = if buffer_is_numeric(&buffer) {
                navigate_slide(&buffer, total_slides)
            } else {
                total_slides.saturating_sub(1)
            };
            State {
                buffer: String::new(),
                page: target,
                total_slides,
            }
        }
        " " | "down" | "j" | "right" | "l" | "enter" | "n" | "pgdown" => State {
            buffer: String::new(),
            page: navigate_next(page, total_slides, &buffer),
            total_slides,
        },
        "up" | "k" | "left" | "h" | "p" | "pgup" | "N" => State {
            buffer: String::new(),
            page: navigate_previous(page, total_slides, &buffer),
            total_slides,
        },
        _ => State {
            buffer: String::new(),
            page,
            total_slides,
        },
    }
}

fn buffer_is_numeric(buffer: &str) -> bool {
    !buffer.is_empty() && buffer.parse::<u32>().is_ok()
}

fn navigate_next(page: usize, total_slides: usize, buffer: &str) -> usize {
    repeatable_action(
        |p, total| {
            if p + 1 < total {
                p + 1
            } else {
                total.saturating_sub(1)
            }
        },
        page,
        total_slides,
        buffer,
    )
}

fn navigate_previous(page: usize, total_slides: usize, buffer: &str) -> usize {
    repeatable_action(
        |p, _total| if p > 0 { p - 1 } else { p },
        page,
        total_slides,
        buffer,
    )
}

/// Jump to a 1-indexed slide number parsed from `buffer`, clamped to
/// `[0, total_slides - 1]`. Matches Go's `navigateSlide`.
fn navigate_slide(buffer: &str, total_slides: usize) -> usize {
    let dest: i64 = buffer.parse().unwrap_or(0);
    let dest = dest - 1;
    if total_slides == 0 {
        return 0;
    }
    if dest > (total_slides as i64 - 1) {
        return total_slides - 1;
    }
    if dest < 0 {
        return 0;
    }
    dest as usize
}

fn repeatable_action<F>(step: F, page: usize, total_slides: usize, buffer: &str) -> usize
where
    F: Fn(usize, usize) -> usize,
{
    if !buffer_is_numeric(buffer) {
        return step(page, total_slides);
    }
    let repeat: u32 = buffer.parse().unwrap_or(0);
    if repeat == 0 {
        // Vim's "0" is a no-op as a count prefix — preserve that.
        return step(page, total_slides);
    }
    let mut p = page;
    for _ in 0..repeat {
        p = step(p, total_slides);
    }
    p
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Indirection so search can mutate the page index without taking a
/// reference to the full app model (mirrors the `navigation.Model`
/// interface in Go).
pub trait Pages {
    fn current_page(&self) -> usize;
    fn set_page(&mut self, page: usize);
    fn pages(&self) -> &[String];
}

/// Search state.
///
/// Unlike the Go version this does not own a textinput widget — the UI
/// layer (Step 9) will wrap this with a `tui-input` field. `active`
/// drives whether the status bar shows the search prompt.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub active: bool,
    query: String,
}

impl Search {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query<S: Into<String>>(&mut self, query: S) {
        self.query = query.into();
    }

    /// Mark the search as done without clearing the query buffer
    /// (so `ctrl+n` can repeat the search).
    pub fn done(&mut self) {
        self.active = false;
    }

    /// Begin a new search, clearing the previous buffer.
    pub fn begin(&mut self) {
        self.active = true;
        self.query.clear();
    }

    /// Run the current query against `model.pages()`, advancing to the
    /// next match (wrapping around to the start if needed). Empty
    /// queries and unparseable regexes are no-ops.
    pub fn execute<M: Pages>(&mut self, model: &mut M) {
        let mut expr = self.query.clone();
        self.done();

        if expr.is_empty() {
            return;
        }
        if let Some(stripped) = expr.strip_suffix("/i") {
            expr = format!("(?i){stripped}");
        }
        let Ok(pattern) = Regex::new(&expr) else {
            return;
        };

        let total = model.pages().len();
        let current = model.current_page();

        // Search from current+1 to end, then 0 to current-1.
        // The current page is intentionally skipped (matches Go).
        let try_match = |i: usize, model: &mut M| -> bool {
            if pattern.is_match(&model.pages()[i]) {
                model.set_page(i);
                true
            } else {
                false
            }
        };

        for i in (current + 1)..total {
            if try_match(i, model) {
                return;
            }
        }
        for i in 0..current {
            if try_match(i, model) {
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn run_keys(keys: &str, total: usize) -> State {
        let mut state = State {
            buffer: String::new(),
            page: 0,
            total_slides: total,
        };
        for ch in keys.chars() {
            // Single-byte ASCII keys only — matches the Go test driver
            // which does `strings.Split(keys, "")`.
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            state = navigate(state, s);
        }
        state
    }

    #[test]
    fn navigation_matches_go_tests() {
        // (keys, target_page) — copied verbatim from navigation_test.go.
        let cases: &[(&str, usize)] = &[
            ("", 0),
            ("l", 1),
            ("jjjjjjjjjj", 10),
            ("jjjjjjjjjjjjj", 10),
            ("G", 10),
            ("llgg", 0),
            ("2j", 2),
            ("0j", 1),
            ("-11G", 10),
            ("0G", 0),
            ("3G", 2),
            ("11G", 10),
            ("101G", 10),
            ("nnN", 1),
        ];
        for (keys, target) in cases {
            let got = run_keys(keys, 11);
            let want = State {
                buffer: String::new(),
                page: *target,
                total_slides: 11,
            };
            assert_eq!(got, want, "keys = {keys:?}");
        }
    }

    #[test]
    fn navigate_named_keys() {
        // Named keys aren't exercised by the Go test driver (which
        // splits on chars), but they're recognized by `navigate`.
        let mut s = State {
            buffer: String::new(),
            page: 0,
            total_slides: 5,
        };
        s = navigate(s, "down");
        s = navigate(s, "right");
        s = navigate(s, "enter");
        s = navigate(s, "pgdown");
        assert_eq!(s.page, 4);
        s = navigate(s, "up");
        s = navigate(s, "left");
        s = navigate(s, "pgup");
        assert_eq!(s.page, 1);
    }

    #[test]
    fn buffer_is_numeric_rules() {
        assert!(buffer_is_numeric("0"));
        assert!(buffer_is_numeric("11"));
        assert!(!buffer_is_numeric(""));
        assert!(!buffer_is_numeric("g"));
        assert!(!buffer_is_numeric("-1"));
    }

    // -- Search -------------------------------------------------------------

    struct MockModel {
        slides: Vec<String>,
        page: usize,
    }

    impl Pages for MockModel {
        fn current_page(&self) -> usize {
            self.page
        }
        fn set_page(&mut self, page: usize) {
            self.page = page;
        }
        fn pages(&self) -> &[String] {
            &self.slides
        }
    }

    #[test]
    fn search_matches_go_tests() {
        let slides: Vec<String> = [
            "hi", "first", "second", "third", "AbCdEfG", "abcdefg", "seconds",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();

        let mut model = MockModel { slides, page: 0 };
        let mut search = Search::new();

        // (query, expected_page) — verbatim from search_test.go.
        let queries: &[(&str, usize)] = &[
            ("first", 1),
            ("abc", 5),
            ("abc", 5), // repeat: only one match → stays
            ("abc/i", 4),
            ("abc/i", 5),
            ("abc/i", 4),
            ("sec", 6),
            ("sec", 2),
            ("a.c", 5),
            ("a.c", 5),
            ("a.c/i", 4),
            ("a.c/i", 5),
        ];

        for (q, expected) in queries {
            search.set_query(*q);
            search.execute(&mut model);
            assert_eq!(model.current_page(), *expected, "query = {q:?}");
        }
    }

    #[test]
    fn search_empty_query_noop() {
        let mut model = MockModel {
            slides: vec!["a".into(), "b".into()],
            page: 0,
        };
        let mut s = Search::new();
        s.execute(&mut model);
        assert_eq!(model.current_page(), 0);
    }

    #[test]
    fn search_invalid_regex_noop() {
        let mut model = MockModel {
            slides: vec!["a".into(), "b".into()],
            page: 0,
        };
        let mut s = Search::new();
        s.set_query("(unclosed");
        s.execute(&mut model);
        assert_eq!(model.current_page(), 0);
    }

    #[test]
    fn search_lifecycle() {
        let mut s = Search::new();
        assert!(!s.active);
        s.begin();
        assert!(s.active);
        assert_eq!(s.query(), "");
        s.set_query("abc");
        s.done();
        assert!(!s.active);
        assert_eq!(s.query(), "abc"); // buffer preserved for ctrl+n
    }
}
