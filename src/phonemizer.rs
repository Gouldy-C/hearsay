//! Text → Kokoro phonemes, following Kokoro's own G2P ("misaki") design:
//!
//! 1. Look the word up in Kokoro's lexicon (misaki's pronunciation dictionary).
//! 2. Derive inflections the dictionary lacks: -s, -es, -'s, -ed, -ing.
//! 3. Pronounce anything else (names, jargon) with espeak-ng and convert its IPA
//!    into Kokoro's notation. Without the `espeak` feature, spell it out.
//!
//! sherpa-onnx's built-in lexicon mode silently *drops* unknown words, which is
//! unacceptable for a reader, so we phonemize ourselves and pass codepoints in.

use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub struct Phonemizer {
    lexicon: HashMap<String, String>,
    /// Characters the model has tokens for; anything else is dropped.
    vocab: HashSet<char>,
}

const VOWELS: &str = "AIOWYaeiouæɑɒɔəɛɜɪʊʌᵊᵻ";
const LETTER_NAMES: [&str; 26] = [
    "ay", "bee", "see", "dee", "ee", "ef", "gee", "aitch", "eye", "jay", "kay", "el", "em", "en",
    "oh", "pee", "cue", "are", "ess", "tee", "you", "vee", "double you", "ex", "why", "zee",
];

/// espeak-ng IPA → Kokoro (misaki, American) notation. Longest patterns first.
const ESPEAK_TO_KOKORO: &[(&str, &str)] = &[
    ("ʔn\u{329}", "ʔn"),
    ("ɜːɹ", "ɜɹ"),
    ("aɪ", "I"),
    ("aʊ", "W"),
    ("eɪ", "A"),
    ("oʊ", "O"),
    ("ɔɪ", "Y"),
    ("dʒ", "ʤ"),
    ("tʃ", "ʧ"),
    ("ɜː", "ɜɹ"),
    ("ɪə", "iə"),
    ("ɚ", "əɹ"),
    ("\u{329}", ""),
    ("\u{303}", ""),
    ("ː", ""),
    ("ʲ", ""),
    ("r", "ɹ"),
    ("x", "k"),
    ("ç", "k"),
    ("ɐ", "ə"),
    ("ɬ", "l"),
    ("e", "A"),
];

pub fn espeak_to_kokoro(ipa: &str) -> String {
    let mut out = String::with_capacity(ipa.len());
    let mut rest = ipa;
    'outer: while !rest.is_empty() {
        for (from, to) in ESPEAK_TO_KOKORO {
            if let Some(r) = rest.strip_prefix(from) {
                out.push_str(to);
                rest = r;
                continue 'outer;
            }
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn last_sound(p: &str) -> Option<char> {
    p.chars().rev().find(|c| !matches!(c, 'ˈ' | 'ˌ' | ' '))
}

fn suffix_s(base: &str) -> String {
    match last_sound(base) {
        Some(c) if "ptkfθ".contains(c) => format!("{base}s"),
        Some(c) if "szʃʒʧʤ".contains(c) => format!("{base}ᵻz"),
        _ => format!("{base}z"),
    }
}

fn suffix_ed(base: &str) -> String {
    match last_sound(base) {
        Some(c) if "td".contains(c) => format!("{base}ᵻd"),
        Some(c) if "pkfθʃsʧ".contains(c) => format!("{base}t"),
        _ => format!("{base}d"),
    }
}

/// "stopp" → "stop": undo consonant doubling before a suffix.
fn undouble(stem: &str) -> Option<&str> {
    let b = stem.as_bytes();
    (b.len() >= 3 && b[b.len() - 1] == b[b.len() - 2] && !b"aeiou".contains(&b[b.len() - 1]))
        .then(|| &stem[..stem.len() - 1])
}

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Punct(char),
    Space,
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let chars: Vec<char> = text.chars().collect();
    let flush = |word: &mut String, tokens: &mut Vec<Token>| {
        if !word.is_empty() {
            tokens.push(Token::Word(std::mem::take(word)));
        }
    };
    for (i, &c) in chars.iter().enumerate() {
        let prev_alnum = i > 0 && chars[i - 1].is_alphanumeric();
        let next_alnum = chars.get(i + 1).is_some_and(|c| c.is_alphanumeric());
        if c.is_alphanumeric() || ((c == '\'' || c == '-' || c == '.') && prev_alnum && next_alnum) {
            word.push(c);
            continue;
        }
        if c == '\'' && prev_alnum && !word.is_empty() {
            // Trailing possessive apostrophe: "students'".
            word.push(c);
            continue;
        }
        flush(&mut word, &mut tokens);
        let t = match c {
            ',' | ';' | ':' | '.' | '!' | '?' | '—' | '…' | '"' | '(' | ')' | '“' | '”' => Token::Punct(c),
            '–' | '-' => Token::Punct('—'),
            '[' | '{' => Token::Punct('('),
            ']' | '}' => Token::Punct(')'),
            _ if c.is_whitespace() => Token::Space,
            _ => Token::Space,
        };
        if t == Token::Space && matches!(tokens.last(), Some(Token::Space) | None) {
            continue;
        }
        tokens.push(t);
    }
    flush(&mut word, &mut tokens);
    tokens
}

impl Phonemizer {
    /// `lexicon`: `word p h o n e s` per line (or `word || p h o n e s`).
    /// `tokens`: the model's `tokens.txt` (`<symbol> <id>` per line).
    pub fn load(lexicon: &Path, tokens: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(lexicon).with_context(|| format!("reading {}", lexicon.display()))?;
        let mut map = HashMap::with_capacity(200_000);
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let (word, phones) = match line.split_once(" || ") {
                Some((w, p)) => (w, p),
                None => match line.split_once(' ') {
                    Some(x) => x,
                    None => continue,
                },
            };
            let phones: String = phones.split(' ').collect();
            map.entry(word.to_lowercase()).or_insert(phones);
        }
        let vocab = std::fs::read_to_string(tokens)
            .with_context(|| format!("reading {}", tokens.display()))?
            .lines()
            .filter_map(|l| l.chars().next())
            .collect();
        Ok(Self { lexicon: map, vocab })
    }

    #[cfg(test)]
    fn from_entries(entries: &[(&str, &str)]) -> Self {
        let lexicon = entries.iter().map(|(w, p)| (w.to_string(), p.replace(' ', ""))).collect();
        let vocab = "AIOWYabdefhijklmnoprstuvwzæðŋɑɔəɛɜɡɪɹʃʊʌʒʤʧˈˌᵊᵻθ ,.!?;:—…\"()“”".chars().collect();
        Self { lexicon, vocab }
    }

    fn lookup(&self, w: &str) -> Option<String> {
        self.lexicon.get(w).cloned()
    }

    /// Dictionary lookup plus misaki-style inflection rules.
    fn known(&self, w: &str) -> Option<String> {
        if let Some(p) = self.lookup(w) {
            return Some(p);
        }
        let try_bases = |bases: &[Option<String>]| -> Option<String> {
            bases.iter().flatten().find_map(|b| self.lookup(b))
        };
        if let Some(stem) = w.strip_suffix("'s") {
            return self.known(stem).map(|p| suffix_s(&p));
        }
        if let Some(stem) = w.strip_suffix("s'") {
            return self.known(stem).map(|p| suffix_s(&p));
        }
        if let Some(stem) = w.strip_suffix("ies") {
            if let Some(p) = self.lookup(&format!("{stem}y")) {
                return Some(suffix_s(&p));
            }
        }
        if let Some(stem) = w.strip_suffix("es") {
            if let Some(p) = self.lookup(stem) {
                return Some(suffix_s(&p));
            }
        }
        if let Some(stem) = w.strip_suffix('s') {
            if stem.len() > 1 && !stem.ends_with('s') {
                if let Some(p) = self.lookup(stem) {
                    return Some(suffix_s(&p));
                }
            }
        }
        if let Some(stem) = w.strip_suffix("ied") {
            if let Some(p) = self.lookup(&format!("{stem}y")) {
                return Some(suffix_ed(&p));
            }
        }
        if let Some(stem) = w.strip_suffix("ed") {
            let bases = [Some(stem.to_string()), Some(format!("{stem}e")), undouble(stem).map(str::to_string)];
            if let Some(p) = try_bases(&bases) {
                return Some(suffix_ed(&p));
            }
        }
        if let Some(stem) = w.strip_suffix("ing") {
            if stem.len() >= 2 {
                let bases = [Some(stem.to_string()), Some(format!("{stem}e")), undouble(stem).map(str::to_string)];
                if let Some(p) = try_bases(&bases) {
                    return Some(format!("{p}ɪŋ"));
                }
            }
        }
        None
    }

    fn unknown(&self, word: &str) -> String {
        #[cfg(feature = "espeak")]
        {
            if let Some(sentences) = piper_phonemize::phonemize_to_string(word, "en-us") {
                let ipa = sentences.join(" ");
                let ipa = ipa.trim_end_matches(['.', ',', '!', '?']).trim();
                if !ipa.is_empty() {
                    return espeak_to_kokoro(ipa);
                }
            }
        }
        // Spell it out: "xkcd" → "ex kay see dee".
        word.chars()
            .filter_map(|c| {
                let i = c.to_ascii_lowercase() as usize;
                (c.is_ascii_alphabetic()).then(|| LETTER_NAMES[i - 'a' as usize])
            })
            .flat_map(|name| name.split(' '))
            .filter_map(|n| self.lookup(n))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn word(&self, raw: &str) -> String {
        let w = raw.to_lowercase();
        let w = w.trim_matches('\'');
        if let Some(p) = self.known(w) {
            return p;
        }
        // Compounds and dotted words: "well-known", "node.js".
        if w.contains(['-', '.']) {
            let parts: Vec<String> = w.split(['-', '.']).filter(|p| !p.is_empty()).map(|p| self.word(p)).collect();
            return parts.join(" ");
        }
        // Keep the original casing for espeak: it reads ALL-CAPS as letters when needed.
        self.unknown(raw.trim_matches('\''))
    }

    /// Phonemes for one chunk of (already normalized) text.
    pub fn phonemes(&self, text: &str) -> String {
        let tokens = tokenize(text);
        let mut words: Vec<Option<String>> = tokens
            .iter()
            .map(|t| match t {
                Token::Word(w) => Some(self.word(w)),
                _ => None,
            })
            .collect();
        // "the" is "ðə" before consonants and "ði" before vowels.
        for i in 0..tokens.len() {
            if let Token::Word(w) = &tokens[i] {
                if w.eq_ignore_ascii_case("the") {
                    let next_vowel = words[i + 1..]
                        .iter()
                        .flatten()
                        .next()
                        .and_then(|p| p.chars().find(|c| !matches!(c, 'ˈ' | 'ˌ')))
                        .is_some_and(|c| VOWELS.contains(c));
                    words[i] = Some(if next_vowel { "ði" } else { "ðə" }.to_string());
                }
            }
        }
        let mut out = String::new();
        for (t, p) in tokens.iter().zip(words) {
            match (t, p) {
                (_, Some(p)) => out.push_str(&p),
                (Token::Punct(c), _) => {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    out.push(*c);
                }
                (Token::Space, _) => out.push(' '),
                _ => {}
            }
        }
        out.chars().filter(|c| self.vocab.contains(c)).collect::<String>().trim().to_string()
    }

    /// Codepoints in the form sherpa-onnx expects for `GenerationConfig::phoneme_codepoints`.
    pub fn codepoints(&self, text: &str) -> Vec<i32> {
        self.phonemes(text).chars().map(|c| c as i32).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex() -> Phonemizer {
        Phonemizer::from_entries(&[
            ("hello", "h ə l ˈ O"),
            ("world", "w ˈ ɜ ɹ l d"),
            ("review", "ɹ ᵻ v j ˈ u"),
            ("stop", "s t ˈ ɑ p"),
            ("love", "l ˈ ʌ v"),
            ("cat", "k ˈ æ t"),
            ("bus", "b ˈ ʌ s"),
            ("carry", "k ˈ æ ɹ i"),
            ("make", "m ˈ A k"),
            ("apple", "ˈ æ p ᵊ l"),
            ("the", "ð i"),
            ("well", "w ˈ ɛ l"),
            ("known", "n ˈ O n"),
        ])
    }

    #[test]
    fn dictionary_words_and_punctuation() {
        assert_eq!(lex().phonemes("Hello, world!"), "həlˈO, wˈɜɹld!");
    }

    #[test]
    fn inflections() {
        let p = lex();
        assert_eq!(p.phonemes("reviewed"), "ɹᵻvjˈud");
        assert_eq!(p.phonemes("stopped"), "stˈɑpt");
        assert_eq!(p.phonemes("loved"), "lˈʌvd");
        assert_eq!(p.phonemes("cats"), "kˈæts");
        assert_eq!(p.phonemes("buses"), "bˈʌsᵻz");
        assert_eq!(p.phonemes("carried"), "kˈæɹid");
        assert_eq!(p.phonemes("making"), "mˈAkɪŋ");
        assert_eq!(p.phonemes("cat's"), "kˈæts");
    }

    #[test]
    fn the_before_vowels_and_consonants() {
        let p = lex();
        assert_eq!(p.phonemes("the cat"), "ðə kˈæt");
        assert_eq!(p.phonemes("the apple"), "ði ˈæpᵊl");
    }

    #[test]
    fn compounds() {
        assert_eq!(lex().phonemes("well-known"), "wˈɛl nˈOn");
    }

    #[test]
    fn espeak_mapping() {
        assert_eq!(espeak_to_kokoro("ɡˌoʊɪŋ hˈoʊm"), "ɡˌOɪŋ hˈOm");
        assert_eq!(espeak_to_kokoro("nˈeɪtʃɚ"), "nˈAʧəɹ");
        assert_eq!(espeak_to_kokoro("dʒˈʌdʒ"), "ʤˈʌʤ");
        assert_eq!(espeak_to_kokoro("bˈɜːd"), "bˈɜɹd");
    }

    #[test]
    fn tokenizer_keeps_contractions_and_decimals_together() {
        let t = tokenize("don't stop — node.js");
        assert_eq!(
            t,
            vec![
                Token::Word("don't".into()),
                Token::Space,
                Token::Word("stop".into()),
                Token::Space,
                Token::Punct('—'),
                Token::Space,
                Token::Word("node.js".into()),
            ]
        );
    }
}
