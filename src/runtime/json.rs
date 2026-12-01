use super::state::*;
use serde_json::value::RawValue;

pub(crate) fn without_comments(text: &str) -> Result<std::borrow::Cow<'_, str>, usize> {
    let bytes = text.as_bytes();
    let mut output = None;
    let mut at = 0;
    let mut quote = None;
    while at < bytes.len() {
        if let Some(delimiter) = quote {
            if bytes[at] == b'\\' { at += 2; continue; }
            if bytes[at] == delimiter { quote = None; }
            at += 1;
            continue;
        }
        if matches!(bytes[at], b'"' | b'\'') {
            quote = Some(bytes[at]);
            at += 1;
            continue;
        }
        let line = bytes.get(at..at + 2) == Some(b"//");
        let block = bytes.get(at..at + 2) == Some(b"/*");
        if !line && !block { at += 1; continue; }
        let start = at;
        at += 2;
        if line {
            while at < bytes.len() && bytes[at] != b'\n' { at += 1; }
        } else {
            while at + 1 < bytes.len() && &bytes[at..at + 2] != b"*/" { at += 1; }
            if at + 1 >= bytes.len() { return Err(start); }
            at += 2;
        }
        let output = output.get_or_insert_with(|| bytes.to_vec());
        for byte in &mut output[start..at] {
            if !matches!(*byte, b'\r' | b'\n') { *byte = b' '; }
        }
    }
    Ok(match output {
        Some(output) => std::borrow::Cow::Owned(String::from_utf8(output).expect("comment masking preserves UTF-8")),
        None => std::borrow::Cow::Borrowed(text),
    })
}

struct Object(Vec<(String, Box<RawValue>)>);

impl<'de> serde::Deserialize<'de> for Object {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Object;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Object, M::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? { entries.push(entry); }
                Ok(Object(entries))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

impl Vm<'_> {
    pub(crate) fn json_raw_to_val(&self, f: &Frame, raw: &RawValue) -> Result<Val, String> {
        let text = raw.get();
        let error = |e: serde_json::Error| format!("json_decode error: {e}");
        match text.as_bytes().first() {
            Some(b'{') => {
                let Object(object) = serde_json::from_str(text).map_err(error)?;
                // The native special-number form is syntax-sensitive: whitespace
                // between the key and colon makes this an ordinary object.
                if object.len() == 1
                    && text[1..].trim_start().starts_with("\"__number__\":")
                    && object[0].0 == "__number__"
                    && let Ok(number) = serde_json::from_str::<String>(object[0].1.get())
                    && let Some(number) = json_number(&number)
                {
                    return Ok(Val::num(number));
                }
                let list = f.push_list(Vec::new());
                // Raw values preserve each nested form's spelling and keep duplicate
                // members from masquerading as a single special-number member.
                for (key, raw) in object {
                    let value = self.json_raw_to_val(f, &raw)?;
                    let key = Val { tag: 0x06, data: self.alloc_string(key) };
                    f.lists().set(list, key, value);
                }
                Ok(Val { tag: 0x28, data: list })
            }
            Some(b'[') => {
                let values: Vec<Box<RawValue>> = serde_json::from_str(text).map_err(error)?;
                let values = values.iter().map(|value| self.json_raw_to_val(f, value)).collect::<Result<Vec<_>, _>>()?;
                Ok(Val { tag: 0x28, data: f.push_list(values) })
            }
            _ => {
                let value = serde_json::from_str(text).map_err(error)?;
                Ok(self.json_to_val(f, &value))
            }
        }
    }
}

fn json_number(text: &str) -> Option<f32> {
    match text {
        "NaN" => Some(f32::NAN),
        "-NaN" => Some(-f32::NAN),
        "Infinity" => Some(f32::INFINITY),
        "-Infinity" => Some(f32::NEG_INFINITY),
        _ => serde_json::from_str::<f64>(text).ok().map(|x| x as f32),
    }
}
