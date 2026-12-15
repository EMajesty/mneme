use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn clean(value: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(x) = chars.next() {
                    if ('@'..='~').contains(&x) {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\0' || c.is_control() {
            if c == '\n' || c == '\r' || c == '\t' {
                space = true;
            }
            continue;
        }
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}
pub fn cells(value: &str, width: usize) -> String {
    let s = clean(value);
    if UnicodeWidthStr::width(s.as_str()) <= width {
        return s;
    }
    truncate_cells(&s, width)
}
pub fn truncate_cells(s: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    if out.chars().count() < s.chars().count() && width > 1 {
        while UnicodeWidthStr::width(out.as_str()) + 1 > width {
            out.pop();
        }
        out.push('…');
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_terminal_controls_and_width_truncates() {
        assert_eq!(clean("\u{1b}[31mBad\r\nTitle\u{1b}[0m"), "Bad Title");
        assert_eq!(cells("界界界", 5), "界界…");
    }
}
