//! Minimal Office Open XML and PDF writers, and the text readers.
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const DOC_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument";

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    // XML 1.0 has no other control characters
    for c in s
        .chars()
        .filter(|&c| c == '\t' || c == '\n' || (c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')))
    {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn rels(items: &[(&str, &str)]) -> String {
    let mut s = format!(r#"{HEAD}<Relationships xmlns="{RELS_NS}">"#);
    for (i, (kind, target)) in items.iter().enumerate() {
        let _ = write!(
            s,
            r#"<Relationship Id="rId{}" Type="{DOC_REL}/{kind}" Target="{target}"/>"#,
            i + 1
        );
    }
    s + "</Relationships>"
}

/// Zip the parts, with the content types and the root relationship added.
fn package(
    main: &str,
    types: &[(String, &str)],
    parts: Vec<(String, String)>,
) -> Result<Vec<u8>, String> {
    let mut ct = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#
    );
    for (name, kind) in types {
        let _ = write!(
            ct,
            r#"<Override PartName="/{name}" ContentType="{CT}.{kind}+xml"/>"#
        );
    }
    ct.push_str("</Types>");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let fail = |e: &dyn std::fmt::Display| format!("Cannot build the file: {e}");
    let root = [
        ("[Content_Types].xml".to_string(), ct),
        ("_rels/.rels".to_string(), rels(&[("officeDocument", main)])),
    ];
    for (name, body) in root.into_iter().chain(parts) {
        zip.start_file(name, SimpleFileOptions::default())
            .map_err(|e| fail(&e))?;
        zip.write_all(body.as_bytes()).map_err(|e| fail(&e))?;
    }
    Ok(zip.finish().map_err(|e| fail(&e))?.into_inner())
}

pub fn docx(text: &str) -> Result<Vec<u8>, String> {
    let mut body = String::new();
    for line in text.lines() {
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:spacing w:after="120"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            esc(line)
        );
    }
    let doc = format!(
        r#"{HEAD}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    package(
        "word/document.xml",
        &[("word/document.xml".into(), "wordprocessingml.document.main")],
        vec![("word/document.xml".into(), doc)],
    )
}

fn column(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return s;
        }
        i = i / 26 - 1;
    }
}

/// "1500000", "12.5", "1,500,000" or "1.500.000". Other text stays text.
fn numeric(s: &str) -> Option<String> {
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let body = s.strip_prefix('-').unwrap_or(s);
    // a leading zero is a code or a phone number
    if body.len() > 15 || body.len() > 1 && body.starts_with('0') && !body.starts_with("0.") {
        return None;
    }
    for sep in [',', '.'] {
        let groups: Vec<&str> = body.split(sep).collect();
        // one dot is ambiguous, so it stays a decimal point
        if groups.len() >= if sep == ',' { 2 } else { 3 }
            && groups[0].len() <= 3
            && groups.iter().all(|g| digits(g))
            && groups[1..].iter().all(|g| g.len() == 3)
        {
            return Some(s.replace(sep, ""));
        }
    }
    let (int, frac) = body.split_once('.').unwrap_or((body, "0"));
    (digits(int) && digits(frac)).then(|| s.to_string())
}

pub fn xlsx(rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    let mut data = String::new();
    let width = rows.iter().map(Vec::len).max().unwrap_or(1);
    for (r, row) in rows.iter().enumerate() {
        let _ = write!(data, r#"<row r="{}">"#, r + 1);
        for (c, cell) in row.iter().enumerate() {
            let at = format!("{}{}", column(c), r + 1);
            // inline strings: a cell that starts with "=" is never a formula
            match numeric(cell).filter(|_| r > 0) {
                Some(n) => {
                    let _ = write!(data, r#"<c r="{at}"><v>{n}</v></c>"#);
                }
                None => {
                    let _ = write!(
                        data,
                        r#"<c r="{at}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                        esc(cell)
                    );
                }
            }
        }
        data.push_str("</row>");
    }
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let sheet = format!(
        r#"{HEAD}<worksheet xmlns="{main}"><cols><col min="1" max="{width}" width="22" customWidth="1"/></cols><sheetData>{data}</sheetData></worksheet>"#
    );
    let book = format!(
        r#"{HEAD}<workbook xmlns="{main}" xmlns:r="{DOC_REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
    );
    package(
        "xl/workbook.xml",
        &[
            ("xl/workbook.xml".into(), "spreadsheetml.sheet.main"),
            ("xl/worksheets/sheet1.xml".into(), "spreadsheetml.worksheet"),
        ],
        vec![
            ("xl/workbook.xml".into(), book),
            (
                "xl/_rels/workbook.xml.rels".into(),
                rels(&[("worksheet", "worksheets/sheet1.xml")]),
            ),
            ("xl/worksheets/sheet1.xml".into(), sheet),
        ],
    )
}

const P_NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const TREE: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

fn shape(id: u32, y: u32, height: u32, size: u32, bold: u32, lines: &[String]) -> String {
    let mut paras = String::new();
    for line in lines {
        let _ = write!(
            paras,
            r#"<a:p><a:r><a:rPr lang="en-US" sz="{size}" b="{bold}"/><a:t>{}</a:t></a:r></a:p>"#,
            esc(line)
        );
    }
    if paras.is_empty() {
        paras = "<a:p/>".into();
    }
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="838200" y="{y}"/><a:ext cx="10515600" cy="{height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square"><a:normAutofit/></a:bodyPr><a:lstStyle/>{paras}</p:txBody></p:sp>"#
    )
}

fn theme() -> String {
    let mut colors = String::new();
    for (name, rgb) in [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "1F2937"),
        ("lt2", "F3F4F6"),
        ("accent1", "1F4E79"),
        ("accent2", "C55A11"),
        ("accent3", "548235"),
        ("accent4", "BF9000"),
        ("accent5", "2E75B6"),
        ("accent6", "7030A0"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ] {
        let _ = write!(colors, r#"<a:{name}><a:srgbClr val="{rgb}"/></a:{name}>"#);
    }
    let font = r#"<a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
    let line = format!(
        r#"<a:ln w="9525">{}</a:ln>"#,
        r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#
    )
    .repeat(3);
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(
        r#"{HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Glint"><a:themeElements><a:clrScheme name="Glint">{colors}</a:clrScheme><a:fontScheme name="Glint"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Glint"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{line}</a:lnStyleLst><a:effectStyleLst>{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
    )
}

pub fn pptx(slides: &[(String, Vec<String>)]) -> Result<Vec<u8>, String> {
    let mut types: Vec<(String, &str)> = vec![
        (
            "ppt/presentation.xml".into(),
            "presentationml.presentation.main",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml".into(),
            "presentationml.slideMaster",
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".into(),
            "presentationml.slideLayout",
        ),
        ("ppt/theme/theme1.xml".into(), "theme"),
    ];
    let master = format!(
        r#"{HEAD}<p:sldMaster {P_NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
    );
    let layout = format!(
        r#"{HEAD}<p:sldLayout {P_NS} type="blank"><p:cSld name="Blank"><p:spTree>{TREE}</p:spTree></p:cSld></p:sldLayout>"#
    );
    let mut parts = vec![
        ("ppt/slideMasters/slideMaster1.xml".to_string(), master),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".into(),
            rels(&[
                ("slideLayout", "../slideLayouts/slideLayout1.xml"),
                ("theme", "../theme/theme1.xml"),
            ]),
        ),
        ("ppt/slideLayouts/slideLayout1.xml".into(), layout),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(),
            rels(&[("slideMaster", "../slideMasters/slideMaster1.xml")]),
        ),
        ("ppt/theme/theme1.xml".into(), theme()),
    ];
    let mut ids = String::new();
    let mut targets = vec![(
        "slideMaster".to_string(),
        "slideMasters/slideMaster1.xml".to_string(),
    )];
    for (i, (title, points)) in slides.iter().enumerate() {
        let n = i + 1;
        let body: Vec<String> = points.iter().map(|p| format!("• {p}")).collect();
        let slide = format!(
            r#"{HEAD}<p:sld {P_NS}><p:cSld><p:spTree>{TREE}{}{}</p:spTree></p:cSld></p:sld>"#,
            shape(2, 457200, 1143000, 3600, 1, std::slice::from_ref(title)),
            shape(3, 1825625, 4351338, 2000, 0, &body),
        );
        let name = format!("ppt/slides/slide{n}.xml");
        types.push((name.clone(), "presentationml.slide"));
        parts.push((name, slide));
        parts.push((
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels(&[("slideLayout", "../slideLayouts/slideLayout1.xml")]),
        ));
        let _ = write!(ids, r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, i + 2);
        targets.push(("slide".into(), format!("slides/slide{n}.xml")));
    }
    let show = format!(
        r#"{HEAD}<p:presentation {P_NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#
    );
    let targets: Vec<(&str, &str)> = targets
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    parts.push(("ppt/presentation.xml".into(), show));
    parts.push(("ppt/_rels/presentation.xml.rels".into(), rels(&targets)));
    package("ppt/presentation.xml", &types, parts)
}

// ---------------------------------------------------------------- PDF

/// The WinAnsi byte of a character.
fn ansi(c: char) -> Option<u8> {
    Some(match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        _ => return None,
    })
}

/// Rough Helvetica width in thousandths of the font size.
fn width(c: char) -> u32 {
    match c {
        'i' | 'j' | 'l' | '.' | ',' | '\'' | ':' | ';' | '!' | '|' => 260,
        ' ' | 'f' | 't' | 'r' | 'I' | '(' | ')' | '-' => 340,
        'm' | 'M' | 'W' | '@' | '%' => 950,
        c if c.is_uppercase() => 730,
        _ => 560,
    }
}

fn wrap(line: &str) -> Vec<String> {
    // 451 points of text at 11 points
    const MAX: u32 = 451_000 / 11;
    let size = |s: &str| s.chars().map(width).sum::<u32>();
    let mut out = vec![String::new()];
    for word in line.split(' ') {
        let last = out.last_mut().expect("never empty");
        if !last.is_empty() && size(last) + size(word) + width(' ') > MAX {
            out.push(String::new());
        }
        let last = out.last_mut().expect("never empty");
        if !last.is_empty() {
            last.push(' ');
        }
        for c in word.chars() {
            let last = out.last_mut().expect("never empty");
            if size(last) + width(c) > MAX {
                out.push(String::new());
            }
            out.last_mut().expect("never empty").push(c);
        }
    }
    out
}

/// A4 pages in Helvetica.
pub fn pdf(text: &str) -> Result<Vec<u8>, String> {
    let text = text.replace('\t', "    ").replace('\r', "");
    if text.trim().is_empty() {
        return Err("There is no text to save.".into());
    }
    if text.chars().any(|c| c != '\n' && ansi(c).is_none()) {
        return Err("The PDF holds Latin letters only. Save this text as a Word file.".into());
    }
    let lines: Vec<String> = text.split('\n').flat_map(wrap).collect();
    let pages: Vec<&[String]> = lines.chunks(50).collect();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect();
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    ];
    for (i, page) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
                5 + i * 2
            )
            .into_bytes(),
        );
        let mut body = b"BT /F1 11 Tf 14 TL 72 770 Td\n".to_vec();
        for line in *page {
            body.extend_from_slice(b"T* (");
            for b in line.chars().filter_map(ansi) {
                if matches!(b, b'(' | b')' | b'\\') {
                    body.push(b'\\');
                }
                body.push(b);
            }
            body.extend_from_slice(b") Tj\n");
        }
        body.extend_from_slice(b"ET");
        let mut stream = format!("<< /Length {} >>\nstream\n", body.len()).into_bytes();
        stream.extend(body);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(tail, "{o:010} 00000 n ");
    }
    let _ = write!(
        tail,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out.extend(tail.into_bytes());
    Ok(out)
}

// ---------------------------------------------------------------- readers

pub fn read_pdf(path: &Path) -> Result<String, String> {
    let fail = || format!("Cannot read the text of {}.", path.display());
    // the PDF parser can panic on a damaged file
    std::panic::catch_unwind(|| pdf_extract::extract_text(path))
        .map_err(|_| fail())?
        .map_err(|_| fail())
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => n
                .strip_prefix("#x")
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| n.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

/// The body text of a Word file, one line per paragraph. Layout is dropped.
pub fn read_docx(path: &Path) -> Result<String, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Cannot read {}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| fail(&e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| fail(&e))?;
    let entry = zip.by_name("word/document.xml").map_err(|e| fail(&e))?;
    let mut xml = String::new();
    // a cap against a zip bomb
    entry
        .take(super::MAX_FILE)
        .read_to_string(&mut xml)
        .map_err(|e| fail(&e))?;
    let mut out = String::new();
    let mut in_text = false;
    for part in xml.split('<') {
        let Some((tag, text)) = part.split_once('>') else {
            continue;
        };
        let name = tag.split([' ', '/']).find(|s| !s.is_empty()).unwrap_or("");
        let closing = tag.starts_with('/');
        match name {
            "w:t" => in_text = !closing && !tag.ends_with('/'),
            "w:tab" => out.push('\t'),
            "w:br" => out.push('\n'),
            "w:p" if closing || tag.ends_with('/') => out.push('\n'),
            _ => {}
        }
        if in_text {
            out.push_str(&unescape(text));
        }
    }
    Ok(out)
}
