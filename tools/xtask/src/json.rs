//! A JSON reader, enough for what `cargo metadata` prints: this crate takes no dependency.

/// A JSON value. The numbers stay text: no task reads one.
#[derive(Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Reads `source`, which holds one value and nothing after it.
    pub fn parse(source: &str) -> Result<Json, String> {
        let mut reader = Reader { source, at: 0 };
        let value = reader.value()?;
        reader.blanks();
        if reader.at < source.len() {
            return Err(reader.error("the end"));
        }
        Ok(value)
    }

    /// The value of `key`, when this is an object that has it.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Json::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The values of a list; none when this is not one.
    pub fn list(&self) -> &[Json] {
        match self {
            Json::List(values) => values,
            _ => &[],
        }
    }
}

struct Reader<'a> {
    source: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn error(&self, wanted: &str) -> String {
        format!("JSON: {wanted} expected at byte {}", self.at)
    }

    fn rest(&self) -> &str {
        &self.source[self.at..]
    }

    fn blanks(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Takes `token` after the blanks, or takes nothing.
    fn take(&mut self, token: &str) -> bool {
        self.blanks();
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.take(token) {
            Ok(())
        } else {
            Err(self.error(&format!("`{token}`")))
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.blanks();
        for (word, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if self.take(word) {
                return Ok(value);
            }
        }
        match self.rest().chars().next() {
            Some('"') => self.string().map(Json::Text),
            Some('[') => {
                let mut values = Vec::new();
                self.items("[", "]", |reader| {
                    values.push(reader.value()?);
                    Ok(())
                })?;
                Ok(Json::List(values))
            }
            Some('{') => {
                let mut fields = Vec::new();
                self.items("{", "}", |reader| {
                    reader.blanks();
                    let key = reader.string()?;
                    reader.expect(":")?;
                    fields.push((key, reader.value()?));
                    Ok(())
                })?;
                Ok(Json::Object(fields))
            }
            Some('-' | '0'..='9') => {
                let rest = self.rest();
                let end = rest
                    .find(|c: char| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E'))
                    .unwrap_or(rest.len());
                let number = rest[..end].to_string();
                self.at += end;
                Ok(Json::Number(number))
            }
            _ => Err(self.error("a value")),
        }
    }

    /// Reads what stands between `open` and `close`, its items split by commas.
    fn items(
        &mut self,
        open: &str,
        close: &str,
        mut item: impl FnMut(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        self.expect(open)?;
        if self.take(close) {
            return Ok(());
        }
        loop {
            item(self)?;
            if self.take(close) {
                return Ok(());
            }
            self.expect(",")?;
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if !self.rest().starts_with('"') {
            return Err(self.error("a string"));
        }
        self.at += 1;
        let mut text = String::new();
        loop {
            let c = self.next()?;
            match c {
                '"' => return Ok(text),
                '\\' => {
                    let escaped = self.next()?;
                    text.push(match escaped {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'u' => self.unicode()?,
                        other => other,
                    });
                }
                c => text.push(c),
            }
        }
    }

    fn next(&mut self) -> Result<char, String> {
        let c = self
            .rest()
            .chars()
            .next()
            .ok_or_else(|| self.error("the end of a string"))?;
        self.at += c.len_utf8();
        Ok(c)
    }

    /// The character of a `\u` escape, whose second half follows when it takes two.
    fn unicode(&mut self) -> Result<char, String> {
        let high = self.hex()?;
        let code = if (0xd800..0xdc00).contains(&high) && self.rest().starts_with("\\u") {
            self.at += 2;
            let low = self.hex()?;
            0x10000 + ((high - 0xd800) << 10) + (low.wrapping_sub(0xdc00) & 0x3ff)
        } else {
            high
        };
        Ok(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn hex(&mut self) -> Result<u32, String> {
        let code = self
            .rest()
            .get(..4)
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .ok_or_else(|| self.error("four hexadecimal digits"))?;
        self.at += 4;
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_values_are_read_with_their_blanks() {
        let json = Json::parse(
            " { \"a\" : [ 1 , -2.5e3, true, null ] , \"b\": { \"c\": \"d\" }, \"e\": [] } ",
        )
        .unwrap();
        assert_eq!(
            json.get("a").unwrap().list(),
            [
                Json::Number("1".into()),
                Json::Number("-2.5e3".into()),
                Json::Bool(true),
                Json::Null
            ]
        );
        let c = json.get("b").and_then(|b| b.get("c"));
        assert_eq!(c.and_then(Json::text), Some("d"));
        assert!(json.get("e").unwrap().list().is_empty());
        assert_eq!(json.get("f"), None);
    }

    #[test]
    fn the_escapes_of_a_string_are_undone() {
        let json = Json::parse(r#""a\"b\\c\/d\n\u00e9\ud83d\ude00 é""#).unwrap();
        assert_eq!(json.text(), Some("a\"b\\c/d\né😀 é"));
    }

    #[test]
    fn what_is_cut_short_or_followed_by_more_is_refused() {
        for wrong in [
            "",
            "{",
            "[1",
            "[1,]",
            "{\"a\"}",
            "\"a",
            "\"\\u12\"",
            "1 2",
            "nul",
        ] {
            assert!(Json::parse(wrong).is_err(), "{wrong:?}");
        }
    }
}
