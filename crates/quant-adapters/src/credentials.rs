//! Explicit environment aliases. This module never reads startup files, prints
//! values, serializes credentials or selects a paid subscription.
use crate::feeds::Credentials;
use anyhow::{bail, Result};
fn alias(
    get: &impl Fn(&str) -> Option<String>,
    primary: &str,
    alternative: &str,
) -> Result<String> {
    match (
        get(primary).filter(|x| !x.is_empty()),
        get(alternative).filter(|x| !x.is_empty()),
    ) {
        (Some(a), Some(b)) if a != b => {
            bail!("conflicting credential aliases {primary} and {alternative}; values suppressed")
        }
        (Some(a), _) | (_, Some(a)) => Ok(a),
        _ => bail!("configure {primary} or {alternative} locally"),
    }
}
fn alpaca_with(get: impl Fn(&str) -> Option<String>) -> Result<Credentials> {
    Credentials::alpaca(
        alias(&get, "APCA_API_KEY_ID", "ALPACA_API_KEY")?,
        alias(&get, "APCA_API_SECRET_KEY", "ALPACA_SECRET_KEY")?,
    )
}
pub fn alpaca() -> Result<Credentials> {
    alpaca_with(|name| std::env::var(name).ok())
}
pub fn massive() -> Result<Credentials> {
    Credentials::massive(
        std::env::var("MASSIVE_API_KEY")
            .map_err(|_| anyhow::anyhow!("configure MASSIVE_API_KEY locally; value suppressed"))?,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_each_explicit_alias_and_matching_aliases() {
        assert!(alpaca_with(|name| match name {
            "ALPACA_API_KEY" => Some("test-key".into()),
            "ALPACA_SECRET_KEY" => Some("test-secret".into()),
            _ => None,
        })
        .is_ok());
        assert!(alpaca_with(|name| match name {
            "APCA_API_KEY_ID" | "ALPACA_API_KEY" => Some("test-key".into()),
            "APCA_API_SECRET_KEY" | "ALPACA_SECRET_KEY" => Some("test-secret".into()),
            _ => None,
        })
        .is_ok());
    }
    #[test]
    fn conflicting_aliases_fail_without_exposing_either_value() {
        let failure = alpaca_with(|name| match name {
            "APCA_API_KEY_ID" => Some("canonical-private-value".into()),
            "ALPACA_API_KEY" => Some("alternate-private-value".into()),
            _ => None,
        });
        let message = failure.err().unwrap().to_string();
        assert!(
            !message.contains("canonical-private-value")
                && !message.contains("alternate-private-value")
        );
        assert!(message.contains("conflicting credential aliases"));
    }
}
