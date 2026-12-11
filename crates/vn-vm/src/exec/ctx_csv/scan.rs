use std::borrow::Cow;

fn trim_blank(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

pub(super) struct FastCsvParser<'a> {
    text: &'a str,
    pos: usize,
    delimiter: u8,
    trim: bool,
}

impl<'a> FastCsvParser<'a> {
    pub(super) fn new(text: &'a str, delimiter: u8, trim: bool) -> Self {
        Self {
            text,
            pos: 0,
            delimiter,
            trim,
        }
    }

    fn plain_cell(&self, start: usize, end: usize) -> Cow<'a, str> {
        let raw = &self.text[start..end];
        let quoted = raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"');
        Cow::Borrowed(if quoted {
            &raw[1..raw.len() - 1]
        } else if self.trim {
            trim_blank(raw)
        } else {
            raw
        })
    }

    pub(super) fn next_row_into(&mut self, fields: &mut Vec<Cow<'a, str>>) -> Result<bool, String> {
        fields.clear();
        let bytes = self.text.as_bytes();
        if self.pos >= bytes.len() {
            return Ok(false);
        }

        let mut field_start = self.pos;
        let mut in_quotes = false;
        let mut unescaped: Option<String> = None;
        let mut copied_to = 0;

        while self.pos < bytes.len() {
            let byte = bytes[self.pos];
            if in_quotes {
                if byte != b'"' {
                    self.pos += 1;
                } else if bytes.get(self.pos + 1) == Some(&b'"') {
                    let from = match unescaped {
                        Some(_) => copied_to,
                        None => field_start + 1,
                    };
                    unescaped
                        .get_or_insert_default()
                        .push_str(&self.text[from..=self.pos]);
                    self.pos += 2;
                    copied_to = self.pos;
                } else {
                    if let Some(cell) = unescaped.as_mut() {
                        cell.push_str(&self.text[copied_to..self.pos]);
                        copied_to = self.pos + 1;
                    }
                    in_quotes = false;
                    self.pos += 1;
                }
            } else if byte == b'"' && self.pos == field_start {
                in_quotes = true;
                self.pos += 1;
            } else if byte == self.delimiter || byte == b'\r' || byte == b'\n' {
                fields.push(match unescaped.take() {
                    Some(mut cell) => {
                        cell.push_str(&self.text[copied_to..self.pos]);
                        Cow::Owned(cell)
                    }
                    None => self.plain_cell(field_start, self.pos),
                });
                let crlf = byte == b'\r' && bytes.get(self.pos + 1) == Some(&b'\n');
                self.pos += if crlf { 2 } else { 1 };
                if byte != self.delimiter {
                    return Ok(true);
                }
                field_start = self.pos;
            } else {
                let rest = &bytes[self.pos + 1..];
                self.pos +=
                    1 + memchr::memchr3(self.delimiter, b'\r', b'\n', rest).unwrap_or(rest.len());
            }
        }

        if in_quotes {
            return Err("Unclosed quote in CSV data".to_string());
        }

        fields.push(match unescaped {
            Some(mut cell) => {
                cell.push_str(&self.text[copied_to..self.pos]);
                Cow::Owned(cell)
            }
            None => self.plain_cell(field_start, self.pos),
        });

        Ok(true)
    }
}
