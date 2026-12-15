use crate::{config::Config, db::LibraryDb, display, search};
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
#[derive(Parser)]
#[command(
    name = "mneme",
    version,
    about = "A fast filesystem-native ebook library"
)]
pub struct Cli {
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
}
#[derive(Subcommand)]
pub enum Command {
    Sync {
        #[arg(long)]
        refresh_metadata: bool,
    },
    List {
        #[arg(long)]
        json: bool,
    },
    Search {
        query: String,
        #[arg(long)]
        json: bool,
    },
    Roots {
        #[command(subcommand)]
        action: RootAction,
    },
    Doctor,
}
#[derive(Subcommand)]
pub enum RootAction {
    Add { path: String },
    List,
}
pub fn list(db: &LibraryDb, json: bool) -> Result<()> {
    let x = db.all()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&x)?)
    } else {
        for b in x {
            println!(
                "{}\t{}\t{}",
                display::clean(&b.title),
                display::clean(&b.authors),
                display::clean(&b.format)
            )
        }
    }
    Ok(())
}
pub fn search(db: &LibraryDb, q: &str, json: bool) -> Result<()> {
    let b = db.all()?;
    let x = search::filter(&b, q);
    if json {
        println!("{}", serde_json::to_string_pretty(&x)?)
    } else {
        for b in x {
            println!(
                "{}\t{}\t{}",
                display::clean(&b.title),
                display::clean(&b.authors),
                display::clean(&b.format)
            )
        }
    }
    Ok(())
}
pub fn roots(cfg: &Config, a: RootAction) -> Result<()> {
    match a {
        RootAction::List => {
            for r in &cfg.library.roots {
                println!("{}", display::clean(r))
            }
        }
        RootAction::Add { path } => {
            let mut c = cfg.clone();
            c.library.roots.push(path);
            c.save()?;
            println!("Root added")
        }
    }
    Ok(())
}
pub fn doctor(cfg: &Config, db: &LibraryDb) -> Result<()> {
    println!(
        "Config: {}",
        display::clean(
            &cfg.path
                .as_deref()
                .unwrap_or(std::path::Path::new("default"))
                .display()
                .to_string()
        )
    );
    println!(
        "Roots: {}\nIndexed files: {}",
        cfg.roots().len(),
        db.all()?.len()
    );
    for r in cfg.roots() {
        println!(
            "  {} [{}]",
            display::clean(&r.display().to_string()),
            if r.is_dir() {
                "available"
            } else {
                "unavailable"
            }
        )
    }
    Ok(())
}
