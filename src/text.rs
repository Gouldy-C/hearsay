//! Turns raw selected text into clean, speakable chunks.
//!
//! * [`clean`] fixes what selections from PDFs, web pages and editors look like:
//!   hard-wrapped lines, words hyphenated across lines, bullets, Markdown, URLs.
//! * [`chunks`] splits text into sentence-sized pieces. The first piece is kept
//!   short so the voice starts speaking almost immediately, while later pieces
//!   are synthesized during playback.

use regex::Regex;
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;

use crate::config::TextOptions;

/// Longest chunk (in words) we hand to the model at once.
const MAX_CHUNK_WORDS: usize = 40;

static HYPHEN_BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\p{L})-[ \t]*\n[ \t]*(\p{Ll})").unwrap());
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:https?://|www\.)([a-z0-9.-]+\.[a-z]{2,})(?::\d+)?(?:[/?#][^\s<>"'()\[\]]*)?"#).unwrap()
});
static MD_IMAGE_OR_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
static MD_HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*#{1,6}[ \t]+").unwrap());
static MD_QUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*>+[ \t]?").unwrap());
static MD_FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*(```|~~~).*$").unwrap());
static MD_UNDERSCORE_EMPH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|[\s(])_{1,2}([^_\n]+?)_{1,2}($|[\s).,;:!?])").unwrap());
static BULLET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*•·◦▪‣–]|\d{1,3}[.)])[ \t]+").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]{2,}").unwrap());

/// Words that end in a period without ending the sentence.
const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "e.g", "i.e", "approx", "no",
    "fig", "inc", "ltd", "co", "corp", "dept", "est", "mt", "jan", "feb", "mar", "apr", "jun",
    "jul", "aug", "sep", "sept", "oct", "nov", "dec", "u.s", "u.k", "a.m", "p.m", "vol", "ch",
    "p", "pp", "ed", "al",
];

pub fn clean(input: &str, opts: &TextOptions) -> String {
    let mut s = input.replace("\r\n", "\n").replace('\r', "\n");
    s.retain(|c| !matches!(c, '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{2060}'));
    s = s.replace(['\t', '\u{00A0}', '\u{2007}', '\u{202F}', '\u{2009}'], " ");
    s = s.replace(['\u{2018}', '\u{2019}', '\u{02BC}'], "'");

    if opts.strip_markdown {
        s = strip_markdown(&s);
    }
    if opts.shorten_urls {
        s = URL
            .replace_all(&s, |c: &regex::Captures| {
                format!("link to {}", c[1].trim_start_matches("www."))
            })
            .into_owned();
    }
    s = HYPHEN_BREAK.replace_all(&s, "$1$2").into_owned();
    s = join_lines(&s);
    s = SPACES.replace_all(&s, " ").into_owned();
    let s = s.trim();
    truncate_words(s, opts.max_chars).to_string()
}

fn strip_markdown(s: &str) -> String {
    let s = MD_FENCE.replace_all(s, "");
    let s = MD_IMAGE_OR_LINK.replace_all(&s, "$1");
    let s = MD_HEADING.replace_all(&s, "");
    let s = MD_QUOTE.replace_all(&s, "");
    let s = MD_UNDERSCORE_EMPH.replace_all(&s, "$1$2$3");
    s.replace("**", "").replace(['*', '`'], "").replace("~~", "").replace('|', ", ")
}

/// Hard-wrapped prose is joined into one line; separate items (list entries,
/// headings, short lines) become their own paragraphs so the voice pauses.
fn join_lines(s: &str) -> String {
    let lines: Vec<&str> = s.split('\n').map(str::trim).collect();
    let mut out = String::with_capacity(s.len());
    let mut prev: Option<&str> = None;
    for line in lines {
        if line.is_empty() {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push_str("\n\n");
            }
            prev = None;
            continue;
        }
        let is_item = BULLET.is_match(line);
        let body = BULLET.replace(line, "");
        if let Some(p) = prev {
            let p_end = p.chars().last().unwrap_or(' ');
            let starts_upper = body.chars().next().is_some_and(|c| c.is_uppercase() || c.is_numeric());
            let separate = is_item
                || (!matches!(p_end, ',' | '-' | '–' | '(') && p.chars().count() < 50 && starts_upper);
            if separate {
                out.push_str("\n\n");
            } else {
                out.push(' ');
            }
        }
        out.push_str(&body);
        prev = Some(line);
    }
    out
}

fn truncate_words(s: &str, max_chars: usize) -> &str {
    if s.chars().count() <= max_chars {
        return s;
    }
    let cut = s.char_indices().nth(max_chars).map(|(i, _)| i).unwrap_or(s.len());
    let head = &s[..cut];
    match head.rfind(char::is_whitespace) {
        Some(i) => &head[..i],
        None => head,
    }
}

fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

fn ends_with_abbreviation(s: &str) -> bool {
    let Some(last) = s.split_whitespace().last() else { return false };
    let Some(stem) = last.strip_suffix('.') else { return false };
    let stem = stem.trim_start_matches(['(', '"', '\'']);
    // Initials like "J." or "J.R.R."
    if stem.chars().all(|c| c.is_uppercase() || c == '.') && stem.chars().filter(|c| c.is_alphabetic()).count() <= 3 && !stem.is_empty() {
        return true;
    }
    ABBREVIATIONS.contains(&stem.to_lowercase().as_str())
}

fn sentences(para: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in para.split_sentence_bounds() {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        let merge = match out.last() {
            Some(prev) => {
                ends_with_abbreviation(prev)
                    // "3. 5" style splits or a lowercase continuation are not new sentences.
                    || s.chars().next().is_some_and(|c| c.is_lowercase())
            }
            None => false,
        };
        if merge {
            let last = out.last_mut().unwrap();
            last.push(' ');
            last.push_str(s);
        } else {
            out.push(s.to_string());
        }
    }
    out
}

const CONJUNCTIONS: &[&str] = &[
    "and", "but", "or", "so", "because", "which", "that", "when", "while", "where", "who",
    "if", "then", "although", "though", "since", "unless", "until", "whereas", "with",
];

/// Split `s` into two parts of at most ~`limit` words for the first part,
/// preferring punctuation, then conjunctions, then a plain word boundary.
fn split_at_clause(s: &str, limit: usize) -> Option<(String, String)> {
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.len() <= limit {
        return None;
    }
    let min = 3.min(limit);
    let is_clause_end = |i: usize| {
        words[i - 1].ends_with([',', ';', ':', '—']) || words[i] == "—" || words[i] == "–"
    };
    // Last clause punctuation within the limit, else the first one a little past it
    // (a pause at a comma sounds far more natural than a cut mid-phrase).
    let stretch = (limit + limit / 2).min(words.len() - 1);
    let punct = (min..=limit).rev().find(|&i| is_clause_end(i)).or_else(|| (limit + 1..=stretch).find(|&i| is_clause_end(i)));
    let conj = || (min..=limit).rev().find(|&i| CONJUNCTIONS.contains(&words[i].to_lowercase().as_str()));
    let at = punct.or_else(conj).unwrap_or(limit);
    Some((words[..at].join(" "), words[at..].join(" ")))
}

fn split_long(s: &str, out: &mut Vec<String>) {
    if word_count(s) <= MAX_CHUNK_WORDS {
        out.push(s.to_string());
        return;
    }
    let (a, b) = split_at_clause(s, MAX_CHUNK_WORDS).expect("longer than limit");
    out.push(a);
    split_long(&b, out);
}

/// Sentence-sized chunks, in reading order.
pub fn chunks(text: &str, first_chunk_words: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let para = para.trim();
        if para.is_empty() {
            continue;
        }
        let mut sents = sentences(para);
        // Make sure each paragraph ends with a pause.
        if let Some(last) = sents.last_mut() {
            if !last.ends_with(['.', '!', '?', '…', ':', ';', '"', ')', '”']) {
                last.push('.');
            }
        }
        for s in sents {
            split_long(&s, &mut out);
        }
    }
    if let Some(first) = out.first().cloned() {
        let limit = first_chunk_words.max(3);
        // Only split when it buys real latency; a slightly long first sentence is fine.
        if word_count(&first) > limit + limit / 2 {
            if let Some((a, b)) = split_at_clause(&first, limit) {
                out.splice(0..1, [a, b]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> TextOptions {
        TextOptions::default()
    }

    #[test]
    fn joins_hard_wrapped_prose_and_hyphenation() {
        let t = "This is an exam-\nple of text that was\nwrapped by a PDF viewer.";
        assert_eq!(clean(t, &opts()), "This is an example of text that was wrapped by a PDF viewer.");
    }

    #[test]
    fn keeps_list_items_separate() {
        let t = "Shopping:\n- Apples\n- Pears\n\nDone";
        assert_eq!(clean(t, &opts()), "Shopping:\n\nApples\n\nPears\n\nDone");
    }

    #[test]
    fn shortens_urls_and_strips_markdown() {
        let t = "## Title\nSee **[the docs](https://example.com/a)** at https://www.github.com/foo/bar?x=1 now.";
        assert_eq!(clean(t, &opts()), "Title\n\nSee the docs at link to github.com now.");
    }

    #[test]
    fn does_not_split_on_abbreviations() {
        let c = chunks("Dr. Smith met Mr. J. Doe at 5 p.m. today. Then they left.", 50);
        assert_eq!(c, vec!["Dr. Smith met Mr. J. Doe at 5 p.m. today.", "Then they left."]);
    }

    #[test]
    fn first_chunk_is_short() {
        let text = "When you highlight a long passage of text in any application, the reader starts speaking right away, and continues while the rest is prepared.";
        let c = chunks(text, 10);
        assert!(word_count(&c[0]) <= 15, "{:?}", c);
        assert!(c[0].ends_with(','), "splits at a comma: {:?}", c);
        assert_eq!(c.join(" "), text);
    }

    #[test]
    fn long_sentences_are_split() {
        let text = vec!["word"; 100].join(" ") + ".";
        let c = chunks(&text, 12);
        assert!(c.iter().all(|s| word_count(s) <= MAX_CHUNK_WORDS));
        assert_eq!(c.iter().map(|s| word_count(s)).sum::<usize>(), 100);
    }

    #[test]
    fn paragraphs_get_terminal_punctuation() {
        assert_eq!(chunks("Heading\n\nBody text here", 12), vec!["Heading.", "Body text here."]);
    }

    #[test]
    fn truncates_on_word_boundary() {
        let o = TextOptions { max_chars: 12, ..opts() };
        assert_eq!(clean("hello wonderful world", &o), "hello");
    }
}
