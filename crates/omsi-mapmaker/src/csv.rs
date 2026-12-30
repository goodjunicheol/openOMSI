//! Tables as people save them: Excel's CP949 or UTF-8, commas, semicolons or tabs, quoted
//! cells, Korean or English column names, `#` comments, empty lines.

use crate::Issue;
use std::path::Path;

/// One table: rows by column name, each with its line in the file (for the messages).
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub file: String,
    columns: Vec<Option<&'static str>>,
    degrees: bool,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub line: usize,
    cells: Vec<String>,
}

/// The text of a file: UTF-8 (with or without a mark), UTF-16 with one, else Korean Excel's
/// CP949.
pub fn decode(bytes: &[u8]) -> String {
    if let Some((enc, skip)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc
            .decode_without_bom_handling(&bytes[skip..])
            .0
            .into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    }
}

/// The separator of a table: the one its first line that says anything has most of.
fn separator(text: &str) -> char {
    let head = text
        .lines()
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .unwrap_or("");
    [',', '\t', ';']
        .into_iter()
        .max_by_key(|c| (head.matches(*c).count(), *c == ','))
        .unwrap_or(',')
}

/// The records of a table with the line each starts on. A quoted cell may hold the separator,
/// line breaks and doubled quotes.
fn records(text: &str, sep: char) -> Vec<(usize, Vec<String>)> {
    let mut out = Vec::new();
    let mut cells = vec![String::new()];
    let (mut line, mut start, mut quoted) = (1, 1, false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        let cell = cells.last_mut().expect("one cell at least");
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\r' if !quoted => {}
            '\n' => {
                line += 1;
                if quoted {
                    cell.push('\n');
                } else {
                    out.push((start, std::mem::replace(&mut cells, vec![String::new()])));
                    start = line;
                }
            }
            c if c == sep && !quoted => cells.push(String::new()),
            c => cell.push(c),
        }
    }
    out.push((start, cells));
    out.retain(|(_, r)| {
        r.iter().any(|c| !c.trim().is_empty()) && !r[0].trim_start().starts_with('#')
    });
    out
}

/// A column's name without what people vary: case, spaces and a unit in brackets.
fn key(name: &str) -> String {
    name.split('(')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// A column: the name the code uses and every spelling a table may have.
pub type Column = (&'static str, &'static [&'static str]);

impl Table {
    /// The first of `names` that is in `dir`. None when there is no such file.
    pub fn load(
        dir: &Path,
        names: &[&str],
        columns: &[Column],
        issues: &mut Vec<Issue>,
    ) -> Option<Table> {
        let (name, path) = names.iter().find_map(|n| {
            let p = dir.join(n);
            p.is_file().then(|| (n.to_string(), p))
        })?;
        match std::fs::read(&path) {
            Ok(bytes) => Some(Table::parse(&name, &decode(&bytes), columns, issues)),
            Err(e) => {
                issues.push(Issue::error(
                    &name,
                    0,
                    format!("파일을 읽을 수 없습니다: {e}"),
                ));
                None
            }
        }
    }

    pub fn parse(file: &str, text: &str, columns: &[Column], issues: &mut Vec<Issue>) -> Table {
        let mut all = records(text, separator(text)).into_iter();
        let Some((line, head)) = all.next() else {
            return Table {
                file: file.to_string(),
                ..Default::default()
            };
        };
        let columns_of: Vec<Option<&'static str>> = head
            .iter()
            .map(|h| {
                let k = key(h);
                let found = columns
                    .iter()
                    .find(|(_, names)| names.iter().any(|n| key(n) == k))
                    .map(|c| c.0);
                if found.is_none() && !k.is_empty() {
                    issues.push(Issue::warn(
                        file,
                        line,
                        format!("모르는 열 이름이라 무시했습니다: {}", h.trim()),
                    ));
                }
                found
            })
            .collect();
        Table {
            file: file.to_string(),
            columns: columns_of,
            degrees: head
                .iter()
                .any(|h| ["위도", "lat", "latitude"].contains(&key(h).as_str())),
            rows: all.map(|(line, cells)| Row { line, cells }).collect(),
        }
    }

    /// Whether its columns say latitude and longitude.
    pub fn degrees(&self) -> bool {
        self.degrees
    }

    pub fn has(&self, column: &str) -> bool {
        self.columns.contains(&Some(column))
    }

    /// The trimmed text of a cell, "" where the row or the table has none.
    pub fn text<'a>(&self, row: &'a Row, column: &str) -> &'a str {
        self.columns
            .iter()
            .position(|c| *c == Some(column))
            .and_then(|i| row.cells.get(i))
            .map(|s| s.trim())
            .unwrap_or("")
    }

    /// The number in a cell. An empty cell is none; one that is no number is reported.
    pub fn number(&self, row: &Row, column: &str, issues: &mut Vec<Issue>) -> Option<f64> {
        let s = self.text(row, column);
        if s.is_empty() {
            return None;
        }
        let v = parse_number(s);
        if v.is_none() {
            issues.push(Issue::error(
                &self.file,
                row.line,
                format!("숫자가 와야 할 자리입니다: {s}"),
            ));
        }
        v
    }
}

/// `1,234.5`, `12m`, `50 km/h` and `-3` are numbers; `NaN` and words are not.
pub fn parse_number(s: &str) -> Option<f64> {
    let s: String = s.chars().filter(|c| *c != ',' && *c != ' ').collect();
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(s.len());
    let (number, unit) = s.split_at(end);
    let unit = unit.to_lowercase();
    if !matches!(
        unit.as_str(),
        "" | "m" | "미터" | "km/h" | "%" | "도" | "분" | "층" | "대"
    ) {
        return None;
    }
    number.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Yes or no, as people write it. None for an empty cell.
pub fn parse_bool(s: &str) -> Option<bool> {
    match key(s).as_str() {
        "" => None,
        "아니오" | "아니요" | "없음" | "편도" | "no" | "n" | "false" | "0" | "x" => {
            Some(false)
        }
        _ => Some(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLS: &[Column] = &[("name", &["이름", "name"]), ("x", &["x", "가로"])];

    #[test]
    fn excel_files_read_the_same_in_every_encoding_and_separator() {
        let text = "이름,X (m)\r\n시청,12\r\n\r\n# 메모\r\n\"역, 광장\",\"1,250\"\r\n";
        let cp949 = encoding_rs::EUC_KR.encode(text).0.into_owned();
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(text.as_bytes());
        for bytes in [text.as_bytes().to_vec(), cp949, bom] {
            let mut issues = Vec::new();
            let t = Table::parse("a.csv", &decode(&bytes), COLS, &mut issues);
            assert_eq!(t.rows.len(), 2);
            assert_eq!(t.text(&t.rows[0], "name"), "시청");
            assert_eq!(t.text(&t.rows[1], "name"), "역, 광장");
            assert_eq!(t.number(&t.rows[1], "x", &mut issues), Some(1250.0));
            assert_eq!(t.rows[1].line, 5);
            assert!(issues.is_empty(), "{issues:?}");
        }
        let mut issues = Vec::new();
        let t = Table::parse("a.csv", "이름\tx\n가\t5m\n", COLS, &mut issues);
        assert_eq!(t.number(&t.rows[0], "x", &mut issues), Some(5.0));
    }

    #[test]
    fn a_word_in_a_number_cell_is_reported_with_its_line() {
        let mut issues = Vec::new();
        let t = Table::parse("a.csv", "이름,x\n가,열\n", COLS, &mut issues);
        assert_eq!(t.number(&t.rows[0], "x", &mut issues), None);
        assert_eq!((issues.len(), issues[0].line), (1, 2));
    }
}
