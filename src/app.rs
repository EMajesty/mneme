use crate::{config::Config, db::LibraryDb, library, search};
use anyhow::Result;
use crossterm::{event::{self, Event, KeyCode}, execute, terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen}};
use ratatui::{backend::CrosstermBackend, layout::{Constraint, Direction, Layout}, style::{Color, Modifier, Style}, text::{Line, Span}, widgets::{Block, Borders, Paragraph, Row, Table, TableState}, Terminal};
use std::{io, thread, time::Duration};

pub fn run(cfg: Config, db: LibraryDb) -> Result<()> {
    if cfg.library.roots.is_empty() { eprintln!("No roots configured. Add one with: mneme roots add ~/Books"); return Ok(()); }
    let (tx, rx) = std::sync::mpsc::channel();
    if cfg.library.sync_on_startup { let d = db.clone(); let c = cfg.clone(); thread::spawn(move || { let _ = tx.send(library::reconcile(&d, &c, None).unwrap_or(0)); }); }
    enable_raw_mode()?; let mut out = io::stdout(); execute!(out, EnterAlternateScreen)?;
    let mut term = Terminal::new(CrosstermBackend::new(out))?;
    let result = ui(&mut term, &db, &cfg, rx);
    disable_raw_mode()?; execute!(term.backend_mut(), LeaveAlternateScreen)?; term.show_cursor()?; result
}

fn ui(term: &mut Terminal<CrosstermBackend<io::Stdout>>, db: &LibraryDb, cfg: &Config, rx: std::sync::mpsc::Receiver<usize>) -> Result<()> {
    let mut query = String::new(); let mut books = db.all()?; let mut state = TableState::default(); state.select(Some(0)); let mut status = "Ready — / search · r sync · ? help · q quit".to_string();
    loop {
        if let Ok(n) = rx.try_recv() { status = format!("Sync complete — {n} files"); books = db.all()?; }
        let shown = search::filter(&books, &query); if shown.is_empty() { state.select(None); } else if state.selected().is_none() { state.select(Some(0)); }
        term.draw(|f| { let rows = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(2), Constraint::Min(3), Constraint::Length(1)]).split(f.area()); f.render_widget(Paragraph::new(Line::from(vec![Span::styled(" mneme", Style::default().add_modifier(Modifier::BOLD)), Span::raw(format!("                         {} books", books.len()))])), rows[0]); let cols = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(70), Constraint::Percentage(30)]).split(rows[1]); let table = Table::new(shown.iter().map(|b| Row::new(vec![b.title.clone(), b.authors.clone(), b.format.to_uppercase()])), [Constraint::Percentage(50), Constraint::Percentage(35), Constraint::Length(8)]).header(Row::new(vec!["TITLE", "AUTHOR", "FORMAT"]).style(Style::default().add_modifier(Modifier::BOLD))).row_highlight_style(Style::default().bg(Color::DarkGray)); f.render_stateful_widget(table, cols[0], &mut state); let detail = state.selected().and_then(|i| shown.get(i)).map(|b| format!("{}\n{}\n{}\n{}\n{}", b.title, b.authors, b.year.map(|x| x.to_string()).unwrap_or_default(), b.tags, b.filename)).unwrap_or_else(|| "No books found".into()); f.render_widget(Paragraph::new(detail).block(Block::default().borders(Borders::LEFT).title(" Details ")), cols[1]); f.render_widget(Paragraph::new(status.as_str()), rows[2]); })?;
        if event::poll(Duration::from_millis(100))? { if let Event::Key(k) = event::read()? { match k.code { KeyCode::Char('q') => break, KeyCode::Down | KeyCode::Char('j') => { if !shown.is_empty() { state.select(Some(state.selected().unwrap_or(0).saturating_add(1).min(shown.len()-1))); } }, KeyCode::Up | KeyCode::Char('k') => state.select(Some(state.selected().unwrap_or(0).saturating_sub(1))), KeyCode::Char('g') => state.select(Some(0)), KeyCode::Char('G') => if !shown.is_empty() { state.select(Some(shown.len()-1)); }, KeyCode::Char('r') => { status = "Syncing…".into(); let d = db.clone(); let c = cfg.clone(); thread::spawn(move || { let _ = library::reconcile(&d, &c, None); }); }, KeyCode::Char('/') => { status = "Search (Enter applies, Esc clears)".into(); loop { if let Event::Key(x) = event::read()? { match x.code { KeyCode::Esc => { query.clear(); break; }, KeyCode::Enter => break, KeyCode::Backspace => { query.pop(); }, KeyCode::Char(c) => query.push(c), _ => {} } } } }, KeyCode::Char('?') => status = "j/k navigate · / search · r sync · q quit".into(), _ => {} } } }
    } Ok(())
}
