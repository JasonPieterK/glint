//! "make a new notepad, write a paragraph about X, then save it as Y on desktop".
//! Parsing only. The model writes the text; Glint writes and opens the file.
use super::{Place, Tool, trim_quotes, words};

const OPENERS: &[&str] = &[
    "make a new notepad",
    "make new notepad",
    "make a notepad",
    "create a new notepad",
    "create a notepad",
    "open a new notepad",
    "open new notepad",
    "open notepad",
    "new notepad",
    "in a new notepad",
    "in notepad",
    "buat notepad baru",
    "bikin notepad baru",
    "buka notepad baru",
    "buka notepad",
    "di notepad baru",
    "di notepad",
];
const ENGLISH: &[&str] = &["write", "compose"];
const INDONESIAN: &[&str] = &[
    "tulis", "tuliskan", "tulislah", "buatkan", "buat", "bikin", "bikinkan", "karang",
];
const KINDS: &[&str] = &[
    "paragraph",
    "paragraphs",
    "essay",
    "poem",
    "story",
    "letter",
    "email",
    "summary",
    "sentence",
    "sentences",
    "article",
    "text",
    "paragraf",
    "puisi",
    "cerita",
    "surat",
    "esai",
    "ringkasan",
    "kalimat",
    "artikel",
    "teks",
];
const ABOUT: &[&str] = &["about", "on", "of", "tentang", "mengenai", "soal"];
const JOINS: &[&str] = &["and", "then", "lalu", "terus", "kemudian", "dan"];
const PLACES: &[(&str, Place)] = &[
    ("desktop", Place::Desktop),
    ("documents", Place::Documents),
    ("document", Place::Documents),
    ("dokumen", Place::Documents),
    ("downloads", Place::Downloads),
    ("download", Place::Downloads),
    ("unduhan", Place::Downloads),
];
const PLACE_JOINS: &[&str] = &["on", "in", "to", "at", "di", "ke"];

fn bare(word: &str) -> &str {
    word.trim_matches([',', ';', '.', '!', '?', ':'])
}

/// Take "on my desktop" and the like out of `rest`.
fn take_place(rest: &mut Vec<&str>) -> Place {
    for i in 0..rest.len() {
        let Some(&(_, place)) = PLACES
            .iter()
            .find(|p| words(bare(rest[i])).first().is_some_and(|w| w == p.0))
        else {
            continue;
        };
        let mut from = i;
        if from > 0
            && ["my", "the", "folder"]
                .iter()
                .any(|w| rest[from - 1].eq_ignore_ascii_case(w))
        {
            from -= 1;
        }
        // without "on" or "di" the word is part of the name
        if from == 0
            || !PLACE_JOINS
                .iter()
                .any(|w| rest[from - 1].eq_ignore_ascii_case(w))
        {
            continue;
        }
        let mut to = i + 1;
        if rest
            .get(to)
            .is_some_and(|w| bare(w).eq_ignore_ascii_case("folder"))
        {
            to += 1;
        }
        rest.drain(from - 1..to);
        return place;
    }
    Place::Desktop
}

/// The words after "save": the file name and the folder. None when more steps follow.
pub(crate) fn name_and_place(tail: &[&str]) -> Option<(Option<String>, Place)> {
    let mut rest = tail.to_vec();
    let place = take_place(&mut rest);
    const FILLER: &[&str] = &[
        "it", "that", "this", "the", "a", "file", "as", "with", "name", "named", "called",
        "dengan", "nama", "sebagai", "file-nya", "filenya", "itu",
    ];
    let start = rest
        .iter()
        .position(|w| !FILLER.iter().any(|f| bare(w).eq_ignore_ascii_case(f)))
        .unwrap_or(rest.len());
    let rest = &rest[start..];
    if rest.len() > 8
        || rest
            .iter()
            .any(|w| JOINS.contains(&bare(w).to_lowercase().as_str()))
    {
        return None;
    }
    let name = trim_quotes(&rest.join(" "));
    let name = match name.len().checked_sub(4) {
        Some(i)
            if name
                .get(i..)
                .is_some_and(|e| e.eq_ignore_ascii_case(".txt")) =>
        {
            name[..i].into()
        }
        _ => name,
    };
    Some(((!name.is_empty()).then_some(name), place))
}

/// "save it as X" for the text written before.
pub(super) fn parse_save_draft(text: &str) -> Option<Tool> {
    let orig: Vec<&str> = text.split_whitespace().collect();
    let said = words(text).join(" ");
    let n = [
        "save it as",
        "save that as",
        "save the text as",
        "simpan sebagai",
        "simpan dengan nama",
    ]
    .iter()
    .find(|p| said.starts_with(&format!("{p} ")))
    .map(|p| p.split(' ').count())?;
    let (name, place) = name_and_place(&orig[n..])?;
    Some(Tool::SaveDraft { name: name?, place })
}

pub(super) fn parse_write(text: &str) -> Option<Tool> {
    // "open note pad , write ..." as speech and quick typing give it
    let text = text
        .replace("note pad", "notepad")
        .replace("Note pad", "Notepad");
    let mut orig: Vec<&str> = text
        .split_whitespace()
        .filter(|w| !bare(w).is_empty())
        .collect();
    let mut norm: Vec<String> = orig.iter().map(|w| words(bare(w)).join("")).collect();
    let is = |w: &str, list: &[&str]| list.contains(&w);

    // the save clause, from the last "save" or "simpan"
    let mut save = None;
    if let Some(at) = norm.iter().rposition(|w| w == "save" || w == "simpan") {
        save = Some(name_and_place(&orig[at + 1..])?);
        orig.truncate(at);
        norm.truncate(at);
    }
    // "... photosisntesis is then"
    while norm
        .last()
        .is_some_and(|w| is(w, JOINS) || is(w, &["is", "it", "itu", ""]))
    {
        norm.pop();
        orig.pop();
    }

    // "in notepad" at the start or the end, or an opener such as "make a new notepad"
    let mut notepad = false;
    let said = |w: &[String]| w.join(" ");
    for o in OPENERS {
        let n = o.split(' ').count();
        if norm.len() > n && said(&norm[..n]) == *o {
            norm.drain(..n);
            orig.drain(..n);
            notepad = true;
            break;
        }
    }
    for end in [
        "in notepad",
        "in a notepad",
        "in a new notepad",
        "on notepad",
        "di notepad",
        "di notepad baru",
    ] {
        let n = end.split(' ').count();
        if norm.len() > n && said(&norm[norm.len() - n..]) == end {
            norm.truncate(norm.len() - n);
            orig.truncate(orig.len() - n);
            notepad = true;
        }
    }
    while norm.first().is_some_and(|w| is(w, JOINS) || w.is_empty()) {
        norm.remove(0);
        orig.remove(0);
    }
    if !notepad && save.is_none() {
        return None;
    }
    let language = match norm.first() {
        Some(v) if is(v, ENGLISH) => "English",
        Some(v) if is(v, INDONESIAN) => "Indonesian",
        _ => return None,
    };
    // another app is a task for the agent
    let other = |p: &[String]| {
        matches!(p[0].as_str(), "in" | "di" | "to" | "ke")
            && ["word", "docs", "gmail", "whatsapp", "outlook"].contains(&p[1].as_str())
    };
    if norm.windows(2).any(other) {
        return None;
    }

    let about = norm.iter().position(|w| is(w, ABOUT));
    let spec_end = about.unwrap_or(norm.len());
    if about.is_none() && !norm.iter().any(|w| is(w, KINDS)) {
        return None;
    }
    let spec = norm[1..spec_end].to_vec();
    let spec = spec
        .strip_prefix(&["me".to_string()])
        .unwrap_or(&spec)
        .join(" ");
    let topic = about.map_or(String::new(), |i| {
        trim_quotes(orig[i + 1..].join(" ").trim_end_matches([',', ';']))
    });
    if spec.is_empty() && topic.is_empty() {
        return None;
    }
    let (name, place) = match save {
        Some((name, place)) => (
            Some(name.unwrap_or_else(|| {
                if topic.is_empty() {
                    "Glint text".into()
                } else {
                    topic.clone()
                }
            })),
            place,
        ),
        None => (None, Place::Desktop),
    };
    Some(Tool::Write {
        spec: if spec.is_empty() {
            "a text".into()
        } else {
            spec
        },
        topic,
        language,
        name,
        place,
    })
}
