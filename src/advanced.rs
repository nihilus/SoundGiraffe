//! Advanced library queries, duplicate detection and playlist codecs.

use crate::library::Track;
use std::collections::HashMap;

pub const FIELDS: &[&str] = &[
    "title", "artist", "album", "genre", "year", "rating", "plays", "path", "comment",
];
const OPERATORS: &[&str] = &[">=", "<=", "!=", ">", "<", "="];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryTerm {
    pub field: Option<String>,
    pub op: String,
    pub value: String,
}

/// Boolean query expression tree. Empty `And` matches every track and empty
/// `Or` matches none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryExpr {
    Term(QueryTerm),
    And(Vec<QueryExpr>),
    Or(Vec<QueryExpr>),
    Not(Box<QueryExpr>),
}

/// Parse a query into ANDed terms. `AND`/`OR` separators are ignored; unknown
/// field prefixes and unrecognised syntax stay as bare text terms.
pub fn parse_query(input: &str) -> Vec<QueryTerm> {
    let mut terms = Vec::new();
    for token in tokenize(input) {
        if token.eq_ignore_ascii_case("AND") || token.eq_ignore_ascii_case("OR") {
            continue;
        }
        let (field, rest) = split_field(&token);
        let (op, raw_value) = split_operator(rest);
        let value = unquote(raw_value);
        if !value.is_empty() {
            terms.push(QueryTerm {
                field,
                op: op.to_string(),
                value,
            });
        }
    }
    terms
}

fn lex_expr(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in input.chars() {
        if escaped {
            current.push('\\');
            current.push(c);
            escaped = false;
        } else if c == '\\' && quoted {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
            current.push(c);
        } else if !quoted && (c == '(' || c == ')') {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            tokens.push(c.to_string());
        } else if c.is_whitespace() && !quoted {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if escaped {
        current.push('\\');
    }
    if quoted {
        return Err("unterminated quoted string".to_string());
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn term_from_token(token: &str) -> Result<QueryExpr, String> {
    let (field, rest) = split_field(token);
    let (op, raw_value) = split_operator(rest);
    let value = unquote(raw_value);
    if value.is_empty() {
        return Err(format!("empty value in query term: {token}"));
    }
    Ok(QueryExpr::Term(QueryTerm {
        field,
        op: op.to_string(),
        value,
    }))
}

struct ExprParser {
    tokens: Vec<String>,
    pos: usize,
}

impl ExprParser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.pos).map(String::as_str)
    }

    fn is_keyword(&self, keyword: &str) -> bool {
        self.peek()
            .is_some_and(|token| token.eq_ignore_ascii_case(keyword))
    }

    fn parse_or(&mut self) -> Result<QueryExpr, String> {
        let mut branches = vec![self.parse_and()?];
        while self.is_keyword("OR") {
            self.pos += 1;
            branches.push(self.parse_and()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().expect("one branch"))
        } else {
            Ok(QueryExpr::Or(branches))
        }
    }

    fn parse_and(&mut self) -> Result<QueryExpr, String> {
        let mut terms = vec![self.parse_not()?];
        loop {
            if self.is_keyword("OR") || self.peek() == Some(")") || self.peek().is_none() {
                break;
            }
            if self.is_keyword("AND") {
                self.pos += 1;
                if self.peek().is_none()
                    || self.peek() == Some(")")
                    || self.is_keyword("AND")
                    || self.is_keyword("OR")
                {
                    return Err("expected expression after AND".to_string());
                }
            }
            terms.push(self.parse_not()?);
        }
        if terms.len() == 1 {
            Ok(terms.pop().expect("one term"))
        } else {
            Ok(QueryExpr::And(terms))
        }
    }

    fn parse_not(&mut self) -> Result<QueryExpr, String> {
        if self.is_keyword("NOT") {
            self.pos += 1;
            if self.peek().is_none()
                || self.peek() == Some(")")
                || self.is_keyword("AND")
                || self.is_keyword("OR")
            {
                return Err("expected expression after NOT".to_string());
            }
            let inner = self.parse_not()?;
            return Ok(QueryExpr::Not(Box::new(inner)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<QueryExpr, String> {
        let Some(token) = self.peek().map(str::to_string) else {
            return Err("unexpected end of query".to_string());
        };
        if token == "(" {
            self.pos += 1;
            if self.peek() == Some(")") {
                return Err("empty parentheses in query".to_string());
            }
            let expr = self.parse_or()?;
            if self.peek() == Some(")") {
                self.pos += 1;
                Ok(expr)
            } else {
                Err("missing closing parenthesis".to_string())
            }
        } else if token == ")" {
            Err("unexpected ')' in query".to_string())
        } else if token.eq_ignore_ascii_case("AND") || token.eq_ignore_ascii_case("OR") {
            Err(format!("unexpected operator {token} in query"))
        } else {
            self.pos += 1;
            term_from_token(&token)
        }
    }
}

/// Parse a boolean query with `AND`, `OR`, `NOT`, parentheses, quoted values,
/// field operators and implicit AND. Precedence is NOT, AND, OR.
pub fn parse_query_expr(input: &str) -> Result<QueryExpr, String> {
    let tokens = lex_expr(input)?;
    if tokens.is_empty() {
        return Ok(QueryExpr::And(Vec::new()));
    }
    let mut parser = ExprParser { tokens, pos: 0 };
    let expr = parser.parse_or()?;
    if let Some(token) = parser.peek() {
        return Err(format!("unexpected token '{token}' in query"));
    }
    Ok(expr)
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in input.chars() {
        if escaped {
            current.push('\\');
            current.push(c);
            escaped = false;
        } else if c == '\\' && quoted {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
            current.push(c);
        } else if c.is_whitespace() && !quoted {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if escaped {
        current.push('\\');
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn split_field(token: &str) -> (Option<String>, &str) {
    if let Some(pos) = token.find(':') {
        let name = &token[..pos];
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            let lower = name.to_lowercase();
            if FIELDS.contains(&lower.as_str()) {
                return (Some(lower), &token[pos + 1..]);
            }
        }
    }
    (None, token)
}

fn split_operator(rest: &str) -> (&str, &str) {
    for op in OPERATORS {
        if let Some(value) = rest.strip_prefix(op) {
            return (op, value);
        }
    }
    (":", rest)
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        let inner = &value[1..value.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        value.to_string()
    }
}

fn field_value(track: &Track, field: &str) -> String {
    match field {
        "title" => track.display_title().to_string(),
        "artist" => track.display_artist().to_string(),
        "album" => track.display_album().to_string(),
        "genre" => track.genre.clone(),
        "year" => track.year.to_string(),
        "rating" => track.rating.to_string(),
        "plays" => track.play_count.to_string(),
        "path" => track.path.clone(),
        "comment" => track.comment.clone(),
        _ => String::new(),
    }
}

fn compare_strings(actual: &str, op: &str, expected: &str) -> bool {
    let actual = actual.to_lowercase();
    let expected = expected.to_lowercase();
    match op {
        ":" | "=" => actual.contains(&expected),
        "!=" => !actual.contains(&expected),
        ">" => actual > expected,
        ">=" => actual >= expected,
        "<" => actual < expected,
        "<=" => actual <= expected,
        _ => actual.contains(&expected),
    }
}

fn compare_numbers(actual: f64, op: &str, expected: &str) -> bool {
    let Ok(expected) = expected.trim().parse::<f64>() else {
        return false;
    };
    match op {
        ":" | "=" => actual == expected,
        "!=" => actual != expected,
        ">" => actual > expected,
        ">=" => actual >= expected,
        "<" => actual < expected,
        "<=" => actual <= expected,
        _ => actual == expected,
    }
}

fn term_matches(track: &Track, term: &QueryTerm) -> bool {
    match term.field.as_deref() {
        Some(field) => {
            let actual = field_value(track, field);
            if matches!(field, "year" | "rating" | "plays") {
                compare_numbers(actual.parse::<f64>().unwrap_or(0.0), &term.op, &term.value)
            } else {
                compare_strings(&actual, &term.op, &term.value)
            }
        }
        None => [
            &track.title,
            &track.artist,
            &track.album,
            &track.genre,
            &track.path,
            &track.comment,
        ]
        .iter()
        .any(|value| compare_strings(value, ":", &term.value)),
    }
}

/// All terms must match (AND semantics). An empty term list matches everything.
pub fn matches_terms(track: &Track, terms: &[QueryTerm]) -> bool {
    terms.iter().all(|term| term_matches(track, term))
}

/// Evaluate a boolean query expression against `track`.
pub fn matches_expr(track: &Track, expr: &QueryExpr) -> bool {
    match expr {
        QueryExpr::Term(term) => term_matches(track, term),
        QueryExpr::And(exprs) => exprs.iter().all(|expr| matches_expr(track, expr)),
        QueryExpr::Or(exprs) => exprs.iter().any(|expr| matches_expr(track, expr)),
        QueryExpr::Not(inner) => !matches_expr(track, inner),
    }
}

fn normalise(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn find_root(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let ra = find_root(parent, a);
    let rb = find_root(parent, b);
    if ra != rb {
        parent[rb] = ra;
    }
}

/// Group tracks that share normalised `(artist, title)` or identical
/// `(size_bytes, duration_ms)`, returning groups of two or more track ids.
pub fn find_duplicates(tracks: &[Track]) -> Vec<Vec<String>> {
    let mut parent: Vec<usize> = (0..tracks.len()).collect();
    let mut by_metadata: HashMap<(String, String), usize> = HashMap::new();
    let mut by_file: HashMap<(u64, u64), usize> = HashMap::new();

    for (i, track) in tracks.iter().enumerate() {
        let artist = normalise(&track.artist);
        let title = normalise(&track.title);
        if !artist.is_empty() && !title.is_empty() {
            let key = (artist, title);
            if let Some(&prev) = by_metadata.get(&key) {
                union(&mut parent, prev, i);
            } else {
                by_metadata.insert(key, i);
            }
        }
        if track.size_bytes > 0 && track.duration_ms > 0 {
            let key = (track.size_bytes, track.duration_ms);
            if let Some(&prev) = by_file.get(&key) {
                union(&mut parent, prev, i);
            } else {
                by_file.insert(key, i);
            }
        }
    }

    let mut groups: HashMap<usize, Vec<String>> = HashMap::new();
    for (i, track) in tracks.iter().enumerate() {
        let root = find_root(&mut parent, i);
        groups.entry(root).or_default().push(track.id.clone());
    }
    let mut result: Vec<Vec<String>> = groups.into_values().filter(|ids| ids.len() >= 2).collect();
    result.sort_by(|a, b| a.first().cmp(&b.first()));
    result
}

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ if c.is_control() && c != '\n' && c != '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// Export a playlist as XSPF 1.0 XML.
pub fn export_xspf(name: &str, tracks: &[Track]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n");
    out.push_str(&format!("  <title>{}</title>\n", escape_xml(name)));
    out.push_str("  <trackList>\n");
    for track in tracks {
        out.push_str("    <track>\n");
        out.push_str(&format!(
            "      <location>{}</location>\n",
            escape_xml(&track.path)
        ));
        out.push_str(&format!(
            "      <title>{}</title>\n",
            escape_xml(track.display_title())
        ));
        out.push_str(&format!(
            "      <creator>{}</creator>\n",
            escape_xml(track.display_artist())
        ));
        out.push_str(&format!(
            "      <album>{}</album>\n",
            escape_xml(track.display_album())
        ));
        out.push_str(&format!(
            "      <duration>{}</duration>\n",
            track.duration_ms
        ));
        out.push_str("    </track>\n");
    }
    out.push_str("  </trackList>\n");
    out.push_str("</playlist>\n");
    out
}

/// Export a playlist in PLS (INI-style) format.
pub fn export_pls(tracks: &[Track]) -> String {
    let mut out = format!("[playlist]\nNumberOfEntries={}\n", tracks.len());
    for (i, track) in tracks.iter().enumerate() {
        let n = i + 1;
        let title = if track.artist.is_empty() {
            track.display_title().to_string()
        } else {
            format!("{} - {}", track.artist, track.display_title())
        };
        out.push_str(&format!("File{n}={}\n", track.path));
        out.push_str(&format!("Title{n}={title}\n"));
        out.push_str(&format!("Length{n}={}\n", track.duration_ms / 1000));
    }
    out.push_str("Version=2\n");
    out
}

/// Return `FileN` entries from a PLS document sorted by numeric index.
pub fn parse_pls(text: &str) -> Vec<String> {
    let mut entries: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("File")
            .or_else(|| line.strip_prefix("file"))
            && let Some((index, value)) = rest.split_once('=')
            && let Ok(index) = index.trim().parse::<usize>()
        {
            entries.push((index, value.trim().to_string()));
        }
    }
    entries.sort_by_key(|(index, _)| *index);
    entries.into_iter().map(|(_, value)| value).collect()
}

fn unescape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let mut entity = String::new();
        while let Some(&next) = chars.peek() {
            if next == ';' {
                chars.next();
                break;
            }
            entity.push(next);
            chars.next();
            if entity.len() > 20 {
                break;
            }
        }
        match entity.as_str() {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                if let Ok(code) = u32::from_str_radix(&entity[2..], 16)
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                }
            }
            _ if entity.starts_with('#') => {
                if let Ok(code) = entity[1..].parse::<u32>()
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                }
            }
            _ => {
                out.push('&');
                out.push_str(&entity);
                out.push(';');
            }
        }
    }
    out
}

/// Extract `<location>` text from an XSPF document with XML entity unescaping.
pub fn parse_xspf(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut locations = Vec::new();
    let mut offset = 0;
    while let Some(rel) = lower[offset..].find("<location") {
        let start = offset + rel;
        let after_name = start + "<location".len();
        let Some(rel_gt) = lower[after_name..].find('>') else {
            break;
        };
        let tag_end = after_name + rel_gt;
        if lower[after_name..tag_end].trim_end().ends_with('/') {
            offset = tag_end + 1;
            continue;
        }
        let content_start = tag_end + 1;
        let Some(rel_close) = lower[content_start..].find("</location>") else {
            break;
        };
        let content_end = content_start + rel_close;
        locations.push(
            unescape_xml(&text[content_start..content_end])
                .trim()
                .to_string(),
        );
        offset = content_end + "</location>".len();
    }
    locations
}
