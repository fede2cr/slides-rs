//! Paging template formatting.
//!
//! Mirrors `paging()` in `slides/internal/model/model.go`. Templates
//! may contain zero, one, or two `%d` placeholders.

/// Format a paging template with the current page and total page count.
/// Both `page` and `total` are 1-indexed for display.
pub fn format_paging(template: &str, page: usize, total: usize) -> String {
    match count_d_placeholders(template) {
        2 => sprintf_two(template, page, total),
        1 => sprintf_one(template, page),
        _ => template.to_string(),
    }
}

fn count_d_placeholders(template: &str) -> usize {
    let bytes = template.as_bytes();
    let mut count = 0;
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'%' && bytes[i + 1] == b'd' {
            count += 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    count
}

fn sprintf_one(template: &str, a: usize) -> String {
    let mut out = String::with_capacity(template.len() + 4);
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut consumed = false;
    while i < bytes.len() {
        if !consumed && i + 1 < bytes.len() && bytes[i] == b'%' && bytes[i + 1] == b'd' {
            out.push_str(&a.to_string());
            consumed = true;
            i += 2;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn sprintf_two(template: &str, a: usize, b: usize) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut consumed = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'%' && bytes[i + 1] == b'd' {
            let n = if consumed == 0 { a } else { b };
            out.push_str(&n.to_string());
            consumed += 1;
            i += 2;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_placeholders() {
        assert_eq!(format_paging("Slide %d / %d", 1, 7), "Slide 1 / 7");
        assert_eq!(format_paging("Page %d of %d", 3, 10), "Page 3 of 10");
    }

    #[test]
    fn one_placeholder() {
        assert_eq!(format_paging("Page %d", 4, 10), "Page 4");
    }

    #[test]
    fn no_placeholders() {
        assert_eq!(format_paging("static text", 2, 5), "static text");
    }
}
