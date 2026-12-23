//! English and Indonesian, with one typo per word. Parsing only.
use super::{Cmd, Kind, Source};
use crate::cmd_tools::Place;
use crate::cmd_tools::write::name_and_place;
use crate::speech::{clean, number};

const VOCAB: &[&str] = &[
    "presentation",
    "presentasi",
    "powerpoint",
    "slides",
    "spreadsheet",
    "budget",
    "anggaran",
    "letter",
    "essay",
    "summarize",
    "summarise",
    "ringkas",
    "ringkasan",
    "rangkum",
    "translate",
    "terjemahkan",
    "document",
    "dokumen",
    "write",
];
const ENGLISH: &[&str] = &["write", "compose", "make", "create", "draft", "generate"];
const INDONESIAN: &[&str] = &[
    "tulis", "tuliskan", "tulislah", "buat", "buatkan", "bikin", "bikinkan", "susun", "karang",
];
const SLIDES: &[&str] = &[
    "presentation",
    "presentations",
    "presentasi",
    "powerpoint",
    "pptx",
    "slides",
    "slide",
];
const SHEETS: &[&str] = &[
    "spreadsheet",
    "budget",
    "anggaran",
    "table",
    "tabel",
    "excel",
    "xlsx",
];
const LETTERS: &[&str] = &["letter", "essay", "surat", "esai"];
const ABOUT: &[&str] = &[
    "about", "tentang", "mengenai", "soal", "for", "untuk", "of", "on",
];
const JOINS: &[&str] = &[
    "and", "then", "lalu", "terus", "kemudian", "dan", "is", "it",
];
const FORMATS: &[&str] = &[
    "as",
    "a",
    "an",
    "the",
    "in",
    "it",
    "that",
    "this",
    "to",
    "word",
    "docx",
    "pdf",
    "excel",
    "xlsx",
    "powerpoint",
    "pptx",
    "document",
    "dokumen",
    "file",
    "format",
    "sebagai",
    "ke",
];

fn norm(word: &str) -> String {
    let w = word
        .trim_matches([',', ';', '.', '!', '?', ':', '"', '\''])
        .to_lowercase();
    if VOCAB.contains(&w.as_str()) {
        return w;
    }
    VOCAB
        .iter()
        .find(|v| glint_win::near(&w, v))
        .map_or(w, |v| v.to_string())
}

fn is(word: &str, list: &[&str]) -> bool {
    list.contains(&word)
}

/// A usable file name from free text.
fn name_from(text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*.,;!".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let joined = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = joined.chars().take(60).collect();
    match short.trim() {
        "" => "Glint document".into(),
        s => s.into(),
    }
}

/// The words after "save": name and folder, without the format words.
fn target(tail: &[&str]) -> Option<(Option<String>, Place)> {
    let skip = tail
        .iter()
        .position(|w| !is(&norm(w), FORMATS))
        .unwrap_or(tail.len());
    let (name, place) = name_and_place(&tail[skip..])?;
    let name = name.map(|n| match n.rsplit_once('.') {
        Some((stem, e)) if is(&e.to_lowercase(), &["docx", "pptx", "xlsx", "pdf"]) => {
            stem.to_string()
        }
        _ => n,
    });
    Some((name.filter(|n| !is(&norm(n), FORMATS)), place))
}

pub fn parse(input: &str) -> Option<Cmd> {
    let text = clean(input);
    let orig: Vec<&str> = text.split_whitespace().collect();
    let w: Vec<String> = orig.iter().map(|w| norm(w)).collect();
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let first = *w.first()?;
    match first {
        "summarize" | "summarise" | "summarized" | "ringkas" | "ringkaskan" | "ringkasan"
        | "rangkum" | "rangkumkan" => summary(&orig, &w),
        "translate" | "terjemahkan" => translate(&orig, &w),
        "save" | "simpan" | "convert" | "export" => save_pdf(&orig, &w),
        v if is(v, ENGLISH) => create(&orig, &w, "English"),
        v if is(v, INDONESIAN) => create(&orig, &w, "Indonesian"),
        _ => None,
    }
}

fn create(orig: &[&str], w: &[&str], language: &'static str) -> Option<Cmd> {
    // text files and other apps keep their own commands
    if w.iter().any(|x| {
        is(
            x,
            &[
                "notepad", "txt", "gmail", "whatsapp", "outlook", "docs", "folder",
            ],
        )
    }) {
        return None;
    }
    let save = w.iter().rposition(|x| is(x, &["save", "simpan"]));
    let (mut end, saved) = match save {
        Some(at) => (at, Some(target(&orig[at + 1..])?)),
        None => (w.len(), None),
    };
    while end > 1 && is(w[end - 1], JOINS) {
        end -= 1;
    }
    // "... as a word document" is the format, not the topic
    if let Some(at) = (2..end).rev().find(|&i| {
        is(w[i], &["as", "in", "sebagai", "dalam", "jadi"])
            && i + 1 < end
            && w[i + 1..end].iter().all(|x| is(x, FORMATS))
    }) {
        end = at;
    }
    let spec_end = w[1..end]
        .iter()
        .position(|x| is(x, ABOUT))
        .map_or(end, |i| i + 1);
    let spec = &w[1..spec_end];
    let tail = &w[end..];
    let said = |list: &[&str]| spec.iter().chain(tail).any(|x| is(x, list));
    let pdf = said(&["pdf"]);
    let word = said(&["docx"])
        || w.windows(2).any(|p| {
            is(p[0], &["word"]) && is(p[1], &["document", "file", "doc"])
                || is(p[0], &["in", "as", "dokumen", "file"]) && p[1] == "word"
        });
    let slides = spec.iter().any(|x| {
        let x = x.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-');
        is(x, SLIDES)
    });
    let sheet = spec.iter().any(|x| is(x, SHEETS)) || said(&["excel", "xlsx", "spreadsheet"]);
    let about = spec_end < end;
    let letter = spec.iter().any(|x| is(x, LETTERS));
    let kind = if slides && (about || saved.is_some()) {
        Kind::Slides(slide_count(&w[1..end]))
    } else if sheet && (about || saved.is_some() || said(&["excel", "xlsx", "spreadsheet"])) {
        Kind::Sheet
    } else if (word || pdf) && (about || letter) || letter && saved.is_some() {
        Kind::Text
    } else {
        return None;
    };
    let request = orig[1..end].join(" ");
    let topic = if about {
        orig[spec_end + 1..end].join(" ")
    } else {
        request.clone()
    };
    let (name, place) = saved.unwrap_or((None, Place::Desktop));
    Some(Cmd::Create {
        kind,
        request: format!("Write {request}"),
        language,
        name: name.unwrap_or_else(|| name_from(&topic)),
        place,
        pdf,
    })
}

/// "5 slides", "5-slide" or "five slide". Five when not said; 20 at most.
fn slide_count(w: &[&str]) -> usize {
    let mut n = None;
    for (i, x) in w.iter().enumerate() {
        if let Some((d, rest)) = x.split_once('-')
            && is(rest, SLIDES)
        {
            n = d.parse().ok();
        } else if is(x, &["slide", "slides", "halaman"]) {
            n = (1..=i.min(3))
                .rev()
                .find_map(|k| number(&w[i - k..i]))
                .or_else(|| {
                    w.get(i + 1)
                        .filter(|_| i > 0 && w[i - 1] == "jumlah")
                        .and_then(|x| x.parse().ok())
                });
        }
        if n.is_some() {
            break;
        }
    }
    n.map_or(5, |n: u64| n.clamp(1, 20) as usize)
}

fn save_pdf(orig: &[&str], w: &[&str]) -> Option<Cmd> {
    let at = (1..w.len()).find(|&i| w[i] == "pdf")?;
    // "pdf" must follow "as", "to", "into", "sebagai", "ke", with "a" between at most
    let mut join = at - 1;
    if join > 0 && is(w[join], &["a", "new", "file"]) {
        join -= 1;
    }
    if !is(
        w[join],
        &["as", "to", "into", "sebagai", "ke", "jadi", "menjadi"],
    ) {
        return None;
    }
    let mut what = orig[1..join].join(" ");
    let mut literal = String::new();
    if let Some((head, rest)) = what.split_once(['"', '“']) {
        literal = rest.trim_end_matches(['"', '”']).trim().to_string();
        what = head.to_string();
    }
    let what: Vec<String> = what
        .split_whitespace()
        .map(norm)
        .filter(|x| !is(x, &["the", "my", "text", "teks", "tulisan", "a"]))
        .collect();
    let source = match what.join(" ").as_str() {
        _ if !literal.is_empty() => None,
        "" | "it" | "that" | "itu" | "teksnya" | "answer" => Some(Source::Draft),
        "selection" | "selected" | "this" | "ini" | "pilihan" | "this selection" => {
            Some(Source::Selection)
        }
        _ => return None,
    };
    let (name, place) = target(&orig[at + 1..])?;
    Some(Cmd::SavePdf {
        source,
        literal,
        name: name.unwrap_or_else(|| "Glint document".into()),
        place,
    })
}

/// The file words of a command, without the words around the name.
fn file_of(orig: &[&str]) -> String {
    const AROUND: &[&str] = &[
        "the",
        "my",
        "a",
        "this",
        "that",
        "file",
        "document",
        "dokumen",
        "berkas",
        "pdf",
        "docx",
        "called",
        "named",
        "bernama",
        "latest",
        "last",
        "newest",
        "terakhir",
        "terbaru",
        "from",
        "in",
        "di",
        "dari",
        "downloads",
        "download",
        "unduhan",
        "folder",
        "ini",
        "itu",
        "isi",
    ];
    let mut s = orig;
    while s.first().is_some_and(|x| is(&norm(x), AROUND)) {
        s = &s[1..];
    }
    while s.last().is_some_and(|x| is(&norm(x), AROUND)) {
        s = &s[..s.len() - 1];
    }
    s.join(" ")
        .trim_matches(['"', '\'', '“', '”', '?', '!'])
        .to_string()
}

fn summary(orig: &[&str], w: &[&str]) -> Option<Cmd> {
    let save = w.iter().position(|x| is(x, &["save", "simpan"]));
    let mut end = save.unwrap_or(w.len());
    while end > 1 && is(w[end - 1], &["and", "then", "lalu", "terus", "dan"]) {
        end -= 1;
    }
    let rest = &w[1..end];
    let pdf = rest.iter().any(|x| *x == "pdf" || x.ends_with(".pdf"));
    if pdf {
        // "summarize the pdf and make notes"
        let end = (1..end)
            .find(|&i| is(w[i], &["and", "then", "lalu", "terus", "into", "ke"]))
            .filter(|&i| {
                w[i..end]
                    .iter()
                    .any(|x| is(x, &["notes", "note", "catatan", "make", "buat"]))
            })
            .unwrap_or(end);
        return Some(Cmd::SummarizePdf {
            file: file_of(&orig[1..end]),
        });
    }
    const PAGE: &[&str] = &[
        "page", "webpage", "window", "article", "halaman", "jendela", "artikel", "reading", "baca",
        "screen", "layar",
    ];
    const SMALL: &[&str] = &[
        "this", "that", "the", "what", "im", "i'm", "i", "am", "current", "web", "for", "me",
        "ini", "yang", "sedang", "saya", "aku", "lagi", "dong", "please",
    ];
    let page = rest.iter().all(|x| is(x, PAGE) || is(x, SMALL))
        && rest.iter().any(|x| is(x, PAGE) || is(x, &["this", "ini"]));
    page.then_some(Cmd::SummarizePage {
        save: save.is_some(),
    })
}

fn language(word: &str) -> Option<String> {
    let w = word.trim_matches(['.', '!', '?', ',', '"']).to_lowercase();
    let known = match w.as_str() {
        "inggris" | "english" => "English",
        "indonesia" | "indonesian" => "Indonesian",
        "jepang" | "japanese" => "Japanese",
        "mandarin" | "chinese" | "cina" => "Chinese",
        "korea" | "korean" => "Korean",
        "arab" | "arabic" => "Arabic",
        "jerman" | "german" => "German",
        "prancis" | "french" => "French",
        "spanyol" | "spanish" => "Spanish",
        "jawa" | "javanese" => "Javanese",
        "sunda" | "sundanese" => "Sundanese",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.into());
    }
    let mut c = w.chars();
    let first = c.next()?;
    w.chars()
        .all(char::is_alphabetic)
        .then(|| first.to_uppercase().chain(c).collect())
}

fn translate(orig: &[&str], w: &[&str]) -> Option<Cmd> {
    let at = (1..w.len())
        .rev()
        .find(|&i| is(w[i], &["to", "into", "ke"]))?;
    let mut tail = &orig[at + 1..];
    if tail
        .first()
        .is_some_and(|x| x.eq_ignore_ascii_case("bahasa"))
    {
        tail = &tail[1..];
    }
    let [lang] = tail else { return None };
    let target = &w[1..at];
    // the selection and the page have their own commands
    if target
        .iter()
        .any(|x| is(x, &["selection", "pilihan", "page", "halaman"]))
    {
        return None;
    }
    let is_file = target.iter().any(|x| {
        is(x, &["file", "document", "dokumen", "berkas", "pdf", "docx"])
            || [".docx", ".txt", ".md", ".pdf"]
                .iter()
                .any(|e| x.ends_with(e))
    });
    is_file.then_some(Cmd::Translate {
        file: file_of(&orig[1..at]),
        language: language(lang)?,
    })
}
