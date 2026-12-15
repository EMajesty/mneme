mod app;
mod cli;
mod config;
mod db;
mod display;
mod jobs;
mod library;
mod metadata;
mod search;

use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let cli = cli::Cli::parse();
    let cfg = config::Config::load(cli.config.as_deref())?;
    let db = db::LibraryDb::open(&cfg.data_dir()?.join("library.sqlite3"))?;
    match cli.command {
        Some(cli::Command::Sync { refresh_metadata }) => {
            jobs::sync_once(&db, &cfg, refresh_metadata)?;
            println!("Sync complete");
        }
        Some(cli::Command::List { json }) => cli::list(&db, json)?,
        Some(cli::Command::Search { query, json }) => cli::search(&db, &query, json)?,
        Some(cli::Command::Roots { action }) => cli::roots(&cfg, action)?,
        Some(cli::Command::Doctor) => cli::doctor(&cfg, &db)?,
        None => app::run(cfg, db)?,
    }
    Ok(())
}
