use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Project canonical JSON profile: sorted object keys; financial values are strings.
/// Float-valued analytical outputs are artifacts, never production strategy identity.
pub fn canonical<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    fn sorted(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                Value::Object(map.into_iter().map(|(k, v)| (k, sorted(v))).collect())
            }
            Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
            other => other,
        }
    }
    serde_json::to_vec(&sorted(
        serde_json::to_value(value).map_err(|e| e.to_string())?,
    ))
    .map_err(|e| e.to_string())
}
pub fn identity<T: Serialize>(domain: &str, value: &T) -> Result<String, String> {
    let mut bytes = domain.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend(canonical(value)?);
    Ok(digest(&bytes))
}
pub fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
pub fn valid_symbol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 16
        && s.bytes()
            .all(|c| c.is_ascii_uppercase() || c == b'.' || c == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_key_order_and_domains() {
        let a = serde_json::json!({"b":1,"a":{"c":2}});
        let b = serde_json::json!({"a":{"c":2},"b":1});
        assert_eq!(canonical(&a).unwrap(), canonical(&b).unwrap());
        assert_ne!(identity("a", &a).unwrap(), identity("b", &a).unwrap());
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
