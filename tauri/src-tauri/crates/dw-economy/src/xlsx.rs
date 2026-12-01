//! Minimal ZIP + XLSX reader (stored/deflate entries, shared strings, numeric cells) for official spreadsheets such as
//! the Bank of England yield-curve archive (the Qt app's macro/Xlsx). Runs in worker threads.
use quick_xml::events::Event as X;
use quick_xml::Reader;
use std::collections::HashMap;
use std::io::Read;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Num(f64),
    Text(String),
}
impl Cell {
    pub fn num(&self) -> Option<f64> {
        if let Cell::Num(v) = self { Some(*v) } else { None }
    }
    pub fn text(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Num(v) => v.to_string(),
            Cell::Empty => String::new(),
        }
    }
}

fn u16le(b: &[u8], i: usize) -> usize {
    b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize).unwrap_or(0)
}
fn u32le(b: &[u8], i: usize) -> usize {
    b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize).unwrap_or(0)
}

/// name → content of every entry (or only `only` when not empty), read from the central directory.
pub fn unzip(zip: &[u8], only: &[&str]) -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    // end of central directory
    let Some(eocd) = (0..zip.len().saturating_sub(21)).rev().find(|&i| zip[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06])) else { return out };
    let count = u16le(zip, eocd + 10);
    let mut p = u32le(zip, eocd + 16);
    for _ in 0..count {
        if !zip.get(p..).map(|x| x.starts_with(&[0x50, 0x4b, 0x01, 0x02])).unwrap_or(false) {
            break;
        }
        let method = u16le(zip, p + 10);
        let csize = u32le(zip, p + 20);
        let nlen = u16le(zip, p + 28);
        let elen = u16le(zip, p + 30);
        let clen = u16le(zip, p + 32);
        let local = u32le(zip, p + 42);
        let name = String::from_utf8_lossy(zip.get(p + 46..p + 46 + nlen).unwrap_or(&[])).into_owned();
        p += 46 + nlen + elen + clen;
        if !only.is_empty() && !only.contains(&name.as_str()) {
            continue;
        }
        if !zip.get(local..).map(|x| x.starts_with(&[0x50, 0x4b, 0x03, 0x04])).unwrap_or(false) {
            continue;
        }
        let start = local + 30 + u16le(zip, local + 26) + u16le(zip, local + 28);
        let Some(data) = zip.get(start..start + csize) else { continue };
        let content = match method {
            0 => data.to_vec(),
            8 => {
                let mut v = vec![];
                if flate2::read::DeflateDecoder::new(data).read_to_end(&mut v).is_err() {
                    continue;
                }
                v
            }
            _ => continue,
        };
        out.insert(name, content);
    }
    out
}

/// An entity between texts (quick-xml reports `&amp;`, `&#10;`… on their own): its character; an unknown one is dropped,
/// as the old unescape did with the whole text.
fn entity(g: &quick_xml::events::BytesRef) -> String {
    match g.resolve_char_ref() {
        Ok(Some(c)) => c.to_string(),
        _ => quick_xml::escape::resolve_predefined_entity(g).unwrap_or_default().to_string(),
    }
}
fn attr(e: &quick_xml::events::BytesStart, k: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == k).map(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default())
}
fn col_index(r: &str) -> usize {
    let mut n = 0usize;
    for c in r.chars().take_while(|c| c.is_ascii_alphabetic()) {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
    }
    n.saturating_sub(1)
}

/// Sheet by its visible name: rows of cells.
pub fn sheet(xlsx: &[u8], name: &str) -> Option<Vec<Vec<Cell>>> {
    let files = unzip(xlsx, &[]);
    // sheet name → rId → target
    let wb = files.get("xl/workbook.xml")?;
    let mut rid = None;
    let mut r = Reader::from_reader(wb.as_slice());
    let mut buf = vec![];
    loop {
        match r.read_event_into(&mut buf) {
            Ok(X::Start(e)) | Ok(X::Empty(e)) if e.local_name().as_ref() == "sheet" => {
                if attr(&e, "name").as_deref() == Some(name) {
                    rid = e.attributes().flatten().find(|a| a.key.local_name().as_ref() == "id").map(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default());
                }
            }
            Ok(X::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    let rid = rid?;
    let rels = files.get("xl/_rels/workbook.xml.rels")?;
    let mut target = None;
    let mut r = Reader::from_reader(rels.as_slice());
    loop {
        match r.read_event_into(&mut buf) {
            Ok(X::Start(e)) | Ok(X::Empty(e)) if e.local_name().as_ref() == "Relationship" => {
                if attr(&e, "Id").as_deref() == Some(rid.as_str()) {
                    target = attr(&e, "Target");
                }
            }
            Ok(X::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    let target = target?;
    let path = if let Some(t) = target.strip_prefix('/') { t.to_string() } else { format!("xl/{target}") };
    // shared strings
    let mut shared: Vec<String> = vec![];
    if let Some(ss) = files.get("xl/sharedStrings.xml") {
        let mut r = Reader::from_reader(ss.as_slice());
        let (mut in_si, mut in_t, mut cur) = (false, false, String::new());
        loop {
            match r.read_event_into(&mut buf) {
                Ok(X::Start(e)) => match e.local_name().as_ref() {
                    "si" => {
                        in_si = true;
                        cur.clear();
                    }
                    "t" => in_t = true,
                    _ => {}
                },
                Ok(X::Text(t)) if in_si && in_t => cur.push_str(&t),
                Ok(X::GeneralRef(g)) if in_si && in_t => cur.push_str(&entity(&g)),
                Ok(X::End(e)) => match e.local_name().as_ref() {
                    "si" => {
                        in_si = false;
                        shared.push(cur.clone());
                    }
                    "t" => in_t = false,
                    _ => {}
                },
                Ok(X::Eof) | Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
    }
    let data = files.get(&path)?;
    let mut rows: Vec<Vec<Cell>> = vec![];
    let mut r = Reader::from_reader(data.as_slice());
    let (mut row, mut ctype, mut cref, mut in_v, mut val) = (Vec::<Cell>::new(), String::new(), String::new(), false, String::new());
    let mut in_row = false;
    loop {
        match r.read_event_into(&mut buf) {
            Ok(X::Start(e)) => match e.local_name().as_ref() {
                "row" => {
                    in_row = true;
                    row.clear();
                }
                "c" => {
                    ctype = attr(&e, "t").unwrap_or_default();
                    cref = attr(&e, "r").unwrap_or_default();
                    val.clear();
                }
                "v" | "t" => in_v = true,
                _ => {}
            },
            Ok(X::Empty(e)) if e.local_name().as_ref() == "row" => rows.push(vec![]),
            Ok(X::Text(t)) if in_v => val.push_str(&t),
            Ok(X::GeneralRef(g)) if in_v => val.push_str(&entity(&g)),
            Ok(X::End(e)) => match e.local_name().as_ref() {
                "v" | "t" => in_v = false,
                "c" => {
                    let idx = if cref.is_empty() { row.len() } else { col_index(&cref) };
                    while row.len() < idx {
                        row.push(Cell::Empty);
                    }
                    let c = if val.is_empty() {
                        Cell::Empty
                    } else if ctype == "s" {
                        Cell::Text(val.parse::<usize>().ok().and_then(|i| shared.get(i).cloned()).unwrap_or_default())
                    } else if ctype == "str" || ctype == "inlineStr" || ctype == "b" || ctype == "e" {
                        Cell::Text(val.clone())
                    } else {
                        val.parse::<f64>().map(Cell::Num).unwrap_or(Cell::Text(val.clone()))
                    };
                    if row.len() == idx {
                        row.push(c);
                    } else {
                        row[idx] = c;
                    }
                }
                "row" if in_row => {
                    in_row = false;
                    rows.push(std::mem::take(&mut row));
                }
                _ => {}
            },
            Ok(X::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn columns() {
        assert_eq!(col_index("A1"), 0);
        assert_eq!(col_index("AB12"), 27);
    }

    /// A zip of stored (uncompressed) entries, with only the fields unzip reads.
    fn stored_zip(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut out, mut dir) = (vec![], vec![]);
        for (name, body) in files {
            let mut local = vec![0u8; 30];
            local[..4].copy_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
            let mut cd = vec![0u8; 46];
            cd[..4].copy_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            cd[20..24].copy_from_slice(&(body.len() as u32).to_le_bytes());
            cd[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            cd[42..46].copy_from_slice(&(out.len() as u32).to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
            dir.extend(cd);
            out.extend(local);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(body.as_bytes());
        }
        let mut eocd = vec![0u8; 22];
        eocd[..4].copy_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        eocd[10..12].copy_from_slice(&(files.len() as u16).to_le_bytes());
        eocd[16..20].copy_from_slice(&(out.len() as u32).to_le_bytes());
        out.extend(dir);
        out.extend(eocd);
        out
    }

    #[test]
    fn sheet_text_keeps_its_entities() {
        let x = stored_zip(&[
            ("xl/workbook.xml", r#"<workbook><sheets><sheet name="Data &amp; more" r:id="rId1"/></sheets></workbook>"#),
            ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#),
            ("xl/sharedStrings.xml", "<sst><si><t>R&amp;D &lt;cost&gt; &#8364;</t></si></sst>"),
            ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1"><v>1.5</v></c><c r="C1" t="str"><v>a&amp;b</v></c></row></sheetData></worksheet>"#),
        ]);
        let rows = sheet(&x, "Data & more").expect("the sheet is found by its unescaped name");
        assert_eq!(rows.len(), 1);
        assert!(matches!(&rows[0][0], Cell::Text(t) if t == "R&D <cost> €"), "{:?}", rows[0][0]);
        assert_eq!(rows[0][1].num(), Some(1.5));
        assert!(matches!(&rows[0][2], Cell::Text(t) if t == "a&b"));
    }
}
