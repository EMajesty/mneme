#![allow(unused_mut)]
#![allow(dead_code)]
use anyhow::Result;
use quick_xml::{Reader, events::Event};
use std::{fs::File, io::Read, path::Path};
use zip::ZipArchive;
#[derive(Default, Debug, Clone)]
pub struct Metadata {
    pub title: String,
    pub authors: String,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub year: Option<i32>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub description: Option<String>,
    pub cover: Option<Vec<u8>>,
}
pub fn extract(path: &Path) -> Result<Metadata> {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "epub" => epub(path),
        "pdf" => pdf(path),
        _ => Ok(fallback(path)),
    }
}
fn fallback(path: &Path) -> Metadata {
    Metadata {
        title: path
            .file_stem()
            .and_then(|x| x.to_str())
            .unwrap_or("Untitled")
            .replace(['_', '-'], " "),
        ..Default::default()
    }
}
fn epub(path: &Path) -> Result<Metadata> {
    let f = File::open(path)?;
    let mut z = ZipArchive::new(f)?;
    let mut opf_name = String::new();
    {
        let mut c = z.by_name("META-INF/container.xml")?;
        let mut x = String::new();
        c.take(128 * 1024).read_to_string(&mut x)?;
        let mut r = Reader::from_str(&x);
        let mut b = Vec::new();
        loop {
            let e = r.read_event_into(&mut b)?;
            if let Event::Start(s) = &e {
                if s.name().as_ref() == b"rootfile" {
                    for a in s.attributes().flatten() {
                        if a.key.as_ref() == b"full-path" {
                            opf_name = String::from_utf8_lossy(&a.value).into();
                        }
                    }
                }
            }
            if matches!(e, Event::Eof) {
                break;
            }
            b.clear();
        }
    }
    let mut opf = z.by_name(&opf_name)?;
    let mut x = String::new();
    opf.take(512 * 1024).read_to_string(&mut x)?;
    let mut m = Metadata::default();
    let mut r = Reader::from_str(&x);
    let mut b = Vec::new();
    let mut current = String::new();
    loop {
        let e = r.read_event_into(&mut b)?;
        match e {
            Event::Start(s) => current = String::from_utf8_lossy(s.name().as_ref()).to_lowercase(),
            Event::Text(t) => {
                let v = String::from_utf8_lossy(&t).trim().to_string();
                match current.as_str() {
                    "dc:title" | "title" if m.title.is_empty() => m.title = v,
                    "dc:creator" | "creator" => {
                        if !m.authors.is_empty() {
                            m.authors.push_str(", ")
                        }
                        m.authors.push_str(&v)
                    }
                    "dc:publisher" | "publisher" => m.publisher = Some(v),
                    "dc:language" | "language" => m.language = Some(v),
                    "dc:description" | "description" => m.description = Some(v),
                    "dc:date" | "date" => m.year = v.get(0..4).and_then(|x| x.parse().ok()),
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
        b.clear();
    }
    if m.title.is_empty() {
        m = fallback(path);
    }
    Ok(m)
}
fn pdf(path: &Path) -> Result<Metadata> {
    let mut f = File::open(path)?;
    let mut b = Vec::new();
    f.by_ref().take(2 * 1024 * 1024).read_to_end(&mut b)?;
    let s = String::from_utf8_lossy(&b);
    let mut m = fallback(path);
    for (key, slot) in [("/Title", &mut m.title), ("/Author", &mut m.authors)] {
        if let Some(i) = s.find(key) {
            let v = &s[i + key.len()..];
            if let Some(a) = v.find('(') {
                if let Some(z) = v[a + 1..].find(')') {
                    *slot = v[a + 1..a + 1 + z].to_string();
                }
            }
        }
    }
    Ok(m)
}
