//! Typed and spoken noise: chatty openings, verb typos, number words and sums.

/// Words that open a chatty sentence and say nothing.
const FILLER: &[&str] = &[
    "ok", "okay", "oke", "okey", "now", "so", "alright", "um", "uh", "umm", "hmm", "hey", "and",
    "then", "just", "please", "pls", "plz", "dong", "tolong", "coba", "bisa", "bisakah",
    "sekarang", "nah", "yuk", "terus",
];
const OPENINGS: &[&str] = &[
    "glint ",
    "can you ",
    "could you ",
    "would you ",
    "bisakah kamu ",
    "bisa kamu ",
    "i want you to ",
    "i need you to ",
    "go ahead and ",
    "aku mau ",
    "saya mau ",
];

/// Only listed misspellings: a fuzzy match would read "oven" or "buku" as a verb.
const VERBS: &[(&str, &[&str])] = &[
    (
        "open",
        &[
            "opne", "oepn", "opn", "ope", "opem", "ipen", "opeb", "poen", "launch",
        ],
    ),
    ("buka", &["buak", "bkua", "bka", "bukain", "bukakan"]),
    ("click", &["clik", "clcik", "clikc", "clck", "cilck"]),
    ("klik", &["kilk", "klk", "klick"]),
    ("scroll", &["scrol", "srcoll", "scrll", "sroll", "scoll"]),
    ("type", &["tpye", "tyep", "typr", "tipe"]),
    ("ketik", &["ketk", "keitk", "ktik"]),
    ("search", &["serach", "seach", "saerch"]),
];

/// The input without chatty openings, in its own case.
pub(crate) fn unpolite(input: &str) -> &str {
    let mut s = input.trim();
    loop {
        if let Some(p) = OPENINGS.iter().find(|p| {
            s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)) && s.len() > p.len()
        }) {
            s = s[p.len()..].trim_start();
            continue;
        }
        let Some((first, rest)) = s.split_once(char::is_whitespace) else {
            return s;
        };
        let first = first.trim_end_matches([',', '.', '!']).to_ascii_lowercase();
        if !FILLER.contains(&first.as_str()) && first != "glint" {
            return s;
        }
        s = rest.trim_start();
    }
}

/// `unpolite`, with a misspelt first verb put right.
pub(crate) fn clean(input: &str) -> String {
    let s = unpolite(input);
    let Some((first, rest)) = s.split_once(' ') else {
        return s.to_string();
    };
    let word = first.trim_end_matches([',', '.']).to_ascii_lowercase();
    match VERBS.iter().find(|v| v.1.contains(&word.as_str())) {
        Some(v) => format!("{} {}", v.0, rest.trim_start()),
        None => s.to_string(),
    }
}

/// "twenty one", "dua puluh satu" or "21".
pub(crate) fn number(words: &[&str]) -> Option<u64> {
    const EN: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const ID: [&str; 12] = [
        "nol", "satu", "dua", "tiga", "empat", "lima", "enam", "tujuh", "delapan", "sembilan",
        "sepuluh", "sebelas",
    ];
    const TENS: [&str; 8] = [
        "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if let [one] = words
        && let Ok(n) = one.parse()
    {
        return Some(n);
    }
    let (mut total, mut part, mut unit) = (0u64, 0u64, 0u64);
    for &w in words {
        let small = EN.iter().position(|x| *x == w);
        if let Some(n) = small.or_else(|| ID.iter().position(|x| *x == w)) {
            unit += n as u64;
        } else if let Some(n) = TENS.iter().position(|x| *x == w) {
            unit += (n as u64 + 2) * 10;
        } else {
            match w {
                "belas" => unit += 10,
                "puluh" => (part, unit) = (part + unit * 10, 0),
                "hundred" | "ratus" => (part, unit) = (part + unit.max(1) * 100, 0),
                "seratus" => part += 100,
                "thousand" | "ribu" => {
                    total += (part + unit).max(1) * 1000;
                    (part, unit) = (0, 0);
                }
                "seribu" => total += 1000,
                _ => return None,
            }
        }
        if unit > 999 || total > 1_000_000_000 {
            return None;
        }
    }
    (!words.is_empty()).then_some(total + part + unit)
}

/// A sum worked out here, without a model.
#[derive(Debug, PartialEq)]
pub(crate) struct Sum {
    /// What a calculator in Standard mode can take: the plain expression when it gives the right
    /// value there, else the result.
    pub keys: String,
    pub result: String,
}

/// Longest first. Standard mode has no key for the word ones.
const PHRASES: &[(&str, &str)] = &[
    ("akar pangkat tiga dari", " cbrt "),
    ("akar pangkat tiga", " cbrt "),
    ("akar kuadrat dari", " sqrt "),
    ("akar kuadrat", " sqrt "),
    ("akar dari", " sqrt "),
    ("akar", " sqrt "),
    ("the cube root of", " cbrt "),
    ("cube root of", " cbrt "),
    ("cube root", " cbrt "),
    ("the square root of", " sqrt "),
    ("square root of", " sqrt "),
    ("square root", " sqrt "),
    ("the square of", " sq "),
    ("square of", " sq "),
    ("the cube of", " cu "),
    ("cube of", " cu "),
    ("to the power of", " ^ "),
    ("raised to", " ^ "),
    ("dipangkatkan", " ^ "),
    ("pangkat", " ^ "),
    ("squared", " ^ 2 "),
    ("kuadrat", " ^ 2 "),
    ("cubed", " ^ 3 "),
    ("percent of", " % "),
    ("persen dari", " % "),
    ("% of", " % "),
    ("sama dengan", " = "),
    ("multiplied by", " * "),
    ("divided by", " / "),
];

#[derive(Clone, Copy, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
    /// sqrt "r", cube root "c", square "s", cube "u".
    Fun(char),
}

fn tokens(text: &str) -> Option<Vec<Tok>> {
    let mut s = text.to_lowercase();
    // "1,000" is a thousand, "3,5" is three and a half
    let c: Vec<char> = s.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    s = (0..c.len())
        .filter_map(|i| {
            if c[i] != ',' || i == 0 || !digit(i - 1) || !digit(i + 1) {
                return Some(c[i]);
            }
            let thousands = digit(i + 2) && digit(i + 3) && !digit(i + 4);
            (!thousands).then_some('.')
        })
        .collect();
    for (from, to) in PHRASES {
        s = s.replace(from, to);
    }
    for op in ['+', '-', '*', '/', '^', '%', '=', '×', '÷', '√', '∛'] {
        s = s.replace(op, &format!(" {op} "));
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    let (mut out, mut run): (Vec<Tok>, Vec<&str>) = (Vec::new(), Vec::new());
    let flush = |run: &mut Vec<&str>, out: &mut Vec<Tok>| -> Option<()> {
        if run.is_empty() {
            return Some(());
        }
        let n = match run.as_slice() {
            [d] if d.chars().all(|c| c.is_ascii_digit() || c == '.') => d.parse().ok()?,
            [a @ .., "point" | "koma", d] if d.chars().all(|c| c.is_ascii_digit()) => {
                format!("{}.{d}", number(a)?).parse().ok()?
            }
            w => number(w)? as f64,
        };
        out.push(Tok::Num(n));
        run.clear();
        Some(())
    };
    for (i, &w) in words.iter().enumerate() {
        let tok = match w {
            "+" | "plus" | "tambah" | "ditambah" => Tok::Op('+'),
            "-" | "minus" | "kurang" | "dikurangi" => Tok::Op('-'),
            "*" | "×" | "x" | "times" | "kali" | "dikali" => Tok::Op('*'),
            "/" | "÷" | "over" | "bagi" | "dibagi" => Tok::Op('/'),
            "^" => Tok::Op('^'),
            "%" => Tok::Op('%'),
            "sqrt" | "√" => Tok::Fun('r'),
            "cbrt" | "∛" => Tok::Fun('c'),
            "sq" => Tok::Fun('s'),
            "cu" => Tok::Fun('u'),
            "=" | "equals" | "equal" if i + 1 == words.len() => break,
            _ => {
                run.push(w);
                continue;
            }
        };
        flush(&mut run, &mut out)?;
        out.push(tok);
    }
    flush(&mut run, &mut out)?;
    Some(out)
}

/// Sums of products of powers. `at` moves over the tokens.
fn expr(t: &[Tok], at: &mut usize, level: u8) -> Option<f64> {
    if level == 2 {
        let mut v = unary(t, at)?;
        if t.get(*at) == Some(&Tok::Op('^')) {
            *at += 1;
            v = v.powf(unary(t, at)?);
        }
        return Some(v);
    }
    let ops: &[char] = [&['+', '-'][..], &['*', '/', '%'][..]][usize::from(level)];
    let mut v = expr(t, at, level + 1)?;
    while let Some(&Tok::Op(op)) = t.get(*at)
        && ops.contains(&op)
    {
        *at += 1;
        let r = expr(t, at, level + 1)?;
        v = match op {
            '+' => v + r,
            '-' => v - r,
            '*' => v * r,
            '/' => v / r,
            _ => v / 100.0 * r,
        };
    }
    Some(v)
}

fn unary(t: &[Tok], at: &mut usize) -> Option<f64> {
    let tok = *t.get(*at)?;
    *at += 1;
    Some(match tok {
        Tok::Num(n) => n,
        Tok::Fun(f) => {
            let v = unary(t, at)?;
            match f {
                'r' => v.sqrt(),
                'c' => v.cbrt(),
                's' => v * v,
                _ => v * v * v,
            }
        }
        Tok::Op(_) => return None,
    })
}

/// Up to 15 significant digits, without trailing zeros.
fn show(v: f64) -> Option<String> {
    if !v.is_finite() || v.abs() >= 1e15 || (v != 0.0 && v.abs() < 1e-9) {
        return None;
    }
    let whole = if v.abs() < 1.0 {
        0
    } else {
        v.abs().log10() as usize + 1
    };
    let s = format!("{v:.*}", 15 - whole.min(15));
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    };
    Some(if s == "-0" { "0".into() } else { s.into() })
}

/// "cube root of 765", "12 times 8", "10 persen dari 200". None when it is not only a sum.
pub(crate) fn math(text: &str) -> Option<Sum> {
    let t = tokens(text.trim().trim_end_matches(['.', '!', '?']))?;
    let mut at = 0;
    let v = expr(&t, &mut at, 0)?;
    if at != t.len() || !t.iter().any(|t| !matches!(t, Tok::Num(_))) {
        return None;
    }
    let result = show(v)?;
    // Standard mode works left to right and has no key for powers, roots or percent of.
    let level = |op: char| match op {
        '+' | '-' => Some(1),
        '*' | '/' => Some(2),
        _ => None,
    };
    let mut levels = t.iter().filter_map(|t| match t {
        Tok::Num(_) => None,
        Tok::Op(o) => Some(level(*o)),
        Tok::Fun(_) => Some(None),
    });
    let first = levels.next()?;
    let plain = first.is_some() && levels.all(|l| l == first);
    let keys = if plain {
        let mut k = String::new();
        for tok in &t {
            match tok {
                Tok::Num(n) => k.push_str(&show(*n)?),
                Tok::Op(o) => k.push(*o),
                Tok::Fun(_) => {}
            }
        }
        k + "="
    } else if v < 0.0 {
        format!("0{result}=")
    } else {
        result.clone()
    };
    Some(Sum { keys, result })
}

/// Words that ask for a sum.
const ASKS: &[&str] = &[
    "what is ",
    "what's ",
    "whats ",
    "how much is ",
    "find ",
    "calculate ",
    "compute ",
    "work out ",
    "hitung ",
    "hitungkan ",
    "berapa ",
    "tentukan ",
    "hasil dari ",
    "the ",
];

/// A whole request that is a sum: "what is the cube root of 765".
pub(crate) fn question(text: &str) -> Option<Sum> {
    let low = clean(text).to_lowercase();
    let mut s = low.trim().trim_end_matches(['.', '!', '?', ' ']);
    for tail in [
        " in calculator",
        " in the calculator",
        " on the calculator",
        " di kalkulator",
        " please",
        " berapa",
        " dong",
        " ya",
    ] {
        s = s.strip_suffix(tail).unwrap_or(s);
    }
    while let Some(rest) = ASKS.iter().find_map(|p| s.strip_prefix(p)) {
        s = rest;
    }
    math(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openings_verbs_and_sums() {
        assert_eq!(clean("Ok now, can you opne Chrome"), "open Chrome");
        assert_eq!(clean("tolong buak paint"), "buka paint");
        assert_eq!(clean("oven the bread"), "oven the bread");
        assert_eq!(clean("now"), "now");
        for (text, keys) in [
            ("12 times 8", "12*8="),
            ("12*8", "12*8="),
            ("twelve plus thirty one equals", "12+31="),
            ("dua puluh satu kali tiga", "21*3="),
            ("seratus dibagi lima sama dengan", "100/5="),
            ("3 point 5 minus 1", "3.5-1="),
        ] {
            assert_eq!(math(text).unwrap().keys, keys, "{text}");
        }
        for no in [
            "hello",
            "12",
            "times 8",
            "12 times",
            "call me at 8",
            "1 / 0",
        ] {
            assert_eq!(math(no), None, "{no}");
        }
    }

    #[test]
    fn roots_powers_and_percent() {
        for (text, result) in [
            ("find the cube root of 765", "9.14577427"),
            ("akar pangkat tiga dari 27", "3"),
            ("what is the square root of 144?", "12"),
            ("akar 2", "1.41421356"),
            ("12 squared", "144"),
            ("cube of 4", "64"),
            ("2 to the power of 10", "1024"),
            ("2 pangkat 3", "8"),
            ("15 percent of 200", "30"),
            ("10 persen dari 50", "5"),
            ("2 plus 3 times 4", "14"),
            ("12 dikali 8", "96"),
            ("100 dibagi 8", "12.5"),
            ("1,000 plus 3,5", "1003.5"),
            ("0.1 + 0.2", "0.3"),
        ] {
            let got = question(text).unwrap_or_else(|| panic!("{text}")).result;
            assert!(got.starts_with(result), "{text}: {got}");
        }
        // left to right would give 20, so the result is typed
        assert_eq!(math("2 plus 3 times 4").unwrap().keys, "14");
        assert_eq!(question("open chrome"), None);
        assert_eq!(question("type 2+2"), None);
    }
}
