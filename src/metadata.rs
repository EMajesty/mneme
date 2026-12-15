#![allow(dead_code)]
use anyhow::Result;
use quick_xml::{Reader, events::Event};
use std::{fs::File, io::Read, path::Path};
use zip::ZipArchive;

pub const REVISION: i64 = 2;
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
    match path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "epub" => epub(path),
        "pdf" => pdf(path),
        _ => Ok(fallback(path)),
    }
}
pub fn fallback(path: &Path) -> Metadata {
    let raw = path
        .file_stem()
        .and_then(|x| x.to_str())
        .unwrap_or("Untitled");
    let title = filename_title(raw);
    Metadata {
        title: valid_title(&title).unwrap_or_else(|| "Untitled".into()),
        ..Default::default()
    }
}
fn filename_title(raw: &str) -> String {
    let mut parts = raw.split("--").collect::<Vec<_>>();
    if parts
        .last()
        .is_some_and(|x| x.trim().len() == 4 && x.trim().chars().all(|c| c.is_ascii_digit()))
    {
        parts.pop();
    }
    let s = parts
        .last()
        .copied()
        .unwrap_or(raw)
        .replace('_', " ")
        .replace('-', " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn valid_title(s: &str) -> Option<String> {
    let v = normalize(s);
    if v.is_empty() || invalid_candidate(&v) {
        None
    } else {
        Some(v)
    }
}
pub fn normalize(s: &str) -> String {
    let s = s
        .replace("\\r", " ")
        .replace("\\n", " ")
        .replace("\\t", " ");
    let mut out = String::new();
    let mut space = false;
    for c in s.chars() {
        if c == '\0' || c.is_control() || c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out.trim().to_string()
}
fn invalid_candidate(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    if s.contains('\u{fffd}') || low.starts_with("d:") {
        return true;
    }
    if matches!(
        low.as_str(),
        "cover" | "cover page" | "contents" | "contents at a glance" | "table of contents"
    ) {
        return true;
    }
    if [".jpg", ".jpeg", ".png", ".gif", ".webp"]
        .iter()
        .any(|x| low.ends_with(x))
    {
        return true;
    }
    let useful = s.chars().filter(|c| c.is_alphanumeric()).count();
    useful * 2 < s.chars().count()
}
fn epub(path: &Path) -> Result<Metadata> {
    let f = File::open(path)?;
    let mut z = ZipArchive::new(f)?;
    let mut container = String::new();
    z.by_name("META-INF/container.xml")?
        .take(128 * 1024)
        .read_to_string(&mut container)?;
    let opf =
        xml_rootfile(&container).ok_or_else(|| anyhow::anyhow!("EPUB has no package document"))?;
    let mut package = String::new();
    z.by_name(&opf)?
        .take(512 * 1024)
        .read_to_string(&mut package)?;
    let mut m = Metadata::default();
    let mut r = Reader::from_str(&package);
    let mut buf = Vec::new();
    let mut current = String::new();
    loop {
        match r.read_event_into(&mut buf)? {
            Event::Start(e) => {
                current = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase()
            }
            Event::Text(e) => {
                let v = normalize(&e.unescape()?.to_string());
                match current.as_str() {
                    "dc:title" | "title" if m.title.is_empty() => {
                        m.title = valid_title(&v).unwrap_or_default()
                    }
                    "dc:creator" | "creator" if m.authors.is_empty() => m.authors = v,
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
        buf.clear();
    }
    if m.title.is_empty() {
        m = fallback(path);
    }
    Ok(m)
}
fn xml_rootfile(x: &str) -> Option<String> {
    let mut r = Reader::from_str(x);
    let mut b = Vec::new();
    loop {
        match r.read_event_into(&mut b).ok()? {
            Event::Empty(e) | Event::Start(e) if e.name().as_ref() == b"rootfile" => {
                for a in e.attributes().flatten() {
                    if a.key.as_ref() == b"full-path" {
                        return Some(String::from_utf8_lossy(&a.value).into());
                    }
                }
            }
            Event::Eof => return None,
            _ => {}
        }
        b.clear();
    }
}
fn pdf(path: &Path) -> Result<Metadata> {
    let mut f = File::open(path)?;
    let mut bytes = Vec::new();
    f.by_ref().take(8 * 1024 * 1024).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut m = fallback(path);
    if let Some(info) = pdf_info_object(&bytes) {
        if let Some(v) =
            pdf_dict_value(info, b"Title").and_then(|x| valid_title(&decode_pdf_string(&x)))
        {
            m.title = v;
        }
        if let Some(v) = pdf_dict_value(info, b"Author")
            .map(|x| normalize(&decode_pdf_string(&x)))
            .filter(|x| !x.is_empty() && !invalid_candidate(x))
        {
            m.authors = v;
        }
    }
    if let Some(xmp) = text.find("<dc:title") {
        if let Some(v) = text[xmp..]
            .split_once('>')
            .and_then(|(_, r)| r.split_once('<'))
            .map(|(v, _)| normalize(v))
            .and_then(|v| valid_title(&v))
        {
            m.title = v;
        }
    }
    Ok(m)
}
fn pdf_info_object<'a>(bytes: &'a [u8]) -> Option<&'a [u8]> {
    let key = b"/Info";
    let i = bytes.windows(key.len()).rposition(|w| w == key)?;
    let mut p = i + key.len();
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    let start = p;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    let obj = std::str::from_utf8(&bytes[start..p])
        .ok()?
        .parse::<usize>()
        .ok()?;
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    let gen_start = p;
    while p < bytes.len() && bytes[p].is_ascii_digit() {
        p += 1;
    }
    if std::str::from_utf8(&bytes[gen_start..p]).ok()? != "0" {
        return None;
    }
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    if bytes.get(p..p + 1)? != b"R" {
        return None;
    }
    let marker = format!("{obj} 0 obj");
    let start = bytes
        .windows(marker.len())
        .position(|w| w == marker.as_bytes())?
        + marker.len();
    let end = bytes[start..].windows(6).position(|w| w == b"endobj")? + start;
    Some(&bytes[start..end])
}
fn pdf_dict_value<'a>(obj: &'a [u8], key: &[u8]) -> Option<Vec<u8>> {
    let needle = [b'/']
        .into_iter()
        .chain(key.iter().copied())
        .collect::<Vec<_>>();
    let i = obj.windows(needle.len()).position(|w| w == needle)?;
    let mut p = i + needle.len();
    while p < obj.len() && obj[p].is_ascii_whitespace() {
        p += 1;
    }
    if p >= obj.len() {
        return None;
    }
    if obj[p] == b'(' {
        let start = p + 1;
        let mut end = start;
        let mut depth = 1;
        while end < obj.len() {
            if obj[end] == b'\\' {
                end += 2;
                continue;
            }
            if obj[end] == b'(' {
                depth += 1;
            }
            if obj[end] == b')' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            end += 1;
        }
        return Some(obj[start..end].to_vec());
    }
    if obj[p] == b'<' && p + 1 < obj.len() && obj[p + 1] != b'<' {
        let end = obj[p + 1..].iter().position(|x| *x == b'>')? + p + 1;
        return Some(obj[p + 1..end].to_vec());
    }
    None
}
fn decode_pdf_string(bytes: &[u8]) -> String {
    let bytes = if bytes.iter().all(|x| x.is_ascii_hexdigit()) && bytes.len() % 2 == 0 {
        let mut v = Vec::new();
        for pair in bytes.chunks(2) {
            v.push((hex(pair[0]) << 4) | hex(pair[1]));
        }
        v
    } else {
        bytes.to_vec()
    };
    if bytes.starts_with(&[0xfe, 0xff]) {
        let u = bytes[2..].chunks(2).filter_map(|x| {
            if x.len() == 2 {
                Some(u16::from_be_bytes([x[0], x[1]]))
            } else {
                None
            }
        });
        return String::from_utf16_lossy(&u.collect::<Vec<_>>());
    }
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'b' => out.push('\u{8}'),
                b'f' => out.push('\u{c}'),
                x => out.push(pdfdoc(x)),
            }
        } else {
            out.push(pdfdoc(bytes[i]))
        }
        i += 1;
    }
    out
}
fn pdfdoc(c: u8) -> char {
    match c {
        0x80 => '€',
        0x82 => '‚',
        0x83 => 'ƒ',
        0x84 => '„',
        0x85 => '…',
        0x86 => '†',
        0x87 => '‡',
        0x88 => 'ˆ',
        0x89 => '‰',
        0x8a => 'Š',
        0x8b => '‹',
        0x8c => 'Œ',
        0x91 => '‘',
        0x92 => '’',
        0x93 => '“',
        0x94 => '”',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0x98 => '˜',
        0x99 => '™',
        0x9a => 'š',
        0x9b => '›',
        0x9c => 'œ',
        0x9f => 'Ÿ',
        x => x as char,
    }
}
fn hex(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, path::PathBuf};
    use tempfile::tempdir;
    use zip::{ZipWriter, write::FileOptions};
    #[test]
    fn fallback_is_conservative() {
        let p = PathBuf::from("corey_james_s_a--leviathan_wakes--2011.epub");
        assert_eq!(fallback(&p).title, "leviathan wakes");
        assert_eq!(valid_title("D:20041214161729+01'00'"), None);
        assert_eq!(valid_title("Cover Page"), None);
    }
    #[test]
    fn epub_resolves_nested_package() {
        let d = tempdir().unwrap();
        let p = d.path().join("x.epub");
        let f = File::create(&p).unwrap();
        let mut z = ZipWriter::new(f);
        z.start_file("META-INF/container.xml", FileOptions::<()>::default())
            .unwrap();
        z.write_all(br#"<container><rootfiles><rootfile full-path="OPS/package.opf"/></rootfiles></container>"#).unwrap();
        z.start_file("OPS/package.opf", FileOptions::<()>::default())
            .unwrap();
        z.write_all("<package xmlns:dc=\"dc\"><metadata><dc:title>  日本語 &amp; Rust </dc:title><dc:creator>Ada</dc:creator></metadata></package>".as_bytes()).unwrap();
        z.finish().unwrap();
        let m = extract(&p).unwrap();
        assert_eq!(m.title, "日本語 & Rust");
        assert_eq!(m.authors, "Ada");
    }
    #[test]
    fn pdf_strings_decode_and_do_not_use_dates() {
        let d = tempdir().unwrap();
        let p = d.path().join("x.pdf");
        std::fs::write(&p,b"trailer /Info 7 0 R 7 0 obj << /Title <FEFF004E0069006D0065> /Author (D:2004) >> endobj").unwrap();
        let m = extract(&p).unwrap();
        assert_eq!(m.title, "Nime");
        assert_eq!(m.authors, "");
    }
}
