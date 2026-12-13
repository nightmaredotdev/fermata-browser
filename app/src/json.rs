//! JSON, read and written by Fermata itself: the engine's protocol replies, the files it
//! keeps (preferences, kept sign-ins, the engine's own settings) and KeePassXC's messages.
//! A general library (serde_json) was about 40 KB of the exe for these few needs.
//!
//! Objects keep their keys in order, and numbers keep the text they were read as, so a
//! file read and written back (the engine's settings) changes only what Fermata changed.

/// Objects: keys in the order read or added.
pub type Map = Vec<(String, Value)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    /// The number as written.
    Number(Box<str>),
    String(String),
    Array(Vec<Value>),
    Object(Map),
}

static NULL: Value = Value::Null;

impl Value {
    /// The value of `key` in an object.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_object()?
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        match self {
            Value::Object(map) => map
                .iter_mut()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// Takes the value out, leaving null.
    pub fn take(&mut self) -> Value {
        std::mem::take(self)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(text) => number(text),
            _ => None,
        }
    }

    /// A whole number (written as one, or as a float with no fraction).
    pub fn as_i64(&self) -> Option<i64> {
        let Value::Number(text) = self else {
            return None;
        };
        text.parse().ok().or_else(|| {
            let value = number(text)?;
            (value.fract() == 0.0 && value.abs() < 9.2e18).then_some(value as i64)
        })
    }

    pub fn as_u64(&self) -> Option<u64> {
        self.as_i64().and_then(|value| u64::try_from(value).ok())
    }

    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(list) => Some(list),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Map> {
        match self {
            Value::Object(map) => Some(map),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Map> {
        match self {
            Value::Object(map) => Some(map),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Value::Number(_))
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Value::Object(_))
    }

    /// The value as JSON text, without spaces. Written straight into one string (through
    /// `Display` it would be built, then copied).
    #[allow(clippy::inherent_to_string)]
    pub fn to_string(&self) -> String {
        let mut text = String::new();
        self.write(&mut text);
        text
    }

    fn write(&self, out: &mut String) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Value::Number(text) => out.push_str(text),
            Value::String(text) => write_string(text, out),
            Value::Array(list) => {
                out.push('[');
                for (index, value) in list.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    value.write(out);
                }
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                for (index, (key, value)) in map.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_string(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

impl std::ops::Index<&str> for Value {
    type Output = Value;
    /// Null for a missing key or what is not an object.
    fn index(&self, key: &str) -> &Value {
        self.get(key).unwrap_or(&NULL)
    }
}

impl std::ops::Index<usize> for Value {
    type Output = Value;
    fn index(&self, index: usize) -> &Value {
        self.as_array()
            .and_then(|list| list.get(index))
            .unwrap_or(&NULL)
    }
}

impl std::ops::IndexMut<&str> for Value {
    /// The value at `key`, added as null if missing; what is not an object becomes one.
    fn index_mut(&mut self, key: &str) -> &mut Value {
        if !self.is_object() {
            *self = Value::Object(Map::new());
        }
        let Value::Object(map) = self else {
            unreachable!()
        };
        let index = match map.iter().position(|(name, _)| name == key) {
            Some(index) => index,
            None => {
                map.push((key.to_owned(), Value::Null));
                map.len() - 1
            }
        };
        &mut map[index].1
    }
}

impl PartialEq<bool> for Value {
    fn eq(&self, other: &bool) -> bool {
        self.as_bool() == Some(*other)
    }
}

impl PartialEq<&str> for Value {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}

impl PartialEq<i64> for Value {
    fn eq(&self, other: &i64) -> bool {
        self.as_i64() == Some(*other)
    }
}

/// What `json!` takes: Rust values written as JSON.
pub trait ToJson {
    fn to_json(&self) -> Value;
}

impl ToJson for Value {
    fn to_json(&self) -> Value {
        self.clone()
    }
}

impl ToJson for str {
    fn to_json(&self) -> Value {
        Value::String(self.to_owned())
    }
}

impl ToJson for String {
    fn to_json(&self) -> Value {
        Value::String(self.clone())
    }
}

impl ToJson for bool {
    fn to_json(&self) -> Value {
        Value::Bool(*self)
    }
}

impl ToJson for f64 {
    fn to_json(&self) -> Value {
        float(*self)
    }
}

macro_rules! whole_numbers {
    ($($kind:ty),*) => {$(
        impl ToJson for $kind {
            fn to_json(&self) -> Value {
                Value::Number(self.to_string().into())
            }
        }
    )*};
}
whole_numbers!(u8, i32, i64, u32, u64, usize);

impl<T: ToJson + ?Sized> ToJson for &T {
    fn to_json(&self) -> Value {
        (**self).to_json()
    }
}

impl<T: ToJson> ToJson for Option<T> {
    fn to_json(&self) -> Value {
        self.as_ref().map_or(Value::Null, ToJson::to_json)
    }
}

impl<T: ToJson> ToJson for [T] {
    fn to_json(&self) -> Value {
        Value::Array(self.iter().map(ToJson::to_json).collect())
    }
}

impl<T: ToJson> ToJson for Vec<T> {
    fn to_json(&self) -> Value {
        self.as_slice().to_json()
    }
}

impl<T: ToJson, const N: usize> ToJson for [T; N] {
    fn to_json(&self) -> Value {
        self.as_slice().to_json()
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Value {
        Value::String(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Value {
        Value::String(text)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Value {
        Value::Bool(value)
    }
}

/// A value written as JSON: `json!({ "key": value, "list": [1, x] })`, `json!(null)`.
/// Rust values are borrowed, as `ToJson` takes them.
macro_rules! json {
    (null) => { $crate::json::Value::Null };
    ([]) => { $crate::json::Value::Array(Vec::new()) };
    ([ $($items:tt)+ ]) => { $crate::json::Value::Array($crate::json::json!(@list [] $($items)+)) };
    ({}) => { $crate::json::Value::Object(Vec::new()) };
    ({ $($fields:tt)+ }) => { $crate::json::Value::Object($crate::json::json!(@map [] $($fields)+)) };

    (@list [$($done:expr,)*]) => { vec![$($done,)*] };
    (@list [$($done:expr,)*] null $(, $($rest:tt)*)?) => {
        $crate::json::json!(@list [$($done,)* $crate::json::Value::Null,] $($($rest)*)?)
    };
    (@list [$($done:expr,)*] [$($inner:tt)*] $(, $($rest:tt)*)?) => {
        $crate::json::json!(@list [$($done,)* $crate::json::json!([$($inner)*]),] $($($rest)*)?)
    };
    (@list [$($done:expr,)*] {$($inner:tt)*} $(, $($rest:tt)*)?) => {
        $crate::json::json!(@list [$($done,)* $crate::json::json!({$($inner)*}),] $($($rest)*)?)
    };
    (@list [$($done:expr,)*] $next:expr $(, $($rest:tt)*)?) => {
        $crate::json::json!(@list [$($done,)* $crate::json::ToJson::to_json(&$next),] $($($rest)*)?)
    };

    (@map [$($done:expr,)*]) => { vec![$($done,)*] };
    (@map [$($done:expr,)*] $key:literal : null $(, $($rest:tt)*)?) => {
        $crate::json::json!(@map [$($done,)* (String::from($key), $crate::json::Value::Null),] $($($rest)*)?)
    };
    (@map [$($done:expr,)*] $key:literal : [$($inner:tt)*] $(, $($rest:tt)*)?) => {
        $crate::json::json!(@map [$($done,)* (String::from($key), $crate::json::json!([$($inner)*])),] $($($rest)*)?)
    };
    (@map [$($done:expr,)*] $key:literal : {$($inner:tt)*} $(, $($rest:tt)*)?) => {
        $crate::json::json!(@map [$($done,)* (String::from($key), $crate::json::json!({$($inner)*})),] $($($rest)*)?)
    };
    (@map [$($done:expr,)*] $key:literal : $value:expr $(, $($rest:tt)*)?) => {
        $crate::json::json!(@map [$($done,)* (String::from($key), $crate::json::ToJson::to_json(&$value)),] $($($rest)*)?)
    };

    ($value:expr) => { $crate::json::ToJson::to_json(&$value) };
}
pub(crate) use json;

/// A float as JSON: whole numbers without a fraction, others to six places. (Rust's own
/// float formatting would add kilobytes to the exe.)
fn float(value: f64) -> Value {
    if !value.is_finite() {
        return Value::Null;
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return Value::Number((value as i64).to_string().into());
    }
    if value.abs() >= 1e15 {
        // Past where six places mean anything; the whole part is close enough.
        return Value::Number(format!("{}", value.round() as i128).into());
    }
    let millionths = (value.abs() * 1e6).round() as u64;
    let (whole, mut fraction) = (millionths / 1_000_000, millionths % 1_000_000);
    let mut text = String::new();
    if value < 0.0 && millionths > 0 {
        text.push('-');
    }
    text.push_str(&whole.to_string());
    if fraction > 0 {
        let mut digits = 6;
        while fraction % 10 == 0 {
            fraction /= 10;
            digits -= 1;
        }
        let fraction = fraction.to_string();
        text.push('.');
        for _ in fraction.len()..digits {
            text.push('0');
        }
        text.push_str(&fraction);
    }
    Value::Number(text.into())
}

/// Reads a JSON number's text (already checked by the parser) as a float: the first 19
/// digits exactly, scaled by the exponent. (Rust's own float parsing would add
/// kilobytes to the exe, for a precision no use here needs.)
fn number(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let (negative, mut at) = match bytes.first() {
        Some(b'-') => (true, 1),
        _ => (false, 0),
    };
    let (mut digits, mut count, mut scale) = (0u64, 0, 0i32);
    let mut fraction = false;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'0'..=b'9' => {
                if count < 19 {
                    digits = digits * 10 + u64::from(byte - b'0');
                    if digits > 0 {
                        count += 1;
                    }
                    scale -= i32::from(fraction);
                } else {
                    scale += i32::from(!fraction);
                }
            }
            b'.' => fraction = true,
            b'e' | b'E' => {
                scale = scale.checked_add(text[at + 1..].parse::<i32>().ok()?)?;
                break;
            }
            _ => return None,
        }
        at += 1;
    }
    let mut value = digits as f64;
    // Powers of ten past 10^22 are not exact anyway; stepping keeps them in range.
    while scale > 0 {
        let step = scale.min(22);
        value *= 10f64.powi(step);
        scale -= step;
    }
    while scale < 0 {
        let step = (-scale).min(22);
        value /= 10f64.powi(step);
        scale += step;
    }
    Some(if negative { -value } else { value })
}

fn write_string(text: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                out.push(HEX[c as usize >> 4] as char);
                out.push(HEX[c as usize & 15] as char);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Reads JSON text that is one value (with spaces around it at most).
pub fn parse(text: impl AsRef<[u8]>) -> Option<Value> {
    let text = text.as_ref();
    let mut reader = Reader { text, at: 0 };
    let value = reader.value(0).ok()?;
    reader.space();
    (reader.at == text.len()).then_some(value)
}

/// Reads the first JSON value of `text`: the value and the bytes it took. `Err(true)`:
/// the text ended inside it (more may come); `Err(false)`: it is not JSON.
pub fn parse_first(text: &[u8]) -> Result<(Value, usize), bool> {
    let mut reader = Reader { text, at: 0 };
    let value = reader.value(0)?;
    Ok((value, reader.at))
}

/// Deeper than this is refused (protects the stack).
const MAX_DEPTH: u32 = 128;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    /// The next byte, after spaces. `Err(true)`: the text ended.
    fn peek(&mut self) -> Result<u8, bool> {
        self.space();
        self.text.get(self.at).copied().ok_or(true)
    }

    fn expect(&mut self, byte: u8) -> Result<(), bool> {
        if self.peek()? != byte {
            return Err(false);
        }
        self.at += 1;
        Ok(())
    }

    fn word(&mut self, word: &[u8], value: Value) -> Result<Value, bool> {
        let rest = &self.text[self.at..];
        if rest.starts_with(word) {
            self.at += word.len();
            Ok(value)
        } else if word.starts_with(rest) {
            Err(true)
        } else {
            Err(false)
        }
    }

    fn value(&mut self, depth: u32) -> Result<Value, bool> {
        if depth > MAX_DEPTH {
            return Err(false);
        }
        match self.peek()? {
            b'n' => self.word(b"null", Value::Null),
            b't' => self.word(b"true", Value::Bool(true)),
            b'f' => self.word(b"false", Value::Bool(false)),
            b'"' => self.string().map(Value::String),
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                if self.peek()? == b']' {
                    self.at += 1;
                    return Ok(Value::Array(list));
                }
                loop {
                    list.push(self.value(depth + 1)?);
                    match self.peek()? {
                        b',' => self.at += 1,
                        b']' => {
                            self.at += 1;
                            return Ok(Value::Array(list));
                        }
                        _ => return Err(false),
                    }
                }
            }
            b'{' => {
                self.at += 1;
                let mut map = Map::new();
                if self.peek()? == b'}' {
                    self.at += 1;
                    return Ok(Value::Object(map));
                }
                loop {
                    if self.peek()? != b'"' {
                        return Err(false);
                    }
                    let key = self.string()?;
                    self.expect(b':')?;
                    map.push((key, self.value(depth + 1)?));
                    match self.peek()? {
                        b',' => self.at += 1,
                        b'}' => {
                            self.at += 1;
                            return Ok(Value::Object(map));
                        }
                        _ => return Err(false),
                    }
                }
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(false),
        }
    }

    fn digits(&mut self) -> Result<usize, bool> {
        let start = self.at;
        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        match self.at - start {
            0 if self.at == self.text.len() => Err(true),
            0 => Err(false),
            count => Ok(count),
        }
    }

    fn number(&mut self) -> Result<Value, bool> {
        let start = self.at;
        if self.text[self.at] == b'-' {
            self.at += 1;
        }
        let whole = self.digits()?;
        if whole > 1 && self.text[self.at - whole] == b'0' {
            return Err(false);
        }
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            self.digits()?;
        }
        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        let text = std::str::from_utf8(&self.text[start..self.at]).map_err(|_| false)?;
        Ok(Value::Number(text.into()))
    }

    fn hex(&mut self) -> Result<u32, bool> {
        let digits = self.text.get(self.at..self.at + 4).ok_or(true)?;
        let digits = std::str::from_utf8(digits).map_err(|_| false)?;
        let value = u32::from_str_radix(digits, 16).map_err(|_| false)?;
        self.at += 4;
        Ok(value)
    }

    fn string(&mut self) -> Result<String, bool> {
        self.at += 1;
        let mut bytes = Vec::new();
        loop {
            let byte = *self.text.get(self.at).ok_or(true)?;
            self.at += 1;
            match byte {
                b'"' => return String::from_utf8(bytes).map_err(|_| false),
                b'\\' => {
                    let escape = *self.text.get(self.at).ok_or(true)?;
                    self.at += 1;
                    let c = match escape {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut code = self.hex()?;
                            // A pair of UTF-16 halves makes one character.
                            if (0xD800..0xDC00).contains(&code)
                                && self.text.get(self.at..self.at + 2) == Some(b"\\u")
                            {
                                let at = self.at;
                                self.at += 2;
                                let low = self.hex()?;
                                if (0xDC00..0xE000).contains(&low) {
                                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                } else {
                                    self.at = at;
                                }
                            }
                            char::from_u32(code).unwrap_or('\u{FFFD}')
                        }
                        _ => return Err(false),
                    };
                    let mut buffer = [0; 4];
                    bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
                }
                0..0x20 => return Err(false),
                byte => bytes.push(byte),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_and_write_back_as_they_were() {
        let text = r#"{"a":[1,-2.5,3e2,true,false,null],"b":{"c":"d\"e\\f\nä😀"},"e":0.1}"#;
        let value = parse(text).unwrap();
        assert_eq!(value.to_string(), text);
        assert_eq!(value["a"][1].as_f64(), Some(-2.5));
        assert_eq!(value["a"][2].as_f64(), Some(300.0));
        assert_eq!(value["a"][2].as_i64(), Some(300));
        assert_eq!(value["b"]["c"], "d\"e\\f\nä😀");
        assert!(value["missing"]["deeper"].is_null());
        assert_eq!(value["e"].as_f64(), Some(0.1));
    }

    #[test]
    fn escapes_are_read() {
        let value = parse(r#""ä😀\/\t""#).unwrap();
        assert_eq!(value, "ä😀/\t");
        assert_eq!(parse(r#""\u0001""#).unwrap().to_string(), r#""\u0001""#);
    }

    #[test]
    fn what_is_not_json_is_refused() {
        for text in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "01",
            "tru",
            "\"a",
            "1 2",
            "{\"a\":1}x",
        ] {
            assert!(parse(text).is_none(), "{text}");
        }
        assert!(parse(" [ 1 , {} ] ").is_some());
    }

    #[test]
    fn the_first_value_is_taken_or_more_is_awaited() {
        assert_eq!(parse_first(br#"{"a":1}{"b":2}"#).unwrap().1, 7);
        assert_eq!(parse_first(br#"{"a":"#), Err(true));
        assert_eq!(parse_first(br#"{"a":tr"#), Err(true));
        assert_eq!(parse_first(br#"{"a":x}"#), Err(false));
    }

    #[test]
    fn rust_values_are_written() {
        let name = String::from("x");
        let value = json!({
            "name": name,
            "list": [{ "value": 0.1 }, null, [1, 2], -3],
            "none": Option::<u32>::None,
            "half": -0.5,
            "big": 1e20,
            "small": 0.0000004,
        });
        assert_eq!(
            value.to_string(),
            r#"{"name":"x","list":[{"value":0.1},null,[1,2],-3],"none":null,"half":-0.5,"big":100000000000000000000,"small":0}"#
        );
        assert_eq!(name, "x");
    }

    #[test]
    fn numbers_are_read_closely_enough() {
        for (text, expected) in [
            ("1767225600.123456", 1767225600.123456),
            ("-0.001", -0.001),
            ("12345678901234567890123", 1.2345678901234568e22),
            ("1.5E-3", 0.0015),
            ("0", 0.0),
        ] {
            let read = parse(text).unwrap().as_f64().unwrap();
            assert!((read - expected).abs() <= expected.abs() * 1e-15, "{text}");
        }
    }

    #[test]
    fn keys_are_set_in_place_or_added() {
        let mut value = json!({ "a": 1 });
        value["a"] = json!(2);
        value["b"] = json!("c");
        assert_eq!(value.to_string(), r#"{"a":2,"b":"c"}"#);
        let mut not_object = json!(3);
        not_object["x"] = json!(true);
        assert_eq!(not_object.to_string(), r#"{"x":true}"#);
    }
}
