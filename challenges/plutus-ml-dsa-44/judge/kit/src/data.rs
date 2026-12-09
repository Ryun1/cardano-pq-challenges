//! Plutus Data values, as the judge builds evaluation arguments.
//!
//! The constructors follow the node's encoding choices (they delegate to the
//! `uplc` crate's `Data` helpers): integers that fit 64 bits are CBOR
//! integers, larger ones bignums; constructor indices 0–6 use tags 121–127,
//! 7–127 use tags 1280–1400, and anything else tag 102.

use num_bigint::BigInt;
use uplc::ast::Data;
use uplc::PlutusData;

/// An integer.
pub fn int(i: &BigInt) -> PlutusData {
    Data::integer(i.clone())
}

/// A bytestring.
pub fn bytes(b: &[u8]) -> PlutusData {
    Data::bytestring(b.to_vec())
}

/// Constructor `tag` applied to `fields`.
pub fn constr(tag: u64, fields: Vec<PlutusData>) -> PlutusData {
    Data::constr(tag, fields)
}

/// A list.
pub fn list(items: Vec<PlutusData>) -> PlutusData {
    Data::list(items)
}

/// A map, its pairs in the order given.
pub fn map(pairs: Vec<(PlutusData, PlutusData)>) -> PlutusData {
    Data::map(pairs)
}

/// The most nested CBOR containers (arrays, maps, tags) an argument, or a
/// `Data` result, may have. Cloning, comparing, encoding and dropping Data
/// recurse once per level; at this depth they fit a 2 MiB thread stack in a
/// debug build with room to spare (measured: 500 levels fit).
pub const PORTABLE_DATA_DEPTH: usize = 256;
/// The stack of the thread that decodes a CBOR argument (decoding takes
/// about 7 KB per level in a debug build).
const DECODE_STACK_BYTES: usize = 16 << 20;

/// Longest decimal accepted for `{"int": …}`: 2^262143 has 78,914 digits.
const MAX_INT_CHARS: usize = 78_915;
/// Longest hex accepted for `{"bytes": …}`: 65,536 bytes.
const MAX_BYTES_HEX: usize = 2 * crate::program::MAX_BYTESTRING;

/// {"int": "<decimal>"} | {"bytes": "<hex>"} | {"cbor": "<hex of a PlutusData>"}; anything else is an Err naming the key.
///
/// The value is also held to the node's bounds (`check_data`), and a CBOR
/// value to at most `PORTABLE_DATA_DEPTH` nested containers, with nothing after it.
pub fn from_json(v: &serde_json::Value) -> Result<PlutusData, String> {
    let shape =
        r#"an argument is one of {"int": "<decimal>"}, {"bytes": "<hex>"}, {"cbor": "<hex>"}"#;
    let obj = v.as_object().ok_or_else(|| shape.to_string())?;
    let mut entries = obj.iter();
    let (key, value) = match (entries.next(), entries.next()) {
        (Some(e), None) => e,
        _ => {
            let keys: Vec<String> = obj.keys().map(|k| key_shown(k)).collect();
            return Err(format!("{shape}; got keys {keys:?}"));
        }
    };
    let key_s = key_shown(key);
    let text = value
        .as_str()
        .ok_or_else(|| format!("\"{key_s}\" must be a string"))?;
    let d = match key.as_str() {
        "int" => parse_int(text)?,
        "bytes" => {
            if text.len() > MAX_BYTES_HEX {
                return Err(format!(
                    "\"bytes\" is {} hex digits; the node's bound is {} bytes",
                    text.len(),
                    crate::program::MAX_BYTESTRING
                ));
            }
            bytes(&hex::decode(text).map_err(|e| format!("\"bytes\" is not hex: {e}"))?)
        }
        "cbor" => {
            let raw = hex::decode(text).map_err(|e| format!("\"cbor\" is not hex: {e}"))?;
            from_cbor(&raw)?
        }
        _ => return Err(format!("unknown argument key \"{key_s}\": {shape}")),
    };
    crate::program::check_data(&d)
        .map_err(|r| format!("\"{key_s}\": {} ({})", r.detail, r.code))?;
    Ok(d)
}

/// A key as it may appear in a message: published text, at most 40 characters.
fn key_shown(k: &str) -> String {
    crate::text::published(k, 40)
}

fn parse_int(text: &str) -> Result<PlutusData, String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("\"int\" must be a decimal integer: an optional '-' and digits".into());
    }
    if text.len() > MAX_INT_CHARS {
        return Err(format!(
            "\"int\" has {} characters; the node's integers have at most 78,914 digits",
            text.len()
        ));
    }
    let i: BigInt = text
        .parse()
        .map_err(|e| format!("\"int\" is not a decimal integer: {e}"))?;
    Ok(int(&i))
}

/// One CBOR-encoded PlutusData, nothing after it, nested at most `PORTABLE_DATA_DEPTH` deep.
fn from_cbor(raw: &[u8]) -> Result<PlutusData, String> {
    use pallas_codec::minicbor::Decoder;
    cbor_depth(raw)?;
    let raw = raw.to_vec();
    let decode = move || -> Result<PlutusData, String> {
        let mut d = Decoder::new(&raw);
        let data: PlutusData = d.decode().map_err(|e| {
            format!(
                "\"cbor\" is not Plutus Data: {}",
                crate::text::published(&e.to_string(), 200)
            )
        })?;
        if d.position() != raw.len() {
            return Err(format!(
                "\"cbor\" has {} byte(s) after the Plutus Data",
                raw.len() - d.position()
            ));
        }
        Ok(data)
    };
    // The decoder recurses: run it on its own thread with a known stack.
    std::thread::Builder::new()
        .name("uplc-data".into())
        .stack_size(DECODE_STACK_BYTES)
        .spawn(move || std::panic::catch_unwind(decode))
        .map_err(|e| format!("could not start the decoding thread: {e}"))?
        .join()
        .map_err(|_| "the CBOR decoder panicked".to_string())?
        .map_err(|_| "the CBOR decoder panicked".to_string())?
}

/// Walks the CBOR tokens without recursion and refuses nesting deeper than
/// `PORTABLE_DATA_DEPTH` before anything recursive sees the bytes.
pub(crate) fn cbor_depth(raw: &[u8]) -> Result<(), String> {
    use pallas_codec::minicbor::data::Token;
    use pallas_codec::minicbor::Decoder;

    /// What an open container still expects.
    enum Open {
        Items(u64),
        Indefinite,
        Tagged,
        Chunks,
    }
    /// One item finished: close every container it completes.
    fn finish(open: &mut Vec<Open>) {
        while let Some(top) = open.last_mut() {
            match top {
                Open::Items(n) => {
                    *n -= 1;
                    if *n > 0 {
                        return;
                    }
                }
                Open::Tagged => {}
                Open::Indefinite | Open::Chunks => return,
            }
            open.pop();
        }
    }

    let bad = |e: &dyn std::fmt::Display| {
        format!(
            "\"cbor\" is not well-formed CBOR: {}",
            crate::text::published(&e.to_string(), 200)
        )
    };
    let mut open: Vec<Open> = Vec::new();
    let mut d = Decoder::new(raw);
    for token in d.tokens() {
        let token = token.map_err(|e| bad(&e))?;
        if matches!(open.last(), Some(Open::Chunks)) && !matches!(token, Token::Break) {
            continue; // a chunk of an indefinite string
        }
        match token {
            Token::Array(0) | Token::Map(0) => finish(&mut open),
            Token::Array(n) => open.push(Open::Items(n)),
            Token::Map(n) => open.push(Open::Items(n.saturating_mul(2))),
            Token::BeginArray | Token::BeginMap => open.push(Open::Indefinite),
            Token::BeginBytes | Token::BeginString => open.push(Open::Chunks),
            Token::Tag(_) => open.push(Open::Tagged),
            Token::Break => match open.pop() {
                Some(Open::Indefinite | Open::Chunks) => finish(&mut open),
                _ => return Err(bad(&"a break outside an indefinite container")),
            },
            _ => finish(&mut open),
        }
        if open.len() > PORTABLE_DATA_DEPTH {
            return Err(format!(
                "\"cbor\" nests more than {PORTABLE_DATA_DEPTH} containers deep"
            ));
        }
        if open.is_empty() {
            break; // one complete item; `from_cbor` refuses anything after it
        }
    }
    Ok(())
}

/// The CBOR encoding of `d`, as lowercase hex.
pub fn to_cbor_hex(d: &PlutusData) -> String {
    Data::to_hex(d.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn data_arguments_from_json() {
        assert_eq!(from_json(&json!({"int": "-7"})).unwrap(), int(&(-7).into()));
        assert_eq!(
            from_json(&json!({"bytes": "00ff"})).unwrap(),
            bytes(&[0, 255])
        );
        assert_eq!(
            from_json(&json!({"cbor": "d87980"})).unwrap(),
            constr(0, vec![])
        );
        assert!(from_json(&json!({"int": "x"})).is_err());
        assert!(from_json(&json!({"string": "a"}))
            .unwrap_err()
            .contains("string"));
    }

    #[test]
    fn malformed_or_hostile_arguments_are_errors_not_panics() {
        for bad in [
            json!(5),
            json!("5"),
            json!({}),
            json!({"int": "1", "bytes": "00"}),
            json!({"int": 5}),
            json!({"int": ""}),
            json!({"int": "-"}),
            json!({"int": "+5"}),
            json!({"int": "1_000"}),
            json!({"int": " 1"}),
            json!({"bytes": "0"}),
            json!({"bytes": "zz"}),
            json!({"cbor": ""}),
            json!({"cbor": "d879"}),
            json!({"cbor": "d8798000"}),
            json!({"cbor": "ff"}),
            json!({"cbor": "9b7fffffffffffffff"}),
            json!({"cbor": "5bffffffffffffffff"}),
            json!({"cbor": "60"}),
        ] {
            assert!(from_json(&bad).is_err(), "{bad}");
        }
        // The node's bounds: 2^262143 - 1 is fine, 2^262143 is not.
        let edge = BigInt::from(2u8).pow(262_143u32);
        let max = (&edge - 1u8).to_string();
        assert!(from_json(&json!({"int": max})).is_ok());
        assert!(from_json(&json!({"int": format!("-{edge}")})).is_ok());
        assert!(from_json(&json!({"int": edge.to_string()})).is_err());
        assert!(from_json(&json!({"int": "1".repeat(1_000_000)}))
            .unwrap_err()
            .contains("characters"));
        assert!(from_json(&json!({"bytes": "00".repeat(65_536)})).is_ok());
        assert!(from_json(&json!({"bytes": "00".repeat(65_537)})).is_err());
        // A bytestring over the bound inside CBOR (chunked) is refused by check_data.
        let mut cbor = vec![0x5f];
        for _ in 0..1025 {
            cbor.push(0x58);
            cbor.push(64);
            cbor.extend([0u8; 64]);
        }
        cbor.push(0xff);
        assert!(from_json(&json!({"cbor": hex::encode(&cbor)})).is_err());
        // A long key is shortened in the message.
        let e = from_json(&json!({"k".repeat(10_000): "1"})).unwrap_err();
        assert!(e.len() < 400, "{e}");
    }

    #[test]
    fn nesting_is_bounded_before_anything_recurses() {
        // A million nested containers is refused by
        // the iterative scan, never handed to the recursive decoder.
        let deep = |n: usize, open: &str, close: &str| {
            format!("{}{}{}", open.repeat(n), "00", close.repeat(n))
        };
        let e = from_json(&json!({"cbor": deep(1_000_000, "81", "")})).unwrap_err();
        assert!(e.contains("256"), "{e}");
        let e = from_json(&json!({"cbor": deep(1_000_000, "9f", "ff")})).unwrap_err();
        assert!(e.contains("256"), "{e}");
        let e = from_json(&json!({"cbor": deep(1_000_000, "d87981", "")})).unwrap_err();
        assert!(e.contains("256"), "{e}");
        // At the bound, on this 2 MiB test thread, the value decodes, and
        // clones, compares, encodes and drops.
        let ok = from_json(&json!({"cbor": deep(256, "81", "")})).unwrap();
        let mut d = &ok;
        let mut levels = 0;
        while let PlutusData::Array(items) = d {
            d = &items[0];
            levels += 1;
        }
        assert_eq!(levels, 256);
        assert_eq!(ok.clone(), ok);
        assert_eq!(to_cbor_hex(&ok), deep(256, "81", ""));
        assert!(from_json(&json!({"cbor": deep(257, "81", "")})).is_err());
        // A constr is two containers (tag and array).
        let c = from_json(&json!({"cbor": deep(128, "d87981", "")})).unwrap();
        assert_eq!(from_json(&json!({"cbor": to_cbor_hex(&c)})).unwrap(), c);
        assert!(from_json(&json!({"cbor": deep(129, "d87981", "")})).is_err());
        // A map counts as one level; definite and indefinite maps both close.
        assert_eq!(
            from_json(&json!({"cbor": "a10102"})).unwrap(),
            map(vec![(int(&1.into()), int(&2.into()))])
        );
        assert!(from_json(&json!({"cbor": "bf0102ff"})).is_ok());
        assert!(from_json(&json!({"cbor": "bf0102ff00"})).is_err());
    }

    #[test]
    fn data_round_trips_through_cbor_hex() {
        let d = constr(
            3,
            vec![
                int(&BigInt::from(2u8).pow(100u32)),
                bytes(&[1, 2]),
                list(vec![int(&(-1).into())]),
                map(vec![(bytes(&[]), int(&0.into()))]),
            ],
        );
        let hex = to_cbor_hex(&d);
        assert_eq!(from_json(&json!({ "cbor": hex })).unwrap(), d);
        assert_eq!(to_cbor_hex(&constr(0, vec![])), "d87980");
    }
}
