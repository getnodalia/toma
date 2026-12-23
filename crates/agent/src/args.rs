//! Reading a tool's input: an agent's numbers are checked before they reach the project, and the
//! message says what was expected.

use serde_json::Value;

/// No sequence is longer than this, in seconds.
pub const LONGEST: f64 = 24.0 * 3600.0;

pub fn text<'v>(input: &'v Value, key: &str) -> Result<Option<&'v str>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("`{key}` must be text")),
    }
}

pub fn flag(input: &Value, key: &str) -> Result<Option<bool>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("`{key}` must be true or false")),
    }
}

/// A number between `low` and `high`.
pub fn number(input: &Value, key: &str, low: f64, high: f64) -> Result<Option<f64>, String> {
    let Some(v) = input.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    match v.as_f64().filter(|n| n.is_finite() && *n >= low && *n <= high) {
        Some(n) => Ok(Some(n)),
        None => Err(format!("`{key}` must be a number from {low} to {high}")),
    }
}

/// A time or a length in seconds.
pub fn seconds(input: &Value, key: &str) -> Result<Option<f64>, String> {
    number(input, key, 0.0, LONGEST)
}

/// The entries of a list, at most `most` of them.
pub fn list<'v>(input: &'v Value, key: &str, most: usize) -> Result<&'v [Value], String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(a)) if a.len() <= most => Ok(a),
        Some(Value::Array(a)) => Err(format!("`{key}` holds {} entries and takes at most {most}: use more than one call", a.len())),
        Some(_) => Err(format!("`{key}` must be a list")),
    }
}

/// `#rrggbb` or `#rrggbbaa`.
pub fn color<'v>(input: &'v Value, key: &str) -> Result<Option<&'v str>, String> {
    let Some(c) = text(input, key)? else { return Ok(None) };
    let digits = c.strip_prefix('#').unwrap_or("");
    if matches!(digits.len(), 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(Some(c))
    } else {
        Err(format!("`{key}` must be a colour such as \"#ffcc00\""))
    }
}

/// Seconds as a model reads them: three decimals at most.
pub fn round(seconds: f64) -> f64 {
    (seconds * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_checked() {
        assert_eq!(seconds(&json!({"at": 2.5}), "at"), Ok(Some(2.5)));
        assert_eq!(seconds(&json!({"at": null}), "at"), Ok(None));
        for bad in [json!(-1), json!("2"), json!(1e12), json!([2])] {
            assert!(seconds(&json!({"at": bad}), "at").is_err(), "{bad}");
        }
        assert!(list(&json!({"shots": [1, 2, 3]}), "shots", 2).is_err());
        assert!(list(&json!({"shots": {}}), "shots", 2).is_err());
    }

    #[test]
    fn colours_are_checked() {
        assert_eq!(color(&json!({"c": "#FFcc00"}), "c"), Ok(Some("#FFcc00")));
        for bad in ["red", "#fff", "#gg0000", "#€€"] {
            assert!(color(&json!({"c": bad}), "c").is_err(), "{bad}");
        }
    }
}
