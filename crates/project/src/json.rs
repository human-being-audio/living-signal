//! Keep the same numbers on every path into a song.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// With arbitrary precision, `serde_json` represents a large number to a
/// visitor as a one-entry map. A real field with that name could otherwise
/// turn its whole object into a number. Check before any Value is built.
/// Only decode candidate *keys*. Never interpret text inside a string.
pub(crate) fn check_names(text: &str) -> Result<(), &'static str> {
    const NUMBER: &str = "$serde_json::private::Number";
    if !text.contains('$') && !text.contains(r"\u0024") {
        return Ok(());
    }
    let mut opening = None;
    let mut chars = text.char_indices();
    while let Some((at, ch)) = chars.next() {
        if ch == '\\' {
            let _escaped = chars.next();
        } else if ch == '"' {
            let began = opening.take();
            let Some(start) = began else {
                opening = Some(at);
                continue;
            };
            // Each ASCII character can take six bytes as a Unicode escape.
            if at - start <= 6 * NUMBER.len() + 1
                && chars.as_str().trim_ascii_start().starts_with(':')
                && let Some(key) = text.get(start..=at)
                && (key.starts_with(r#""$"#) || key.starts_with(r#""\u0024"#))
                && serde_json::from_str::<String>(key).is_ok_and(|name| name == NUMBER)
            {
                return Err("The field name $serde_json::private::Number is reserved.");
            }
        }
    }
    Ok(())
}

/// A Value can send a 128-bit integer directly to Serde. Its buffer for
/// flattened fields cannot hold one. Retry from JSON, the same way a file
/// is read, before deciding a part needs repair or a pad cannot be used.
pub(crate) fn part<T: DeserializeOwned>(value: &Value) -> serde_json::Result<T> {
    T::deserialize(value).or_else(|_| serde_json::from_str(&value.to_string()))
}
