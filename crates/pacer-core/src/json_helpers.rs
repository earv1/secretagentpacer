use chrono::{DateTime, Utc};
use serde_json::Value;

pub fn value_as_f64(value: Option<&Value>) -> Option<f64> {
    let v = value?;
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

pub fn value_as_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

pub fn parse_iso8601(s: &str) -> Option<DateTime<Utc>> {
    if s.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn from_epoch(d: f64) -> Option<DateTime<Utc>> {
    if !d.is_finite() {
        return None;
    }
    let secs_f64 = if d > 1e12 { d / 1000.0 } else { d };
    let secs = secs_f64.trunc() as i64;
    let nanos = ((secs_f64.fract()) * 1_000_000_000.0).round() as i64;
    let (adj_secs, adj_nanos) = if nanos < 0 {
        (secs - 1, (nanos + 1_000_000_000) as u32)
    } else if nanos >= 1_000_000_000 {
        (secs + 1, (nanos - 1_000_000_000) as u32)
    } else {
        (secs, nanos as u32)
    };
    DateTime::from_timestamp(adj_secs, adj_nanos)
}

pub fn epoch_or_iso(value: Option<&Value>) -> Option<DateTime<Utc>> {
    let v = value?;
    match v {
        Value::String(s) => parse_iso8601(s).or_else(|| s.trim().parse::<f64>().ok().and_then(from_epoch)),
        Value::Number(_) => value_as_f64(Some(v)).and_then(from_epoch),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathToken {
    Key(String),
    Index(isize),
}

pub fn json_path_extract<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokenize(trimmed)?;
    let mut current = root;
    for token in tokens {
        match token {
            PathToken::Key(key) => {
                let obj = current.as_object()?;
                let next = obj.get(&key)?;
                if next.is_null() {
                    return None;
                }
                current = next;
            }
            PathToken::Index(idx) => {
                let arr = current.as_array()?;
                if arr.is_empty() {
                    return None;
                }
                let len = arr.len() as isize;
                let resolved = if idx < 0 { len + idx } else { idx };
                if resolved < 0 || resolved >= len {
                    return None;
                }
                let next = &arr[resolved as usize];
                if next.is_null() {
                    return None;
                }
                current = next;
            }
        }
    }
    Some(current)
}

fn tokenize(raw: &str) -> Option<Vec<PathToken>> {
    let mut s = raw;
    if s == "$" {
        return Some(Vec::new());
    }
    if let Some(rest) = s.strip_prefix("$.") {
        s = rest;
    } else if let Some(rest) = s.strip_prefix('$') {
        s = rest;
    }

    let chars: Vec<char> = s.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '.' {
            i += 1;
            continue;
        }
        if ch == '[' {
            i += 1;
            if i >= chars.len() {
                return None;
            }
            if chars[i] == '"' || chars[i] == '\'' {
                let quote = chars[i];
                i += 1;
                let mut key = String::new();
                while i < chars.len() && chars[i] != quote {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        key.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    key.push(chars[i]);
                    i += 1;
                }
                if i >= chars.len() || chars[i] != quote {
                    return None;
                }
                i += 1;
                if i >= chars.len() || chars[i] != ']' {
                    return None;
                }
                i += 1;
                tokens.push(PathToken::Key(key));
            } else {
                let start = i;
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                if i >= chars.len() || chars[i] != ']' {
                    return None;
                }
                let num_str: String = chars[start..i].iter().collect();
                let idx = num_str.trim().parse::<isize>().ok()?;
                i += 1;
                tokens.push(PathToken::Index(idx));
            }
        } else {
            let start = i;
            while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                i += 1;
            }
            let key: String = chars[start..i].iter().collect();
            if !key.is_empty() {
                tokens.push(PathToken::Key(key));
            }
        }
    }

    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_path_extract_supports_dots_brackets_and_negative_indices() {
        let root = json!({
            "data": {
                "usage": [
                    { "pct": 12.5 },
                    { "pct": 42.0 }
                ]
            },
            "rate.limit": { "used": 80 }
        });
        assert_eq!(json_path_extract(&root, "$.data.usage[0].pct"), Some(&json!(12.5)));
        assert_eq!(json_path_extract(&root, "data.usage[-1].pct"), Some(&json!(42.0)));
        assert_eq!(json_path_extract(&root, "[\"rate.limit\"].used"), Some(&json!(80)));
    }
}
