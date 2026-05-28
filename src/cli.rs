//! Command-line interface for `slides`.
//!
//! Mirrors the Go entrypoint at `slides/main.go` and the `serve` subcommand
//! at `slides/internal/cmd/serve.go`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Terminal based presentation tool.
#[derive(Debug, Parser)]
#[command(name = "slides", version, about, long_about = None)]
pub struct Cli {
    /// Markdown file to present. Reads from stdin if omitted.
    pub file: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Start an SSH server to run slides.
    Serve {
        /// Markdown file to serve.
        file: Option<PathBuf>,
    },
}
