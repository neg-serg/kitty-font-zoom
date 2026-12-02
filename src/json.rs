//! Minimal dependency-free JSON support for `hyprctl activewindow -j`.
//! The parser and `jq -r`-style scalar conversion are extracted from the
//! original command's helper; no unrelated JSON conveniences are retained.

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i128),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(entries) => entries
                .iter()
                .find_map(|(name, value)| (name == key).then_some(value)),
            _ => None,
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Json, ParseError> {
        parse(bytes)
    }

    fn truthy(&self) -> bool {
        !matches!(self, Json::Null | Json::Bool(false))
    }

    /// `jq -r '.pid // empty'`: null and false produce no output.
    pub fn raw_or_empty(&self) -> String {
        if self.truthy() {
            self.raw()
        } else {
            String::new()
        }
    }

    fn raw(&self) -> String {
        match self {
            Json::Str(text) => text.clone(),
            Json::Int(number) => number.to_string(),
            Json::Arr(_) | Json::Obj(_) => self.pretty(),
            other => dump(other),
        }
    }

    fn pretty(&self) -> String {
        let mut out = String::new();
        pretty_into(self, &mut out, Some(2), 0);
        out
    }
}

#[derive(Debug, Clone)]
pub struct ParseError {
    message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

fn location(bytes: &[u8], position: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut column = 1usize;
    for byte in &bytes[..position.min(bytes.len())] {
        if *byte == b'\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

fn error_at(bytes: &[u8], position: usize, message: &str) -> ParseError {
    let (line, column) = location(bytes, position);
    ParseError {
        message: format!("{message}: line {line} column {column} (char {position})"),
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    index: usize,
}

impl<'a> Parser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, index: 0 }
    }

    fn error(&self, position: usize, message: &str) -> ParseError {
        error_at(self.bytes, position, message)
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.bytes.get(self.index) {
            if matches!(*byte, b' ' | b'\t' | b'\n' | b'\r') {
                self.index += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self) -> Result<Json, ParseError> {
        self.skip_whitespace();
        let Some(byte) = self.bytes.get(self.index).copied() else {
            return Err(self.error(self.index, "unexpected end of data"));
        };
        match byte {
            b'n' => {
                self.parse_literal(b"null", "null")?;
                Ok(Json::Null)
            }
            b't' => {
                self.parse_literal(b"true", "true")?;
                Ok(Json::Bool(true))
            }
            b'f' => {
                self.parse_literal(b"false", "false")?;
                Ok(Json::Bool(false))
            }
            b'"' => Ok(Json::Str(self.parse_string()?)),
            b'[' => self.parse_array(),
            b'{' => self.parse_object(),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(self.error(self.index, "unexpected character, expected a JSON value")),
        }
    }

    fn parse_literal(&mut self, literal: &[u8], name: &str) -> Result<(), ParseError> {
        let start = self.index;
        if self.bytes.len() < start + literal.len()
            || &self.bytes[start..start + literal.len()] != literal
        {
            return Err(self.error(start, &format!("invalid literal, expected '{name}'")));
        }
        self.index += literal.len();
        Ok(())
    }

    fn parse_array(&mut self) -> Result<Json, ParseError> {
        self.index += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.index) == Some(&b']') {
            self.index += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_whitespace();
            match self.bytes.get(self.index).copied() {
                Some(b',') => {
                    let comma = self.index;
                    self.index += 1;
                    self.skip_whitespace();
                    if self.bytes.get(self.index) == Some(&b']') {
                        return Err(self.error(comma, "trailing comma is not allowed"));
                    }
                }
                Some(b']') => {
                    self.index += 1;
                    return Ok(Json::Arr(items));
                }
                Some(_) => {
                    return Err(self.error(self.index, "unexpected character, expected ',' or ']'"))
                }
                None => return Err(self.error(self.index, "unexpected end of data")),
            }
        }
    }

    fn parse_object(&mut self) -> Result<Json, ParseError> {
        self.index += 1;
        let mut entries: Vec<(String, Json)> = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.index) == Some(&b'}') {
            self.index += 1;
            return Ok(Json::Obj(entries));
        }
        loop {
            self.skip_whitespace();
            if self.bytes.get(self.index) != Some(&b'"') {
                return Err(self.error(self.index, "unexpected character, expected a string key"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.bytes.get(self.index) != Some(&b':') {
                return Err(self.error(self.index, "unexpected character, expected ':'"));
            }
            self.index += 1;
            let value = self.parse_value()?;
            if let Some(existing) = entries.iter_mut().find(|(name, _)| *name == key) {
                existing.1 = value;
            } else {
                entries.push((key, value));
            }
            self.skip_whitespace();
            match self.bytes.get(self.index).copied() {
                Some(b',') => {
                    let comma = self.index;
                    self.index += 1;
                    self.skip_whitespace();
                    if self.bytes.get(self.index) == Some(&b'}') {
                        return Err(self.error(comma, "trailing comma is not allowed"));
                    }
                }
                Some(b'}') => {
                    self.index += 1;
                    return Ok(Json::Obj(entries));
                }
                Some(_) => {
                    return Err(self.error(self.index, "unexpected character, expected ',' or '}'"))
                }
                None => return Err(self.error(self.index, "unexpected end of data")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, ParseError> {
        self.index += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(byte) = self.bytes.get(self.index).copied() else {
                return Err(self.error(self.index, "unexpected end of data"));
            };
            match byte {
                b'"' => {
                    self.index += 1;
                    return String::from_utf8(out)
                        .map_err(|_| self.error(self.index, "invalid UTF-8 in string"));
                }
                b'\\' => {
                    let escape_start = self.index;
                    self.index += 1;
                    let Some(escape) = self.bytes.get(self.index).copied() else {
                        return Err(self.error(self.index, "unexpected end of data"));
                    };
                    self.index += 1;
                    match escape {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let (first, first_start) = self.parse_hex4()?;
                            let scalar = if (0xd800..=0xdbff).contains(&first) {
                                let save = self.index;
                                if self.bytes.get(self.index) == Some(&b'\\')
                                    && self.bytes.get(self.index + 1) == Some(&b'u')
                                {
                                    self.index += 2;
                                    let (second, _) = self.parse_hex4()?;
                                    if !(0xdc00..=0xdfff).contains(&second) {
                                        return Err(
                                            self.error(first_start, "no low surrogate in string")
                                        );
                                    }
                                    0x10000
                                        + (((first as u32) - 0xd800) << 10)
                                        + ((second as u32) - 0xdc00)
                                } else {
                                    self.index = save;
                                    return Err(
                                        self.error(first_start, "no low surrogate in string")
                                    );
                                }
                            } else if (0xdc00..=0xdfff).contains(&first) {
                                return Err(self.error(first_start, "no low surrogate in string"));
                            } else {
                                first as u32
                            };
                            let character = char::from_u32(scalar).ok_or_else(|| {
                                self.error(escape_start, "invalid unicode escape")
                            })?;
                            let mut buffer = [0u8; 4];
                            out.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
                        }
                        _ => {
                            return Err(self.error(escape_start, "invalid escape character"));
                        }
                    }
                }
                0x00..=0x1f => {
                    return Err(self.error(self.index, "unexpected control character in string"));
                }
                _ => {
                    out.push(byte);
                    self.index += 1;
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<(u16, usize), ParseError> {
        let start = self.index;
        if self.index + 4 > self.bytes.len() {
            return Err(self.error(self.index, "unexpected end of data"));
        }
        let mut value = 0u16;
        for offset in 0..4 {
            let byte = self.bytes[self.index + offset];
            let digit = match byte {
                b'0'..=b'9' => (byte - b'0') as u16,
                b'a'..=b'f' => (byte - b'a' + 10) as u16,
                b'A'..=b'F' => (byte - b'A' + 10) as u16,
                _ => return Err(self.error(start, "invalid unicode escape")),
            };
            value = value * 16 + digit;
        }
        self.index += 4;
        Ok((value, start))
    }

    fn parse_number(&mut self) -> Result<Json, ParseError> {
        let start = self.index;
        if self.bytes.get(self.index) == Some(&b'-') {
            self.index += 1;
        }
        let digits_start = self.index;
        while matches!(self.bytes.get(self.index), Some(b'0'..=b'9')) {
            self.index += 1;
        }
        if self.index == digits_start {
            return Err(self.error(start, "no digit after sign"));
        }
        if self.bytes[digits_start] == b'0' && self.index - digits_start > 1 {
            return Err(self.error(start, "number with leading zero is not allowed"));
        }
        if self.bytes.get(self.index) == Some(&b'.') {
            self.index += 1;
            let fraction_start = self.index;
            while matches!(self.bytes.get(self.index), Some(b'0'..=b'9')) {
                self.index += 1;
            }
            if self.index == fraction_start {
                return Err(self.error(self.index, "unexpected end of data"));
            }
        }
        if matches!(self.bytes.get(self.index), Some(b'e' | b'E')) {
            self.index += 1;
            if matches!(self.bytes.get(self.index), Some(b'+' | b'-')) {
                self.index += 1;
            }
            let exponent_start = self.index;
            while matches!(self.bytes.get(self.index), Some(b'0'..=b'9')) {
                self.index += 1;
            }
            if self.index == exponent_start {
                return Err(self.error(self.index, "unexpected end of data"));
            }
        }
        let text =
            std::str::from_utf8(&self.bytes[start..self.index]).expect("number grammar is ASCII");
        let is_integer_token = !text.contains(['.', 'e', 'E']);
        if is_integer_token {
            if let Ok(value) = text.parse::<i128>() {
                if value >= i64::MIN as i128 && value <= u64::MAX as i128 {
                    return Ok(Json::Int(value));
                }
            }
        }
        let value: f64 = text
            .parse()
            .map_err(|_| self.error(start, "invalid number"))?;
        if !value.is_finite() {
            return Err(self.error(start, "number is infinity when parsed as double"));
        }
        Ok(Json::Num(value))
    }
}

fn parse(bytes: &[u8]) -> Result<Json, ParseError> {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(error_at(
            bytes,
            0,
            "UTF-8 byte order mark (BOM) is not supported",
        ));
    }
    let mut parser = Parser::new(bytes);
    parser.skip_whitespace();
    if parser.index == bytes.len() {
        return Err(error_at(bytes, 0, "Input is a zero-length, empty document"));
    }
    let value = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.index != bytes.len() {
        return Err(parser.error(parser.index, "unexpected content after document"));
    }
    Ok(value)
}

fn dump(value: &Json) -> String {
    let mut out = String::new();
    dump_into(value, &mut out);
    out
}

fn dump_into(value: &Json, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Int(number) => out.push_str(&number.to_string()),
        Json::Num(number) => out.push_str(&orjson_float(*number)),
        Json::Str(text) => dump_string(text, out),
        Json::Arr(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                dump_into(item, out);
            }
            out.push(']');
        }
        Json::Obj(entries) => {
            out.push('{');
            for (index, (name, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                dump_string(name, out);
                out.push(':');
                dump_into(item, out);
            }
            out.push('}');
        }
    }
}

fn dump_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{00}'..='\u{1f}' => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            _ => out.push(character),
        }
    }
    out.push('"');
}

fn pretty_into(value: &Json, out: &mut String, indent: Option<usize>, level: usize) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Int(number) => out.push_str(&number.to_string()),
        Json::Num(number) => {
            if number.fract() == 0.0 && number.abs() < 1e15 {
                out.push_str(&format!("{}", *number as i64));
            } else {
                out.push_str(&format!("{number}"));
            }
        }
        Json::Str(text) => pretty_string(text, out),
        Json::Arr(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                pretty_newline(out, indent, level + 1);
                pretty_into(item, out, indent, level + 1);
            }
            pretty_close(out, indent, level);
            out.push(']');
        }
        Json::Obj(entries) => {
            if entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (index, (name, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                pretty_newline(out, indent, level + 1);
                pretty_string(name, out);
                out.push_str(": ");
                pretty_into(item, out, indent, level + 1);
            }
            pretty_close(out, indent, level);
            out.push('}');
        }
    }
}

fn pretty_newline(out: &mut String, indent: Option<usize>, level: usize) {
    out.push('\n');
    if let Some(width) = indent {
        for _ in 0..width * level {
            out.push(' ');
        }
    }
}

fn pretty_close(out: &mut String, indent: Option<usize>, level: usize) {
    if indent.is_some() {
        pretty_newline(out, indent, level);
    }
}

fn pretty_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
}

fn shortest_digits(value: f64) -> (Vec<u8>, i32) {
    let formatted = format!("{:e}", value.abs());
    let (mantissa, exponent) = formatted
        .split_once('e')
        .expect("LowerExp always contains an exponent");
    let digits: Vec<u8> = mantissa.bytes().filter(|byte| *byte != b'.').collect();
    let exponent: i32 = exponent.parse().expect("integer exponent");
    (digits, exponent)
}

fn decimal_from_digits(digits: &[u8], exponent: i32) -> Vec<u8> {
    let mut out = Vec::new();
    if exponent >= 0 {
        let integer_len = exponent as usize + 1;
        if digits.len() <= integer_len {
            out.extend_from_slice(digits);
            out.extend(std::iter::repeat_n(b'0', integer_len - digits.len()));
            out.extend_from_slice(b".0");
        } else {
            out.extend_from_slice(&digits[..integer_len]);
            out.push(b'.');
            out.extend_from_slice(&digits[integer_len..]);
        }
    } else {
        out.extend_from_slice(b"0.");
        out.extend(std::iter::repeat_n(b'0', (-exponent - 1) as usize));
        out.extend_from_slice(digits);
    }
    out
}

fn scientific_from_digits(digits: &[u8], exponent: i32) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(digits[0]);
    if digits.len() > 1 {
        out.push(b'.');
        out.extend_from_slice(&digits[1..]);
    }
    out.push(b'e');
    if exponent >= 0 {
        out.push(b'+');
    } else {
        out.push(b'-');
    }
    out.extend_from_slice(exponent.unsigned_abs().to_string().as_bytes());
    out
}

fn orjson_float(value: f64) -> String {
    if value.is_nan() {
        return "null".to_string();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-1e999".to_string()
        } else {
            "1e999".to_string()
        };
    }
    let negative = value.is_sign_negative();
    if value == 0.0 {
        return if negative { "-0.0" } else { "0.0" }.to_string();
    }
    let (digits, exponent) = shortest_digits(value);
    let mut out = Vec::new();
    if negative {
        out.push(b'-');
    }
    if (-5..16).contains(&exponent) {
        out.extend_from_slice(&decimal_from_digits(&digits, exponent));
    } else {
        out.extend_from_slice(&scientific_from_digits(&digits, exponent));
    }
    String::from_utf8(out).expect("ASCII digits")
}
