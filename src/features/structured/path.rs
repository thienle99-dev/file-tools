//! Shared dot + index path parser for the YAML and TOML tools.
//!
//! One syntax serves both formats so a caller can move between them without
//! relearning paths: `server.host`, `items[0].name`, `items.0`, and `a\.b` for
//! a key that contains a dot. The rules mirror `yaml_edit::path::try_parse_path`
//! so the YAML side and this parser always agree.

/// One step of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// A mapping key or table name.
    Key(String),
    /// A sequence or array index.
    Index(usize),
}

/// Parses a path into segments.
///
/// An empty path yields no segments, which callers treat as "the whole
/// document". A malformed path returns a message starting with `invalid_path`.
pub fn parse_path(path: &str) -> Result<Vec<Segment>, String> {
    #[derive(PartialEq)]
    enum State {
        /// At the start, where `[0]` may appear without a key.
        Start,
        /// Just after a `.`; a key or digits must follow.
        AfterDot,
        InSegment,
        AfterIndex,
    }

    let mut segments = Vec::new();
    let mut current = String::new();
    // A segment with an escaped character is always a key, so `\0` names the
    // key "0" rather than an index.
    let mut current_has_escape = false;
    let mut state = State::Start;
    let mut chars = path.chars();

    while let Some(ch) = chars.next() {
        match (ch, &state) {
            ('.', State::Start | State::AfterDot) | ('[', State::AfterDot) => {
                return Err("invalid_path: empty segment".to_string());
            }
            ('.', State::InSegment) => {
                segments.push(dotted_segment(&current, current_has_escape));
                current.clear();
                current_has_escape = false;
                state = State::AfterDot;
            }
            ('.', State::AfterIndex) => state = State::AfterDot,
            ('[', _) => {
                if state == State::InSegment {
                    segments.push(Segment::Key(std::mem::take(&mut current)));
                    current_has_escape = false;
                }
                let mut index_str = String::new();
                loop {
                    match chars.next() {
                        Some(']') => break,
                        Some(c) => index_str.push(c),
                        None => return Err("invalid_path: unclosed '['".to_string()),
                    }
                }
                let index = parse_index(&index_str)
                    .ok_or_else(|| format!("invalid_path: invalid index [{index_str}]"))?;
                segments.push(Segment::Index(index));
                state = State::AfterIndex;
            }
            (_, State::AfterIndex) => {
                return Err("invalid_path: expected '.' or '[' after ']'".to_string());
            }
            ('\\', _) => {
                let escaped = chars
                    .next()
                    .ok_or_else(|| "invalid_path: trailing '\\'".to_string())?;
                current.push(escaped);
                current_has_escape = true;
                state = State::InSegment;
            }
            _ => {
                current.push(ch);
                state = State::InSegment;
            }
        }
    }

    match state {
        State::AfterDot => return Err("invalid_path: empty segment".to_string()),
        State::InSegment => segments.push(dotted_segment(&current, current_has_escape)),
        State::Start | State::AfterIndex => {}
    }

    Ok(segments)
}

/// Parses an index made of ASCII digits only; `usize::from_str` would also
/// accept a leading `+`.
fn parse_index(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A dot-separated segment is an index when it is a bare number written
/// without leading zeros (`items.0`, `items.10`), and a key otherwise.
fn dotted_segment(text: &str, has_escape: bool) -> Segment {
    match parse_index(text) {
        Some(index) if !has_escape && (text == "0" || !text.starts_with('0')) => {
            Segment::Index(index)
        }
        _ => Segment::Key(text.to_string()),
    }
}

/// Renders segments back into a path, escaping dots and backslashes in keys.
pub fn format_path(segments: &[Segment]) -> String {
    let mut out = String::new();
    for (position, segment) in segments.iter().enumerate() {
        match segment {
            Segment::Key(key) => {
                if position > 0 {
                    out.push('.');
                }
                for ch in key.chars() {
                    if ch == '.' || ch == '\\' {
                        out.push('\\');
                    }
                    out.push(ch);
                }
            }
            Segment::Index(index) => {
                out.push('[');
                out.push_str(&index.to_string());
                out.push(']');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(path: &str) -> Vec<Segment> {
        parse_path(path).unwrap()
    }

    #[test]
    fn parses_dot_and_bracket_indexes() {
        assert_eq!(
            keys("server.host"),
            vec![Segment::Key("server".into()), Segment::Key("host".into())]
        );
        assert_eq!(
            keys("items[0].name"),
            vec![
                Segment::Key("items".into()),
                Segment::Index(0),
                Segment::Key("name".into())
            ]
        );
        assert_eq!(
            keys("items.0"),
            vec![Segment::Key("items".into()), Segment::Index(0)]
        );
        assert_eq!(keys("[0]"), vec![Segment::Index(0)]);
        assert_eq!(keys(""), Vec::<Segment>::new());
    }

    #[test]
    fn escaped_dots_and_leading_zeros_stay_keys() {
        assert_eq!(
            keys(r"key\.with\.dots"),
            vec![Segment::Key("key.with.dots".into())]
        );
        assert_eq!(
            keys(r"items.\0"),
            vec![Segment::Key("items".into()), Segment::Key("0".into())]
        );
        assert_eq!(
            keys("zip.01"),
            vec![Segment::Key("zip".into()), Segment::Key("01".into())]
        );
    }

    #[test]
    fn rejects_malformed_paths() {
        for bad in ["a..b", ".a", "a.", "a.[0]", "a[0]b", "a[", "a[x]", "a\\"] {
            let error = parse_path(bad).unwrap_err();
            assert!(error.starts_with("invalid_path:"), "{bad} -> {error}");
        }
    }

    #[test]
    fn stays_in_sync_with_yaml_edit_path_parser() {
        // Keep this parser aligned with the crate that executes YAML paths, so a
        // path accepted here means the same thing there.
        let corpus = [
            "server.host",
            "items[0].name",
            "items.0",
            "[0]",
            "zip.01",
            r"key\.with\.dots",
            "a.b.c[12]",
            "a..b",
            "a[",
            "a[]",
            "a[x]",
            "",
        ];
        for path in corpus {
            let ours = parse_path(path).map(|segments| {
                segments
                    .into_iter()
                    .map(|segment| match segment {
                        Segment::Key(key) => key,
                        Segment::Index(index) => index.to_string(),
                    })
                    .collect::<Vec<_>>()
            });
            let theirs = yaml_edit::path::try_parse_path(path).map(|segments| {
                segments
                    .into_iter()
                    .map(|segment| match segment {
                        yaml_edit::path::PathSegment::Key(key) => key,
                        yaml_edit::path::PathSegment::Index(index) => index.to_string(),
                    })
                    .collect::<Vec<_>>()
            });
            match (ours, theirs) {
                (Ok(ours), Ok(theirs)) => {
                    assert_eq!(ours, theirs, "path {path:?} parsed differently")
                }
                (Err(_), Err(_)) => {}
                (ours, theirs) => panic!("path {path:?}: ours={ours:?} theirs={theirs:?}"),
            }
        }
    }

    #[test]
    fn format_round_trips_escaped_keys() {
        let segments = vec![
            Segment::Key("a.b".into()),
            Segment::Index(2),
            Segment::Key("c".into()),
        ];
        assert_eq!(format_path(&segments), r"a\.b[2].c");
        assert_eq!(parse_path(&format_path(&segments)).unwrap(), segments);
    }
}
