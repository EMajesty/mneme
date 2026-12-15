use crate::db::Book;
pub fn filter<'a>(books: &'a [Book], query: &str) -> Vec<&'a Book> {
    let (terms, filters) = parse(query);
    books
        .iter()
        .filter(|b| {
            filters.iter().all(|(neg, k, v)| {
                let x = match k.as_str() {
                    "author" => b.authors.clone(),
                    "title" => b.title.clone(),
                    "tag" => b.tags.clone(),
                    "format" => b.format.clone(),
                    "series" => b.series.clone().unwrap_or_default(),
                    "missing" => b.missing.to_string(),
                    "duplicate" => b.duplicate.to_string(),
                    _ => String::new(),
                };
                let yes = x.to_lowercase().contains(&v.to_lowercase());
                if *neg { !yes } else { yes }
            }) && terms.iter().all(|t| {
                format!(
                    "{} {} {} {} {}",
                    b.title,
                    b.authors,
                    b.series.clone().unwrap_or_default(),
                    b.tags,
                    b.filename
                )
                .to_lowercase()
                .contains(&t.to_lowercase())
            })
        })
        .collect()
}
fn parse(q: &str) -> (Vec<String>, Vec<(bool, String, String)>) {
    let mut terms = Vec::new();
    let mut fs = Vec::new();
    let mut cur = String::new();
    let mut quote = false;
    for ch in q.chars() {
        if ch == '"' {
            quote = !quote;
        } else if ch.is_whitespace() && !quote {
            if !cur.is_empty() {
                add(&mut terms, &mut fs, &cur);
                cur.clear();
            }
        } else {
            cur.push(ch)
        }
    }
    if !cur.is_empty() {
        add(&mut terms, &mut fs, &cur)
    }
    (terms, fs)
}
fn add(t: &mut Vec<String>, f: &mut Vec<(bool, String, String)>, s: &str) {
    let neg = s.starts_with('-');
    let x = s.trim_start_matches('-');
    if let Some((k, v)) = x.split_once(':') {
        f.push((neg, k.to_lowercase(), v.to_string()))
    } else {
        t.push(x.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Book;
    #[test]
    fn filters() {
        let b = Book {
            id: 1,
            title: "Neuromancer".into(),
            authors: "William Gibson".into(),
            series: None,
            series_index: None,
            year: None,
            publisher: None,
            language: None,
            description: None,
            cover: None,
            tags: "cyberpunk".into(),
            filename: "n.epub".into(),
            format: "epub".into(),
            size: 1,
            missing: false,
            duplicate: false,
        };
        assert_eq!(filter(&[b], "author:gibson tag:cyberpunk").len(), 1);
    }
}
