use super::state::{alloc_creation_seq, object_field, Frame, ObjSlot, Val, Vm};
use fancy_regex::{Captures, Regex, RegexBuilder};
use std::cell::RefCell;
use std::collections::HashMap;

pub(crate) struct RegexStore {
    states: RefCell<HashMap<u32, RegexState>>,
    fields: [Option<u32>; 5],
}

struct RegexState {
    engine: Regex,
    global: bool,
    cursor: Option<(Val, usize)>,
}

impl RegexStore {
    pub(crate) fn new(strings: &[String]) -> Self {
        Self {
            states: RefCell::new(HashMap::new()),
            fields: ["name", "match", "group", "index", "next"]
                .map(|name| strings.iter().position(|s| s == name).map(|id| id as u32)),
        }
    }

    pub(crate) fn contains(&self, value: Val) -> bool {
        value.tag == 0x29 && self.states.borrow().contains_key(&value.data)
    }

    pub(crate) fn remove(&self, id: u32) {
        self.states.borrow_mut().remove(&id);
    }

    fn set(&self, f: &Frame, subject: Val, field: usize, value: Val) {
        if let Some(id) = self.fields[field] {
            f.objects.borrow_mut()[subject.data as usize]
                .fields
                .insert(id, value);
        }
    }
}

impl Vm<'_> {
    fn regex_text(&self, text: impl Into<String>) -> Val {
        Val {
            tag: 0x06,
            data: self.alloc_string(text.into()),
        }
    }

    pub(crate) fn regex_new(
        &self,
        f: &Frame,
        src: Option<Val>,
        pattern: Val,
        flags: Val,
    ) -> Result<Val, String> {
        let pattern = self.render_val(&pattern);
        if src.is_none() && flags.tag == 0x2a && matches!(flags.as_f32(), 1.0 | 2.0) {
            let mut quoted = String::with_capacity(pattern.len());
            for c in pattern.chars() {
                match flags.as_f32() {
                    1.0 if r"\.^$|?*+()[]{}".contains(c) => quoted.push('\\'),
                    2.0 if c == '$' => quoted.push('$'),
                    _ => {}
                }
                quoted.push(c);
            }
            return Ok(self.regex_text(quoted));
        }
        let flags = self.render_val(&flags);
        let engine_pattern = translate_pattern(&pattern);
        let engine = RegexBuilder::new(&engine_pattern)
            .case_insensitive(flags.contains('i'))
            .multi_line(flags.contains('m'))
            .build()
            .map_err(|error| {
                if self.boot_progress.is_some() {
                    eprintln!("BOOT-REGEX-ERROR pattern={pattern:?} flags={flags:?}");
                }
                format!("Regex fail: {error}")
            })?;
        // DM 516 rejects named capture extensions and exposes the pattern as name.
        if engine.capture_names().flatten().next().is_some() {
            return Err("Regex fail: ? + * or { follows nothing".into());
        }
        let obj = match src {
            Some(src) if src.tag == 0x29 => src,
            Some(_) => return Err("invalid regex receiver".into()),
            None => {
                if !self.class_paths.iter().any(|p| p == "/regex") {
                    return Err("missing /regex class".into());
                }
                // The same class and `type` setup as every other built-in datum.
                let mut fields = super::state::Fields::default();
                let class_id = self.builtin_class("/regex", &mut fields);
                let mut objects = f.objects.borrow_mut();
                let id = objects.len() as u32;
                objects.push(ObjSlot {
                    class_id,
                    fields,
                    created: alloc_creation_seq(&f.world),
                });
                Val::object(id)
            }
        };
        self.regex_store.states.borrow_mut().insert(
            obj.data,
            RegexState {
                engine,
                global: flags.contains('g'),
                cursor: None,
            },
        );
        self.regex_store.set(f, obj, 0, self.regex_text(pattern));
        // A fresh regex has null state, including `group`. Find() reuses the
        // first group list it allocates so TG's map parser does not grow the
        // list table on every match.
        for field in [1, 2, 3, 4] {
            self.regex_store.set(f, obj, field, Val::null());
        }
        Ok(obj)
    }

    pub(crate) fn regex_find(
        &self,
        f: &Frame,
        subject: Val,
        hay: Val,
        start: Val,
        end: Val,
        chars: bool,
    ) -> Result<Val, String> {
        // The same haystack is passed hundreds of times while TG parses a DMM.
        // `render_val` clones the whole 190 KiB string on every call; a cached Rc
        // turns that into a pointer copy and keeps the parser off the allocator.
        let text = if hay.tag == 0x06 {
            self.string_rc(hay.data)
        } else {
            std::rc::Rc::new(self.render_val(&hay))
        };
        let text = text.as_str();
        let mut states = self.regex_store.states.borrow_mut();
        let state = states.get_mut(&subject.data).ok_or("invalid regex")?;
        let (mut start_byte, end_byte) = bounds(text, start, end, chars);
        if state.global
            && let Some((last, next)) = state.cursor
            && (last == hay || (last.tag == 0x06 && self.string_rc(last.data).as_str() == text))
        {
            start_byte = start_byte.max(next);
        }
        let captures = if start_byte <= end_byte {
            state
                .engine
                .captures_from_pos(&text[..end_byte], start_byte)
                .map_err(|error| format!("Regex fail: {error}"))?
        } else {
            None
        };
        let Some(captures) = captures else {
            state.cursor = None;
            self.regex_store.set(f, subject, 4, Val::null());
            return Ok(Val::num(0.0));
        };
        let matched = captures.get(0).ok_or("missing whole regex match")?;
        let offset = |byte: usize| {
            if chars {
                text[..byte.min(text.len())].chars().count() + byte.saturating_sub(text.len())
            } else {
                byte
            }
        };
        let next = if matched.start() == matched.end() {
            advance(text, matched.end())
        } else {
            matched.end()
        };
        let index = Val::num((offset(matched.start()) + 1) as f32);
        let group = if captures.len() > 1 {
            let entries: Vec<Val> = (1..captures.len())
                .map(|i| {
                    captures
                        .get(i)
                        .filter(|capture| !capture.as_str().is_empty())
                        .map_or_else(Val::null, |capture| self.regex_text(capture.as_str()))
                })
                .collect();
            let existing = self.regex_store.fields[2]
                .and_then(|id| {
                    let objects = f.objects.borrow();
                    object_field(f, objects.get(subject.data as usize)?, id)
                })
                .unwrap_or(Val::null());
            if existing.tag == 0x28 {
                if let Some(list) = f.dmlists.borrow_mut().get_mut(existing.data as usize) {
                    *list = entries;
                }
                existing
            } else {
                Val { tag: 0x28, data: f.push_list(entries) }
            }
        } else {
            Val::null()
        };
        state.cursor = state.global.then_some((hay, next));
        self.regex_store
            .set(f, subject, 1, self.regex_text(matched.as_str()));
        self.regex_store.set(f, subject, 2, group);
        self.regex_store.set(f, subject, 3, index);
        self.regex_store.set(
            f,
            subject,
            4,
            if state.global {
                Val::num((offset(next) + 1) as f32)
            } else {
                Val::null()
            },
        );
        Ok(index)
    }

    pub(crate) fn regex_replace(
        &self,
        subject: Val,
        hay: Val,
        replacement: Val,
        start: Val,
        end: Val,
        chars: bool,
    ) -> Result<Val, String> {
        let text = self.render_val(&hay);
        let replacement = self.render_val(&replacement);
        let states = self.regex_store.states.borrow();
        let state = states.get(&subject.data).ok_or("invalid regex")?;
        let (mut search, end) = bounds(&text, start, end, chars);
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        while search <= end {
            let Some(captures) = state
                .engine
                .captures_from_pos(&text[..end], search)
                .map_err(|error| format!("Regex fail: {error}"))?
            else {
                break;
            };
            let matched = captures.get(0).ok_or("missing whole regex match")?;
            out.push_str(&text[copied..matched.start()]);
            expand(&mut out, &captures, &replacement);
            copied = matched.end();
            if !state.global {
                break;
            }
            search = if matched.start() == copied {
                advance(&text, copied)
            } else {
                copied
            };
        }
        out.push_str(&text[copied..]);
        // Replace() does not change the regex state. A fresh regex's group is
        // null, while a regex that has run Find() keeps that match's state.
        Ok(self.regex_text(out))
    }
}

// BYOND uses ASCII letters for these two escapes, including inside classes.
fn translate_pattern(pattern: &str) -> String {
    let mut translated = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('l') => translated.push_str("[A-Za-z]"),
                Some('L') => translated.push_str("[^A-Za-z]"),
                Some(escaped) => {
                    translated.push('\\');
                    translated.push(escaped);
                }
                None => translated.push('\\'),
            }
        } else {
            match c {
                // DM reads an opening bracket inside a class as a literal.
                // The Rust regex parser would interpret it as a nested set.
                '[' if in_class => translated.push('\\'),
                '[' => in_class = true,
                ']' => in_class = false,
                _ => {}
            }
            translated.push(c);
        }
    }
    translated
}

fn advance(text: &str, byte: usize) -> usize {
    byte + text[byte..].chars().next().map_or(1, char::len_utf8)
}

fn bounds(text: &str, start: Val, end: Val, chars: bool) -> (usize, usize) {
    let convert = |index: usize, is_end: bool| {
        if chars {
            return text
                .char_indices()
                .map(|(byte, _)| byte)
                .chain(std::iter::once(text.len()))
                .nth(index)
                .unwrap_or(if is_end { text.len() } else { text.len() + 1 });
        }
        let mut byte = index.min(text.len());
        while !text.is_char_boundary(byte) {
            byte += 1;
        }
        if !is_end && index > text.len() {
            text.len() + 1
        } else {
            byte
        }
    };
    let start = start.as_f32() as i64;
    let end = end.as_f32() as i64;
    let start = convert(start.saturating_sub(1).max(0) as usize, false);
    let end = if end <= 0 {
        text.len()
    } else {
        convert(end as usize - 1, true)
    };
    (start, end)
}

fn expand(out: &mut String, captures: &Captures<'_, str>, replacement: &str) {
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            match chars.peek().copied() {
                Some('$') => {
                    chars.next();
                }
                Some(d @ '0'..='9') => {
                    chars.next();
                    if let Some(group) = captures.get((d as u8 - b'0') as usize) {
                        out.push_str(group.as_str());
                    }
                    continue;
                }
                _ => {}
            }
        }
        out.push(c);
    }
}
