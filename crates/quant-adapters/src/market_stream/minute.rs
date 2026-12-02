//! Exact lexical normalization of one captured Alpaca b/u object. No I/O.
use anyhow::{bail, Context, Result};
use quant_core::{
    identity::valid_symbol,
    market_stream::{MinuteKind, MinuteObservation},
};
use serde::{Deserialize, Deserializer};
use serde_json::{value::RawValue, Value};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    #[serde(rename = "T")]
    kind: String,
    #[serde(rename = "S")]
    symbol: String,
    t: String,
    o: Box<RawValue>,
    h: Box<RawValue>,
    l: Box<RawValue>,
    c: Box<RawValue>,
    v: Box<RawValue>,
    #[serde(default, deserialize_with = "present_raw")]
    n: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_raw")]
    vw: Option<Box<RawValue>>,
}
fn present_raw<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(deserializer).map(Some)
}

fn decimal_parts(raw: &RawValue) -> Result<(&str, &str, i32)> {
    let token = raw.get().trim();
    if token.is_empty() || token.len() > 96 || token.starts_with(['-', '+']) {
        bail!("minute decimal requires bounded nonnegative JSON number")
    }
    let (mantissa, exponent) = match token.split_once(['e', 'E']) {
        Some((m, e)) => (
            m,
            e.parse::<i32>()
                .context("invalid exact minute decimal exponent")?,
        ),
        None => (token, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty()
        || whole.len() + fraction.len() > 40
        || exponent.unsigned_abs() > 38
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        bail!("minute decimal outside exact lexical bounds")
    }
    Ok((whole, fraction, exponent))
}
fn price_micros(raw: &RawValue) -> Result<i128> {
    let (whole, fraction, exponent) = decimal_parts(raw)?;
    let mut digits = format!("{whole}{fraction}");
    let scale = i32::try_from(fraction.len())? - exponent;
    if scale > 6 {
        let remove = usize::try_from(scale - 6)?;
        if remove > digits.len() || !digits[digits.len() - remove..].bytes().all(|b| b == b'0') {
            bail!("minute OHLC exceeds exact micro-USD precision")
        }
        digits.truncate(digits.len() - remove);
    } else if scale < 6 {
        digits.extend(std::iter::repeat_n('0', usize::try_from(6 - scale)?));
    }
    let amount = digits
        .parse::<i128>()
        .context("minute exact price overflow")?;
    if amount <= 0 {
        bail!("minute OHLC must be positive")
    }
    Ok(amount)
}
fn integer(raw: &RawValue) -> Result<u64> {
    let token = raw.get().trim();
    if token.is_empty() || token.len() > 20 || !token.bytes().all(|b| b.is_ascii_digit()) {
        bail!("minute volume/trade count must be a whole u64 JSON integer")
    }
    token.parse().context("minute whole quantity overflow")
}

pub fn normalize(
    point_raw: &RawValue,
    symbols: &[String],
    raw_hash: &str,
    captured_at_ns: i64,
) -> Result<MinuteObservation> {
    if point_raw.get().len() > 65536
        || symbols.is_empty()
        || symbols.len() > 16
        || symbols.iter().any(|s| !valid_symbol(s))
        || symbols.iter().collect::<BTreeSet<_>>().len() != symbols.len()
    {
        bail!("invalid bounded minute point/subscription")
    }
    // The existing strict decoder rejects duplicate keys. Its parsed numbers
    // are discarded: accounting uses only the original RawValue lexemes below.
    let _: Value = crate::store::json(point_raw.get().as_bytes())?;
    let point: Point = serde_json::from_str(point_raw.get())?;
    let kind = match point.kind.as_str() {
        "b" => MinuteKind::Original,
        "u" => MinuteKind::Revision,
        _ => bail!("only original/revised minute bars are supported"),
    };
    if !symbols.contains(&point.symbol) {
        bail!("unexpected minute symbol outside exact subscription")
    }
    if point.t.len() > 64 {
        bail!("oversized minute timestamp")
    }
    let event_at_ns = chrono::DateTime::parse_from_rfc3339(&point.t)
        .context("invalid minute RFC3339 timestamp")?
        .timestamp_nanos_opt()
        .context("minute nanosecond timestamp overflow")?;
    if let Some(n) = point.n.as_deref() {
        integer(n)?;
    }
    if let Some(vwap) = point.vw.as_deref() {
        decimal_parts(vwap)?;
    }
    let observation = MinuteObservation {
        schema: "minute-observation/1".into(),
        symbol: point.symbol,
        event_at_ns,
        captured_at_ns,
        open_micros: price_micros(&point.o)?,
        high_micros: price_micros(&point.h)?,
        low_micros: price_micros(&point.l)?,
        close_micros: price_micros(&point.c)?,
        volume: integer(&point.v)?,
        kind,
        raw_hash: raw_hash.into(),
    };
    observation.validate().map_err(anyhow::Error::msg)?;
    Ok(observation)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CAPTURE: i64 = 1_704_201_060_000_000_001; // 2024-01-02 13:11 UTC + 1ns
    fn parse(raw: &str) -> Result<MinuteObservation> {
        let raw: Box<RawValue> = serde_json::from_str(raw)?;
        normalize(&raw, &["AAA".into()], &"a".repeat(64), CAPTURE)
    }
    fn point() -> &'static str {
        r#"{"T":"b","S":"AAA","t":"2024-01-02T13:10:00Z","o":1.234567,"h":1.3,"l":1.2,"c":1.2500000,"v":7,"n":2,"vw":1.243123456789}"#
    }
    #[test]
    fn exact_lexemes_and_unused_precise_vwap_keep_original_receive_time() {
        let o = parse(point()).unwrap();
        assert_eq!(o.open_micros, 1_234_567);
        assert_eq!(o.close_micros, 1_250_000);
        assert_eq!(o.volume, 7);
        assert_eq!(o.captured_at_ns, CAPTURE);
        assert_eq!(o.kind, MinuteKind::Original);
        let exp = parse(&point().replace("1.234567", "1234567e-6")).unwrap();
        assert_eq!(o, exp);
        let revised = parse(&point().replace("\"b\"", "\"u\"")).unwrap();
        assert_eq!(revised.kind, MinuteKind::Revision);
        assert_ne!(o.id().unwrap(), revised.id().unwrap());
        let raw: Box<RawValue> = serde_json::from_str(point()).unwrap();
        assert!(normalize(&raw, &["AAA".into()], &"a".repeat(64), CAPTURE - 1).is_err());
    }
    #[test]
    fn malformed_unrequested_duplicate_and_wrong_kind_points_are_denied() {
        for raw in [
            point().replace("\"AAA\"", "\"BBB\""),
            point().replace("\"b\"", "\"d\""),
            point().replace("\"v\":7", "\"v\":7.0"),
            point().replace("\"v\":7", "\"v\":18446744073709551616"),
            point().replace("\"n\":2", "\"n\":-1"),
            point().replace("\"n\":2", "\"n\":null"),
            point().replace("\"vw\":1.243123456789", "\"vw\":null"),
            point().replace("\"vw\":1.243123456789", "\"vw\":\"1.2\""),
            point().replace("\"o\":1.234567", "\"o\":1.234567,\"o\":1.25"),
            point().replace("\"v\":7", "\"v\":7,\"unused\":1"),
            point().replace("13:10:00Z", "13:10:00.000000001Z"),
            point().replace("13:10:00Z", "13:11:00Z"),
            point().replace("2024-01-02T13:10:00Z", "9999-01-02T13:10:00Z"),
        ] {
            assert!(parse(&raw).is_err(), "accepted {raw}");
        }
    }
    #[test]
    fn zero_precision_and_checked_money_overflow_are_denied() {
        for token in [
            "0",
            "-1",
            "0.0000001",
            "1e39",
            "170141183460469231731687303715884.105728",
            "\"1.234567\"",
        ] {
            let raw = point().replace("1.234567", token);
            assert!(parse(&raw).is_err(), "accepted {token}");
        }
        let raw: Box<RawValue> =
            serde_json::from_str("170141183460469231731687303715884.105727").unwrap();
        assert_eq!(price_micros(&raw).unwrap(), i128::MAX);
        let zero_volume = parse(&point().replace("\"v\":7", "\"v\":0")).unwrap();
        assert_eq!(zero_volume.volume, 0);
        assert!(parse(&point().replace("\"c\":1.2500000", "\"c\":1.4")).is_err());
    }
}
