//! Helpers of the economy services: the macro CSV reader (RFC 4180), dates in the interface language, NaN-safe JSON.
use chrono::{Datelike, NaiveDate};
pub use dw_news::util::{add_months, fixed, grouped, ser_f64, ymd};

/// Minimal CSV reader (RFC 4180 quotes, CRLF or LF), the Qt app's macro::csv::parse.
pub fn csv(body: &[u8], sep: u8) -> Vec<Vec<String>> {
    let mut rows = vec![];
    csv_each(body, sep, |r| rows.push(r.to_vec()));
    rows
}

/// [`csv`] one row at a time: `f` sees each row [`csv`] returns, in order, in a buffer reused for the next row. The
/// bulk files (OECD, BIS: a few MB, ~30 columns, tens of thousands of rows) are read without holding every cell of the
/// file as a string of its own at once.
pub fn csv_each(body: &[u8], sep: u8, mut f: impl FnMut(&[String])) {
    // the row's cells are row[..len]; the strings past len keep their buffers for the next rows
    let mut row: Vec<String> = vec![];
    let mut len = 0usize;
    let mut cell: Vec<u8> = vec![];
    let mut first = true;
    let put = |row: &mut Vec<String>, len: &mut usize, cell: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(cell);
        if *len < row.len() {
            row[*len].clear();
            row[*len].push_str(&text);
        } else {
            row.push(text.into_owned());
        }
        *len += 1;
        cell.clear();
    };
    let mut emit = |row: &mut Vec<String>, len: usize| {
        // a byte order mark leaves the first row's first cell
        if std::mem::take(&mut first) && len > 0 && row[0].starts_with('\u{FEFF}') {
            row[0].remove(0);
        }
        f(&row[..len]);
    };
    let mut q = false;
    let n = body.len();
    let mut i = 0;
    while i < n {
        let c = body[i];
        if q {
            if c == b'"' {
                if i + 1 < n && body[i + 1] == b'"' {
                    cell.push(b'"');
                    i += 1;
                } else {
                    q = false;
                }
            } else {
                cell.push(c);
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            q = true;
        } else if c == sep {
            put(&mut row, &mut len, &mut cell);
        } else if c == b'\n' || c == b'\r' {
            if c == b'\r' && i + 1 < n && body[i + 1] == b'\n' {
                i += 1;
            }
            put(&mut row, &mut len, &mut cell);
            if !(len == 1 && row[0].is_empty()) {
                emit(&mut row, len);
            }
            len = 0;
        } else {
            cell.push(c);
        }
        i += 1;
    }
    if !cell.is_empty() || len > 0 {
        put(&mut row, &mut len, &mut cell);
        emit(&mut row, len);
    }
}
pub fn col(row: &[String], name: &str) -> Option<usize> {
    row.iter().position(|c| c == name)
}

const EN_MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const FR_MONTHS: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
pub fn short_month_en(m: u32) -> &'static str {
    EN_MONTHS[(m - 1) as usize]
}
pub fn short_month(m: u32) -> &'static str {
    if dw_core::i18n::is_french() { FR_MONTHS[(m - 1) as usize] } else { EN_MONTHS[(m - 1) as usize] }
}
/// QLocale(interface language).toString(d, pattern) for the patterns the services use: "MMM d", "d MMM", "d MMM yyyy",
/// "MMM yyyy", "dd MMM", "dd MMM HH:mm" (time given separately).
pub fn fmt_date(d: NaiveDate, pattern: &str) -> String {
    let mut out = String::new();
    let p: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        let mut n = 1;
        while i + n < p.len() && p[i + n] == c {
            n += 1;
        }
        match (c, n) {
            ('y', 4) => out.push_str(&d.year().to_string()),
            ('y', 2) => out.push_str(&format!("{:02}", d.year() % 100)),
            ('M', 3) => out.push_str(short_month(d.month())),
            ('M', 2) => out.push_str(&format!("{:02}", d.month())),
            ('M', 1) => out.push_str(&d.month().to_string()),
            ('d', 2) => out.push_str(&format!("{:02}", d.day())),
            ('d', 1) => out.push_str(&d.day().to_string()),
            _ => {
                for _ in 0..n {
                    out.push(c);
                }
            }
        }
        i += n;
    }
    out
}
/// The local time of a UTC moment as "dd MMM HH:mm" (the Qt app's shownTime).
pub fn shown_time(t: &chrono::DateTime<chrono::Utc>) -> String {
    let l = t.with_timezone(&chrono::Local);
    format!("{} {}", fmt_date(l.date_naive(), "dd MMM"), l.format("%H:%M"))
}

pub fn nan_to_none(v: f64) -> Option<f64> {
    if v.is_finite() { Some(v) } else { None }
}
pub fn opt(v: Option<f64>) -> f64 {
    v.unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The reader of 2.6.2 (every row and cell of the file at once), the test's reference.
    fn whole_file_csv(body: &[u8], sep: u8) -> Vec<Vec<String>> {
        let mut rows = vec![];
        let mut row: Vec<String> = vec![];
        let mut cell: Vec<u8> = vec![];
        let mut q = false;
        let n = body.len();
        let mut i = 0;
        while i < n {
            let c = body[i];
            if q {
                if c == b'"' {
                    if i + 1 < n && body[i + 1] == b'"' {
                        cell.push(b'"');
                        i += 1;
                    } else {
                        q = false;
                    }
                } else {
                    cell.push(c);
                }
                i += 1;
                continue;
            }
            if c == b'"' {
                q = true;
            } else if c == sep {
                row.push(String::from_utf8_lossy(&cell).into_owned());
                cell.clear();
            } else if c == b'\n' || c == b'\r' {
                if c == b'\r' && i + 1 < n && body[i + 1] == b'\n' {
                    i += 1;
                }
                row.push(String::from_utf8_lossy(&cell).into_owned());
                cell.clear();
                if !(row.len() == 1 && row[0].is_empty()) {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
            } else {
                cell.push(c);
            }
            i += 1;
        }
        if !cell.is_empty() || !row.is_empty() {
            row.push(String::from_utf8_lossy(&cell).into_owned());
            rows.push(row);
        }
        if let Some(first) = rows.first_mut().and_then(|r| r.first_mut()) {
            if first.starts_with('\u{FEFF}') {
                first.remove(0);
            }
        }
        rows
    }
    #[test]
    fn csv_quotes() {
        let r = csv(b"a,\"b,c\",\"d\"\"e\"\r\n1,2,3\n", b',');
        assert_eq!(r, vec![vec!["a", "b,c", "d\"e"], vec!["1", "2", "3"]]);
        // csv_each's rows are the ones of the whole-file reader it replaced: blank lines skipped, a byte order mark taken
        // off, a last line without its newline, a short row after a long one (the reused buffer), invalid UTF-8
        let bodies: [&[u8]; 7] = [b"\xEF\xBB\xBFx,y\n\n1,\"2\n3\"\r\n\r\nlong,row,of,cells\nshort\n,\nlast", b"\"\"", b"", b"\n\n", b"a\n \"\"",
            b"\xFF\xFE,\xC3\xA9\r", b"\xEF\xBB\xBF\nb"];
        for body in bodies {
            let mut each = vec![];
            csv_each(body, b',', |r| each.push(r.to_vec()));
            assert_eq!(each, whole_file_csv(body, b','), "{:?}", String::from_utf8_lossy(body));
            assert_eq!(csv(body, b','), each);
        }
        assert_eq!(fmt_date(NaiveDate::from_ymd_opt(2026, 11, 5).unwrap(), "MMM d"), "Nov 5");
    }
}
