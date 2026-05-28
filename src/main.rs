mod app;
mod cli;
mod code;
mod file;
mod markdown;
mod meta;
mod navigation;
mod paging;
mod process;
mod styles;

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;

use crate::app::{App, install_panic_hook};
use crate::cli::{Cli, Command};
use crate::meta::Meta;

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Command::Serve { file }) => {
            let _ = file;
            eprintln!("slides: `serve` subcommand is not yet implemented");
            std::process::exit(1);
        }
        None => run(cli.file)?,
    }
    Ok(())
}

fn run(file: Option<PathBuf>) -> Result<()> {
    install_panic_hook();

    let mut src = markdown::load(file.as_deref())?;
    let (meta, has_front_matter) = Meta::parse(&src.front_matter);
    if has_front_matter && src.slides.len() > 1 {
        src.slides.remove(0);
    }

    let last_mtime = file
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());

    let app = App::new(src.slides, meta, file, last_mtime);
    app.run()
}
