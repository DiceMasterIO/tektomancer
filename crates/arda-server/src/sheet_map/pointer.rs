//! JSON Pointer (RFC 6901) parsing, writing and removal for the mapping
//! layer. Reads use `serde_json::Value::pointer`.

use serde_json::{Map, Value};

/// The reference tokens of `ptr`, unescaped (`~1` is `/`, `~0` is `~`).
///
/// # Errors
/// A pointer that is neither `""` nor starts with `/`, or a bad escape.
pub fn tokens(ptr: &str) -> Result<Vec<String>, String> {
    if ptr.is_empty() {
        return Ok(Vec::new());
    }
    let Some(rest) = ptr.strip_prefix('/') else {
        return Err(format!("pointer {ptr:?} must be empty or start with '/'"));
    };
    rest.split('/')
        .map(|t| {
            let mut out = String::with_capacity(t.len());
            let mut chars = t.chars();
            while let Some(c) = chars.next() {
                if c == '~' {
                    match chars.next() {
                        Some('0') => out.push('~'),
                        Some('1') => out.push('/'),
                        _ => return Err(format!("pointer {ptr:?} has a bad '~' escape")),
                    }
                } else {
                    out.push(c);
                }
            }
            Ok(out)
        })
        .collect()
}

/// An output pointer: non-empty and well formed.
///
/// # Errors
/// As [`tokens`], or the empty pointer.
pub fn target(ptr: &str) -> Result<Vec<String>, String> {
    let t = tokens(ptr)?;
    if t.is_empty() {
        return Err("`to` must name a location below the root, not \"\"".into());
    }
    Ok(t)
}

fn index(token: &str, len: usize, ptr: &str) -> Result<usize, String> {
    if token == "-" {
        return Ok(len);
    }
    let canonical = token == "0" || (!token.starts_with('0') && !token.is_empty());
    match token.parse::<usize>() {
        Ok(i) if canonical && i <= len => Ok(i),
        Ok(i) if canonical => Err(format!(
            "{ptr}: index {i} is past the end of an array of {len}"
        )),
        _ => Err(format!("{ptr}: {token:?} is not an array index")),
    }
}

/// The empty container a pointer's token `next` is written in.
fn container_for(next: &str) -> Value {
    if next == "-" || next.bytes().all(|b| b.is_ascii_digit()) && !next.is_empty() {
        Value::Array(Vec::new())
    } else {
        Value::Object(Map::new())
    }
}

/// Writes `value` at `ptr` in `out`, creating missing objects and arrays
/// (an array when the next token is an index or `-`; `null` on the way is
/// replaced). With `append`, an array value extends an array already there.
///
/// # Errors
/// A malformed pointer, an index past the end, or a scalar on the path.
pub fn write(out: &mut Value, ptr: &str, value: Value, append: bool) -> Result<(), String> {
    let mut cur = out;
    for tok in target(ptr)? {
        if cur.is_null() {
            *cur = container_for(&tok);
        }
        cur = match cur {
            Value::Object(map) => map.entry(tok).or_insert(Value::Null),
            Value::Array(items) => {
                let at = index(&tok, items.len(), ptr)?;
                if at == items.len() {
                    items.push(Value::Null);
                }
                &mut items[at]
            }
            other => return Err(format!("{ptr}: cannot write below a {} value", kind(other))),
        };
    }
    match (cur, value) {
        (Value::Array(have), Value::Array(more)) if append => have.extend(more),
        (slot, value) => *slot = value,
    }
    Ok(())
}

/// Removes the value at `ptr`; a missing location is left alone.
///
/// # Errors
/// A malformed pointer.
pub fn remove(out: &mut Value, ptr: &str) -> Result<(), String> {
    let toks = target(ptr)?;
    let Some((last, path)) = toks.split_last() else {
        return Ok(());
    };
    let mut cur = out;
    for tok in path {
        let next = match cur {
            Value::Object(map) => map.get_mut(tok.as_str()),
            Value::Array(items) => tok.parse::<usize>().ok().and_then(|i| items.get_mut(i)),
            _ => None,
        };
        match next {
            Some(v) => cur = v,
            None => return Ok(()),
        }
    }
    match cur {
        Value::Object(map) => {
            map.remove(last.as_str());
        }
        Value::Array(items) => {
            if let Some(i) = last.parse::<usize>().ok().filter(|&i| i < items.len()) {
                items.remove(i);
            }
        }
        _ => {}
    }
    Ok(())
}

/// A JSON type name for messages.
#[must_use]
pub fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
