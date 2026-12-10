//! Spell out numbers, money, times, ordinals, abbreviations and symbols as words,
//! so that the lexicon can pronounce them naturally ("$5.99" → "five dollars and
//! ninety-nine cents", "2026" → "twenty twenty-six").

use regex::{Captures, Regex};
use std::sync::LazyLock;

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen",
    "nineteen",
];
const TENS: [&str; 10] =
    ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const SCALES: [&str; 6] = ["", "thousand", "million", "billion", "trillion", "quadrillion"];

fn below_hundred(n: u64) -> String {
    debug_assert!(n < 100);
    if n < 20 {
        ONES[n as usize].to_string()
    } else if n % 10 == 0 {
        TENS[(n / 10) as usize].to_string()
    } else {
        format!("{}-{}", TENS[(n / 10) as usize], ONES[(n % 10) as usize])
    }
}

fn below_thousand(n: u64) -> String {
    debug_assert!(n < 1000);
    match (n / 100, n % 100) {
        (0, r) => below_hundred(r),
        (h, 0) => format!("{} hundred", ONES[h as usize]),
        (h, r) => format!("{} hundred {}", ONES[h as usize], below_hundred(r)),
    }
}

/// 1234 → "one thousand two hundred thirty-four".
pub fn int_words(mut n: u64) -> String {
    if n == 0 {
        return "zero".into();
    }
    let mut groups = Vec::new();
    let mut scale = 0;
    while n > 0 && scale < SCALES.len() {
        let g = n % 1000;
        if g > 0 {
            let w = below_thousand(g);
            groups.push(if scale == 0 { w } else { format!("{w} {}", SCALES[scale]) });
        }
        n /= 1000;
        scale += 1;
    }
    groups.reverse();
    groups.join(" ")
}

/// Read a four-digit year the way people say it.
fn year_words(n: u64) -> String {
    match n {
        2000..=2009 => int_words(n),
        _ if n % 100 == 0 => format!("{} hundred", below_hundred(n / 100)),
        _ => {
            let (hi, lo) = (n / 100, n % 100);
            if lo < 10 {
                format!("{} oh {}", below_hundred(hi), ONES[lo as usize])
            } else {
                format!("{} {}", below_hundred(hi), below_hundred(lo))
            }
        }
    }
}

fn digits_words(s: &str) -> String {
    s.chars().filter_map(|c| c.to_digit(10)).map(|d| ONES[d as usize]).collect::<Vec<_>>().join(" ")
}

/// "twenty-one" → "twenty-first".
fn ordinalize(words: &str) -> String {
    let (head, last, sep) = match words.rfind([' ', '-']) {
        Some(i) => (&words[..i], &words[i + 1..], &words[i..i + 1]),
        None => ("", words, ""),
    };
    let last = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        w if w.ends_with('y') => format!("{}ieth", &w[..w.len() - 1]),
        w => format!("{w}th"),
    };
    format!("{head}{sep}{last}")
}

/// A number as written ("1,234", "3.14", "0042") in words.
fn number_words(int_part: &str, frac: Option<&str>, allow_year: bool) -> String {
    let digits: String = int_part.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut out = if digits.len() > 1 && digits.starts_with('0') || digits.len() > 18 {
        digits_words(&digits)
    } else {
        let n: u64 = digits.parse().unwrap_or(0);
        if allow_year && digits.len() == 4 && !int_part.contains(',') && (1100..=2099).contains(&n) {
            year_words(n)
        } else {
            int_words(n)
        }
    };
    if let Some(f) = frac {
        out.push_str(" point ");
        out.push_str(&digits_words(f));
    }
    out
}

static ABBREV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(Mr|Mrs|Ms|Dr|Prof|Jr|Sr|vs|etc|e\.g|i\.e|approx|Jan|Feb|Mar|Apr|Jun|Jul|Aug|Sept?|Oct|Nov|Dec)\.(\s+\d)?").unwrap()
});
static NUMBER_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:No|no|#)\.?\s?(\d)").unwrap());
static CURRENCY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([$£€¥])\s?(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?(?:\s?(thousand|million|billion|trillion|[kKmMbB])\b)?").unwrap()
});
static PERCENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d)\s?%").unwrap());
static TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([01]?\d|2[0-3]):([0-5]\d)(?::[0-5]\d)?(?:\s?(?:([AaPp])\.[Mm]\.|([AaPp])[Mm]\b))?").unwrap()
});
static AMPM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{1,2})\s?(?:([AaPp])\.[Mm]\.|([AaPp])[Mm]\b)").unwrap());
static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d+)(st|nd|rd|th)\b").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^|[\s(\[])?(-)?(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?").unwrap()
});
static DEGREES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"°\s?([CF])\b|°").unwrap());
static SLASH_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\p{L})/(\p{L})").unwrap());

fn currency_names(sym: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match sym {
        "£" => ("pound", "pounds", "penny", "pence"),
        "€" => ("euro", "euros", "cent", "cents"),
        "¥" => ("yen", "yen", "sen", "sen"),
        _ => ("dollar", "dollars", "cent", "cents"),
    }
}

fn currency(c: &Captures) -> String {
    let (one, many, sub_one, sub_many) = currency_names(&c[1]);
    let int_part = &c[2];
    let frac = c.get(3).map(|m| m.as_str());
    if let Some(scale) = c.get(4) {
        let scale = match scale.as_str() {
            "k" | "K" => "thousand",
            "m" | "M" => "million",
            "b" | "B" => "billion",
            s => s,
        };
        return format!("{} {scale} {many}", number_words(int_part, frac, false));
    }
    let whole: u64 = int_part.replace(',', "").parse().unwrap_or(0);
    let cents: u64 = match frac {
        Some(f) if f.len() <= 2 => format!("{f:0<2}").parse().unwrap_or(0),
        Some(f) => return format!("{} {many}", number_words(int_part, Some(f), false)),
        None => 0,
    };
    let whole_words = format!("{} {}", int_words(whole), if whole == 1 { one } else { many });
    match (whole, cents) {
        (_, 0) => whole_words,
        (0, c) => format!("{} {}", int_words(c), if c == 1 { sub_one } else { sub_many }),
        (_, c) => format!("{whole_words} and {} {}", int_words(c), if c == 1 { sub_one } else { sub_many }),
    }
}

fn time(c: &Captures) -> String {
    let h: u64 = c[1].parse().unwrap_or(0);
    let m: u64 = c[2].parse().unwrap_or(0);
    let ampm = c.get(3).or(c.get(4)).map(|x| if x.as_str().eq_ignore_ascii_case("a") { " a m" } else { " p m" });
    let hour = int_words(h);
    let mins = match m {
        0 if ampm.is_some() => String::new(),
        0 => " o'clock".into(),
        1..=9 => format!(" oh {}", ONES[m as usize]),
        _ => format!(" {}", below_hundred(m)),
    };
    format!("{hour}{mins}{}", ampm.unwrap_or(""))
}

pub fn normalize(text: &str) -> String {
    let s = ABBREV.replace_all(text, |c: &Captures| {
        let word = match &c[1] {
            "Mr" => "Mister",
            "Mrs" => "Missus",
            "Ms" => "Miz",
            "Dr" => "Doctor",
            "Prof" => "Professor",
            "Jr" => "Junior",
            "Sr" => "Senior",
            "vs" => "versus",
            "etc" => "et cetera",
            "e.g" => "for example",
            "i.e" => "that is",
            "approx" => "approximately",
            "Jan" => "January",
            "Feb" => "February",
            "Mar" => "March",
            "Apr" => "April",
            "Jun" => "June",
            "Jul" => "July",
            "Aug" => "August",
            "Sep" | "Sept" => "September",
            "Oct" => "October",
            "Nov" => "November",
            "Dec" => "December",
            other => other,
        };
        // "etc." at the end of a sentence keeps its period.
        let tail = c.get(2).map_or("", |m| m.as_str());
        if word == "et cetera" && tail.is_empty() { "et cetera.".to_string() } else { format!("{word}{tail}") }
    });
    let s = NUMBER_NO.replace_all(&s, "number $1");
    let s = CURRENCY.replace_all(&s, currency);
    let s = PERCENT.replace_all(&s, "$1 percent");
    let s = TIME.replace_all(&s, time);
    let s = AMPM.replace_all(&s, |c: &Captures| {
        let ap = c.get(2).or(c.get(3)).map_or("p", |m| m.as_str());
        let ap = if ap.eq_ignore_ascii_case("a") { "a m" } else { "p m" };
        format!("{} {ap}", int_words(c[1].parse().unwrap_or(0)))
    });
    // "…at 5 p.m." ending the text: the abbreviation's period also ended the sentence.
    let s = if text.trim_end().ends_with("m.") && !s.trim_end().ends_with(['.', '!', '?']) {
        format!("{}.", s.trim_end())
    } else {
        s.into_owned()
    };
    let s = ORDINAL.replace_all(&s, |c: &Captures| {
        ordinalize(&int_words(c[1].parse().unwrap_or(0)))
    });
    let s = NUMBER.replace_all(&s, |c: &Captures| {
        let lead = c.get(1).map_or("", |m| m.as_str());
        let minus = c.get(2).is_some();
        // A leading "-" only means minus at the start of a word ("-5", not "1-5").
        let at_word_start = c.get(1).is_some() || c.get(0).unwrap().start() == 0;
        let words = number_words(&c[3], c.get(4).map(|m| m.as_str()), true);
        match (minus, at_word_start) {
            (true, true) => format!("{lead}minus {words}"),
            (true, false) => format!("{lead} {words}"),
            _ => format!("{lead}{words}"),
        }
    });
    let s = DEGREES.replace_all(&s, |c: &Captures| match c.get(1).map(|m| m.as_str()) {
        Some("C") => " degrees Celsius",
        Some("F") => " degrees Fahrenheit",
        _ => " degrees",
    });
    let s = SLASH_WORDS.replace_all(&s, "$1 or $2");
    s.replace(" & ", " and ")
        .replace('&', " and ")
        .replace(" + ", " plus ")
        .replace(" = ", " equals ")
        .replace('@', " at ")
        .replace('×', " times ")
        .replace('~', " about ")
        .replace('/', " slash ")
        .replace("...", "…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers() {
        assert_eq!(int_words(0), "zero");
        assert_eq!(int_words(42), "forty-two");
        assert_eq!(int_words(1234), "one thousand two hundred thirty-four");
        assert_eq!(int_words(3_000_005), "three million five");
    }

    #[test]
    fn years_and_quantities() {
        assert_eq!(normalize("In 2026 and 1984 and 2005 and 1900."), "In twenty twenty-six and nineteen eighty-four and two thousand five and nineteen hundred.");
        assert_eq!(normalize("1,234 people"), "one thousand two hundred thirty-four people");
        assert_eq!(normalize("pi is 3.14"), "pi is three point one four");
        assert_eq!(normalize("It was -5 outside"), "It was minus five outside");
    }

    #[test]
    fn money() {
        assert_eq!(normalize("$5.99"), "five dollars and ninety-nine cents");
        assert_eq!(normalize("$1"), "one dollar");
        assert_eq!(normalize("$0.50"), "fifty cents");
        assert_eq!(normalize("$3.5 million"), "three point five million dollars");
        assert_eq!(normalize("£20"), "twenty pounds");
    }

    #[test]
    fn dates_times_ordinals() {
        assert_eq!(normalize("Dec. 10th, 2026"), "December tenth, twenty twenty-six");
        assert_eq!(normalize("the 21st and 3rd"), "the twenty-first and third");
        assert_eq!(normalize("at 10:30 am"), "at ten thirty a m");
        assert_eq!(normalize("at 9:05"), "at nine oh five");
        assert_eq!(normalize("at 5pm"), "at five p m");
        assert_eq!(normalize("at 3:30 pm."), "at three thirty p m.");
        assert_eq!(normalize("at 5 p.m. today"), "at five p m today");
        assert_eq!(normalize("Meet at 5 p.m."), "Meet at five p m.");
    }

    #[test]
    fn symbols_and_abbreviations() {
        assert_eq!(normalize("Dr. Who & Mr. Smith"), "Doctor Who and Mister Smith");
        assert_eq!(normalize("50% off"), "fifty percent off");
        assert_eq!(normalize("he/she"), "he or she");
        assert_eq!(normalize("No. 5"), "number five");
        assert_eq!(normalize("72°F"), "seventy-two degrees Fahrenheit");
    }
}
