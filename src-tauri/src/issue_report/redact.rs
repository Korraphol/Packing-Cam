use crate::config::{redact_url_credentials, safe_order};
use std::collections::HashMap;

const SENSITIVE_QUERY_KEYS: [&str; 13] = [
    "password",
    "pwd",
    "pass",
    "passwd",
    "token",
    "access_token",
    "key",
    "api_key",
    "apikey",
    "auth",
    "secret",
    "sig",
    "signature",
];

fn is_token_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\''
                | '`'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | ','
                | ';'
                | '='
                | '|'
                | '/'
                | '\\'
                | ':'
                | '*'
                | '?'
                | '!'
                | '&'
                | '#'
                | '@'
                | '+'
        )
}

const GITHUB_TOKEN_PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];

fn looks_like_github_token(token: &str) -> bool {
    GITHUB_TOKEN_PREFIXES
        .iter()
        .any(|p| token.len() > p.len() + 8 && token.starts_with(p))
}

fn is_sensitive_query_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SENSITIVE_QUERY_KEYS.contains(&lower.as_str())
}

/// Redacts sensitive query-string credential values across URLs and paths
/// (`?pwd=secret&token=abc` -> `?pwd=[REDACTED]&token=[REDACTED]`).
pub fn redact_url_query_credentials(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'?' {
            let prev_ok = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'/' | b'.' | b'-' | b'_'));
            let q_start = i + 1;
            let next_ok = q_start < bytes.len()
                && !text[q_start..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_whitespace());
            if prev_ok && next_ok {
                let tail = &text[q_start..];
                let q_len = tail
                    .find(|c: char| {
                        c.is_whitespace()
                            || matches!(c, '\'' | '"' | '<' | '>' | '`' | '#' | ')' | ']')
                    })
                    .unwrap_or(tail.len());
                let query = &tail[..q_len];
                if query.contains('=') {
                    out.push_str(&text[cursor..q_start]);
                    for (idx, pair) in query.split('&').enumerate() {
                        if idx > 0 {
                            out.push('&');
                        }
                        if let Some(eq) = pair.find('=') {
                            let key = &pair[..eq];
                            let val = &pair[eq + 1..];
                            if !key.is_empty() && !val.is_empty() && is_sensitive_query_key(key) {
                                out.push_str(key);
                                out.push_str("=[REDACTED]");
                                continue;
                            }
                        }
                        out.push_str(pair);
                    }
                    cursor = q_start + q_len;
                    i = cursor;
                    continue;
                }
            }
        }
        i += 1;
    }

    out.push_str(&text[cursor..]);
    out
}

/// `/media/<per-session token>/` → `/media/[token]/` (the local media server secret).
fn redact_media_tokens(text: &str) -> String {
    const NEEDLE: &str = "/media/";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(NEEDLE) {
        let after = pos + NEEDLE.len();
        out.push_str(&rest[..after]);
        let tail = &rest[after..];
        let seg_len = tail
            .find(|c: char| c == '/' || is_token_separator(c))
            .unwrap_or(tail.len());
        if seg_len >= 16 {
            out.push_str("[token]");
        } else {
            out.push_str(&tail[..seg_len]);
        }
        rest = &tail[seg_len..];
    }
    out.push_str(rest);
    out
}

/// `C:\Users\somchai\...` / `/Users/somchai/...` → `...\Users\<user>\...`.
fn redact_user_profile_paths(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("users") {
        let pos = search_from + rel;
        let end = pos + "users".len();
        search_from = end;
        let before_ok = pos > 0 && matches!(lower.as_bytes()[pos - 1], b'\\' | b'/');
        let sep = lower.as_bytes().get(end).copied();
        if !before_ok || !matches!(sep, Some(b'\\') | Some(b'/')) {
            continue;
        }
        let name_start = end + 1;
        let name_len = text[name_start..]
            .find(|c: char| {
                matches!(c, '\\' | '/' | '"' | '\'') || c.is_whitespace() || c.is_control()
            })
            .unwrap_or(text.len() - name_start);
        if name_len == 0 {
            continue;
        }
        out.push_str(&text[cursor..name_start]);
        out.push_str("<user>");
        cursor = name_start + name_len;
        search_from = cursor;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Length of the `-YYYYMMDD-HHMMSS-mmm-xxxxxxxx` suffix the app appends to clip names
/// (see `build_video_rel_path`) when it starts at `bytes[i]`.
fn clip_suffix_len(bytes: &[u8], i: usize) -> Option<usize> {
    const SHAPE: &[u8] = b"-dddddddd-dddddd-ddd-hhhhhhhh";
    if bytes.len() < i + SHAPE.len() {
        return None;
    }
    for (k, &kind) in SHAPE.iter().enumerate() {
        let b = bytes[i + k];
        let ok = match kind {
            b'd' => b.is_ascii_digit(),
            b'h' => b.is_ascii_hexdigit(),
            other => b == other,
        };
        if !ok {
            return None;
        }
    }
    Some(SHAPE.len())
}

/// Matches order-like / tracking-like codes not yet in DB, e.g. `ORD-12345`, `TH2401123456`,
/// `SPXTH0123456789`, `SO-2026-0001`, `EMS123456789TH`, while avoiding dates, builds,
/// versions, hex hashes (`0x...` / 8-char lowercase hex), and `[ORDER-1]`.
pub(crate) fn looks_like_order_code(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.len() < 6 || bytes.len() > 32 {
        return false;
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
    {
        return false;
    }
    if !bytes.last().is_some_and(u8::is_ascii_alphanumeric) {
        return false;
    }

    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if !(2..=6).contains(&i) {
        return false;
    }

    let has_sep = i < bytes.len() && matches!(bytes[i], b'-' | b'_');
    if has_sep {
        i += 1;
    }

    let digit_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let digit_count = i - digit_start;
    if digit_count < 4 {
        return false;
    }

    // Avoid false positives on short lowercase hex hashes (e.g. `ab123456`, `dead1234`).
    if !has_sep
        && bytes.len() == 8
        && bytes
            .iter()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return false;
    }

    // Trailing segment (like `-0001`, `TH`, `A`) must be short and not look like a date/clip suffix.
    bytes.len() - i <= 12
}

fn is_non_profile_absolute_dir(raw: &str) -> bool {
    let trimmed = raw.trim().trim_end_matches(['\\', '/']);
    if trimmed.chars().count() < 4 {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let is_win_abs = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let is_unix_abs = bytes.starts_with(b"/");
    if !is_win_abs && !is_unix_abs {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase().replace('\\', "/");
    !lower.contains("/users/") && !lower.ends_with("/users") && !lower.contains("/home/")
}

fn starts_with_ignore_case(haystack: &str, needle_lower: &str) -> Option<usize> {
    let mut h_chars = haystack.char_indices();
    let mut n_chars = needle_lower.chars().peekable();
    let mut matched_end = 0usize;

    while let Some(nc) = n_chars.next() {
        let (idx, hc) = h_chars.next()?;
        let mut hc_lower = hc.to_lowercase();
        if hc_lower.next() != Some(nc) {
            return None;
        }
        for extra in hc_lower {
            if n_chars.next() != Some(extra) {
                return None;
            }
        }
        matched_end = idx + hc.len_utf8();
    }
    Some(matched_end)
}

fn replace_case_insensitive(text: &str, needle_lower: &str, replacement: &str) -> String {
    if needle_lower.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < text.len() {
        if let Some(len) = starts_with_ignore_case(&text[i..], needle_lower) {
            out.push_str(&text[cursor..i]);
            out.push_str(replacement);
            i += len;
            cursor = i;
        } else {
            let ch = text[i..].chars().next().expect("valid char boundary");
            i += ch.len_utf8();
        }
    }
    out.push_str(&text[cursor..]);
    out
}

fn match_path_prefix_ignore_case(haystack: &str, prefix_lower: &str) -> Option<usize> {
    let mut h_chars = haystack.char_indices();
    let mut n_chars = prefix_lower.chars().peekable();
    let mut matched_end = 0usize;

    while let Some(nc) = n_chars.next() {
        let (idx, hc) = h_chars.next()?;
        if matches!(nc, '\\' | '/') && matches!(hc, '\\' | '/') {
            matched_end = idx + hc.len_utf8();
            continue;
        }
        let mut hc_lower = hc.to_lowercase();
        if hc_lower.next() != Some(nc) {
            return None;
        }
        for extra in hc_lower {
            if n_chars.next() != Some(extra) {
                return None;
            }
        }
        matched_end = idx + hc.len_utf8();
    }

    let next_ok = match haystack[matched_end..].chars().next() {
        None => true,
        Some(c) => {
            matches!(c, '\\' | '/' | '"' | '\'' | '`' | ')' | ']' | '>' | ',' | ';')
                || c.is_whitespace()
                || c.is_control()
        }
    };
    next_ok.then_some(matched_end)
}

fn replace_video_dir_prefix(text: &str, prefix_lower: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < text.len() {
        let prev_ok = i == 0
            || text[..i]
                .chars()
                .next_back()
                .is_some_and(|c| is_token_separator(c) || c == '-');
        if prev_ok {
            if let Some(len) = match_path_prefix_ignore_case(&text[i..], prefix_lower) {
                out.push_str(&text[cursor..i]);
                out.push_str("[VIDEO_DIR]");
                i += len;
                cursor = i;
                continue;
            }
        }
        let ch = text[i..].chars().next().expect("valid char boundary");
        i += ch.len_utf8();
    }
    out.push_str(&text[cursor..]);
    out
}

pub struct Redactor {
    enabled: bool,
    /// Lowercased exact single-token replacements.
    exact: HashMap<String, String>,
    /// Lowercased phrase replacements (containing separators), sorted longest first.
    phrases: Vec<(String, String)>,
    /// Lowercased `safe_order(order)` -> `[ORDER-N]` for clip filenames.
    by_safe_order: HashMap<String, String>,
    /// Non-profile absolute `video_dir` prefixes (lowercased, trimmed of trailing slashes).
    video_dirs: Vec<String>,
    next_order: usize,
}

impl Redactor {
    /// Only credentials / tokens are masked (private repository).
    pub fn secrets_only() -> Self {
        Self {
            enabled: false,
            exact: HashMap::new(),
            phrases: Vec::new(),
            by_safe_order: HashMap::new(),
            video_dirs: Vec::new(),
            next_order: 1,
        }
    }

    pub fn new(orders: &[String], operators: &[String], user_names: &[String]) -> Self {
        Self::new_with_env(orders, operators, user_names, &[], &[], &[])
    }

    pub fn new_with_env(
        orders: &[String],
        operators: &[String],
        user_names: &[String],
        hostnames: &[String],
        stations: &[String],
        video_dirs: &[String],
    ) -> Self {
        let mut r = Self::secrets_only();
        r.enabled = true;
        for order in orders {
            let order = order.trim();
            let char_count = order.chars().count();
            if char_count < 4 {
                continue;
            }
            r.register_order(order);
        }
        let mut next_operator = 1;
        for name in operators {
            let name = name.trim();
            if name.chars().count() < 2 || r.exact.contains_key(&name.to_lowercase()) {
                continue;
            }
            let placeholder = format!("[OPERATOR-{next_operator}]");
            next_operator += 1;
            r.add_value(name, &placeholder);
        }
        for user in user_names {
            let user = user.trim();
            if user.chars().count() >= 2 && !r.exact.contains_key(&user.to_lowercase()) {
                r.add_value(user, "<user>");
            }
        }
        r = r.with_context_values(hostnames, stations, video_dirs);
        r
    }

    pub fn with_context_values(
        mut self,
        hostnames: &[String],
        stations: &[String],
        video_dirs: &[String],
    ) -> Self {
        if !self.enabled {
            return self;
        }
        for host in hostnames {
            let host = host.trim();
            if host.chars().count() >= 2 && !self.exact.contains_key(&host.to_lowercase()) {
                self.add_value(host, "[HOSTNAME]");
            }
        }
        for station in stations {
            let station = station.trim();
            if station.chars().count() >= 2 && !self.exact.contains_key(&station.to_lowercase()) {
                self.add_value(station, "[STATION]");
            }
        }
        for dir in video_dirs {
            if is_non_profile_absolute_dir(dir) {
                let norm = dir
                    .trim()
                    .trim_end_matches(['\\', '/'])
                    .to_lowercase();
                if !self.video_dirs.contains(&norm) {
                    self.video_dirs.push(norm);
                }
            }
        }
        self.video_dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
        // Longest first so "สมชาย ใจดี" wins over a shorter overlapping value.
        self.phrases.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
        self
    }

    /// Registers an explicit UI-context order (`active_order` / `queued_order`), allowing
    /// 3-character alphanumeric codes like `AB1` while still skipping 2-digit numbers.
    pub fn add_explicit_order(&mut self, order: &str) {
        if !self.enabled {
            return;
        }
        let order = order.trim();
        let count = order.chars().count();
        let has_alpha = order.chars().any(|c| c.is_ascii_alphabetic());
        if count >= 4 || (count >= 3 && has_alpha) {
            self.register_order(order);
            self.phrases.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
        }
    }

    fn register_order(&mut self, order: &str) {
        let lower = order.to_lowercase();
        let safe = safe_order(order);
        let safe_lower = safe.to_lowercase();
        let placeholder = match self
            .exact
            .get(&lower)
            .or_else(|| self.by_safe_order.get(&safe_lower))
        {
            Some(existing) => existing.clone(),
            None => {
                let p = format!("[ORDER-{}]", self.next_order);
                self.next_order += 1;
                p
            }
        };
        self.add_value(order, &placeholder);
        if safe.len() >= 4 {
            self.add_value(&safe, &placeholder);
            self.by_safe_order.entry(safe_lower).or_insert(placeholder);
        }
    }

    fn add_value(&mut self, value: &str, placeholder: &str) {
        let key = value.to_lowercase();
        if value.chars().any(is_token_separator) {
            if self.phrases.len() < 2_000 && !self.phrases.iter().any(|(k, _)| k == &key) {
                self.phrases.push((key, placeholder.to_string()));
            }
        } else {
            self.exact
                .entry(key)
                .or_insert_with(|| placeholder.to_string());
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn redact(&mut self, text: &str) -> String {
        let mut s = redact_url_credentials(text);
        s = redact_url_query_credentials(&s);
        s = redact_media_tokens(&s);
        if self.enabled {
            s = self.redact_clip_names(&s);
            for dir in &self.video_dirs {
                s = replace_video_dir_prefix(&s, dir);
            }
            s = redact_user_profile_paths(&s);
            for (value_lower, placeholder) in &self.phrases {
                s = replace_case_insensitive(&s, value_lower, placeholder);
            }
        }
        self.redact_tokens(&s)
    }

    fn redact_clip_names(&mut self, text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'-' {
                if let Some(len) = clip_suffix_len(bytes, i) {
                    let mut start = i;
                    while start > cursor
                        && (bytes[start - 1].is_ascii_alphanumeric()
                            || matches!(bytes[start - 1], b'.' | b'_' | b'-'))
                    {
                        start -= 1;
                    }
                    if start < i {
                        let order_part = &text[start..i];
                        let order_lower = order_part.to_lowercase();
                        let placeholder = match self
                            .by_safe_order
                            .get(&order_lower)
                            .or_else(|| self.exact.get(&order_lower))
                        {
                            Some(p) => p.clone(),
                            None => {
                                let p = format!("[ORDER-{}]", self.next_order);
                                self.next_order += 1;
                                self.by_safe_order.insert(order_lower, p.clone());
                                p
                            }
                        };
                        out.push_str(&text[cursor..start]);
                        out.push_str(&placeholder);
                        out.push_str(&text[i..i + len]);
                        cursor = i + len;
                    }
                    i += len;
                    continue;
                }
            }
            i += 1;
        }
        out.push_str(&text[cursor..]);
        out
    }

    fn redact_token(&mut self, token: &str, out: &mut String) {
        if token.is_empty() {
            return;
        }
        if looks_like_github_token(token) {
            out.push_str("[REDACTED-TOKEN]");
            return;
        }
        if self.enabled {
            let lower = token.to_lowercase();
            if let Some(p) = self.exact.get(&lower) {
                out.push_str(p);
                return;
            }
            let trimmed = token.trim_end_matches('.');
            if trimmed.len() != token.len() {
                let trimmed_lower = trimmed.to_lowercase();
                if let Some(p) = self.exact.get(&trimmed_lower) {
                    out.push_str(p);
                    out.push_str(&token[trimmed.len()..]);
                    return;
                }
                if looks_like_order_code(trimmed) {
                    let p = self.alloc_pattern_order(&trimmed_lower);
                    out.push_str(&p);
                    out.push_str(&token[trimmed.len()..]);
                    return;
                }
            }
            if looks_like_order_code(token) {
                let p = self.alloc_pattern_order(&lower);
                out.push_str(&p);
                return;
            }
        }
        out.push_str(token);
    }

    fn alloc_pattern_order(&mut self, lower_key: &str) -> String {
        if let Some(existing) = self.exact.get(lower_key) {
            return existing.clone();
        }
        let p = format!("[ORDER-{}]", self.next_order);
        self.next_order += 1;
        self.exact.insert(lower_key.to_string(), p.clone());
        p
    }

    fn redact_tokens(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut token_start = 0;
        for (idx, c) in text.char_indices() {
            if is_token_separator(c) {
                self.redact_token(&text[token_start..idx], &mut out);
                out.push(c);
                token_start = idx + c.len_utf8();
            }
        }
        self.redact_token(&text[token_start..], &mut out);
        out
    }
}
