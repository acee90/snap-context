use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, ImageFormat, RgbaImage};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Cursor, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

const DAY: i64 = 86_400;
/// How long an unsaved capture stays in the archive before it goes to the trash.
const RETENTION: i64 = 30 * DAY;

/// When an unsaved capture goes to the trash: one day in the recent list, then the archive.
fn expiry(created_at: i64, now: i64) -> i64 {
    created_at.saturating_add(DAY).max(now).saturating_add(RETENTION)
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub id: i64,
    pub name: String,
    pub app: String,
    pub created_at: i64,
    pub archived_at: Option<i64>,
    /// `None` once the user has saved the capture; anything else is temporary.
    pub delete_at: Option<i64>,
    pub width: u32,
    pub height: u32,
    pub digest: String,
    pub ocr_status: String,
    pub has_ocr_text: bool,
}

struct Entry {
    item: Capture,
    pending: String,
}

fn entry_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        item: Capture {
            id: r.get(0)?,
            name: r.get(1)?,
            app: r.get(2)?,
            created_at: r.get(3)?,
            archived_at: r.get(4)?,
            delete_at: r.get(5)?,
            width: r.get(6)?,
            height: r.get(7)?,
            digest: r.get(8)?,
            ocr_status: r.get(10)?,
            has_ocr_text: r.get(11)?,
        },
        pending: r.get(9)?,
    })
}

pub struct TagRecord {
    pub json: String,
    pub search_text: String,
    pub schema_version: i64,
    pub app_version: String,
    pub tagged_at: i64,
    pub model: String,
    pub prompt_version: i64,
    /// Coarse brightness grid of the image, to recognize repeats.
    pub fingerprint: Vec<u8>,
}

/// A tagged capture whose tags may be reused.
pub struct TaggedCapture {
    pub size: (u32, u32),
    pub body: String,
    pub tags: TagRecord,
}

pub struct Library {
    db: Connection,
    pub root: PathBuf,
    legacy: PathBuf,
}

#[derive(Default)]
pub struct Cleanup {
    pub changed: bool,
    pub errors: Vec<String>,
}

fn strip_invisible(text: &str) -> String {
    text.chars()
        .filter(|&c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .collect()
}

fn sanitize_filename_stem(raw: &str, max_chars: usize) -> Option<String> {
    let cleaned: String = strip_invisible(raw)
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let short: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect();
    let short = short.trim_matches(['.', ' ']);
    if short.is_empty() {
        return None;
    }
    // Windows treats a reserved device name before the first dot as a device, even with a suffix.
    let first = short
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let numbered = first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"));
    if matches!(first.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        || numbered.is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        return Some(format!("_{short}"));
    }
    Some(short.into())
}

fn safe_subject(title: &str) -> String {
    sanitize_filename_stem(title, 56).unwrap_or_else(|| "화면 캡처".into())
}

fn is_numeric_badge(inner: &str) -> bool {
    let inner = inner.trim();
    let core = inner.strip_suffix('+').unwrap_or(inner);
    !core.is_empty()
        && core.chars().any(|c| c.is_ascii_digit())
        && core.chars().all(|c| c.is_ascii_digit() || c == ',')
}

fn strip_leading_prefixes(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        let Some(first) = s.chars().next() else {
            return "";
        };
        if matches!(
            first,
            '●' | '•'
                | '◦'
                | '▪'
                | '▫'
                | '🔴'
                | '🔵'
                | '🟢'
                | '🟡'
                | '🟠'
                | '🟣'
                | '⚪'
                | '⚫'
                | '🔔'
                | '🔊'
                | '🔇'
                | '▶'
                | '▸'
        ) {
            let rest = s[first.len_utf8()..].trim_start();
            if !rest.is_empty() {
                s = rest;
                continue;
            }
        }
        if first == '*' && s[1..].starts_with(char::is_whitespace) {
            let rest = s[1..].trim_start();
            if !rest.is_empty() {
                s = rest;
                continue;
            }
        }
        if first == '(' || first == '[' {
            let close = if first == '(' { ')' } else { ']' };
            if let Some(end) = s[1..].find(close) {
                let inner = &s[1..1 + end];
                let after = &s[1 + end + 1..];
                if is_numeric_badge(inner) && after.starts_with(char::is_whitespace) {
                    let rest = after.trim_start();
                    if !rest.is_empty() {
                        s = rest;
                        continue;
                    }
                }
            }
        }
        return s;
    }
}

fn strip_trailing_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let char_count = suffix.chars().count();
    let (idx, _) = s.char_indices().rev().nth(char_count.checked_sub(1)?)?;
    s.get(idx..)
        .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
        .then_some(&s[..idx])
}

fn strip_trailing_private_tag(s: &str) -> &str {
    const TAGS: &[&str] = &[
        "(incognito)",
        "(inprivate)",
        "(private browsing)",
        "(private)",
        "(시크릿 모드)",
        "(시크릿)",
        "(inprivate 브라우징)",
        "(guest)",
        "(게스트)",
    ];
    let trimmed = s.trim_end();
    for tag in TAGS {
        if let Some(prefix) = strip_trailing_suffix_ci(trimmed, tag) {
            let prefix = prefix.trim_end();
            if !prefix.is_empty() {
                return prefix;
            }
        }
    }
    trimmed
}

fn strip_edge_multi_tab_tail(s: &str) -> Option<&str> {
    let trimmed = s.trim_end();
    if let Some(before_pages) = trimmed
        .strip_suffix(" more pages")
        .or_else(|| trimmed.strip_suffix(" more page"))
    {
        let digits_len = before_pages
            .bytes()
            .rev()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits_len > 0 {
            let before_digits = &before_pages[..before_pages.len() - digits_len];
            if let Some(head) = before_digits.strip_suffix(" and ") {
                let head = head.trim_end();
                if !head.is_empty() {
                    return Some(head);
                }
            }
        }
    }
    if let Some(before_pages) = trimmed.strip_suffix("개 페이지") {
        let digits_len = before_pages
            .bytes()
            .rev()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits_len > 0 {
            let before_digits = &before_pages[..before_pages.len() - digits_len];
            if let Some(head) = before_digits.strip_suffix(" 외 ") {
                let head = head.trim_end();
                if !head.is_empty() {
                    return Some(head);
                }
            }
        }
    }
    None
}

fn normalize_app_name(app: &str) -> String {
    let trimmed = app.trim();
    let lower = trimmed.to_lowercase();
    for ext in [".exe", ".app"] {
        if let Some(stripped) = lower.strip_suffix(ext) {
            return stripped.trim().to_string();
        }
    }
    lower
}

fn is_known_browser(name: &str) -> bool {
    const KNOWN_BROWSERS: &[&str] = &[
        "google chrome",
        "chrome",
        "google chrome canary",
        "chromium",
        "arc",
        "microsoft edge",
        "edge",
        "microsoft edge dev",
        "microsoft edge beta",
        "microsoft edge canary",
        "mozilla firefox",
        "firefox",
        "firefox developer edition",
        "firefox nightly",
        "safari",
        "brave",
        "brave browser",
        "opera",
        "opera gx",
        "vivaldi",
        "whale",
        "naver whale",
        "네이버 웨일",
        "zen browser",
    ];
    let lower = strip_trailing_private_tag(name).to_lowercase();
    KNOWN_BROWSERS.contains(&lower.as_str())
}

fn is_known_app(name: &str) -> bool {
    const KNOWN_APPS: &[&str] = &[
        "figma",
        "figma desktop",
        "visual studio code",
        "vs code",
        "code",
        "visual studio code - insiders",
        "cursor",
        "windsurf",
        "zed",
        "sublime text",
        "intellij idea",
        "webstorm",
        "pycharm",
        "android studio",
        "xcode",
        "antigravity",
        "notion",
        "slack",
        "discord",
        "linear",
        "jira",
        "confluence",
        "obsidian",
        "microsoft teams",
        "teams",
        "zoom",
        "zoom workplace",
        "microsoft word",
        "word",
        "microsoft excel",
        "excel",
        "microsoft powerpoint",
        "powerpoint",
        "google docs",
        "google sheets",
        "google slides",
        "google drive",
        "postman",
        "insomnia",
        "warp",
        "iterm2",
        "terminal",
        "windows terminal",
        "finder",
        "file explorer",
        "파일 탐색기",
    ];
    let lower = name.trim().to_lowercase();
    KNOWN_APPS.contains(&lower.as_str())
}

fn is_browser_profile(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if matches!(
        lower.as_str(),
        "inprivate" | "incognito" | "guest" | "개인" | "게스트" | "시크릿" | "시크릿 모드"
    ) {
        return true;
    }
    lower
        .strip_prefix("profile ")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn strip_trailing_suffixes<'a>(mut s: &'a str, app: &str) -> &'a str {
    const SEPARATORS: [&str; 5] = [" - ", " – ", " — ", " | ", " · "];
    let app_norm = normalize_app_name(app);
    let mut stripped_browser = false;

    loop {
        s = strip_trailing_private_tag(s);
        if let Some(before_insiders) = strip_trailing_suffix_ci(s, "visual studio code - insiders")
        {
            if let Some(sep_left) = SEPARATORS
                .iter()
                .filter_map(|sep| before_insiders.strip_suffix(sep).map(str::trim_end))
                .next()
            {
                if !sep_left.is_empty() {
                    s = sep_left;
                    continue;
                }
            }
        }

        let Some((left, right)) = SEPARATORS
            .iter()
            .filter_map(|sep| s.rfind(sep).map(|idx| (idx, sep.len())))
            .max_by_key(|&(idx, _)| idx)
            .map(|(idx, len)| (s[..idx].trim(), s[idx + len..].trim()))
        else {
            break;
        };
        if left.is_empty() {
            break;
        }
        if is_known_browser(right) {
            s = left;
            stripped_browser = true;
            continue;
        }
        if stripped_browser {
            if let Some(trimmed) = strip_edge_multi_tab_tail(left) {
                s = trimmed;
                continue;
            }
            if is_browser_profile(right) {
                s = left;
                continue;
            }
        }
        let right_norm = normalize_app_name(strip_trailing_private_tag(right));
        if is_known_app(right) || (!app_norm.is_empty() && right_norm == app_norm) {
            s = left;
            continue;
        }
        break;
    }

    s = strip_trailing_private_tag(s);
    if stripped_browser {
        if let Some(trimmed) = strip_edge_multi_tab_tail(s) {
            s = trimmed;
        }
    }
    s
}

fn clean_window_title(title: &str, app: &str) -> String {
    let title_clean = strip_invisible(title);
    let title_trimmed = title_clean.trim();
    let app_clean = strip_invisible(app);
    let app_trimmed = app_clean.trim();
    if title_trimmed.is_empty() {
        return app_trimmed.to_string();
    }
    let stage1 = strip_leading_prefixes(title_trimmed);
    let stage2 = strip_trailing_suffixes(stage1, app_trimmed);
    let stage3 = strip_leading_prefixes(stage2).trim();
    if stage3.is_empty() {
        app_trimmed.to_string()
    } else {
        stage3.to_string()
    }
}

fn encode(img: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>> {
    let mut buffer = Cursor::new(Vec::new());
    img.write_to(&mut buffer, format)?;
    Ok(buffer.into_inner())
}

fn verify(path: &Path, digest: &str) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "일반 파일만 정리할 수 있습니다."
    );
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(fs::File::open(path)?)?;
    ensure!(
        hasher.finalize().to_hex().as_str() == digest,
        "외부에서 변경된 파일을 유지했습니다."
    );
    Ok(())
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

const CHOSEONG: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

fn is_hangul_syllable(ch: char) -> bool {
    ('가'..='힣').contains(&ch)
}

fn initial_consonant(ch: char) -> Option<char> {
    is_hangul_syllable(ch).then(|| CHOSEONG[(ch as usize - '가' as usize) / 588])
}

/// Korean IMEs merge some consecutive consonants (ㄱ + ㅅ becomes ㄳ), so split them back.
fn split_consonant_clusters(term: &str) -> String {
    let mut out = String::with_capacity(term.len());
    for ch in term.chars() {
        match ch {
            'ㄳ' => out.push_str("ㄱㅅ"),
            'ㄵ' => out.push_str("ㄴㅈ"),
            'ㄶ' => out.push_str("ㄴㅎ"),
            'ㄺ' => out.push_str("ㄹㄱ"),
            'ㄻ' => out.push_str("ㄹㅁ"),
            'ㄼ' => out.push_str("ㄹㅂ"),
            'ㄽ' => out.push_str("ㄹㅅ"),
            'ㄾ' => out.push_str("ㄹㅌ"),
            'ㄿ' => out.push_str("ㄹㅍ"),
            'ㅀ' => out.push_str("ㄹㅎ"),
            'ㅄ' => out.push_str("ㅂㅅ"),
            _ => out.push(ch),
        }
    }
    out
}

/// Words that describe the act of searching rather than the capture itself.
const FILLER_WORDS: &[&str] = &[
    "저번에", "전에", "예전에", "아까", "본", "봤던", "봤었던", "찍은", "찍었던", "캡처", "캡처한",
    "캡처했던", "있는", "있던", "나온", "나오는", "나왔던", "관련", "관련된", "그", "그거", "화면",
    "사진", "이미지", "찾아줘", "보여줘",
];

const PARTICLES: &[&str] = &[
    "에서", "으로", "이랑", "하고", "의", "을", "를", "이", "가", "은", "는", "에", "로", "와", "과",
    "랑", "도",
];

/// Names that are written differently in captures than they are typed.
const ALIASES: &[&[&str]] = &[
    &["에러", "오류", "error"],
    &["달력", "캘린더", "calendar"],
    &["피그마", "figma"],
    &["크롬", "chrome"],
    &["사파리", "safari"],
    &["슬랙", "slack"],
    &["노션", "notion"],
    &["엑셀", "excel"],
    &["파워포인트", "powerpoint"],
    &["유튜브", "youtube"],
    &["깃허브", "github"],
    &["지메일", "gmail"],
    &["디스코드", "discord"],
    &["텔레그램", "telegram"],
    &["카톡", "카카오톡", "kakaotalk"],
    &["인스타", "인스타그램", "instagram"],
];

fn strip_particle(word: &str) -> Option<&str> {
    PARTICLES
        .iter()
        .find_map(|particle| word.strip_suffix(particle))
        .filter(|stem| stem.chars().count() >= 2)
}

/// SQLite date modifiers for the start and end of a relative period, in local time.
fn period_modifiers(word: &str) -> Option<[&'static str; 2]> {
    // "-6 days, weekday 1" is this week's Monday.
    Some(match word {
        "오늘" => ["+0 days", "+1 days"],
        "어제" => ["-1 days", "+0 days"],
        "그제" | "그저께" | "엊그제" => ["-2 days", "-1 days"],
        "이번주" => ["-6 days,weekday 1", "-6 days,weekday 1,+7 days"],
        "지난주" | "저번주" => ["-6 days,weekday 1,-7 days", "-6 days,weekday 1"],
        "이번달" => ["start of month", "start of month,+1 month"],
        "지난달" | "저번달" => ["start of month,-1 month", "start of month"],
        _ => return None,
    })
}

/// Lowercased text, with characters split out only when a term matches by initial consonant.
struct Haystack {
    lower: String,
    chars: Vec<char>,
    is_body: bool,
}

impl Haystack {
    fn new(text: &str, is_body: bool, split: bool) -> Self {
        let lower = text.to_lowercase();
        let chars = if split { lower.chars().collect() } else { Vec::new() };
        Self { lower, chars, is_body }
    }
}

/// A search term in which a lone consonant also matches any syllable starting with it.
struct Needle {
    raw: String,
    pattern: Vec<char>,
    has_consonant: bool,
    only_consonants: bool,
}

impl Needle {
    fn new(term: &str) -> Self {
        let raw = term.to_lowercase();
        let pattern: Vec<char> = split_consonant_clusters(&raw).chars().collect();
        Self {
            has_consonant: pattern.iter().any(|ch| CHOSEONG.contains(ch)),
            only_consonants: pattern.iter().all(|ch| CHOSEONG.contains(ch)),
            raw,
            pattern,
        }
    }

    /// Returns the matched text. Long body text contains almost every short run of initials,
    /// so there a consonant-only term needs two letters and has to match from a word start.
    fn find(&self, text: &Haystack) -> Option<String> {
        if text.lower.contains(&self.raw) {
            return Some(self.raw.clone());
        }
        let word_start_only = text.is_body && self.only_consonants;
        if !self.has_consonant || (word_start_only && self.pattern.len() < 2) {
            return None;
        }
        text.chars
            .windows(self.pattern.len())
            .enumerate()
            .find(|(start, window)| {
                window.iter().zip(&self.pattern).all(|(&ch, &want)| {
                    ch == want || initial_consonant(ch) == Some(want)
                }) && (!word_start_only
                    || *start == 0
                    || !is_hangul_syllable(text.chars[start - 1]))
            })
            .map(|(_, window)| window.iter().collect())
    }
}

/// One word of the query with its interchangeable spellings.
struct SearchTerm(Vec<Needle>);

impl SearchTerm {
    fn new(word: &str) -> Self {
        let mut spellings = vec![word.to_lowercase()];
        spellings.extend(strip_particle(word).map(str::to_lowercase));
        if let Some(group) = ALIASES
            .iter()
            .find(|group| spellings.iter().any(|word| group.contains(&word.as_str())))
        {
            spellings.extend(group.iter().map(|word| word.to_string()));
        }
        Self(spellings.iter().map(|word| Needle::new(word)).collect())
    }

    fn find(&self, text: &Haystack) -> Option<String> {
        self.0.iter().find_map(|needle| needle.find(text))
    }

    /// The trigram index only answers literal terms of three or more characters.
    fn indexed(&self) -> Option<&str> {
        match self.0.as_slice() {
            [only] if !only.has_consonant && only.raw.chars().count() >= 3 => Some(&only.raw),
            _ => None,
        }
    }
}

/// Splits a query into the terms to look for and the relative period it mentions.
fn parse_query(query: &str) -> (Vec<SearchTerm>, Option<String>) {
    let mut words = query.split_whitespace().peekable();
    let mut terms = Vec::new();
    let mut period = None;
    while let Some(word) = words.next() {
        if matches!(word, "이번" | "지난" | "저번") {
            let joined = words.peek().map(|next| format!("{word}{next}")).unwrap_or_default();
            let joined = strip_particle(&joined).unwrap_or(&joined);
            if period_modifiers(joined).is_some() {
                period = Some(joined.to_string());
                words.next();
                continue;
            }
        }
        let stem = strip_particle(word).unwrap_or(word);
        if period_modifiers(stem).is_some() {
            period = Some(stem.to_string());
        } else if !FILLER_WORDS.contains(&word) {
            terms.push(SearchTerm::new(word));
        }
    }
    if terms.is_empty() && period.is_none() {
        terms = query.split_whitespace().map(SearchTerm::new).collect();
    }
    terms.truncate(8);
    (terms, period)
}

fn make_ocr_snippet(text: &str, terms: &[&str]) -> String {
    let collapsed = collapse_whitespace(text);
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let mut lower_chars = Vec::with_capacity(chars.len());
    let mut orig_idx_for_lower = Vec::with_capacity(chars.len());
    for (idx, &ch) in chars.iter().enumerate() {
        for lc in ch.to_lowercase() {
            lower_chars.push(lc);
            orig_idx_for_lower.push(idx);
        }
    }
    let mut match_char_idx = None;
    for term in terms {
        let needle: Vec<char> = term.to_lowercase().chars().collect();
        if needle.is_empty() || needle.len() > lower_chars.len() {
            continue;
        }
        if let Some(pos) = lower_chars
            .windows(needle.len())
            .position(|window| window == needle.as_slice())
        {
            let mapped = orig_idx_for_lower[pos];
            match_char_idx = Some(match_char_idx.map_or(mapped, |prev: usize| prev.min(mapped)));
        }
    }
    let anchor = match_char_idx.unwrap_or(0);
    const BEFORE: usize = 16;
    const WINDOW: usize = 60;
    let max_end = chars.len();
    let start = anchor.saturating_sub(BEFORE);
    let end = (start + WINDOW).min(max_end);
    let start = if end == max_end {
        end.saturating_sub(WINDOW)
    } else {
        start
    };
    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    for &ch in &chars[start..end] {
        snippet.push(ch);
    }
    if end < max_end {
        snippet.push('…');
    }
    snippet
}

impl Library {
    #[cfg(test)]
    fn open(root: PathBuf, data: &Path) -> Result<Self> {
        Self::open_at(root.clone(), root, data)
    }

    pub fn open_at(legacy: PathBuf, root: PathBuf, data: &Path) -> Result<Self> {
        fs::create_dir_all(&root)?;
        fs::create_dir_all(legacy.join("Archive"))?;
        fs::create_dir_all(data)?;
        let mut db = Connection::open(data.join("library.sqlite3"))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS counters(subject TEXT PRIMARY KEY, last_number INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS captures(
               id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
               app TEXT NOT NULL, created_at INTEGER NOT NULL, archived_at INTEGER, delete_at INTEGER,
               width INTEGER NOT NULL, height INTEGER NOT NULL, thumb BLOB NOT NULL,
               digest TEXT NOT NULL, pending TEXT NOT NULL DEFAULT ''
             );"
        )?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version == 0 {
            let tx = db.transaction()?;
            // Give captures from earlier versions a full retention period after upgrading.
            tx.execute("UPDATE captures SET delete_at=?1", [now() + RETENTION])?;
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version < 2 {
            let tx = db.transaction()?;
            let existing_columns: HashSet<String> = {
                let mut stmt = tx.prepare("PRAGMA table_info(captures)")?;
                let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
                rows.collect::<rusqlite::Result<HashSet<_>>>()?
            };
            if !existing_columns.contains("ocr_text") {
                tx.execute(
                    "ALTER TABLE captures ADD COLUMN ocr_text TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
            if !existing_columns.contains("ocr_status") {
                tx.execute(
                    "ALTER TABLE captures ADD COLUMN ocr_status TEXT NOT NULL DEFAULT 'pending'",
                    [],
                )?;
            }
            tx.execute_batch(
                "CREATE VIRTUAL TABLE IF NOT EXISTS captures_fts USING fts5(
                   text,
                   tokenize='trigram'
                 );
                 CREATE TRIGGER IF NOT EXISTS captures_ad AFTER DELETE ON captures BEGIN
                   DELETE FROM captures_fts WHERE rowid = OLD.id;
                 END;
                 DELETE FROM captures_fts;
                 INSERT INTO captures_fts(rowid, text)
                   SELECT id, ocr_text FROM captures WHERE ocr_text != '';",
            )?;
            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
        }
        if !db.prepare("SELECT * FROM captures")?.column_names().any(|name| name == "folder") {
            db.execute("ALTER TABLE captures ADD COLUMN folder TEXT", [])?;
        }
        // Tags belong to one version of the image: readers compare `digest` with the capture.
        // The versions are columns so they stay readable when the shape of `tags` changes.
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS capture_tags(
               capture_id INTEGER PRIMARY KEY, digest TEXT NOT NULL, status TEXT NOT NULL,
               due_at INTEGER NOT NULL DEFAULT 0, attempts INTEGER NOT NULL DEFAULT 0,
               tags TEXT NOT NULL DEFAULT '', search_text TEXT NOT NULL DEFAULT '',
               schema_version INTEGER, app_version TEXT, tagged_at INTEGER,
               model TEXT, prompt_version INTEGER
             );
             CREATE INDEX IF NOT EXISTS capture_tags_queue ON capture_tags(status, due_at);
             CREATE TRIGGER IF NOT EXISTS capture_tags_ad AFTER DELETE ON captures BEGIN
               DELETE FROM capture_tags WHERE capture_id = OLD.id;
             END;",
        )?;
        if !db.prepare("SELECT * FROM capture_tags")?.column_names().any(|name| name == "fingerprint") {
            db.execute("ALTER TABLE capture_tags ADD COLUMN fingerprint BLOB", [])?;
        }
        Ok(Self { db, root, legacy })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn settings(&mut self, pairs: &[(&str, &str)]) -> Result<()> {
        let tx = self.db.transaction()?;
        for &(key, value) in pairs {
            tx.execute(
                "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
                [key, value],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub fn save(
        &mut self,
        pixels: &RgbaImage,
        title: &str,
        app: &str,
        timestamp: i64,
    ) -> Result<i64> {
        let subject = safe_subject(&clean_window_title(title, app));
        let image = DynamicImage::ImageRgba8(pixels.clone());
        let png_bytes = encode(&image, ImageFormat::Png)?;
        self.save_encoded(
            &png_bytes,
            &image,
            &subject,
            app,
            timestamp,
            Some(expiry(timestamp, timestamp)),
        )
    }

    fn save_encoded(
        &mut self,
        png_bytes: &[u8],
        image: &DynamicImage,
        subject: &str,
        app: &str,
        timestamp: i64,
        delete_at: Option<i64>,
    ) -> Result<i64> {
        let preview = encode(&image.thumbnail(240, 160), ImageFormat::Png)?;
        let mut temp = NamedTempFile::new_in(&self.root)?;
        temp.as_file_mut().write_all(png_bytes)?;
        temp.as_file_mut().flush()?;
        temp.as_file().sync_all()?;
        let digest = blake3::hash(png_bytes).to_hex().to_string();
        loop {
            let tx = self.db.transaction()?;
            let mut n: i64 = tx
                .query_row(
                    "SELECT last_number FROM counters WHERE subject=?1",
                    [subject],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            let name = loop {
                n += 1;
                let candidate = format!("{subject} {n:02}.png");
                let tracked: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM captures WHERE name=?1)",
                    [&candidate],
                    |r| r.get(0),
                )?;
                if !tracked
                    && !self.root.join(&candidate).try_exists()?
                    && !self.legacy.join("Archive").join(&candidate).try_exists()?
                {
                    break candidate;
                }
            };
            tx.execute(
                "INSERT OR REPLACE INTO counters VALUES(?1,?2)",
                params![subject, n],
            )?;
            tx.execute(
                "INSERT INTO captures(name,app,created_at,width,height,thumb,digest,delete_at,pending,folder)
                        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'save',?9)",
                params![
                    name,
                    app,
                    timestamp,
                    image.width(),
                    image.height(),
                    preview,
                    digest,
                    delete_at,
                    self.root.to_str().context("저장 경로를 읽을 수 없습니다.")?
                ],
            )?;
            let id = tx.last_insert_rowid();
            tx.commit()?;
            match temp.persist_noclobber(self.root.join(&name)) {
                Ok(_) => {
                    self.db
                        .execute("UPDATE captures SET pending='' WHERE id=?1", [id])?;
                    return Ok(id);
                }
                Err(e) => {
                    self.db.execute("DELETE FROM captures WHERE id=?1", [id])?;
                    if e.error.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e.error.into());
                    }
                    temp = e.file;
                }
            }
        }
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        let mut query = self.db.prepare(
            "SELECT id,name,app,created_at,archived_at,delete_at,width,height,digest,pending,ocr_status,ocr_text!=''
             FROM captures ORDER BY created_at DESC,id DESC",
        )?;
        let entries = query
            .query_map([], entry_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entries)
    }

    pub fn get(&self, id: i64) -> Result<Capture> {
        let entry = self
            .db
            .query_row(
                "SELECT id,name,app,created_at,archived_at,delete_at,width,height,digest,pending,ocr_status,ocr_text!=''
                 FROM captures WHERE id=?1 AND pending!='save'",
                [id],
                entry_from_row,
            )
            .optional()?
            .context("캡처를 찾을 수 없습니다.")?;
        ensure!(
            self.capture_exists(&entry)?,
            "파일이 원래 위치에 없습니다."
        );
        Ok(entry.item)
    }

    pub fn ocr_state(&self, id: i64) -> Result<(String, String, String)> {
        self.db
            .query_row(
                "SELECT ocr_status, ocr_text, digest FROM captures WHERE id=?1 AND pending!='save'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .context("캡처를 찾을 수 없습니다.")
    }

    pub fn ocr_target(&self, id: i64) -> Result<(PathBuf, String)> {
        let (name, archived, digest): (String, bool, String) = self
            .db
            .query_row(
                "SELECT name, archived_at IS NOT NULL, digest FROM captures WHERE id=?1 AND pending!='save'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .context("캡처를 찾을 수 없습니다.")?;
        let path = self.capture_path(id, &name, archived)?;
        ensure!(path.is_file(), "파일이 원래 위치에 없습니다.");
        Ok((path, digest))
    }

    pub fn set_ocr_result(
        &mut self,
        id: i64,
        expected_digest: &str,
        status: &str,
        text: &str,
    ) -> Result<bool> {
        let tx = self.db.transaction()?;
        let current_digest: Option<String> = tx
            .query_row(
                "SELECT digest FROM captures WHERE id=?1 AND pending!='save'",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if current_digest.as_deref() != Some(expected_digest) {
            return Ok(false);
        }
        let updated = tx.execute(
            "UPDATE captures SET ocr_status=?2, ocr_text=?3 WHERE id=?1 AND digest=?4 AND pending!='save'",
            params![id, status, text, expected_digest],
        )?;
        if updated == 0 {
            return Ok(false);
        }
        tx.execute("DELETE FROM captures_fts WHERE rowid=?1", [id])?;
        if !text.is_empty() {
            tx.execute(
                "INSERT INTO captures_fts(rowid, text) VALUES(?1, ?2)",
                params![id, text],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn pending_ocr_ids(&self, limit: usize) -> Result<Vec<i64>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.db.prepare(
            "SELECT id FROM captures WHERE pending='' AND ocr_status='pending'
             ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let ids = stmt
            .query_map([limit], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    }

    /// Queues captures for tagging, except those whose current image is already queued, tagged
    /// or skipped.
    pub fn queue_tags(&mut self, ids: &[i64], due_at: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        for id in ids {
            tx.execute(
                "INSERT INTO capture_tags(capture_id, digest, status, due_at)
                   SELECT id, digest, 'queued', ?2 FROM captures WHERE id=?1 AND pending IN ('','restore')
                 ON CONFLICT(capture_id) DO UPDATE SET
                   digest=excluded.digest, status='queued', due_at=excluded.due_at, attempts=0,
                   tags='', search_text='', schema_version=NULL, app_version=NULL,
                   tagged_at=NULL, model=NULL, prompt_version=NULL, fingerprint=NULL
                 WHERE digest!=excluded.digest OR status='failed'",
                [*id, due_at],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Saved captures whose current image has never been queued, with the app they were taken in.
    pub fn untagged(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.db.prepare(
            "SELECT c.id, c.app FROM captures c
             LEFT JOIN capture_tags t ON t.capture_id=c.id AND t.digest=c.digest
             WHERE c.pending='' AND c.delete_at IS NULL
               AND (t.status IS NULL OR t.status='failed') ORDER BY c.id DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn cancel_queued_tags(&self) -> Result<()> {
        self.db.execute("DELETE FROM capture_tags WHERE status='queued'", [])?;
        Ok(())
    }

    /// Queued captures that are still saved, as id, due time and failed attempts, the first due first.
    pub fn queued_tags(&self) -> Result<Vec<(i64, i64, i64)>> {
        let mut stmt = self.db.prepare(
            "SELECT t.capture_id, t.due_at, t.attempts FROM capture_tags t
             JOIN captures c ON c.id=t.capture_id AND c.digest=t.digest AND c.pending=''
             WHERE t.status='queued' AND c.delete_at IS NULL ORDER BY t.due_at, t.capture_id DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Makes every queued capture due.
    pub fn hurry_tags(&self, due_at: i64) -> Result<()> {
        self.db.execute(
            "UPDATE capture_tags SET due_at=MIN(due_at, ?1) WHERE status='queued'",
            [due_at],
        )?;
        Ok(())
    }

    /// The latest captures tagged by this model and prompt, to reuse for repeats.
    pub fn recent_tags(&self, model: &str, prompt_version: i64) -> Result<Vec<TaggedCapture>> {
        let mut stmt = self.db.prepare(
            "SELECT c.width, c.height, c.ocr_text, t.tags, t.search_text, t.schema_version,
               t.app_version, t.tagged_at, t.model, t.prompt_version, t.fingerprint
             FROM capture_tags t JOIN captures c ON c.id=t.capture_id AND c.digest=t.digest
             WHERE t.status='done' AND t.model=?1 AND t.prompt_version=?2
               AND t.fingerprint IS NOT NULL
             ORDER BY t.capture_id DESC LIMIT 300",
        )?;
        let rows = stmt.query_map(params![model, prompt_version], |r| {
            Ok(TaggedCapture {
                size: (r.get(0)?, r.get(1)?),
                body: r.get(2)?,
                tags: TagRecord {
                    json: r.get(3)?,
                    search_text: r.get(4)?,
                    schema_version: r.get(5)?,
                    app_version: r.get(6)?,
                    tagged_at: r.get(7)?,
                    model: r.get(8)?,
                    prompt_version: r.get(9)?,
                    fingerprint: r.get(10)?,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Numbers of queued and tagged captures.
    pub fn tag_counts(&self) -> Result<(i64, i64)> {
        Ok(self.db.query_row(
            "SELECT COUNT(*) FILTER (WHERE t.status='queued' AND c.delete_at IS NULL), COUNT(*) FILTER (WHERE t.status='done')
             FROM capture_tags t JOIN captures c ON c.id=t.capture_id AND c.digest=t.digest",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    pub fn set_tag_status(&self, id: i64, status: &str) -> Result<()> {
        self.db.execute(
            "UPDATE capture_tags SET status=?2 WHERE capture_id=?1 AND status='queued'",
            params![id, status],
        )?;
        Ok(())
    }

    pub fn delay_tag(&self, id: i64, due_at: i64) -> Result<()> {
        self.db.execute(
            "UPDATE capture_tags SET due_at=?2 WHERE capture_id=?1 AND status='queued'",
            [id, due_at],
        )?;
        Ok(())
    }

    /// Schedules another attempt, or gives up after the third failure.
    pub fn tag_failed(&self, id: i64, retry_at: i64) -> Result<()> {
        self.db.execute(
            "UPDATE capture_tags SET attempts=attempts+1, due_at=?2,
               status=CASE WHEN attempts>=2 THEN 'failed' ELSE status END
             WHERE capture_id=?1 AND status='queued'",
            [id, retry_at],
        )?;
        Ok(())
    }

    /// Stores tags unless the image changed or tagging was cancelled in the meantime.
    pub fn set_tags(&self, id: i64, digest: &str, tags: &TagRecord) -> Result<bool> {
        Ok(self.db.execute(
            "UPDATE capture_tags SET status='done', tags=?3, search_text=?4, schema_version=?5,
               app_version=?6, tagged_at=?7, model=?8, prompt_version=?9, fingerprint=?10
             WHERE capture_id=?1 AND digest=?2 AND status='queued'
               AND EXISTS(SELECT 1 FROM captures WHERE id=?1 AND digest=?2)",
            params![
                id,
                digest,
                tags.json,
                tags.search_text,
                tags.schema_version,
                tags.app_version,
                tags.tagged_at,
                tags.model,
                tags.prompt_version,
                tags.fingerprint
            ],
        )? > 0)
    }

    /// Searches names, apps, body text and tags. Values are snippets of the
    /// body text or tags, empty when only the name, app or date matched.
    pub fn search_ocr(&self, query: &str) -> Result<HashMap<i64, String>> {
        self.search_at(query, now())
    }

    fn search_at(&self, query: &str, timestamp: i64) -> Result<HashMap<i64, String>> {
        let (mut terms, period) = parse_query(query);
        if let Some(word) = period {
            let range = self.period_range(&word, timestamp)?;
            let mut matches = self.scan(&terms, range, false)?;
            // The word may also be part of the captured text rather than a date.
            if matches.is_empty() || terms.is_empty() {
                terms.push(SearchTerm::new(&word));
                for (id, snippet) in self.scan(&terms, None, true)? {
                    matches.insert(id, snippet);
                }
            }
            return Ok(matches);
        }
        match terms.as_slice() {
            [] => Ok(HashMap::new()),
            [term] => match term.indexed() {
                Some(word) => self.search_index(word),
                None => self.scan(&terms, None, false),
            },
            _ => self.scan(&terms, None, false),
        }
    }

    fn period_range(&self, word: &str, timestamp: i64) -> Result<Option<(i64, i64)>> {
        let Some(modifiers) = period_modifiers(word) else {
            return Ok(None);
        };
        let resolve = |modifiers: &str| -> Result<i64> {
            let modifiers: String = modifiers.split(',').map(|part| format!("'{part}',")).collect();
            Ok(self.db.query_row(
                &format!(
                    "SELECT CAST(strftime('%s', ?1, 'unixepoch', 'localtime', 'start of day',
                     {modifiers} 'utc') AS INTEGER)"
                ),
                [timestamp],
                |row| row.get(0),
            )?)
        };
        Ok(Some((resolve(modifiers[0])?, resolve(modifiers[1])?)))
    }

    fn search_index(&self, word: &str) -> Result<HashMap<i64, String>> {
        let mut stmt = self.db.prepare(
            "SELECT c.id, c.ocr_text
             FROM captures_fts f
             JOIN captures c ON c.id = f.rowid
             WHERE captures_fts MATCH ?1 AND c.pending != 'save'",
        )?;
        let mut rows = stmt.query([format!("\"{}\"", word.replace('"', "\"\""))])?;
        let mut matches = HashMap::new();
        while let Some(row) = rows.next()? {
            let text: String = row.get(1)?;
            if text.to_lowercase().contains(word) {
                matches.insert(row.get(0)?, make_ocr_snippet(&text, &[word]));
            }
        }
        let mut stmt = self.db.prepare(
            "SELECT c.id, t.search_text FROM capture_tags t
             JOIN captures c ON c.id=t.capture_id AND c.digest=t.digest
             WHERE t.status='done' AND c.pending!='save'",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let text = row.get_ref(1)?.as_str()?;
            if text.to_lowercase().contains(word) {
                matches
                    .entry(row.get(0)?)
                    .or_insert_with(|| make_ocr_snippet(text, &[word]));
            }
        }
        Ok(matches)
    }

    /// Keeps only the captures that match the most terms, and at least half of them, or all of
    /// them when `strict`. Rows are read one at a time so memory use does not grow with the
    /// library.
    fn scan(
        &self,
        terms: &[SearchTerm],
        range: Option<(i64, i64)>,
        strict: bool,
    ) -> Result<HashMap<i64, String>> {
        let split = terms.iter().any(|term| term.0.iter().any(|needle| needle.has_consonant));
        let (start, end) = range.unwrap_or((i64::MIN, i64::MAX));
        let mut best = if strict { terms.len() } else { terms.len().div_ceil(2) };
        let mut found = Vec::new();
        let mut stmt = self.db.prepare(
            "SELECT c.id, c.name, c.app, c.ocr_text, IFNULL(t.search_text, '') FROM captures c
             LEFT JOIN capture_tags t ON t.capture_id=c.id AND t.digest=c.digest
             WHERE c.pending != 'save' AND c.created_at >= ?1 AND c.created_at < ?2",
        )?;
        let mut rows = stmt.query([start, end])?;
        while let Some(row) = rows.next()? {
            let name = row.get_ref(1)?.as_str()?;
            let texts = [
                Haystack::new(row.get_ref(3)?.as_str()?, true, split),
                Haystack::new(name.strip_suffix(".png").unwrap_or(name), false, split),
                Haystack::new(row.get_ref(2)?.as_str()?, false, split),
                Haystack::new(row.get_ref(4)?.as_str()?, false, split),
            ];
            let mut count = 0;
            let mut body_hits = Vec::new();
            let mut tag_hits = Vec::new();
            for term in terms {
                let body_hit = term.find(&texts[0]);
                let tag_hit = term.find(&texts[3]);
                if body_hit.is_some()
                    || tag_hit.is_some()
                    || texts[1..3].iter().any(|text| term.find(text).is_some())
                {
                    count += 1;
                }
                body_hits.extend(body_hit);
                tag_hits.extend(tag_hit);
            }
            if count > best {
                best = count;
                found.clear();
            }
            if count == best {
                found.push((row.get::<_, i64>(0)?, body_hits, tag_hits));
            }
        }

        let mut body = self.db.prepare("SELECT ocr_text FROM captures WHERE id = ?1")?;
        let mut tags = self.db.prepare("SELECT search_text FROM capture_tags WHERE capture_id = ?1")?;
        let mut matches = HashMap::with_capacity(found.len());
        for (id, body_hits, tag_hits) in found {
            let (source, hits) = if body_hits.is_empty() {
                (&mut tags, tag_hits)
            } else {
                (&mut body, body_hits)
            };
            let snippet = if hits.is_empty() {
                String::new()
            } else {
                let hits: Vec<&str> = hits.iter().map(String::as_str).collect();
                source.query_row([id], |row| {
                    Ok(make_ocr_snippet(row.get_ref(0)?.as_str()?, &hits))
                })?
            };
            matches.insert(id, snippet);
        }
        Ok(matches)
    }

    pub fn overwrite(&mut self, id: i64, png_bytes: &[u8], image: &DynamicImage) -> Result<Capture> {
        let (name, app, created_at, archived_at, pending): (
            String,
            String,
            i64,
            Option<i64>,
            String,
        ) = self
            .db
            .query_row(
                "SELECT name,app,created_at,archived_at,pending FROM captures WHERE id=?1",
                [id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                    ))
                },
            )
            .optional()?
            .context("편집할 캡처를 찾을 수 없습니다.")?;
        ensure!(
            pending.is_empty(),
            "정리 중인 캡처입니다. 잠시 후 다시 시도하세요."
        );
        let target_path = self.capture_path(id, &name, archived_at.is_some())?;
        ensure!(
            fs::symlink_metadata(&target_path).is_ok_and(|m| m.is_file()),
            "파일이 원래 위치에 없습니다."
        );
        let thumb = encode(&image.thumbnail(240, 160), ImageFormat::Png)?;
        let digest = blake3::hash(png_bytes).to_hex().to_string();
        let mut temp =
            NamedTempFile::new_in(target_path.parent().context("저장 폴더 오류")?)?;
        temp.as_file_mut().write_all(png_bytes)?;
        temp.as_file_mut().flush()?;
        temp.as_file().sync_all()?;
        temp.persist(&target_path)
            .map_err(|e| e.error)
            .context("편집한 캡처를 저장할 수 없습니다.")?;
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE captures
             SET width=?2, height=?3, thumb=?4, digest=?5, ocr_text='', ocr_status='pending'
             WHERE id=?1",
            params![id, image.width(), image.height(), thumb, digest],
        )?;
        tx.execute("DELETE FROM captures_fts WHERE rowid=?1", [id])?;
        // Saving an edit is as deliberate as pressing the save button.
        Self::mark_saved(&tx, id, &self.root)?;
        tx.commit()?;
        Ok(Capture {
            id,
            name,
            app,
            created_at,
            archived_at,
            delete_at: None,
            width: image.width(),
            height: image.height(),
            digest,
            ocr_status: "pending".into(),
            has_ocr_text: false,
        })
    }

    pub fn save_copy(
        &mut self,
        source_id: i64,
        png_bytes: &[u8],
        image: &DynamicImage,
        timestamp: i64,
    ) -> Result<Capture> {
        let (name, app): (String, String) = self
            .db
            .query_row(
                "SELECT name,app FROM captures WHERE id=?1 AND pending!='save'",
                [source_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context("원본 캡처를 찾을 수 없습니다.")?;
        let trimmed = name.trim();
        let stem = trimmed
            .len()
            .checked_sub(4)
            .filter(|&split| {
                trimmed
                    .get(split..)
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(".png"))
            })
            .and_then(|split| trimmed.get(..split))
            .map(str::trim)
            .unwrap_or(trimmed);
        let raw_subject = match stem.rsplit_once(' ') {
            Some((head, tail))
                if !head.trim().is_empty()
                    && tail.len() >= 2
                    && tail.bytes().all(|b| b.is_ascii_digit()) =>
            {
                head
            }
            _ => stem,
        };
        let subject = safe_subject(raw_subject);
        let id = self.save_encoded(png_bytes, image, &subject, &app, timestamp, None)?;
        // The copy may exist because something in the original had to be hidden.
        self.db.execute(
            "INSERT INTO capture_tags(capture_id, digest, status)
               SELECT id, digest, 'skipped' FROM captures WHERE id=?1
             ON CONFLICT(capture_id) DO UPDATE SET
               digest=excluded.digest, status='skipped', tags='', search_text=''
             WHERE digest!=excluded.digest OR status!='done'",
            [source_id],
        )?;
        self.get(id)
    }

    pub fn list(&self) -> Result<Vec<Capture>> {
        Ok(self
            .entries()?
            .into_iter()
            .filter(|e| e.pending != "save" && !matches!(self.capture_exists(e), Ok(false)))
            .map(|e| e.item)
            .collect())
    }

    pub fn thumbnail(&self, id: i64) -> Result<Vec<u8>> {
        Ok(self
            .db
            .query_row("SELECT thumb FROM captures WHERE id=?1", [id], |r| r.get(0))?)
    }

    pub fn path(&self, id: i64) -> Result<PathBuf> {
        let (name, archived): (String, bool) = self.db.query_row(
            "SELECT name,archived_at IS NOT NULL FROM captures WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let path = self.capture_path(id, &name, archived)?;
        ensure!(path.is_file(), "파일이 원래 위치에 없습니다.");
        Ok(path)
    }

    fn capture_path(&self, id: i64, name: &str, archived: bool) -> Result<PathBuf> {
        if archived {
            return Ok(self.legacy.join("Archive").join(name));
        }
        let folder: Option<String> = self.db.query_row(
            "SELECT folder FROM captures WHERE id=?1", [id], |row| row.get(0),
        )?;
        let directory = folder.as_deref().map(Path::new).unwrap_or(&self.legacy);
        ensure!(directory == self.root || directory == self.legacy, "캡처 저장 폴더가 변경되었습니다.");
        Ok(directory.join(name))
    }

    fn capture_exists(&self, entry: &Entry) -> Result<bool> {
        fn file_exists(path: &Path) -> io::Result<bool> {
            match fs::metadata(path) {
                Ok(metadata) => Ok(metadata.is_file()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error),
            }
        }

        let item = &entry.item;
        let path = self.capture_path(item.id, &item.name, item.archived_at.is_some())?;
        if file_exists(&path)? {
            return Ok(true);
        }
        // An interrupted archive move may have published the file before updating SQLite.
        match entry.pending.as_str() {
            "move" => Ok(file_exists(&self.capture_path(item.id, &item.name, true)?)?),
            "restore" => Ok(file_exists(&self.capture_path(item.id, &item.name, false)?)?),
            _ => Ok(false),
        }
    }

    /// Exempts a capture from expiry. One that had expired into the archive is marked to go back
    /// to the capture folder; `clean` moves the file.
    fn mark_saved(tx: &rusqlite::Transaction<'_>, id: i64, root: &Path) -> Result<usize> {
        let folder = root.to_str().context("저장 경로를 읽을 수 없습니다.")?;
        Ok(tx.execute(
            "UPDATE captures SET
               folder=CASE WHEN archived_at IS NOT NULL AND delete_at IS NOT NULL THEN ?2 ELSE folder END,
               pending=CASE WHEN archived_at IS NOT NULL AND delete_at IS NOT NULL THEN 'restore'
                            WHEN pending='trash' THEN '' ELSE pending END,
               delete_at=NULL
             WHERE id=?1 AND pending!='save'",
            params![id, folder],
        )?)
    }

    pub fn set_kept(&mut self, ids: &[i64], kept: bool, timestamp: i64) -> Result<()> {
        ensure!(!ids.is_empty(), "먼저 캡처를 선택하세요.");
        let tx = self.db.transaction()?;
        for id in ids {
            let updated = if kept {
                Self::mark_saved(&tx, *id, &self.root)?
            } else {
                tx.execute(
                    "UPDATE captures
                     SET delete_at=COALESCE(delete_at, MAX(created_at + ?2, ?3) + ?4)
                     WHERE id=?1 AND pending!='save'",
                    params![id, DAY, timestamp, RETENTION],
                )?
            };
            ensure!(updated == 1, "선택한 캡처를 찾을 수 없습니다.");
        }
        Ok(tx.commit()?)
    }

    pub fn rename(&mut self, id: i64, new_stem: &str) -> Result<String> {
        let trimmed = new_stem.trim();
        let stem_input = trimmed
            .len()
            .checked_sub(4)
            .filter(|&split| {
                trimmed
                    .get(split..)
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(".png"))
            })
            .and_then(|split| trimmed.get(..split))
            .map(str::trim)
            .unwrap_or(trimmed);
        let stem =
            sanitize_filename_stem(stem_input, 60).context("사용할 수 있는 파일 이름을 입력하세요.")?;
        let new_name = format!("{stem}.png");
        let (current_name, archived, pending): (String, bool, String) = self
            .db
            .query_row(
                "SELECT name, archived_at IS NOT NULL, pending FROM captures WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .context("이름을 변경할 캡처를 찾을 수 없습니다.")?;
        ensure!(
            pending.is_empty(),
            "정리 중인 캡처입니다. 잠시 후 다시 시도하세요."
        );
        let old_path = self.capture_path(id, &current_name, archived)?;
        ensure!(
            fs::symlink_metadata(&old_path).is_ok_and(|m| m.is_file()),
            "파일이 원래 위치에 없습니다."
        );
        if new_name == current_name {
            return Ok(current_name);
        }
        let new_path = self.capture_path(id, &new_name, archived)?;
        let other_path = self.capture_path(id, &new_name, !archived)?;
        ensure!(
            !other_path.try_exists()?,
            "같은 이름의 캡처가 이미 있습니다."
        );
        let case_only = new_name.to_lowercase() == current_name.to_lowercase();
        let duplicate: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM captures WHERE name=?1 AND id!=?2)",
            params![new_name, id],
            |r| r.get(0),
        )?;
        ensure!(!duplicate, "같은 이름의 캡처가 이미 있습니다.");
        if !case_only || cfg!(target_os = "linux") {
            ensure!(!new_path.try_exists()?, "같은 이름의 캡처가 이미 있습니다.");
        }
        if case_only {
            fs::rename(&old_path, &new_path).context("파일 이름을 변경할 수 없습니다.")?;
            if let Err(err) = self
                .db
                .execute("UPDATE captures SET name=?2 WHERE id=?1", params![id, new_name])
            {
                let _ = fs::rename(&new_path, &old_path);
                return Err(err.into());
            }
        } else {
            match fs::hard_link(&old_path, &new_path) {
                Ok(()) => {
                    if let Err(err) = self
                        .db
                        .execute("UPDATE captures SET name=?2 WHERE id=?1", params![id, new_name])
                    {
                        let _ = fs::remove_file(&new_path);
                        return Err(err.into());
                    }
                    if let Err(err) = fs::remove_file(&old_path) {
                        let _ = self.db.execute(
                            "UPDATE captures SET name=?2 WHERE id=?1",
                            params![id, current_name],
                        );
                        let _ = fs::remove_file(&new_path);
                        return Err(err.into());
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    bail!("같은 이름의 캡처가 이미 있습니다.");
                }
                Err(_) => {
                    ensure!(!new_path.try_exists()?, "같은 이름의 캡처가 이미 있습니다.");
                    fs::rename(&old_path, &new_path).context("파일 이름을 변경할 수 없습니다.")?;
                    if let Err(err) = self
                        .db
                        .execute("UPDATE captures SET name=?2 WHERE id=?1", params![id, new_name])
                    {
                        let _ = fs::rename(&new_path, &old_path);
                        return Err(err.into());
                    }
                }
            }
        }
        Ok(new_name)
    }

    pub fn clean(&mut self, timestamp: i64) -> Result<Cleanup> {
        let context = Self::trash_context();
        self.clean_with(timestamp, |p| Ok(context.delete(p)?))
    }

    pub fn trash_selected(&mut self, ids: &[i64], timestamp: i64) -> Result<Cleanup> {
        ensure!(!ids.is_empty(), "먼저 캡처를 선택하세요.");
        let ids = ids.iter().copied().collect();
        let context = Self::trash_context();
        self.clean_entries(timestamp, Some(&ids), |p| Ok(context.delete(p)?))
    }

    fn trash_context() -> trash::TrashContext {
        let context = trash::TrashContext::new();
        #[cfg(target_os = "macos")]
        let context = {
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            let mut context = context;
            context.set_delete_method(DeleteMethod::NsFileManager);
            context
        };
        context
    }

    fn clean_with(
        &mut self,
        timestamp: i64,
        trash_file: impl FnMut(&Path) -> Result<()>,
    ) -> Result<Cleanup> {
        // Preserve the index if the configured storage folder is unavailable.
        if !self.root.try_exists()? || !self.legacy.try_exists()? {
            return Ok(Cleanup::default());
        }
        self.clean_entries(timestamp, None, trash_file)
    }

    fn clean_entries(
        &mut self,
        timestamp: i64,
        selected: Option<&HashSet<i64>>,
        mut trash_file: impl FnMut(&Path) -> Result<()>,
    ) -> Result<Cleanup> {
        let mut report = Cleanup::default();
        for entry in self.entries()? {
            if selected.is_some_and(|ids| entry.pending == "save" || !ids.contains(&entry.item.id))
            {
                continue;
            }
            let result = (|| -> Result<bool> {
                if !self.capture_exists(&entry)? {
                    self.db
                        .execute("DELETE FROM captures WHERE id=?1", [entry.item.id])?;
                    return Ok(true);
                }
                self.clean_entry(
                    &entry,
                    timestamp,
                    selected.is_some(),
                    &mut trash_file,
                )
            })();
            match result {
                Ok(changed) => report.changed |= changed,
                Err(e) => report.errors.push(format!("{} · {e}", entry.item.name)),
            }
        }
        Ok(report)
    }

    fn clean_entry(
        &self,
        e: &Entry,
        time: i64,
        delete_now: bool,
        trash_file: &mut impl FnMut(&Path) -> Result<()>,
    ) -> Result<bool> {
        let c = &e.item;
        let recent = self.capture_path(c.id, &c.name, false)?;
        let archive = self.capture_path(c.id, &c.name, true)?;
        let mut path = if c.archived_at.is_some() {
            &archive
        } else {
            &recent
        };
        if e.pending == "save" {
            if path.try_exists()? {
                verify(path, &e.item.digest)?;
                self.db
                    .execute("UPDATE captures SET pending='' WHERE id=?1", [c.id])?;
            } else {
                self.db
                    .execute("DELETE FROM captures WHERE id=?1", [c.id])?;
            }
            return Ok(true);
        }
        // Finish an interrupted move before applying another deadline to this file.
        if e.pending == "move" {
            self.relocate(e, &recent, &archive, Some(time))?;
            if !delete_now {
                return Ok(true);
            }
            path = &archive;
        }
        if e.pending == "restore" {
            if let Err(error) = self.relocate(e, &archive, &recent, None) {
                // The capture is safe where it is, so a name clash must not fail every cleanup.
                if !archive.try_exists()? {
                    return Err(error);
                }
                self.db
                    .execute("UPDATE captures SET pending='' WHERE id=?1", [c.id])?;
            } else {
                path = &recent;
            }
            if !delete_now {
                return Ok(true);
            }
        }
        let due = c.delete_at.is_some_and(|t| t <= time);
        if delete_now || due || e.pending == "trash" {
            if path.try_exists()? {
                verify(path, &e.item.digest)?;
                self.db
                    .execute("UPDATE captures SET pending='trash' WHERE id=?1", [c.id])?;
                trash_file(path)?;
            }
            self.db
                .execute("DELETE FROM captures WHERE id=?1", [c.id])?;
            return Ok(true);
        }
        if c.archived_at.is_none()
            && c.delete_at.is_some()
            && time.saturating_sub(c.created_at) >= DAY
        {
            ensure!(
                !archive.try_exists()?,
                "Archive에 같은 이름의 파일이 있습니다."
            );
            verify(&recent, &e.item.digest)?;
            self.db
                .execute("UPDATE captures SET pending='move' WHERE id=?1", [c.id])?;
            return self.relocate(e, &recent, &archive, Some(time));
        }
        Ok(false)
    }

    /// Moves a capture's file, then records whether it is in the archive.
    fn relocate(&self, e: &Entry, from: &Path, to: &Path, archived_at: Option<i64>) -> Result<bool> {
        if !to.try_exists()? {
            verify(from, &e.item.digest)?;
            // Stage a copy in the destination directory. Publication must never overwrite a user's file.
            if fs::hard_link(from, to).is_err() && !to.try_exists()? {
                let mut tmp = NamedTempFile::new_in(to.parent().context("저장 폴더 오류")?)?;
                io::copy(&mut fs::File::open(from)?, tmp.as_file_mut())?;
                tmp.as_file().sync_all()?;
                tmp.persist_noclobber(to)?;
            }
        }
        verify(to, &e.item.digest)?;
        if from.try_exists()? {
            verify(from, &e.item.digest)?;
            fs::remove_file(from)?;
        }
        self.db.execute(
            "UPDATE captures SET archived_at=?2,pending='' WHERE id=?1",
            params![e.item.id, archived_at],
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use tempfile::{tempdir, TempDir};

    fn library(dir: &TempDir) -> Library {
        Library::open(dir.path().join("Pictures"), &dir.path().join("state")).unwrap()
    }
    fn save(lib: &mut Library, timestamp: i64) -> i64 {
        let image = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
        lib.save(&image, "설계: 일정", "Editor", timestamp).unwrap()
    }
    fn sweep(lib: &mut Library, time: i64) -> Cleanup {
        lib.clean_with(time, |p| Ok(fs::remove_file(p)?)).unwrap()
    }

    #[test]
    fn sequence_and_history_survive_rotation_restart_and_expiry() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        fs::write(lib.root.join("설계 일정 01.png"), b"external").unwrap();
        let ids: Vec<_> = (0..6).map(|_| save(&mut lib, 100)).collect();
        // Taking many captures in a row leaves them all in the recent list for a day.
        assert!(!sweep(&mut lib, 100 + DAY - 1).changed);
        assert!(sweep(&mut lib, 100 + DAY).errors.is_empty());
        assert_eq!(
            lib.path(ids[0]).unwrap(),
            lib.root.join("Archive/설계 일정 02.png")
        );
        assert_eq!(lib.list().unwrap()[0].id, ids[5]);
        assert!(lib.thumbnail(ids[0]).unwrap().starts_with(b"\x89PNG"));
        drop(lib);
        let mut lib = library(&dir);
        assert!(!sweep(&mut lib, 100 + DAY + RETENTION - 1).changed);
        assert!(sweep(&mut lib, 100 + DAY + RETENTION).changed);
        assert!(lib.list().unwrap().is_empty());
        assert_eq!(
            fs::read(lib.root.join("설계 일정 01.png")).unwrap(),
            b"external"
        );
        let id = save(&mut lib, 100 + RETENTION + DAY);
        assert!(lib.path(id).unwrap().ends_with("설계 일정 08.png"));
    }

    #[test]
    fn saved_captures_never_expire_and_unsaved_ones_pass_through_the_archive() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let a = save(&mut lib, 0);
        let b = save(&mut lib, 0);
        assert!(lib.set_kept(&[a, -1], true, 1).is_err());
        assert!(lib
            .list()
            .unwrap()
            .iter()
            .all(|e| e.delete_at == Some(DAY + RETENTION)));
        lib.set_kept(&[a], true, 1).unwrap();
        assert!(sweep(&mut lib, DAY).changed);
        assert!(lib.get(a).unwrap().archived_at.is_none());
        assert!(lib.get(b).unwrap().archived_at.is_some());
        drop(lib);
        let mut lib = library(&dir);
        assert!(!sweep(&mut lib, DAY + RETENTION - 1).changed);
        assert!(sweep(&mut lib, DAY + RETENTION).changed);
        assert!(lib.path(a).is_ok());
        assert!(lib.path(b).is_err());

        // Giving up a saved capture after its first day archives it for a full retention period.
        let later = 2 * RETENTION;
        lib.set_kept(&[a], false, later).unwrap();
        lib.set_kept(&[a], false, later + DAY).unwrap();
        assert!(sweep(&mut lib, later).changed);
        assert!(lib.get(a).unwrap().archived_at.is_some());
        assert!(!sweep(&mut lib, later + RETENTION - 1).changed);
        assert!(sweep(&mut lib, later + RETENTION).changed);
        assert!(lib.list().unwrap().is_empty());
    }

    #[test]
    fn saving_from_the_archive_brings_the_file_back() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 0);
        let recent = lib.path(id).unwrap();
        sweep(&mut lib, DAY);
        let archive = lib.path(id).unwrap();
        assert_ne!(recent, archive);

        lib.set_kept(&[id], true, DAY).unwrap();
        // An interrupted move back is finished on the next start.
        fs::rename(&archive, &recent).unwrap();
        drop(lib);
        let mut lib = library(&dir);
        assert_eq!(lib.list().unwrap().len(), 1);
        assert!(sweep(&mut lib, DAY).errors.is_empty());
        assert_eq!(lib.path(id).unwrap(), recent);
        assert!(!archive.exists());
        assert!(!sweep(&mut lib, 10 * RETENTION).changed);

        // A file with the same name in the capture folder stays; the capture remains archived.
        lib.set_kept(&[id], false, DAY).unwrap();
        sweep(&mut lib, DAY);
        fs::write(&recent, b"user-file").unwrap();
        lib.set_kept(&[id], true, DAY).unwrap();
        assert!(sweep(&mut lib, DAY).errors.is_empty());
        assert_eq!(lib.path(id).unwrap(), archive);
        assert!(lib.get(id).unwrap().delete_at.is_none());
        assert_eq!(fs::read(&recent).unwrap(), b"user-file");
        assert!(!sweep(&mut lib, 10 * RETENTION).changed);
    }

    #[test]
    fn upgrade_gives_existing_captures_thirty_days_once() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 1);
        lib.db
            .execute("UPDATE captures SET delete_at=2", [])
            .unwrap();
        lib.db.pragma_update(None, "user_version", 0).unwrap();
        drop(lib);
        let upgraded_at = now();
        let mut lib = library(&dir);
        let deadline = lib.list().unwrap()[0].delete_at.unwrap();
        assert!(deadline >= upgraded_at + RETENTION);
        assert!(deadline <= now() + RETENTION);
        lib.set_kept(&[id], true, now()).unwrap();
        drop(lib);
        assert!(library(&dir).list().unwrap()[0].delete_at.is_none());
    }

    #[test]
    fn external_deletions_disappear_from_history_and_are_pruned() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let archived = save(&mut lib, 0);
        assert!(sweep(&mut lib, DAY).changed);
        let recent = save(&mut lib, DAY + 1);
        let retained = save(&mut lib, DAY + 2);
        for id in [recent, archived] {
            fs::remove_file(lib.path(id).unwrap()).unwrap();
        }

        let listed = lib.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, retained);
        let result = lib
            .clean_with(DAY + 3, |_| {
                panic!("externally deleted files need no trash operation")
            })
            .unwrap();
        assert!(result.changed);
        assert!(result.errors.is_empty());
        assert!(lib.thumbnail(recent).is_err());
        assert!(lib.thumbnail(archived).is_err());
        assert!(lib.path(retained).is_ok());
        assert!(!sweep(&mut lib, DAY + 3).changed);
    }

    #[test]
    fn immediate_deletion_only_trashes_selected_captures() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let unrelated = save(&mut lib, 0);
        let moving = save(&mut lib, 1);
        let recent = save(&mut lib, DAY);
        lib.db
            .execute("UPDATE captures SET pending='move' WHERE id=?1", [moving])
            .unwrap();
        let recent_path = lib.path(recent).unwrap();
        let moving_path = lib.path(moving).unwrap();
        let archive_path = lib
            .root
            .join("Archive")
            .join(moving_path.file_name().unwrap());
        let selected = HashSet::from([moving, recent]);
        let mut trashed = Vec::new();
        let report = lib
            .clean_entries(RETENTION, Some(&selected), |p| {
                trashed.push(p.to_path_buf());
                Ok(fs::remove_file(p)?)
            })
            .unwrap();
        assert!(report.changed);
        assert!(report.errors.is_empty());
        assert_eq!(trashed, [recent_path, archive_path]);
        assert!(!moving_path.exists());
        assert_eq!(lib.list().unwrap()[0].id, unrelated);
        assert_eq!(lib.list().unwrap().len(), 1);
        assert!(lib.path(unrelated).is_ok());
    }

    #[test]
    fn conflicts_and_trash_failures_preserve_files_for_retry() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 10);
        let recent = lib.path(id).unwrap();
        let archive = lib.root.join("Archive").join(recent.file_name().unwrap());
        fs::write(&archive, b"user-file").unwrap();
        assert_eq!(sweep(&mut lib, 10 + DAY).errors.len(), 1);
        assert_eq!(fs::read(&archive).unwrap(), b"user-file");
        assert_eq!(lib.path(id).unwrap(), recent);
        fs::remove_file(&archive).unwrap();
        assert!(sweep(&mut lib, 11 + DAY).changed);
        let result = lib
            .clean_with(10 + DAY + RETENTION, |_| anyhow::bail!("locked"))
            .unwrap();
        assert!(!result.errors.is_empty());
        assert!(lib.path(id).is_ok());
        lib.set_kept(&[id], true, 11 + DAY + RETENTION).unwrap();
        assert!(sweep(&mut lib, 11 + DAY + RETENTION).errors.is_empty());
        assert_eq!(lib.path(id).unwrap(), recent);
        fs::write(&recent, b"replacement").unwrap();
        let selected = HashSet::from([id]);
        assert!(!lib
            .clean_entries(12 + DAY + RETENTION, Some(&selected), |_| Ok(()))
            .unwrap()
            .errors
            .is_empty());
        assert_eq!(fs::read(&recent).unwrap(), b"replacement");
    }

    #[test]
    fn finish_interrupted_save_move_and_trash() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 0);
        lib.db
            .execute("UPDATE captures SET pending='save' WHERE id=?1", [id])
            .unwrap();
        assert!(sweep(&mut lib, 1).changed);
        let recent = lib.path(id).unwrap();
        let archive = lib.root.join("Archive").join(recent.file_name().unwrap());
        lib.db
            .execute("UPDATE captures SET pending='move' WHERE id=?1", [id])
            .unwrap();
        fs::hard_link(&recent, &archive).unwrap();
        fs::remove_file(&recent).unwrap();
        drop(lib);
        let mut lib = library(&dir);
        assert_eq!(lib.list().unwrap()[0].id, id);
        assert!(sweep(&mut lib, 15).changed);
        assert_eq!(lib.path(id).unwrap(), archive);
        assert!(!recent.exists());
        lib.db
            .execute("UPDATE captures SET pending='trash' WHERE id=?1", [id])
            .unwrap();
        fs::remove_file(&archive).unwrap();
        assert!(sweep(&mut lib, 16).changed);
        assert!(lib.list().unwrap().is_empty());
    }

    #[test]
    fn subjects_are_valid_filename_components() {
        assert_eq!(safe_subject("../NUL.report"), "_NUL.report");
        assert_eq!(safe_subject(" ..??.. "), "화면 캡처");
        assert!(safe_subject(&"화".repeat(200)).chars().count() <= 56);
    }

    #[test]
    fn smart_title_cleans_browsers_apps_and_badges() {
        let subject = |title, app| safe_subject(&clean_window_title(title, app));
        assert_eq!(
            subject("(3) Slack | general - Google Chrome", "Google Chrome"),
            "Slack general"
        );
        assert_eq!(
            subject("(3) Slack | general - Chrome", "Chrome"),
            "Slack general"
        );
        assert_eq!(
            subject(
                "● main.rs - snap-context - Visual Studio Code",
                "Code"
            ),
            "main.rs - snap-context"
        );
        assert_eq!(
            subject("• 스프린트 회의록 - Notion - Arc", "Arc"),
            "스프린트 회의록"
        );
        assert_eq!(
            subject("결제 개편 시안 – Figma — Mozilla Firefox", "Firefox"),
            "결제 개편 시안"
        );
        assert_eq!(
            subject(
                "쿠폰 오류 and 4 more pages - Work - Microsoft\u{200B} Edge",
                "Microsoft Edge"
            ),
            "쿠폰 오류"
        );
        assert_eq!(
            subject("결제 화면 외 2개 페이지 - 개인 - Microsoft Edge", "Microsoft Edge"),
            "결제 화면"
        );
        assert_eq!(subject("[12] 메일함 - Safari", "Safari"), "메일함");
        assert_eq!(subject("* notes.md - Cursor", "Cursor"), "notes.md");
        assert_eq!(
            subject("Custom Doc - MySpecialApp", "MySpecialApp.exe"),
            "Custom Doc"
        );
        assert_eq!(subject("Google Chrome", "Google Chrome"), "Google Chrome");
        assert_eq!(subject("", "Figma"), "Figma");
        assert_eq!(subject("my-arc-project", "Arc"), "my-arc-project");
        assert_eq!(
            subject(
                "app.rs - snap-context - Visual Studio Code - Insiders",
                "Code - Insiders"
            ),
            "app.rs - snap-context"
        );
        assert_eq!(
            subject("결제 시안 - Google Chrome (Incognito)", "Google Chrome"),
            "결제 시안"
        );
        assert_eq!(
            subject("İstanbul İstatistik - Google Chrome (Incognito)", "Google Chrome"),
            "İstanbul İstatistik"
        );
    }

    #[test]
    fn rename_updates_file_and_db_in_recent_and_archive() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let image = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
        let recent_id = lib.save(&image, "demo", "Editor", 10).unwrap();
        let archived_id = lib.save(&image, "old", "Editor", 0).unwrap();
        assert!(sweep(&mut lib, DAY).changed);

        let old_recent = lib.path(recent_id).unwrap();
        assert_eq!(lib.rename(recent_id, "새 제목").unwrap(), "새 제목.png");
        assert!(!old_recent.exists());
        assert_eq!(
            lib.path(recent_id).unwrap(),
            lib.root.join("새 제목.png")
        );
        assert_eq!(
            lib.list()
                .unwrap()
                .into_iter()
                .find(|c| c.id == recent_id)
                .unwrap()
                .name,
            "새 제목.png"
        );

        let old_archive = lib.path(archived_id).unwrap();
        assert_eq!(
            lib.rename(archived_id, "보관 제목.png").unwrap(),
            "보관 제목.png"
        );
        assert!(!old_archive.exists());
        assert_eq!(
            lib.path(archived_id).unwrap(),
            lib.root.join("Archive/보관 제목.png")
        );
        assert!(lib
            .list()
            .unwrap()
            .into_iter()
            .find(|c| c.id == archived_id)
            .unwrap()
            .archived_at
            .is_some());

        // No-op rename succeeds cleanly.
        assert_eq!(lib.rename(recent_id, "새 제목").unwrap(), "새 제목.png");

        // Case-only rename works on disk and in DB.
        let case_id = lib.save(&image, "demo", "Editor", 20).unwrap();
        assert_eq!(lib.rename(case_id, "Demo").unwrap(), "Demo.png");
        assert_eq!(lib.path(case_id).unwrap(), lib.root.join("Demo.png"));

        // Collisions (case-insensitive DB match, external files in root or Archive) fail safely.
        assert!(lib.rename(case_id, "새 제목").is_err());
        assert!(lib.rename(case_id, "보관 제목").is_err());
        assert!(lib.rename(case_id, "DEMO").is_ok()); // same capture, different case
        fs::write(lib.root.join("external.png"), b"keep").unwrap();
        fs::write(lib.root.join("Archive/ext-arch.png"), b"keep-arch").unwrap();
        assert!(lib.rename(case_id, "external").is_err());
        assert!(lib.rename(case_id, "ext-arch").is_err());
        assert_eq!(fs::read(lib.root.join("external.png")).unwrap(), b"keep");
        assert_eq!(
            fs::read(lib.root.join("Archive/ext-arch.png")).unwrap(),
            b"keep-arch"
        );
        assert!(lib.path(case_id).is_ok());

        // Invalid names fail cleanly.
        assert!(lib.rename(case_id, "   ").is_err());
        assert!(lib.rename(case_id, "???").is_err());
        assert!(lib.rename(case_id, ".png").is_err());

        // Pending captures cannot be renamed.
        lib.db
            .execute("UPDATE captures SET pending='move' WHERE id=?1", [case_id])
            .unwrap();
        assert!(lib.rename(case_id, "renamed-pending").is_err());
        lib.db
            .execute("UPDATE captures SET pending='' WHERE id=?1", [case_id])
            .unwrap();

        // Renaming into a numbered subject causes subsequent save to skip the occupied name.
        assert_eq!(
            lib.rename(case_id, "설계 일정 01").unwrap(),
            "설계 일정 01.png"
        );
        let next_id = save(&mut lib, 30);
        assert_eq!(
            lib.path(next_id).unwrap(),
            lib.root.join("설계 일정 02.png")
        );
    }

    #[test]
    fn overwrite_replaces_png_updates_thumb_and_digest_and_survives_clean() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 100);
        let initial = lib.get(id).unwrap();
        assert_eq!((initial.width, initial.height), (3, 2));

        let edited = DynamicImage::ImageRgba8(RgbaImage::from_pixel(6, 4, Rgba([9, 8, 7, 255])));
        let edited_bytes = encode(&edited, ImageFormat::Png).unwrap();
        let updated = lib.overwrite(id, &edited_bytes, &edited).unwrap();
        assert_eq!((updated.width, updated.height), (6, 4));
        assert_ne!(updated.digest, initial.digest);
        assert_eq!(fs::read(lib.path(id).unwrap()).unwrap(), edited_bytes);
        assert_eq!(lib.get(id).unwrap().digest, updated.digest);
        assert_eq!(lib.list().unwrap()[0].width, 6);
        assert!(lib.thumbnail(id).unwrap().starts_with(b"\x89PNG"));

        // Saving an edit keeps the capture.
        assert!(updated.delete_at.is_none());
        assert!(!sweep(&mut lib, 100 + DAY).changed);
        lib.set_kept(&[id], false, 100 + DAY).unwrap();
        let report = sweep(&mut lib, 100 + DAY);
        assert!(report.changed);
        assert!(report.errors.is_empty());
        let archived = lib.get(id).unwrap();
        assert!(archived.archived_at.is_some());
        assert_eq!(lib.path(id).unwrap(), lib.root.join("Archive/설계 일정 01.png"));

        let edited2 = DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 5, Rgba([4, 5, 6, 255])));
        let edited2_bytes = encode(&edited2, ImageFormat::Png).unwrap();
        let updated2 = lib.overwrite(id, &edited2_bytes, &edited2).unwrap();
        assert!(updated2.archived_at.is_some());
        assert_eq!((updated2.width, updated2.height), (8, 5));
        assert_eq!(fs::read(lib.path(id).unwrap()).unwrap(), edited2_bytes);
        assert!(sweep(&mut lib, 100 + DAY).errors.is_empty());
        assert_eq!(lib.path(id).unwrap(), lib.root.join("설계 일정 01.png"));
        assert_eq!(fs::read(lib.path(id).unwrap()).unwrap(), edited2_bytes);

        lib.db
            .execute("UPDATE captures SET pending='move' WHERE id=?1", [id])
            .unwrap();
        assert!(lib.overwrite(id, &edited2_bytes, &edited2).is_err());
    }

    #[test]
    fn legacy_and_new_captures_keep_their_paths() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let old = save(&mut lib, 1);
        let legacy = lib.root.clone();
        lib.db.execute("ALTER TABLE captures DROP COLUMN folder", []).unwrap();
        drop(lib);
        let desktop = dir.path().join("Desktop");
        let data = dir.path().join("state");
        let mut lib = Library::open_at(legacy.clone(), desktop.clone(), &data).unwrap();
        let new = save(&mut lib, 2);
        assert!(lib.path(old).unwrap().starts_with(&legacy));
        assert!(lib.path(new).unwrap().starts_with(&desktop));
        assert!(sweep(&mut lib, DAY + 2).errors.is_empty());
        assert!(lib.path(new).unwrap().starts_with(legacy.join("Archive")));
        lib.set_kept(&[old, new], true, DAY + 2).unwrap();
        assert!(sweep(&mut lib, DAY + 2).errors.is_empty());
        assert!(lib.path(old).unwrap().starts_with(&desktop));
        assert!(lib.path(new).unwrap().starts_with(&desktop));
    }

    #[test]
    fn save_copy_preserves_original_and_increments_sequence() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let orig_img = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
        let orig_id = lib
            .save(&orig_img, "결제 개편 시안", "Chrome", 10)
            .unwrap();
        let orig_bytes = fs::read(lib.path(orig_id).unwrap()).unwrap();

        let copy_img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, Rgba([20, 30, 40, 255])));
        let copy_bytes = encode(&copy_img, ImageFormat::Png).unwrap();
        let copy1 = lib.save_copy(orig_id, &copy_bytes, &copy_img, 20).unwrap();
        assert_eq!(copy1.name, "결제 개편 시안 02.png");
        assert_eq!((copy1.width, copy1.height), (4, 4));
        assert_eq!(fs::read(lib.path(orig_id).unwrap()).unwrap(), orig_bytes);
        assert_eq!(fs::read(lib.path(copy1.id).unwrap()).unwrap(), copy_bytes);

        lib.rename(copy1.id, "최종 시안").unwrap();
        let copy2 = lib.save_copy(copy1.id, &copy_bytes, &copy_img, 30).unwrap();
        assert_eq!(copy2.name, "최종 시안 01.png");
    }

    #[test]
    fn ocr_fts5_search_handles_korean_short_terms_punctuation_and_unicode() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id1 = save(&mut lib, 10);
        let id2 = save(&mut lib, 20);
        let id3 = save(&mut lib, 30);

        let d1 = lib.ocr_target(id1).unwrap().1;
        let d2 = lib.ocr_target(id2).unwrap().1;
        let d3 = lib.ocr_target(id3).unwrap().1;

        assert_eq!(lib.pending_ocr_ids(10).unwrap(), vec![id3, id2, id1]);
        assert!(lib
            .set_ocr_result(
                id1,
                &d1,
                "done",
                "신규 쿠폰 할인 적용됨\nHTTP err-404: \"timeout\"\nİstanbul foo* bar",
            )
            .unwrap());
        assert!(lib
            .set_ocr_result(id2, &d2, "done", "결제 완료 영수증 금액 40,000원")
            .unwrap());
        assert!(lib.set_ocr_result(id3, &d3, "done", "").unwrap());

        assert!(lib.get(id1).unwrap().has_ocr_text);
        assert_eq!(lib.get(id1).unwrap().ocr_status, "done");
        assert!(!lib.get(id3).unwrap().has_ocr_text);
        assert!(lib.pending_ocr_ids(10).unwrap().is_empty());

        // 3+ char trigram searches (Korean, case-insensitive English, punctuation).
        let hits = lib.search_ocr("영수증").unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[&id2].contains("영수증"));

        let hits_ci = lib.search_ocr("TIMEOUT").unwrap();
        assert_eq!(hits_ci.len(), 1);
        assert!(hits_ci.contains_key(&id1));

        let hits_punct = lib.search_ocr("err-404: \"timeout\"").unwrap();
        assert_eq!(hits_punct.len(), 1);
        assert!(hits_punct.contains_key(&id1));

        let hits_glob = lib.search_ocr("foo*").unwrap();
        assert_eq!(hits_glob.len(), 1);
        assert!(hits_glob.contains_key(&id1));

        // 1-2 char fallback searches.
        let hits_ko_short = lib.search_ocr("쿠폰").unwrap();
        assert_eq!(hits_ko_short.len(), 1);
        assert!(hits_ko_short[&id1].contains("쿠폰"));

        let hits_num_short = lib.search_ocr("40").unwrap();
        assert_eq!(hits_num_short.len(), 2);
        assert!(hits_num_short.contains_key(&id1));
        assert!(hits_num_short.contains_key(&id2));

        let hits_short_unique = lib.search_ocr("40,").unwrap();
        assert_eq!(hits_short_unique.len(), 1);
        assert!(hits_short_unique.contains_key(&id2));

        // Multi-term mixed query (both terms must match).
        let hits_mixed = lib.search_ocr("결제 40,000원").unwrap();
        assert_eq!(hits_mixed.len(), 1);
        assert!(hits_mixed.contains_key(&id2));
        // With no capture matching both terms, the best partial match is shown.
        assert_eq!(lib.search_ocr("결제 999").unwrap().len(), 1);

        // Unicode snippet extraction (including Turkish İ expansion before the match) stays centered and never panics.
        let long_text = format!(
            "{} İstanbul 쿠폰 테스트 {}",
            "가".repeat(40),
            "나".repeat(40)
        );
        let snippet = make_ocr_snippet(&long_text, &["쿠폰"]);
        assert!(snippet.contains("İstanbul 쿠폰 테스트"));
        assert!(snippet.starts_with('…'));
        assert!(snippet.ends_with('…'));
    }

    #[test]
    fn choseong_search_matches_name_app_and_body() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let body = save(&mut lib, 10);
        let named = save(&mut lib, 20);
        let digest = lib.ocr_target(body).unwrap().1;
        lib.set_ocr_result(body, &digest, "done", "토스 앱\n결제 오류 40,000원 감사합니다 API키")
            .unwrap();
        lib.rename(named, "카카오톡 대화").unwrap();
        lib.db
            .execute("UPDATE captures SET app='슬랙' WHERE id=?1", [named])
            .unwrap();
        let ids = |query: &str| {
            let mut ids: Vec<i64> = lib.search_ocr(query).unwrap().into_keys().collect();
            ids.sort();
            ids
        };

        assert_eq!(ids("ㅌㅅ ㄱㅈ"), [body]);
        assert!(lib.search_ocr("ㅌㅅ ㄱㅈ").unwrap()[&body].contains("토스 앱 결제"));
        assert_eq!(ids("토스 ㄱㅈ"), [body]);
        assert_eq!(ids("결ㅈ"), [body]);
        assert_eq!(ids("40, ㄱㅈ"), [body]);
        assert_eq!(ids("apiㅋ"), [body]);
        // An IME turns ㄱ + ㅅ into ㄳ.
        assert_eq!(ids("ㄳ"), [body]);
        assert!(ids("ㅌㅅ ㅎㅂ ㅍㅍ").is_empty());

        // Names and apps match anywhere, even with one consonant, and have no snippet.
        assert_eq!(ids("ㅋㅇㅌ"), [named]);
        assert_eq!(ids("ㅅㄹ ㄷㅎ"), [named]);
        assert_eq!(ids("ㄷ"), [named]);
        assert_eq!(lib.search_ocr("ㅋㅇㅌ").unwrap()[&named], "");

        // Body text ignores single consonants and matches inside a word.
        assert!(!ids("ㅌ").contains(&body));
        assert!(ids("ㅅㅎㄴㄷ").is_empty());
    }

    #[test]
    fn choseong_terms_keep_literal_jamo_matches() {
        let hit = |term: &str, text: &str, is_body| {
            Needle::new(term).find(&Haystack::new(text, is_body, true)).is_some()
        };
        assert!(hit("ㅋㅋ", "아 그래ㅋㅋ", true));
        assert!(hit("ㄳ", "네 ㄳ", true));
        assert!(!hit("ㄱ", "까치", false));
        assert!(hit("ㅎ", "힣", false));
        assert!(!Needle::new("ㅏ결제").has_consonant);
    }

    #[test]
    fn natural_language_search_drops_filler_and_keeps_best_matches() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        // Local 2026-12-23 12:00, a Wednesday.
        let noon: i64 = lib
            .db
            .query_row(
                "SELECT CAST(strftime('%s','2026-12-23 12:00','utc') AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        const DAY: i64 = 86_400;
        let mut add = |days: i64, name: &str, text: &str| {
            let id = save(&mut lib, noon - days * DAY);
            lib.rename(id, name).unwrap();
            let digest = lib.ocr_target(id).unwrap().1;
            lib.set_ocr_result(id, &digest, "done", text).unwrap();
            id
        };
        let failed = add(8, "토스 결제", "결제 오류가 발생했습니다");
        let pricing = add(3, "요금제 비교", "다크모드 가격표 9,900원");
        let sent = add(1, "토스 송금", "송금 완료");
        let notes = add(0, "회의록 Figma", "가격 인상, 어제 논의한 배포");
        let november = add(30, "영수증", "주차 영수증");
        let ids = |query: &str| {
            let mut ids: Vec<i64> = lib.search_at(query, noon).unwrap().into_keys().collect();
            ids.sort();
            ids
        };

        assert_eq!(ids("저번에 본 다크모드 가격표"), [pricing]);
        assert_eq!(ids("토스 결제 에러 화면"), [failed]);
        assert_eq!(ids("회의록에서 본 가격"), [notes]);
        assert_eq!(ids("피그마 가격"), [notes]);
        assert_eq!(ids("토스 ㅅㄱ"), [sent]);
        // One of three terms is too weak a match.
        assert!(ids("토스 환불 규정").is_empty());

        // Periods filter by capture time.
        assert_eq!(ids("어제 찍은 토스"), [sent]);
        assert_eq!(ids("지난주에 본 결제"), [failed]);
        assert_eq!(ids("지난 주 토스"), [failed]);
        assert_eq!(ids("이번주 토스"), [sent]);
        assert_eq!(ids("지난달 영수증"), [november]);
        assert!(ids("어제 영수증").is_empty());
        // A period alone lists that period and text containing the word.
        assert_eq!(ids("어제"), [sent, notes]);
        assert_eq!(ids("그저께"), Vec::<i64>::new());
        assert_eq!(ids("어제 배포"), [notes]);

        // Filler words are searched literally when nothing else is left.
        assert!(ids("화면").is_empty());
        assert!(ids("  ").is_empty());
    }

    #[test]
    fn tags_are_searchable_versioned_and_tied_to_the_image() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let next = |lib: &Library| lib.queued_tags().unwrap().first().map(|row| (row.0, row.1));
        let record = |search_text: &str| TagRecord {
            json: "{}".into(),
            search_text: search_text.into(),
            schema_version: 1,
            app_version: "0.3.0".into(),
            tagged_at: 500,
            model: "test/model".into(),
            prompt_version: 1,
            fingerprint: vec![1, 2],
        };
        let id = save(&mut lib, 100);
        let other = save(&mut lib, 110);
        // Only saved captures are ever sent.
        assert!(lib.untagged().unwrap().is_empty());
        lib.queue_tags(&[id], 210).unwrap();
        assert_eq!(next(&lib), None);
        assert_eq!(lib.tag_counts().unwrap(), (0, 0));
        lib.cancel_queued_tags().unwrap();
        lib.set_kept(&[id, other], true, 110).unwrap();
        assert_eq!(lib.untagged().unwrap().len(), 2);
        lib.queue_tags(&[id], 220).unwrap();
        assert_eq!(next(&lib), Some((id, 220)));
        assert_eq!(lib.untagged().unwrap().len(), 1);

        let digest = lib.get(id).unwrap().digest;
        assert!(!lib.set_tags(id, "outdated", &record("가격표")).unwrap());
        assert!(lib.set_tags(id, &digest, &record("다크모드 가격표 요금제 비교")).unwrap());
        assert_eq!(next(&lib), None);
        assert_eq!(lib.tag_counts().unwrap(), (0, 1));
        let saved: (i64, String, i64, String, i64) = lib
            .db
            .query_row(
                "SELECT schema_version,app_version,tagged_at,model,prompt_version FROM capture_tags",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        let recent = lib.recent_tags("test/model", 1).unwrap();
        assert_eq!((recent.len(), &recent[0].tags.fingerprint[..]), (1, &[1u8, 2][..]));
        assert!(lib.recent_tags("test/model", 2).unwrap().is_empty());
        assert_eq!(saved, (1, "0.3.0".into(), 500, "test/model".into(), 1));

        // Single indexed term, sentence and initials all reach tags.
        for query in ["다크모드", "저번에 본 다크모드 가격표", "ㄷㅋㅁㄷ ㄱㄱㅍ"] {
            let hits = lib.search_ocr(query).unwrap();
            assert_eq!(hits.len(), 1, "{query}");
            assert!(hits[&id].contains("다크모드"));
        }

        // Editing the image drops its tags and lets it be queued again.
        let edited = DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 5, Rgba([2, 3, 4, 255])));
        let bytes = encode(&edited, ImageFormat::Png).unwrap();
        lib.overwrite(id, &bytes, &edited).unwrap();
        assert!(lib.search_ocr("다크모드").unwrap().is_empty());
        assert!(lib.search_ocr("다크모드 가격표").unwrap().is_empty());
        lib.queue_tags(&[id], 300).unwrap();
        assert_eq!(next(&lib), Some((id, 300)));

        // Saving an edited copy keeps the original from being sent.
        lib.save_copy(id, &bytes, &edited, 310).unwrap();
        assert_eq!(next(&lib), None);
        lib.queue_tags(&[id], 320).unwrap();
        assert_eq!(next(&lib), None);

        // The third failure is final until the capture is queued by hand.
        lib.queue_tags(&[other], 400).unwrap();
        for retry in [410, 420, 430] {
            assert!(next(&lib).is_some());
            lib.tag_failed(other, retry).unwrap();
        }
        assert_eq!(next(&lib), None);
        lib.queue_tags(&[other], 440).unwrap();
        assert_eq!(next(&lib), Some((other, 440)));
        lib.hurry_tags(435).unwrap();
        assert_eq!(next(&lib), Some((other, 435)));
        lib.cancel_queued_tags().unwrap();
        assert_eq!(next(&lib), None);

        // Deleting a capture deletes its tags.
        let selected = HashSet::from([id, other]);
        lib.clean_entries(500, Some(&selected), |p| Ok(fs::remove_file(p)?)).unwrap();
        let left: i64 =
            lib.db.query_row("SELECT COUNT(*) FROM capture_tags WHERE capture_id IN (?1,?2)", [id, other], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn ocr_stale_digest_overwrite_migration_and_delete_cleanup() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 100);
        let initial_digest = lib.ocr_target(id).unwrap().1;

        assert!(lib
            .set_ocr_result(id, &initial_digest, "done", "초기 추출 본문 텍스트")
            .unwrap());
        assert!(lib.search_ocr("초기 추출").unwrap().contains_key(&id));

        // Stale digest writes are ignored.
        assert!(!lib
            .set_ocr_result(id, "outdated-digest", "done", "잘못된 덮어쓰기")
            .unwrap());
        assert!(lib.search_ocr("초기 추출").unwrap().contains_key(&id));

        // Overwrite clears old OCR text & FTS index and resets status to pending.
        let edited = DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 5, Rgba([2, 3, 4, 255])));
        let edited_bytes = encode(&edited, ImageFormat::Png).unwrap();
        let overwritten = lib.overwrite(id, &edited_bytes, &edited).unwrap();
        assert_eq!(overwritten.ocr_status, "pending");
        assert!(!overwritten.has_ocr_text);
        assert!(lib.search_ocr("초기 추출").unwrap().is_empty());
        assert_eq!(lib.pending_ocr_ids(10).unwrap(), vec![id]);

        // Re-index with updated digest, then test idempotent migration backfill and deletion trigger.
        assert!(lib
            .set_ocr_result(id, &overwritten.digest, "done", "편집 후 본문 내용")
            .unwrap());
        lib.db.execute("DELETE FROM captures_fts", []).unwrap();
        lib.db.pragma_update(None, "user_version", 1).unwrap();
        drop(lib);

        let mut lib = library(&dir);
        assert!(lib.search_ocr("편집 후").unwrap().contains_key(&id));

        let selected = HashSet::from([id]);
        let report = lib
            .clean_entries(200, Some(&selected), |p| Ok(fs::remove_file(p)?))
            .unwrap();
        assert!(report.changed);
        assert!(lib.search_ocr("편집 후").unwrap().is_empty());
        let fts_remaining: i64 = lib
            .db
            .query_row("SELECT COUNT(*) FROM captures_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fts_remaining, 0);
    }
}
