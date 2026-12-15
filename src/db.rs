#![allow(dead_code)]
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub authors: String,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub year: Option<i32>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub description: Option<String>,
    pub cover: Option<String>,
    pub tags: String,
    pub filename: String,
    pub format: String,
    pub size: i64,
    pub missing: bool,
    pub duplicate: bool,
}

#[derive(Clone, Debug)]
pub struct LibraryDb {
    path: PathBuf,
}

pub struct LibraryStore {
    pub(crate) conn: Connection,
}

impl LibraryDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let db = Self {
            path: path.to_path_buf(),
        };
        let store = db.store()?;
        store.conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;",
        )?;
        Ok(db)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub(crate) fn store(&self) -> Result<LibraryStore> {
        let conn = Connection::open(&self.path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;",
        )?;
        migrate(&conn)?;
        Ok(LibraryStore { conn })
    }
    pub fn all(&self) -> Result<Vec<Book>> {
        self.store()?.all()
    }
    pub fn tag(&self, id: i64, tag: &str, add: bool) -> Result<()> {
        self.store()?.tag(id, tag, add)
    }
    pub fn tags(&self) -> Result<Vec<(String, i64)>> {
        self.store()?.tags()
    }
}

impl LibraryStore {
    pub fn all(&self) -> Result<Vec<Book>> {
        let mut stmt = self.conn.prepare("SELECT b.id, COALESCE(b.override_title,b.title), COALESCE(b.override_authors,b.authors), COALESCE(b.override_series,b.series), f.series_index, f.year, f.publisher, f.language, f.description, f.cover, COALESCE((SELECT group_concat(tag, ', ') FROM tags WHERE book_id=b.id),''), f.path, f.format, f.size, f.missing, (SELECT count(*) FROM files x WHERE x.hash=f.hash)>1 FROM books b LEFT JOIN files f ON f.id=(SELECT id FROM files WHERE book_id=b.id ORDER BY missing ASC, path LIMIT 1) ORDER BY b.title COLLATE NOCASE, f.path")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Book {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    authors: r.get(2)?,
                    series: r.get(3)?,
                    series_index: r.get(4)?,
                    year: r.get(5)?,
                    publisher: r.get(6)?,
                    language: r.get(7)?,
                    description: r.get(8)?,
                    cover: r.get(9)?,
                    tags: r.get(10)?,
                    filename: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
                    format: r.get::<_, Option<String>>(12)?.unwrap_or_default(),
                    size: r.get::<_, Option<i64>>(13)?.unwrap_or_default(),
                    missing: r.get::<_, Option<bool>>(14)?.unwrap_or(true),
                    duplicate: r.get::<_, Option<bool>>(15)?.unwrap_or(false),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn tag(&self, id: i64, tag: &str, add: bool) -> Result<()> {
        if add {
            self.conn
                .execute("INSERT OR IGNORE INTO tags VALUES (?,?)", params![id, tag])?;
        } else {
            self.conn.execute(
                "DELETE FROM tags WHERE book_id=? AND tag=?",
                params![id, tag],
            )?;
        }
        Ok(())
    }
    pub fn tags(&self) -> Result<Vec<(String, i64)>> {
        let mut s = self
            .conn
            .prepare("SELECT tag,count(*) FROM tags GROUP BY tag ORDER BY tag")?;
        Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn unchanged(&self, path: &str, size: i64, modified: i64) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT size= ? AND modified=? AND metadata_revision=? FROM files WHERE path=?",
                params![size, modified, crate::metadata::REVISION, path],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }
    pub(crate) fn mark_seen(&self, path: &str) -> Result<()> {
        self.conn
            .execute("UPDATE files SET missing=0 WHERE path=?", [path])?;
        Ok(())
    }
    pub(crate) fn index(
        &mut self,
        path: &Path,
        _cfg: &crate::config::Config,
        cancel: &std::sync::atomic::AtomicBool,
        refresh: bool,
    ) -> Result<(Book, bool)> {
        let meta = std::fs::metadata(path)?;
        let size = meta.len() as i64;
        let modified = meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs() as i64;
        let p = path.to_string_lossy().to_string();
        let existing: Option<(String, String, i64, i64)> = self
            .conn
            .query_row(
                "SELECT hash,format,book_id,metadata_revision FROM files WHERE path=?",
                [&p],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if !refresh && self.unchanged(&p, size, modified)? {
            self.mark_seen(&p)?;
            return Ok((
                self.book_for_path(&p)?.expect("unchanged file has book"),
                false,
            ));
        }
        let (hash, old_book) = if let Some((hash, _, book, _revision)) =
            existing.filter(|x| refresh || x.3 != crate::metadata::REVISION)
        {
            (hash, Some(book))
        } else {
            let mut file = std::fs::File::open(path)?;
            let mut hasher = blake3::Hasher::new();
            let mut buf = [0u8; 65536];
            loop {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    anyhow::bail!("cancelled");
                }
                let n = std::io::Read::read(&mut file, &mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            (hasher.finalize().to_hex().to_string(), None)
        };
        let format = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_lowercase();
        let md = crate::metadata::extract(path).unwrap_or_else(|_| crate::metadata::fallback(path));
        let tx = self.conn.transaction()?;
        let book_id: i64=old_book.or(tx.query_row("SELECT book_id FROM files WHERE hash=? AND format=? LIMIT 1",params![hash,format],|r|r.get(0)).optional()?).unwrap_or_else(||{tx.execute("INSERT INTO books(title,authors,series,series_index,year,publisher,language,description) VALUES(?,?,?,?,?,?,?,?)",params![md.title,md.authors,md.series,md.series_index,md.year,md.publisher,md.language,md.description]).unwrap();tx.last_insert_rowid()});
        tx.execute("UPDATE books SET title=?,authors=?,series=?,series_index=?,year=?,publisher=?,language=?,description=? WHERE id=?",params![md.title,md.authors,md.series,md.series_index,md.year,md.publisher,md.language,md.description,book_id])?;
        tx.execute("INSERT INTO files(book_id,hash,format,size,modified,path,title,authors,series,series_index,year,publisher,language,description,cover,missing,metadata_revision) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(path) DO UPDATE SET book_id=excluded.book_id,hash=excluded.hash,format=excluded.format,size=excluded.size,modified=excluded.modified,title=excluded.title,authors=excluded.authors,series=excluded.series,series_index=excluded.series_index,year=excluded.year,publisher=excluded.publisher,language=excluded.language,description=excluded.description,missing=0,metadata_revision=excluded.metadata_revision",params![book_id,hash,format,size,modified,p,md.title,md.authors,md.series,md.series_index,md.year,md.publisher,md.language,md.description,Option::<String>::None,0,crate::metadata::REVISION])?;
        tx.commit()?;
        Ok((
            self.book_for_path(&p)?.expect("indexed file has book"),
            true,
        ))
    }
    fn book_for_path(&self, path: &str) -> Result<Option<Book>> {
        let all = self.all()?;
        Ok(all.into_iter().find(|b| b.filename == path))
    }
    pub(crate) fn finish_root(
        &mut self,
        root: &Path,
        seen: &std::collections::HashSet<String>,
    ) -> Result<usize> {
        let mut n = 0;
        let paths: Vec<(i64, String)> = self
            .conn
            .prepare("SELECT id,path FROM files WHERE missing=0")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, path) in paths {
            let p = Path::new(&path);
            if p.starts_with(root) && !seen.contains(&path) && !p.exists() {
                self.conn
                    .execute("UPDATE files SET missing=1 WHERE id=?", [id])?;
                n += 1;
            }
        }
        Ok(n)
    }
}

fn migrate(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS schema_version(version INTEGER NOT NULL); INSERT INTO schema_version SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM schema_version);")?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS books(id INTEGER PRIMARY KEY,title TEXT NOT NULL,authors TEXT NOT NULL DEFAULT '',series TEXT,series_index REAL,year INTEGER,isbn TEXT,publisher TEXT,language TEXT,description TEXT,cover TEXT,first_indexed TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,override_title TEXT,override_authors TEXT,override_series TEXT);")?;
    let version: i64 = c.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    let initial_has_files: bool = c.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='files'",
        [],
        |r| r.get::<_, i64>(0),
    )? != 0;
    if version < 2 && initial_has_files {
        c.execute_batch("ALTER TABLE files RENAME TO files_legacy; CREATE TABLE files(id INTEGER PRIMARY KEY,book_id INTEGER NOT NULL REFERENCES books(id),hash TEXT NOT NULL,format TEXT NOT NULL,size INTEGER NOT NULL,modified INTEGER NOT NULL,path TEXT NOT NULL UNIQUE,title TEXT,authors TEXT,series TEXT,series_index REAL,year INTEGER,isbn TEXT,publisher TEXT,language TEXT,description TEXT,cover TEXT,missing INTEGER NOT NULL DEFAULT 0); INSERT INTO files SELECT * FROM files_legacy; DROP TABLE files_legacy; UPDATE schema_version SET version=2;")?;
    }
    let has_files: bool = c.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='files'",
        [],
        |r| r.get::<_, i64>(0),
    )? != 0;
    if version < 3 && has_files {
        c.execute_batch("ALTER TABLE files ADD COLUMN metadata_revision INTEGER NOT NULL DEFAULT 1; UPDATE schema_version SET version=3;")?;
    }
    c.execute_batch("CREATE TABLE IF NOT EXISTS files(id INTEGER PRIMARY KEY,book_id INTEGER NOT NULL REFERENCES books(id),hash TEXT NOT NULL,format TEXT NOT NULL,size INTEGER NOT NULL,modified INTEGER NOT NULL,path TEXT NOT NULL UNIQUE,title TEXT,authors TEXT,series TEXT,series_index REAL,year INTEGER,isbn TEXT,publisher TEXT,language TEXT,description TEXT,cover TEXT,missing INTEGER NOT NULL DEFAULT 0,metadata_revision INTEGER NOT NULL DEFAULT 1); CREATE TABLE IF NOT EXISTS tags(book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,tag TEXT NOT NULL,PRIMARY KEY(book_id,tag)); CREATE INDEX IF NOT EXISTS files_hash ON files(hash); CREATE INDEX IF NOT EXISTS tags_tag ON tags(tag); UPDATE schema_version SET version=3;")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    #[test]
    fn migrates_old_schema_without_losing_user_data() {
        let d = tempdir().unwrap();
        let p = d.path().join("old.sqlite3");
        let c = Connection::open(&p).unwrap();
        c.execute_batch("CREATE TABLE schema_version(version INTEGER NOT NULL); INSERT INTO schema_version VALUES(1); CREATE TABLE books(id INTEGER PRIMARY KEY,title TEXT NOT NULL,authors TEXT NOT NULL DEFAULT '',series TEXT,series_index REAL,year INTEGER,isbn TEXT,publisher TEXT,language TEXT,description TEXT,cover TEXT,first_indexed TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,override_title TEXT,override_authors TEXT,override_series TEXT); INSERT INTO books(id,title,authors,override_title) VALUES(1,'Extracted','Author','My title'); CREATE TABLE files(id INTEGER PRIMARY KEY,book_id INTEGER,hash TEXT,format TEXT,size INTEGER,modified INTEGER,path TEXT UNIQUE,title TEXT,authors TEXT,series TEXT,series_index REAL,year INTEGER,isbn TEXT,publisher TEXT,language TEXT,description TEXT,cover TEXT,missing INTEGER DEFAULT 0,UNIQUE(hash,format)); INSERT INTO files(id,book_id,hash,format,size,modified,path,title,authors,missing) VALUES(1,1,'abc','epub',3,1,'/tmp/a.epub','Extracted','Author',0); CREATE TABLE tags(book_id INTEGER,tag TEXT,PRIMARY KEY(book_id,tag)); INSERT INTO tags VALUES(1,'kept');") .unwrap();
        drop(c);
        let db = LibraryDb::open(&p).unwrap();
        let books = db.all().unwrap();
        assert_eq!(books[0].title, "My title");
        assert_eq!(books[0].tags, "kept");
    }
}
