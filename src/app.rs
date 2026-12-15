use crate::{
    config::Config,
    db::{Book, LibraryDb},
    display,
    jobs::{JobEvent, Worker},
    search,
};
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table, TableState},
};
use std::{
    io,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    Search,
}

pub fn run(cfg: Config, db: LibraryDb) -> Result<()> {
    if cfg.library.roots.is_empty() {
        eprintln!("No roots configured. Add one with: mneme roots add ~/Books");
        return Ok(());
    }
    let worker = Worker::start(db, cfg);
    let _ = worker.sync(false);
    enable_raw_mode()?;
    let mut out = io::stdout();
    execute!(out, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(out))?;
    let result = ui(&mut terminal, worker);
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

fn ui(term: &mut Terminal<CrosstermBackend<io::Stdout>>, worker: Worker) -> Result<()> {
    let mut books = Vec::<Book>::new();
    let mut visible = Vec::<i64>::new();
    let mut query = String::new();
    let mut mode = Mode::Normal;
    let mut selected = None::<i64>;
    let mut state = TableState::default();
    let mut dirty = true;
    let mut scanning = false;
    let mut status = "Loading library…".to_string();
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    loop {
        let mut processed = 0;
        while processed < 32 {
            match worker.events.try_recv() {
                Ok(event) => {
                    processed += 1;
                    match event {
                        JobEvent::Loaded(mut loaded) => {
                            books.append(&mut loaded);
                            dirty = true;
                            status = format!("Ready · {} books", books.len());
                        }
                        JobEvent::ScanStarted => {
                            scanning = true;
                            status = "Scanning…".into();
                        }
                        JobEvent::RootStarted(root) => status = format!("Scanning {root}"),
                        JobEvent::Book(book) => {
                            if let Some(old) = books.iter_mut().find(|b| b.id == book.id) {
                                *old = book;
                            } else {
                                books.push(book);
                            }
                            dirty = true;
                        }
                        JobEvent::Progress {
                            indexed,
                            new_books,
                            errors,
                            current,
                        } => {
                            status = format!(
                                "Scanning · {indexed} indexed · {new_books} new · {errors} errors · {}",
                                display::cells(&current, 35)
                            )
                        }
                        JobEvent::Error(error) => {
                            status = format!("Indexing error: {}", display::cells(&error, 55))
                        }
                        JobEvent::Completed {
                            indexed,
                            new_books,
                            missing,
                            errors,
                        } => {
                            scanning = false;
                            status = format!(
                                "Synced · {indexed} files · {new_books} new · {missing} missing · {errors} errors"
                            );
                        }
                        JobEvent::Cancelled => {
                            scanning = false;
                            status = "Sync cancelled".into();
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    status = "Worker stopped".into();
                    break;
                }
            }
        }
        if dirty {
            let old = selected;
            visible = search::filter(&books, &query)
                .into_iter()
                .map(|b| b.id)
                .collect();
            selected = old
                .filter(|id| visible.contains(id))
                .or_else(|| visible.first().copied());
            state.select(selected.and_then(|id| visible.iter().position(|x| *x == id)));
            dirty = false;
        }
        if last_draw.elapsed() >= Duration::from_millis(50) {
            draw(
                term, &books, &visible, selected, &mut state, &query, &status,
            )?;
            last_draw = Instant::now();
        }
        if event::poll(Duration::from_millis(20))? {
            if let Event::Key(key) = event::read()? {
                if handle_key(
                    key,
                    &mut mode,
                    &mut query,
                    &mut selected,
                    &visible,
                    &mut state,
                    &worker,
                    &mut status,
                    &mut dirty,
                    &mut scanning,
                ) {
                    break;
                }
            }
        }
    }
    Ok(())
}

fn handle_key(
    key: KeyEvent,
    mode: &mut Mode,
    query: &mut String,
    selected: &mut Option<i64>,
    visible: &[i64],
    state: &mut TableState,
    worker: &Worker,
    status: &mut String,
    dirty: &mut bool,
    scanning: &mut bool,
) -> bool {
    if *mode == Mode::Search {
        match key.code {
            KeyCode::Esc => {
                query.clear();
                *mode = Mode::Normal;
                *dirty = true;
            }
            KeyCode::Enter => *mode = Mode::Normal,
            KeyCode::Backspace => {
                query.pop();
                *dirty = true;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                query.push(c);
                *dirty = true;
            }
            _ => {}
        }
        return false;
    }
    match (key.code, key.modifiers) {
        (KeyCode::Char('q'), _) => true,
        (KeyCode::Char('/'), _) => {
            *mode = Mode::Search;
            *status = "Search: type terms · Enter applies · Esc clears".into();
            false
        }
        (KeyCode::Char('r'), _) => {
            if *scanning {
                worker.cancel();
                *status = "Cancelling scan…".into();
            } else if worker.sync(false) {
                *scanning = true;
                *status = "Starting sync…".into();
            }
            false
        }
        (KeyCode::Char('R'), _) => {
            if !*scanning && worker.sync(true) {
                *scanning = true;
                *status = "Refreshing metadata…".into();
            }
            false
        }
        (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
            if *scanning {
                worker.cancel();
                *status = "Cancelling scan…".into();
            }
            false
        }
        (KeyCode::Down, _) | (KeyCode::Char('j'), _) => move_selection(1, selected, visible, state),
        (KeyCode::Up, _) | (KeyCode::Char('k'), _) => move_selection(-1, selected, visible, state),
        (KeyCode::Char('g'), _) => {
            *selected = visible.first().copied();
            state.select(Some(0));
            false
        }
        (KeyCode::Char('G'), _) => {
            *selected = visible.last().copied();
            state.select(visible.len().checked_sub(1));
            false
        }
        (KeyCode::Char('?'), _) => {
            *status =
                "j/k navigate · / search · r sync · R refresh metadata · Ctrl-c cancel · q quit"
                    .into();
            false
        }
        _ => false,
    }
}
fn move_selection(
    delta: i32,
    selected: &mut Option<i64>,
    visible: &[i64],
    state: &mut TableState,
) -> bool {
    if visible.is_empty() {
        return false;
    }
    let i = selected
        .and_then(|id| visible.iter().position(|x| *x == id))
        .unwrap_or(0) as i32;
    let n = (i + delta).clamp(0, visible.len() as i32 - 1) as usize;
    *selected = Some(visible[n]);
    state.select(Some(n));
    false
}
fn draw(
    term: &mut Terminal<CrosstermBackend<io::Stdout>>,
    books: &[Book],
    visible: &[i64],
    selected: Option<i64>,
    state: &mut TableState,
    query: &str,
    status: &str,
) -> Result<()> {
    term.draw(|f| {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(3),
                Constraint::Length(1),
            ])
            .split(f.area());
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" mneme", Style::default().add_modifier(Modifier::BOLD)),
                Span::raw(format!("                         {} books", books.len())),
            ])),
            rows[0],
        );
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
            .split(rows[1]);
        let rows_data = visible
            .iter()
            .filter_map(|id| books.iter().find(|b| b.id == *id))
            .map(|b| {
                Row::new(vec![
                    display::cells(&b.title, 38),
                    display::cells(&b.authors, 25),
                    display::cells(&b.format.to_uppercase(), 8),
                ])
            });
        let table = Table::new(
            rows_data,
            [
                Constraint::Percentage(50),
                Constraint::Percentage(35),
                Constraint::Length(8),
            ],
        )
        .header(
            Row::new(vec!["TITLE", "AUTHOR", "FORMAT"])
                .style(Style::default().add_modifier(Modifier::BOLD)),
        )
        .row_highlight_style(Style::default().bg(Color::DarkGray));
        f.render_stateful_widget(table, cols[0], state);
        let detail = selected
            .and_then(|id| books.iter().find(|b| b.id == id))
            .map(|b| {
                format!(
                    "{}\n{}\n{}\n{}\n{}",
                    display::clean(&b.title),
                    display::clean(&b.authors),
                    b.year.map(|x| x.to_string()).unwrap_or_default(),
                    display::clean(&b.tags),
                    display::clean(&b.filename)
                )
            })
            .unwrap_or_else(|| {
                if query.is_empty() {
                    "No books found".into()
                } else {
                    "No matches".into()
                }
            });
        f.render_widget(
            Paragraph::new(detail)
                .block(Block::default().borders(Borders::LEFT).title(" Details ")),
            cols[1],
        );
        f.render_widget(Paragraph::new(display::clean(status)), rows[2]);
    })?;
    Ok(())
}
