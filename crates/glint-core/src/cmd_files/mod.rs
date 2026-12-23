//! Bigger file commands: sort, rename, duplicates, compare, research, study, day summary.
//! English and Indonesian. Sort, rename and undo show a list and wait for a click.
mod run;
#[cfg(test)]
mod tests;

use crate::cmd_tools::{Place, duration};
pub(crate) use run::run;

#[derive(Clone, Debug, PartialEq)]
pub enum FileCmd {
    SortDownloads,
    /// None: the Pictures folder.
    RenamePhotos(Option<Place>),
    Undo,
    /// None: every user folder.
    Duplicates(Option<Place>),
    Research(String),
    Compare(String, String),
    Study {
        secs: u64,
        apps: Vec<String>,
    },
    Today,
}

/// Words that may carry one typo.
const VOCAB: &[&str] = &[
    "sort",
    "organize",
    "downloads",
    "download",
    "rename",
    "photos",
    "pictures",
    "date",
    "duplicate",
    "duplicates",
    "files",
    "file",
    "research",
    "report",
    "compare",
    "study",
    "session",
    "minutes",
    "today",
    "undo",
    "urutkan",
    "rapikan",
    "unduhan",
    "tanggal",
    "duplikat",
    "bandingkan",
    "belajar",
    "laporan",
    "desktop",
    "documents",
];

fn norm(word: &str) -> String {
    let w = word
        .trim_matches([',', '.', '!', '?', ':', ';'])
        .to_lowercase();
    if w.len() < 4 || VOCAB.contains(&w.as_str()) {
        return w;
    }
    VOCAB
        .iter()
        .find(|v| glint_win::near(&w, v))
        .map_or(w, |v| v.to_string())
}

fn place(word: &str) -> Option<Place> {
    Some(match word {
        "desktop" => Place::Desktop,
        "documents" | "dokumen" => Place::Documents,
        "downloads" | "download" | "unduhan" => Place::Downloads,
        _ => return None,
    })
}

/// Every word is in `list`, so nothing is left that changes the meaning.
fn only(words: &[&str], list: &str) -> bool {
    words
        .iter()
        .all(|w| list.split(' ').any(|x| x == *w) || place(w).is_some())
}

const FILLER: &str =
    "my the all folder folders in on by of di ke saya ku semua berdasarkan sesuai per";

pub(crate) fn parse(input: &str) -> Option<FileCmd> {
    let mut orig: Vec<&str> = input.split_whitespace().collect();
    let mut w: Vec<String> = orig.iter().map(|x| norm(x)).collect();
    const POLITE: [&str; 5] = ["please", "pls", "tolong", "dong", "ya"];
    while w.first().is_some_and(|x| POLITE.contains(&x.as_str())) {
        w.remove(0);
        orig.remove(0);
    }
    while w.last().is_some_and(|x| POLITE.contains(&x.as_str())) {
        w.pop();
        orig.pop();
    }
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let said = w.join(" ");
    let has = |list: &[&str]| w.iter().any(|x| list.contains(x));
    let first = *w.first()?;

    if [
        "undo file changes",
        "undo files",
        "undo sort",
        "undo sorting",
        "undo the sort",
        "undo rename",
        "undo the rename",
        "batalkan urutan",
        "batalkan pengurutan",
        "batalkan ganti nama",
    ]
    .contains(&said.as_str())
    {
        return Some(FileCmd::Undo);
    }
    if [
        "what did i do today",
        "what did i do today on this computer",
        "what did glint do today",
        "what have i done today",
        "apa yang saya lakukan hari ini",
        "apa yang aku lakukan hari ini",
        "apa saja yang saya lakukan hari ini",
        "hari ini saya ngapain",
        "hari ini aku ngapain",
    ]
    .contains(&said.as_str())
    {
        return Some(FileCmd::Today);
    }
    if [
        "sort", "organize", "organise", "urutkan", "rapikan", "susun",
    ]
    .contains(&first)
        && has(&["downloads", "download", "unduhan"])
        && only(
            &w[1..],
            &format!("{FILLER} type file files jenis tipe berkas"),
        )
    {
        return Some(FileCmd::SortDownloads);
    }
    let renames =
        first == "rename" || said.starts_with("ganti nama ") || said.starts_with("ubah nama ");
    if renames
        && has(&["photos", "pictures", "foto"])
        && has(&["date", "tanggal"])
        && only(
            &w[1..],
            &format!("{FILLER} nama photos pictures foto date tanggal"),
        )
    {
        return Some(FileCmd::RenamePhotos(w.iter().find_map(|x| place(x))));
    }
    if ["find", "show", "list", "cari", "tampilkan"].contains(&first)
        && has(&["duplicate", "duplicates", "duplikat", "ganda", "kembar"])
        && has(&["files", "file", "berkas"])
        && only(
            &w[1..],
            &format!("{FILLER} duplicate duplicates duplikat ganda kembar files file berkas yang"),
        )
    {
        return Some(FileCmd::Duplicates(w.iter().find_map(|x| place(x))));
    }
    if let Some(topic) = research(&w, &orig) {
        return Some(FileCmd::Research(topic));
    }
    if first == "compare" || first == "bandingkan" {
        return compare(&w, &orig);
    }
    study(&w, &orig)
}

/// "research X and save a report". The word "report" is needed: "research" alone is a task.
fn research(w: &[&str], orig: &[&str]) -> Option<String> {
    let said = w.join(" ");
    let topic = |from: usize, to: usize| {
        let t = orig.get(from..to)?.join(" ");
        let t = t.trim_matches([',', '.', '"', '\'', ' ']).to_string();
        (!t.is_empty()).then_some(t)
    };
    for p in [
        "research report on",
        "research report about",
        "write a research report on",
        "write a research report about",
        "make a research report on",
        "make a research report about",
        "laporan riset tentang",
        "buat laporan riset tentang",
        "buatkan laporan riset tentang",
    ] {
        if said.starts_with(&format!("{p} ")) {
            return topic(p.split(' ').count(), w.len());
        }
    }
    if !["research", "riset", "teliti"].contains(w.first()?) {
        return None;
    }
    let end = w.iter().rposition(|x| ["report", "laporan"].contains(x))?;
    let join = w[..end]
        .iter()
        .rposition(|x| ["and", "then", "dan", "lalu"].contains(x))?;
    let from = if ["about", "on", "tentang"].contains(w.get(1)?) {
        2
    } else {
        1
    };
    topic(from, join)
}

fn compare(w: &[&str], orig: &[&str]) -> Option<FileCmd> {
    let mut from = 1;
    while w.get(from).is_some_and(|x| ["the", "two"].contains(x)) {
        from += 1;
    }
    let named = w
        .get(from)
        .is_some_and(|x| ["file", "files", "berkas"].contains(x));
    from += usize::from(named);
    let at = (from + 1..w.len())
        .find(|&i| ["and", "with", "to", "dengan", "dan", "vs"].contains(&w[i]))?;
    let name = |a: usize, b: usize| {
        let mut part = orig.get(a..b)?;
        if part.first().is_some_and(|f| f.eq_ignore_ascii_case("file")) {
            part = &part[1..];
        }
        let n = part.join(" ");
        let n = n
            .trim_matches([',', '"', '\'', ' '])
            .trim_end_matches(['.', '?', '!']);
        (!n.is_empty()).then(|| n.to_string())
    };
    let (a, b) = (name(from, at)?, name(at + 1, orig.len())?);
    // "compare prices and reviews" is a task for the model
    let dotted = |n: &str| {
        n.rsplit_once('.')
            .is_some_and(|(s, e)| !s.is_empty() && !e.contains(' '))
    };
    (named || dotted(&a) && dotted(&b)).then_some(FileCmd::Compare(a, b))
}

/// "study for 25 minutes with notepad and chrome", "mulai sesi belajar 25 menit".
fn study(w: &[&str], orig: &[&str]) -> Option<FileCmd> {
    let at = w.iter().position(|x| ["study", "belajar"].contains(x))?;
    if !w[..at]
        .iter()
        .all(|x| ["start", "begin", "a", "mulai", "sesi"].contains(x))
    {
        return None;
    }
    let mut i = at + 1;
    while w
        .get(i)
        .is_some_and(|x| ["session", "for", "selama"].contains(x))
    {
        i += 1;
    }
    let (secs, used) = duration(w.get(i..)?)?;
    i += used;
    let mut apps = Vec::new();
    if i < w.len() {
        if !["with", "dengan", "and", "buka", "open"].contains(&w[i]) {
            return None;
        }
        let rest = orig
            .get(i + 1..)?
            .join(" ")
            .replace(" and ", ",")
            .replace(" dan ", ",");
        apps = rest
            .split(',')
            .map(|a| a.trim().trim_end_matches(['.', '!']).to_string())
            .filter(|a| !a.is_empty())
            .collect();
    }
    Some(FileCmd::Study { secs, apps })
}
