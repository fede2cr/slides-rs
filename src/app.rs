//! Ratatui application — owns the slide state, handles input, draws frames.
//!
//! Mirrors `Model.Update` / `Model.View` in
//! `slides/internal/model/model.go`. Bubble Tea's message loop becomes
//! a straightforward `crossterm::event::poll` loop here, with a
//! once-per-second mtime check standing in for the `fileWatchCmd`
//! goroutine.

#![allow(dead_code)] // exercised through `main::run`.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use ansi_to_tui::IntoText;
use anyhow::{Context, Result};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::Paragraph;
use termimad::MadSkin;

use crate::code;
use crate::markdown;
use crate::meta::Meta;
use crate::navigation::{self, Pages, Search, State};
use crate::paging::format_paging;
use crate::styles;

/// The poll interval for the event loop. Short enough to feel responsive;
/// long enough to amortise the mtime check cost.
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// The file-watch cadence — mirrors `tea.Every(time.Second, ...)`.
const FILE_WATCH_INTERVAL: Duration = Duration::from_secs(1);

/// Top-level presentation app. Built by [`App::new`] and driven by
/// [`App::run`].
pub struct App {
    pub slides: Vec<String>,
    pub page: usize,
    pub buffer: String,
    pub virtual_text: String,
    pub meta: Meta,
    pub skin: MadSkin,
    pub file_name: Option<PathBuf>,
    pub last_mtime: Option<SystemTime>,
    pub search: Search,
    pub size: Rect,
}

impl App {
    /// Build a new [`App`] from a fully-parsed source and metadata.
    pub fn new(
        slides: Vec<String>,
        meta: Meta,
        file_name: Option<PathBuf>,
        last_mtime: Option<SystemTime>,
    ) -> Self {
        let skin = styles::select_theme(&meta.theme);
        Self {
            slides,
            page: 0,
            buffer: String::new(),
            virtual_text: String::new(),
            meta,
            skin,
            file_name,
            last_mtime,
            search: Search::new(),
            size: Rect::default(),
        }
    }

    /// Run the app to completion: enters alt-screen + raw mode, drives
    /// the event loop, then restores the terminal on exit (including on
    /// panic, via the [`TerminalGuard`] RAII wrapper).
    pub fn run(mut self) -> Result<()> {
        let mut stdout = io::stdout();
        enable_raw_mode().context("enable raw mode")?;
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .context("enter alt screen")?;
        let _guard = TerminalGuard;

        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend).context("create terminal")?;

        let mut last_watch = Instant::now();
        loop {
            terminal.draw(|f| {
                self.size = f.area();
                draw(f, &self);
            })?;

            if event::poll(POLL_INTERVAL)? {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => {
                        if !self.handle_key(key) {
                            break;
                        }
                    }
                    Event::Resize(w, h) => {
                        self.size = Rect::new(0, 0, w, h);
                    }
                    _ => {}
                }
            }

            if last_watch.elapsed() >= FILE_WATCH_INTERVAL {
                self.check_file_changed();
                last_watch = Instant::now();
            }
        }

        Ok(())
    }

    /// Handle one key event. Returns `false` to request app shutdown.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        // Quit shortcuts work from any mode.
        if matches!(key.code, KeyCode::Char('c')) && key.modifiers.contains(KeyModifiers::CONTROL)
            && !self.search.active
        {
            return false;
        }

        if self.search.active {
            self.handle_search_key(key);
            return true;
        }

        match key.code {
            KeyCode::Char('/') => {
                self.search.begin();
                return true;
            }
            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let mut search = std::mem::take(&mut self.search);
                search.execute(self);
                self.search = search;
                return true;
            }
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.run_code_blocks();
                return true;
            }
            KeyCode::Char('y') => {
                self.yank_code_blocks();
                return true;
            }
            KeyCode::Char('q') => return false,
            _ => {}
        }

        // Translate the key event into the string keys understood by
        // `navigation::navigate`, then drive the state machine.
        let key_str = key_to_str(key);
        let state = navigation::navigate(
            State {
                buffer: self.buffer.clone(),
                page: self.page,
                total_slides: self.slides.len(),
            },
            &key_str,
        );
        self.buffer = state.buffer;
        self.set_page(state.page);
        true
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => {
                if !self.search.query().is_empty() {
                    let mut search = std::mem::replace(&mut self.search, Search::new());
                    search.execute(self);
                    self.search = search;
                } else {
                    self.search.done();
                }
            }
            KeyCode::Esc => {
                self.search.set_query("");
                self.search.done();
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.search.set_query("");
                self.search.done();
            }
            KeyCode::Char(c) => {
                let mut q = self.search.query().to_string();
                q.push(c);
                self.search.set_query(&q);
            }
            KeyCode::Backspace => {
                let mut q = self.search.query().to_string();
                q.pop();
                self.search.set_query(&q);
            }
            _ => {}
        }
    }

    fn run_code_blocks(&mut self) {
        let slide = self.current_slide().to_string();
        match code::parse(&slide) {
            Ok(blocks) => {
                let outs: Vec<String> = blocks
                    .iter()
                    .map(|b| code::execute(b).out)
                    .collect();
                self.virtual_text = outs.join("\n");
            }
            Err(err) => {
                self.virtual_text = format!("\n{err}");
            }
        }
    }

    fn yank_code_blocks(&mut self) {
        let slide = self.current_slide().to_string();
        let Ok(blocks) = code::parse(&slide) else {
            return;
        };
        // Best-effort clipboard write — silently ignored if no clipboard
        // backend is available (no DISPLAY, no Wayland socket, etc.).
        if let Ok(mut cb) = arboard::Clipboard::new() {
            for b in &blocks {
                let _ = cb.set_text(b.code.clone());
            }
        }
    }

    fn check_file_changed(&mut self) {
        let Some(path) = self.file_name.clone() else {
            return;
        };
        let Ok(meta) = std::fs::metadata(&path) else {
            return;
        };
        let Ok(mtime) = meta.modified() else { return };
        if Some(mtime) == self.last_mtime {
            return;
        }
        self.last_mtime = Some(mtime);
        if let Ok(mut src) = markdown::load(Some(&path)) {
            let (meta, has_fm) = Meta::parse(&src.front_matter);
            if has_fm && src.slides.len() > 1 {
                src.slides.remove(0);
            }
            self.meta = meta;
            self.slides = src.slides;
            if self.page >= self.slides.len() {
                self.page = self.slides.len().saturating_sub(1);
            }
        }
    }

    fn current_slide(&self) -> &str {
        self.slides
            .get(self.page)
            .map(|s| s.as_str())
            .unwrap_or_default()
    }
}

impl Pages for App {
    fn current_page(&self) -> usize {
        self.page
    }
    fn set_page(&mut self, page: usize) {
        if self.page == page {
            return;
        }
        self.virtual_text.clear();
        self.page = page;
    }
    fn pages(&self) -> &[String] {
        &self.slides
    }
}

/// RAII guard that restores the terminal on drop, including from a panic.
struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
    }
}

/// Install a `set_hook` that runs the same teardown as [`TerminalGuard`]
/// before the default panic handler prints — otherwise a panic leaves the
/// user in alt-screen + raw mode with no echo.
pub fn install_panic_hook() {
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        original(info);
    }));
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Draw one frame. Public so the headless test backend can call it too.
pub fn draw(frame: &mut ratatui::Frame, app: &App) {
    let area = frame.area();
    // Status bar gets 2 rows: a blank padding row + the status line, to
    // mirror lipgloss `Status.Padding(1)` from the Go version.
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(2)])
        .split(area);

    // Slide body.
    let slide_text = render_slide_text(app, chunks[0].width);
    frame.render_widget(Paragraph::new(slide_text), chunks[0]);

    // Status bar: row 0 is blank padding, row 1 is content.
    let status_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(chunks[1]);
    frame.render_widget(status_paragraph(app, status_rows[1].width), status_rows[1]);
}

fn render_slide_text<'a>(app: &App, width: u16) -> Text<'a> {
    let raw = app.current_slide();
    // Strip presenter-only `///` lines before rendering.
    let cleaned = code::hide_comments(raw);
    let mut rendered = styles::render_slide(&cleaned, &app.skin, width as usize);
    if !app.virtual_text.is_empty() {
        rendered.push_str(&app.virtual_text);
    }
    rendered
        .into_text()
        .unwrap_or_else(|_| Text::from(rendered))
}

fn status_paragraph<'a>(app: &App, width: u16) -> Paragraph<'a> {
    let salmon = Color::Rgb(styles::SALMON.0, styles::SALMON.1, styles::SALMON.2);

    // Left side: search prompt (faint, 2-space left margin to mimic
    // `styles.Search.MarginLeft(2)`) or author + date (salmon + faint,
    // matching `styles.Author` and `styles.Date`).
    let (left_spans, left_plain): (Vec<Span<'a>>, String) = if app.search.active {
        let text = format!("  / {}", app.search.query());
        (
            vec![Span::styled(
                text.clone(),
                Style::default().add_modifier(Modifier::DIM),
            )],
            text,
        )
    } else {
        // `Author.MarginLeft(2)` + author, then `Date.Margin(0, 1)` =
        // 1 space on each side, then date.
        let author = format!("  {}", app.meta.author);
        let date = format!(" {} ", app.meta.date);
        let plain = format!("{author}{date}");
        (
            vec![
                Span::styled(author, Style::default().fg(salmon)),
                Span::styled(date, Style::default().add_modifier(Modifier::DIM)),
            ],
            plain,
        )
    };

    // Right side: paging + `Page.MarginRight(3)` = 3 trailing spaces.
    let paging = format_paging(&app.meta.paging, app.page + 1, app.slides.len());
    let right_text = format!("{paging}   ");

    let left_width = styles::display_width(&left_plain);
    let right_width = styles::display_width(&right_text);
    let pad = (width as usize)
        .saturating_sub(left_width)
        .saturating_sub(right_width);

    let mut spans = left_spans;
    spans.push(Span::raw(" ".repeat(pad)));
    spans.push(Span::styled(right_text, Style::default().fg(salmon)));

    Paragraph::new(Line::from(spans))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Translate a [`KeyEvent`] into the string keys understood by
/// [`navigation::navigate`]: digits, lower/uppercase letters, named keys
/// (`up`, `down`, `left`, `right`, `enter`, `pgup`, `pgdown`).
fn key_to_str(key: KeyEvent) -> String {
    match key.code {
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Enter => "enter".into(),
        KeyCode::PageUp => "pgup".into(),
        KeyCode::PageDown => "pgdown".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::Esc => "esc".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Tab => "tab".into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Meta;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn sample_app() -> App {
        let slides = vec![
            "# Slide 1\n\nFirst slide body.\n".to_string(),
            "# Slide 2\n\nSecond slide body.\n".to_string(),
            "# Slide 3\n\nThird slide body.\n".to_string(),
        ];
        App::new(slides, Meta::defaults(), None, None)
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press_with(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn arrow_keys_navigate() {
        let mut app = sample_app();
        assert_eq!(app.page, 0);
        assert!(app.handle_key(press(KeyCode::Right)));
        assert_eq!(app.page, 1);
        assert!(app.handle_key(press(KeyCode::Down)));
        assert_eq!(app.page, 2);
        assert!(app.handle_key(press(KeyCode::Left)));
        assert_eq!(app.page, 1);
    }

    #[test]
    fn buffer_count_then_g_jumps() {
        let mut app = sample_app();
        app.handle_key(press(KeyCode::Char('2')));
        assert_eq!(app.buffer, "2");
        app.handle_key(press(KeyCode::Char('G')));
        // 1-indexed clamp: 2G → page index 1.
        assert_eq!(app.page, 1);
        assert_eq!(app.buffer, "");
    }

    #[test]
    fn q_quits() {
        let mut app = sample_app();
        assert!(!app.handle_key(press(KeyCode::Char('q'))));
    }

    #[test]
    fn ctrl_c_quits() {
        let mut app = sample_app();
        assert!(!app.handle_key(press_with(KeyCode::Char('c'), KeyModifiers::CONTROL)));
    }

    #[test]
    fn slash_enters_search() {
        let mut app = sample_app();
        assert!(!app.search.active);
        app.handle_key(press(KeyCode::Char('/')));
        assert!(app.search.active);
        // Typing chars appends to the query.
        app.handle_key(press(KeyCode::Char('S')));
        app.handle_key(press(KeyCode::Char('l')));
        assert_eq!(app.search.query(), "Sl");
        // Esc cancels.
        app.handle_key(press(KeyCode::Esc));
        assert!(!app.search.active);
    }

    #[test]
    fn search_enter_jumps_to_match() {
        let mut app = sample_app();
        app.handle_key(press(KeyCode::Char('/')));
        for c in "Third".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        app.handle_key(press(KeyCode::Enter));
        assert_eq!(app.page, 2);
        assert!(!app.search.active);
    }

    #[test]
    fn set_page_clears_virtual_text() {
        let mut app = sample_app();
        app.virtual_text = "leftover".into();
        app.set_page(1);
        assert!(app.virtual_text.is_empty());
    }

    #[test]
    fn draws_without_panic_on_test_backend() {
        let mut terminal =
            Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        let app = sample_app();
        terminal
            .draw(|f| draw(f, &app))
            .expect("draw");
    }

    #[test]
    fn status_bar_has_padding_row_and_paging() {
        // 40x10 keeps the buffer dump readable.
        let mut terminal =
            Terminal::new(TestBackend::new(40, 10)).expect("terminal");
        let mut app = sample_app();
        // Force a deterministic paging template so we can search the buffer.
        app.meta.paging = "Slide %d / %d".to_string();
        app.meta.author = "Tester".to_string();
        app.meta.date = "2026-05-27".to_string();
        terminal.draw(|f| draw(f, &app)).expect("draw");

        let buffer = terminal.backend().buffer().clone();
        // Last row holds the status content; row above it is the padding
        // blank line that mirrors lipgloss `Status.Padding(1)`.
        let last = buffer.area().height - 1;
        let padding = buffer.area().height - 2;

        let status_line: String = (0..buffer.area().width)
            .map(|x| buffer[(x, last)].symbol())
            .collect::<Vec<_>>()
            .concat();
        let padding_line: String = (0..buffer.area().width)
            .map(|x| buffer[(x, padding)].symbol())
            .collect::<Vec<_>>()
            .concat();

        assert!(padding_line.trim().is_empty(), "padding row should be blank");
        assert!(status_line.contains("Tester"), "missing author: {status_line:?}");
        assert!(status_line.contains("2026-05-27"), "missing date: {status_line:?}");
        assert!(
            status_line.contains("Slide 1 / 3"),
            "missing paging: {status_line:?}"
        );
        // Author has a 2-space left margin.
        assert!(
            status_line.starts_with("  Tester"),
            "author margin missing: {status_line:?}"
        );
        // Page has a 3-space right margin.
        assert!(
            status_line.trim_end_matches(' ').ends_with("Slide 1 / 3"),
            "page margin missing: {status_line:?}"
        );
    }

    #[test]
    fn search_mode_shows_query_in_status() {
        let mut terminal =
            Terminal::new(TestBackend::new(40, 6)).expect("terminal");
        let mut app = sample_app();
        app.search.begin();
        app.search.set_query("foo");
        terminal.draw(|f| draw(f, &app)).expect("draw");

        let buffer = terminal.backend().buffer().clone();
        let last = buffer.area().height - 1;
        let status_line: String = (0..buffer.area().width)
            .map(|x| buffer[(x, last)].symbol())
            .collect::<Vec<_>>()
            .concat();
        assert!(
            status_line.contains("/ foo"),
            "missing search prompt: {status_line:?}"
        );
    }
}
