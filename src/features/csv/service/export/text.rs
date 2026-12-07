//! HTML and Markdown table rendering.

use polars::prelude::DataFrame;
/// Escape a string for HTML text content.
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Render a cell as plain text (null → empty string).
fn cell_text(col: &polars::prelude::Column, i: usize) -> String {
    use polars::prelude::AnyValue;
    match col.get(i).unwrap_or(AnyValue::Null) {
        AnyValue::Null => String::new(),
        v => format!("{v}"),
    }
}

/// Render a frame as a standalone HTML table.
pub(crate) fn render_html(df: &DataFrame) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>CSV export</title></head><body>\n<table border=\"1\">\n<thead><tr>",
    );
    for c in df.columns() {
        out.push_str(&format!("<th>{}</th>", html_escape(c.name().as_str())));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for i in 0..df.height() {
        out.push_str("<tr>");
        for c in df.columns() {
            out.push_str(&format!("<td>{}</td>", html_escape(&cell_text(c, i))));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n</body></html>\n");
    out
}

/// Escape a string for a Markdown table cell (pipes and newlines).
fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Render a frame as a GitHub-flavored Markdown table.
pub(crate) fn render_markdown(df: &DataFrame) -> String {
    let mut out = String::new();
    // Header row.
    out.push('|');
    for c in df.columns() {
        out.push_str(&format!(" {} |", md_escape(c.name().as_str())));
    }
    out.push('\n');
    // Separator row.
    out.push('|');
    for _ in df.columns() {
        out.push_str(" --- |");
    }
    out.push('\n');
    // Body rows.
    for i in 0..df.height() {
        out.push('|');
        for c in df.columns() {
            out.push_str(&format!(" {} |", md_escape(&cell_text(c, i))));
        }
        out.push('\n');
    }
    out
}
