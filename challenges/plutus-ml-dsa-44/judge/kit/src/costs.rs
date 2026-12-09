//! The pinned Cardano mainnet cost model the judge scores with: the 350
//! PlutusV3 parameters at protocol version 11, the execution-unit prices and
//! the per-transaction limits (`cost-model/`, see `cost-model/SOURCE.md`).
//!
//! The `uplc` crate silently fills a short parameter list with a huge
//! placeholder and ignores extra entries, so the loader refuses any list that
//! is not exactly the pinned one: wrong length, or any edited value (the
//! canonical sha256 differs).

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Execution units: cpu steps and memory units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExUnits {
    pub cpu: i64,
    pub mem: i64,
}

/// The pinned cost model, prices and limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Costs {
    /// The PlutusV3 cost-model parameters, in ledger order.
    pub plutus_v3: Vec<i64>,
    /// The protocol major version the evaluator runs at.
    pub protocol_major: u16,
    /// Lovelace per memory unit, as numerator / denominator.
    pub price_memory: (u64, u64),
    /// Lovelace per cpu step, as numerator / denominator.
    pub price_steps: (u64, u64),
    /// Mainnet's per-transaction execution-unit limit.
    pub max_tx: ExUnits,
    /// Mainnet's maximum transaction size, in bytes.
    pub max_tx_size: u64,
    /// The largest flat-encoded script the judge accepts, in bytes.
    pub max_script_bytes: usize,
    /// Mainnet's `minFeeRefScriptCostPerByte`: lovelace per byte of
    /// reference script, paid by every transaction that runs the script.
    pub min_fee_ref_script_cost_per_byte: u64,
}

/// The number of PlutusV3 parameters at protocol 11.
pub const PLUTUS_V3_PARAMS: usize = 350;
/// The evaluation budget is this many times the per-transaction limit.
pub const EVAL_CAP_FACTOR: i64 = 100;
/// The protocol major version the judge evaluates at.
const PROTOCOL_MAJOR: u16 = 11;
/// Fees are counted in units of 1e-7 lovelace.
const FEE_UNITS_PER_LOVELACE: u64 = 10_000_000;
/// The ledger's reference-script fee is tiered: each further 25,600 bytes of
/// a transaction's total reference-script size cost 1.2× the bytes before
/// them (Conway `tierRefScriptFee`, size increment 25,600). Up to this many
/// bytes the fee is linear, `bytes × minFeeRefScriptCostPerByte`, and that is
/// all the judge implements: the 16,384-byte program cap keeps one program,
/// wrapped as a CBOR bytestring, below this boundary (asserted below and by
/// `parse`).
pub const REF_SCRIPT_TIER_BYTES: usize = 25_600;
/// The program cap the judge is built for (also pinned in mainnet.json).
const PROGRAM_CAP_BYTES: usize = 16_384;
const _: () = assert!(ref_script_bytes(PROGRAM_CAP_BYTES) <= REF_SCRIPT_TIER_BYTES);

const PINNED_LIST: &str = include_str!("../../cost-model/plutusv3-costs.json");
const PINNED_META: &str = include_str!("../../cost-model/mainnet.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Meta {
    protocol_major: u16,
    plutus_v3_params: usize,
    plutus_v3_sha256: String,
    price_memory: (u64, u64),
    price_steps: (u64, u64),
    max_tx_cpu: i64,
    max_tx_mem: i64,
    max_tx_size: u64,
    max_script_bytes: usize,
    min_fee_ref_script_cost_per_byte: u64,
    #[allow(dead_code)] // provenance only; checked by check-koios.sh
    source: Source,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Source {
    url: String,
    fetched_at: String,
    epoch: u64,
}

/// The pinned files, compiled in with include_str!.
pub fn mainnet() -> Result<Costs, String> {
    parse(PINNED_LIST, PINNED_META)
}

/// Testable form of `mainnet`: refuses a list whose length is not
/// `plutus_v3_params`, or whose canonical sha256 differs, or protocol_major != 11.
pub fn parse(list_json: &str, meta_json: &str) -> Result<Costs, String> {
    let meta: Meta =
        serde_json::from_str(meta_json).map_err(|e| format!("cost model metadata: {e}"))?;
    let list: Vec<i64> = serde_json::from_str(list_json)
        .map_err(|e| format!("PlutusV3 cost model is not a list of integers: {e}"))?;

    if meta.protocol_major != PROTOCOL_MAJOR {
        return Err(format!(
            "cost model metadata says protocol_major {}, but the judge evaluates at protocol {PROTOCOL_MAJOR}",
            meta.protocol_major
        ));
    }
    if meta.plutus_v3_params != PLUTUS_V3_PARAMS {
        return Err(format!(
            "cost model metadata says plutus_v3_params {}, but protocol {PROTOCOL_MAJOR} has {PLUTUS_V3_PARAMS}",
            meta.plutus_v3_params
        ));
    }
    if list.len() != meta.plutus_v3_params {
        return Err(format!(
            "PlutusV3 cost model has {} parameters, expected {}",
            list.len(),
            meta.plutus_v3_params
        ));
    }
    let sha = canonical_sha256(&list);
    if sha != meta.plutus_v3_sha256 {
        return Err(format!(
            "PlutusV3 cost model sha256 is {sha}, the pin is {}",
            meta.plutus_v3_sha256
        ));
    }
    for (name, price) in [
        ("price_memory", meta.price_memory),
        ("price_steps", meta.price_steps),
    ] {
        if per_unit_e7(price).is_none() {
            return Err(format!(
                "{name} {}/{} is not a whole number of 1e-7 lovelace per unit below 2^64",
                price.0, price.1
            ));
        }
    }
    if meta.max_tx_cpu <= 0 || meta.max_tx_mem <= 0 {
        return Err("max_tx_cpu and max_tx_mem must be positive".into());
    }
    if meta.max_tx_cpu.checked_mul(EVAL_CAP_FACTOR).is_none()
        || meta.max_tx_mem.checked_mul(EVAL_CAP_FACTOR).is_none()
    {
        return Err("max_tx_cpu or max_tx_mem is too large for the evaluation cap".into());
    }

    if ref_script_bytes(meta.max_script_bytes) > REF_SCRIPT_TIER_BYTES {
        return Err(format!(
            "max_script_bytes {} is past the reference-script fee's first tier ({REF_SCRIPT_TIER_BYTES} bytes), which the judge does not price",
            meta.max_script_bytes
        ));
    }

    Ok(Costs {
        plutus_v3: list,
        protocol_major: meta.protocol_major,
        price_memory: meta.price_memory,
        price_steps: meta.price_steps,
        max_tx: ExUnits {
            cpu: meta.max_tx_cpu,
            mem: meta.max_tx_mem,
        },
        max_tx_size: meta.max_tx_size,
        max_script_bytes: meta.max_script_bytes,
        min_fee_ref_script_cost_per_byte: meta.min_fee_ref_script_cost_per_byte,
    })
}

/// sha256 (lowercase hex) of the compact JSON list "[a,b,...]", no whitespace,
/// no newline: equals `jq -cj .costModels.PlutusV3 | shasum -a 256`.
pub fn canonical_sha256(list: &[i64]) -> String {
    let mut text = String::with_capacity(list.len() * 8 + 2);
    text.push('[');
    for (i, v) in list.iter().enumerate() {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&v.to_string());
    }
    text.push(']');
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// The size the ledger charges the reference-script fee on for a program of
/// `flat_bytes` bytes of flat: the flat wrapped once as a CBOR bytestring,
/// i.e. plus a 1-, 2-, 3- or 5-byte header for lengths below 24, 256,
/// 65,536 and 2^32 (9 bytes beyond). Saturates instead of overflowing.
pub const fn ref_script_bytes(flat_bytes: usize) -> usize {
    let header = if flat_bytes < 24 {
        1
    } else if flat_bytes < 256 {
        2
    } else if flat_bytes < 65_536 {
        3
    } else if (flat_bytes as u64) < (1 << 32) {
        5
    } else {
        9
    };
    flat_bytes.saturating_add(header)
}

/// A price `num/den` lovelace per unit as a whole number of 1e-7 lovelace per
/// unit, if `den` divides 10^7 and the result fits in a u64.
fn per_unit_e7((num, den): (u64, u64)) -> Option<u64> {
    if den == 0 || !FEE_UNITS_PER_LOVELACE.is_multiple_of(den) {
        return None;
    }
    num.checked_mul(FEE_UNITS_PER_LOVELACE / den)
}

impl Costs {
    /// The evaluation budget: `max_tx` × `EVAL_CAP_FACTOR`.
    pub fn eval_cap(&self) -> ExUnits {
        ExUnits {
            cpu: self.max_tx.cpu.saturating_mul(EVAL_CAP_FACTOR),
            mem: self.max_tx.mem.saturating_mul(EVAL_CAP_FACTOR),
        }
    }

    /// The exact execution fee in units of 1e-7 lovelace:
    /// `mem × price_memory + cpu × price_steps`. Negative units count as 0.
    ///
    /// Cannot overflow: each term is below (2^63)·(2^64) = 2^127, so the sum is
    /// below 2^128. `parse` guarantees both prices are whole numbers of 1e-7
    /// lovelace below 2^64; a `Costs` built by hand with a price that is not
    /// gives `u128::MAX` rather than a wrong fee.
    pub fn fee_e7(&self, u: ExUnits) -> u128 {
        let (Some(mem_price), Some(cpu_price)) = (
            per_unit_e7(self.price_memory),
            per_unit_e7(self.price_steps),
        ) else {
            return u128::MAX;
        };
        let mem = u.mem.max(0) as u128 * mem_price as u128;
        let cpu = u.cpu.max(0) as u128 * cpu_price as u128;
        mem + cpu
    }

    /// The exact reference-script fee of one run of a program of `flat_bytes`
    /// bytes of flat, in units of 1e-7 lovelace:
    /// `ref_script_bytes(flat_bytes) × min_fee_ref_script_cost_per_byte × 10^7`.
    /// Every transaction that runs a script held as a reference script pays
    /// it. Linear below `REF_SCRIPT_TIER_BYTES`; past it (never, under the
    /// program cap) it is `u128::MAX` rather than a wrong fee.
    pub fn ref_script_fee_e7(&self, flat_bytes: usize) -> u128 {
        let bytes = ref_script_bytes(flat_bytes);
        if bytes > REF_SCRIPT_TIER_BYTES {
            return u128::MAX;
        }
        // Below 2^15 · 2^64 · 2^24: no overflow.
        bytes as u128
            * self.min_fee_ref_script_cost_per_byte as u128
            * FEE_UNITS_PER_LOVELACE as u128
    }

    /// The reference-script fee of one transaction that runs the scripts of
    /// `flat_bytes` bytes of flat each (a candidate and its wrapper, say), in
    /// units of 1e-7 lovelace. The ledger prices a transaction's reference
    /// scripts by their total size, so the tier applies to the sum of their
    /// `ref_script_bytes`: past `REF_SCRIPT_TIER_BYTES` in total it is
    /// `u128::MAX`. Below, the sum of each script's `ref_script_fee_e7`.
    pub fn ref_scripts_fee_e7(&self, flat_bytes: &[usize]) -> u128 {
        let total = flat_bytes
            .iter()
            .fold(0usize, |s, &b| s.saturating_add(ref_script_bytes(b)));
        if total > REF_SCRIPT_TIER_BYTES {
            return u128::MAX;
        }
        // Below 2^15 · 2^64 · 2^24: no overflow.
        total as u128
            * self.min_fee_ref_script_cost_per_byte as u128
            * FEE_UNITS_PER_LOVELACE as u128
    }

    /// The fee of one run, in units of 1e-7 lovelace: the execution fee of
    /// `u` plus the reference-script fee of `flat_bytes` (saturating).
    pub fn total_fee_e7(&self, u: ExUnits, flat_bytes: usize) -> u128 {
        self.fee_e7(u)
            .saturating_add(self.ref_script_fee_e7(flat_bytes))
    }

    /// A fee in 1e-7 lovelace as lovelace, for display only.
    pub fn e7_to_lovelace(e7: u128) -> f64 {
        e7 as f64 / FEE_UNITS_PER_LOVELACE as f64
    }

    /// The mean of `n` fees (n > 0) summing to `sum_e7` 1e-7 lovelace, in
    /// lovelace, for display only: the exact quotient, its integer part and
    /// its remainder each converted once (never rounded to 1e-7 first).
    /// The one mean fee the judge prints: `bench`'s wrapper metric and
    /// `uplc-judge eval`'s summary both use it.
    pub fn mean_lovelace(sum_e7: u128, n: u128) -> f64 {
        Costs::e7_to_lovelace(sum_e7 / n) + Costs::e7_to_lovelace(sum_e7 % n) / n as f64
    }

    /// The fee in lovelace, for display only; rank with `fee_e7`.
    pub fn fee_lovelace(&self, u: ExUnits) -> f64 {
        self.fee_e7(u) as f64 / FEE_UNITS_PER_LOVELACE as f64
    }

    /// Whether `u` fits in one mainnet transaction (limits inclusive).
    pub fn fits_tx(&self, u: ExUnits) -> bool {
        u.cpu <= self.max_tx.cpu && u.mem <= self.max_tx.mem
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pallas_primitives::conway::Language;
    use uplc::ast::{NamedDeBruijn, Program};
    use uplc::machine::cost_model::ExBudget;

    #[test]
    fn the_mean_fee_is_the_exact_quotient_never_rounded_first() {
        // 10 / 3 = 3.33… units of 1e-7: not 3e-7 (rounded to the unit).
        let third = Costs::mean_lovelace(10, 3);
        assert!((third - 10.0 / 3e7).abs() < 1e-20, "{third}");
        assert_ne!(third, 3e-7);
        assert!((Costs::mean_lovelace(20_000_005, 2) - 1.000_000_25).abs() < 1e-15);
        assert_eq!(Costs::mean_lovelace(3_268_766_112, 3), 108.958_870_4);
    }

    #[test]
    fn eval_cap_is_100x() {
        assert_eq!(
            mainnet().unwrap().eval_cap(),
            ExUnits {
                cpu: 1_000_000_000_000,
                mem: 1_650_000_000
            }
        );
    }

    #[test]
    fn the_pinned_model_loads() {
        let c = mainnet().unwrap();
        assert_eq!(c.plutus_v3.len(), 350);
        assert_eq!((c.plutus_v3[0], *c.plutus_v3.last().unwrap()), (100788, 21));
        assert_eq!(c.protocol_major, 11);
        assert_eq!(
            c.eval_cap(),
            ExUnits {
                cpu: 1_000_000_000_000,
                mem: 1_650_000_000
            }
        );
        assert_eq!(
            canonical_sha256(&c.plutus_v3),
            "6b74a19b00bcca178a4c723c0ce871d41fc5c5a417d738798faea60930961b4e"
        );
        assert_eq!(c.price_memory, (577, 10_000));
        assert_eq!(c.price_steps, (721, 10_000_000));
        assert_eq!(c.max_tx_size, 16_384);
        assert_eq!(c.max_script_bytes, 16_384);
        assert_eq!(c.min_fee_ref_script_cost_per_byte, 15);
    }

    #[test]
    fn the_reference_script_fee_is_15_lovelace_per_wrapped_byte() {
        let c = mainnet().unwrap();
        // The CBOR bytestring header: 1 byte below 24, 2 below 256, 3 below 65,536.
        for (flat, wrapped) in [
            (0, 1),
            (7, 8),
            (18, 19),
            (23, 24),
            (24, 26),
            (255, 257),
            (256, 259),
            (16_384, 16_387),
            (65_535, 65_538),
            (65_536, 65_541),
        ] {
            assert_eq!(ref_script_bytes(flat), wrapped, "{flat}");
        }
        // BASE (18 B) and FAST (14 B): 19 and 15 bytes charged.
        assert_eq!(c.ref_script_fee_e7(18), 19 * 15 * 10_000_000);
        assert_eq!(c.ref_script_fee_e7(14), 2_250_000_000);
        // At the cap: 16,387 × 15 = 245,805 lovelace.
        assert_eq!(c.ref_script_fee_e7(16_384), 2_458_050_000_000);
        // Past the first tier it is never a (wrong) linear fee.
        // 25,597 B of flat are 25,600 B charged, the last linear size.
        assert_eq!(c.ref_script_fee_e7(25_597), 25_600 * 15 * 10_000_000);
        assert_eq!(c.ref_script_fee_e7(25_598), u128::MAX);
        // Several scripts in one transaction: the tier is on their total.
        assert_eq!(c.ref_scripts_fee_e7(&[]), 0);
        assert_eq!(
            c.ref_scripts_fee_e7(&[18, 14]),
            c.ref_script_fee_e7(18) + c.ref_script_fee_e7(14)
        );
        assert_eq!(c.ref_scripts_fee_e7(&[25_597]), c.ref_script_fee_e7(25_597));
        assert_eq!(
            c.ref_scripts_fee_e7(&[16_384, 9_210]),
            25_600 * 15 * 10_000_000
        );
        assert_eq!(c.ref_scripts_fee_e7(&[16_384, 9_211]), u128::MAX);
        assert_eq!(c.ref_scripts_fee_e7(&[usize::MAX, usize::MAX]), u128::MAX);
        let base = ExUnits {
            cpu: 548_004,
            mem: 2_068,
        };
        assert_eq!(c.total_fee_e7(base, 18), 1_588_346_884 + 2_850_000_000);
        assert_eq!(Costs::e7_to_lovelace(2_850_000_000), 285.0);
        assert_eq!(c.total_fee_e7(base, usize::MAX), u128::MAX);
    }

    #[test] // Review Focus 3
    fn a_truncated_padded_or_edited_model_is_refused() {
        let list: Vec<i64> =
            serde_json::from_str(include_str!("../../cost-model/plutusv3-costs.json")).unwrap();
        let meta = include_str!("../../cost-model/mainnet.json");
        let j = |l: &[i64]| serde_json::to_string(l).unwrap();
        assert!(parse(&j(&list[..349]), meta).unwrap_err().contains("349"));
        let mut long = list.clone();
        long.push(0);
        assert!(parse(&j(&long), meta).unwrap_err().contains("351"));
        let mut edited = list.clone();
        edited[57] += 1;
        assert!(parse(&j(&edited), meta).unwrap_err().contains("sha256"));
        assert!(parse(
            &j(&list),
            &meta.replace("\"protocol_major\": 11", "\"protocol_major\": 10")
        )
        .unwrap_err()
        .contains("protocol"));
        // The unedited list in any JSON layout loads.
        assert!(parse(&j(&list), meta).is_ok());
    }

    #[test]
    fn metadata_that_cannot_be_honoured_is_refused() {
        let list = include_str!("../../cost-model/plutusv3-costs.json");
        let meta = include_str!("../../cost-model/mainnet.json");
        let bad = |from: &str, to: &str| {
            assert!(meta.contains(from), "{from}");
            parse(list, &meta.replace(from, to)).unwrap_err()
        };
        assert!(bad("\"plutus_v3_params\": 350", "\"plutus_v3_params\": 349").contains("349"));
        assert!(bad("[577, 10000]", "[577, 3]").contains("price_memory"));
        assert!(bad("[577, 10000]", "[577, 0]").contains("price_memory"));
        assert!(bad("[721, 10000000]", "[721, 100000000]").contains("price_steps"));
        assert!(bad("[721, 10000000]", "[18446744073709551615, 1]").contains("price_steps"));
        assert!(bad("\"max_tx_mem\": 16500000", "\"max_tx_mem\": 0").contains("positive"));
        assert!(bad(
            "\"max_tx_cpu\": 10000000000",
            "\"max_tx_cpu\": 9223372036854775807"
        )
        .contains("too large"));
        assert!(bad("\"max_tx_size\": 16384,", "").contains("max_tx_size"));
        assert!(bad("\"max_tx_size\"", "\"extra\": 1, \"max_tx_size\"").contains("extra"));
        assert!(bad("\"min_fee_ref_script_cost_per_byte\": 15, ", "")
            .contains("min_fee_ref_script_cost_per_byte"));
        assert!(bad("\"max_script_bytes\": 16384", "\"max_script_bytes\": 25598").contains("tier"));
        assert!(parse("[1, 2", meta).unwrap_err().contains("not a list"));
        assert!(parse("[1.5]", meta).unwrap_err().contains("not a list"));
    }

    #[test]
    fn fees_are_exact_and_fits_tx_is_inclusive() {
        let c = mainnet().unwrap();
        assert_eq!(
            c.fee_e7(ExUnits {
                cpu: 548_004,
                mem: 2_068
            }),
            1_588_346_884
        );
        assert_eq!(
            c.fee_e7(ExUnits {
                cpu: 382_796,
                mem: 1_666
            }),
            1_237_277_916
        );
        assert_eq!(
            c.fee_lovelace(ExUnits {
                cpu: 548_004,
                mem: 2_068
            }),
            158.8346884
        );
        assert!(c.fits_tx(ExUnits {
            cpu: 10_000_000_000,
            mem: 16_500_000
        }));
        assert!(!c.fits_tx(ExUnits {
            cpu: 10_000_000_001,
            mem: 1
        }));
        assert!(!c.fits_tx(ExUnits {
            cpu: 1,
            mem: 16_500_001
        }));
    }

    #[test]
    fn fees_at_the_caps_do_not_overflow() {
        let c = mainnet().unwrap();
        // 1650e6 · 577000 + 1000e9 · 721
        assert_eq!(c.fee_e7(c.eval_cap()), 1_673_050_000_000_000);
        assert_eq!(c.fee_lovelace(c.eval_cap()), 167_305_000.0);
        // 16.5e6 · 577000 + 10e9 · 721
        assert_eq!(c.fee_e7(c.max_tx), 16_730_500_000_000);
        let max = ExUnits {
            cpu: i64::MAX,
            mem: i64::MAX,
        };
        assert_eq!(
            c.fee_e7(max),
            i64::MAX as u128 * 577_000 + i64::MAX as u128 * 721
        );
        // The largest prices parse admits still cannot overflow.
        let worst = Costs {
            price_memory: (u64::MAX, FEE_UNITS_PER_LOVELACE),
            price_steps: (u64::MAX, FEE_UNITS_PER_LOVELACE),
            ..c.clone()
        };
        assert_eq!(worst.fee_e7(max), 2 * (i64::MAX as u128 * u64::MAX as u128));
        assert_eq!(
            c.fee_e7(ExUnits {
                cpu: -1,
                mem: i64::MIN
            }),
            0
        );
        // A hand-built price that parse would refuse never yields a fee.
        let broken = Costs {
            price_steps: (1, 3),
            ..c
        };
        assert_eq!(broken.fee_e7(ExUnits { cpu: 1, mem: 1 }), u128::MAX);
    }

    /// Evaluates textual UPLC with the pinned model at protocol 11;
    /// (cpu, mem, pretty result or "ERROR ...").
    fn eval_text(src: &str) -> (i64, i64, String) {
        let c = mainnet().unwrap();
        assert_eq!(c.plutus_v3.len(), PLUTUS_V3_PARAMS);
        eval_text_with(src, c.protocol_major, &c.plutus_v3)
    }

    /// `eval_text` at another protocol or with another parameter list (controls).
    fn eval_text_with(src: &str, protocol_major: u16, params: &[i64]) -> (i64, i64, String) {
        let c = mainnet().unwrap();
        let program = uplc::parser::program(src).expect("probe parses");
        let program = Program::<NamedDeBruijn>::try_from(program).expect("probe converts");
        let cap = c.eval_cap();
        let budget = ExBudget {
            cpu: cap.cpu,
            mem: cap.mem,
        };
        let r = program.eval_as_with_protocol(
            &Language::PlutusV3,
            protocol_major,
            params,
            Some(&budget),
        );
        let used = r.cost();
        let shown = match &r.result {
            Ok(t) => t.to_pretty(),
            Err(e) => format!("ERROR {e}"),
        };
        let shown = shown.split_whitespace().collect::<Vec<_>>().join(" ");
        (used.cpu, used.mem, shown)
    }

    // Proves the pinned cost model is protocol 11's, all 350 parameters.
    // Budgets measured before the kit was written, by a separate evaluator on
    // uplc 1.1.24 (`eval_as_with_protocol(PlutusV3, 11, …)`, its
    // probes/results.tsv rows "1.1.24 with_protocol(11)"). What proves protocol 11 is in effect are the
    // probes whose budget differs at protocol 10: divideInteger small by big
    // (PV10: 165,948 cpu), appendString (PV10: 24,063,900 / 1,004) and `case`
    // on a bool (PV10: an error). quotientInteger is the control: it costs the
    // same at both. expModInteger and dropList cost the same at both too; they
    // prove parameters 297-349 are loaded (missing ones cost 30e9).
    #[test]
    fn pv11_costs_are_in_effect() {
        let big = num_bigint::BigInt::from(2u8).pow(4000u32);
        assert_eq!(
            eval_text(&format!(
                "(program 1.1.0 [(builtin divideInteger) (con integer 7) (con integer {big})])"
            )),
            (604_529, 601, "(con integer 0)".into())
        );
        assert_eq!(
            eval_text(&format!(
                "(program 1.1.0 [(builtin quotientInteger) (con integer 7) (con integer {big})])"
            ))
            .0,
            165_948
        );
        let a = "a".repeat(200);
        let (cpu, mem, _) = eval_text(&format!(
            "(program 1.1.0 [(builtin appendString) (con string \"{a}\") (con string \"{a}\")])"
        ));
        assert_eq!((cpu, mem), (6_076_800, 704));
        assert_eq!(
            eval_text("(program 1.1.0 (case (con bool True) (con integer 1) (con integer 2)))"),
            (48_100, 400, "(con integer 2)".into())
        );
        assert_eq!(
            eval_text(
                "(program 1.1.0 [(builtin expModInteger) (con integer 3) (con integer 5) (con integer 7)])"
            ),
            (1_004_094, 801, "(con integer 5)".into())
        );
        let (cpu, mem, _) = eval_text(
            "(program 1.1.0 [(force (builtin dropList)) (con integer 1) (con (list integer) [1,2,3])])",
        );
        assert_eq!((cpu, mem), (214_768, 704));
        let toy = "(program 1.1.0 [(lam a (lam b [(builtin addInteger) [(builtin unIData) a] [(builtin addInteger) [(builtin unIData) b] (con integer 0)]])) (con data (I 2)) (con data (I 3))])";
        assert_eq!(eval_text(toy), (548_004, 2_068, "(con integer 5)".into()));
    }

    // The controls: the same call at protocol 10, or with only the first 297
    // parameters, gives other budgets, so the numbers above are evidence.
    #[test]
    fn protocol_10_or_fewer_parameters_give_other_budgets() {
        let c = mainnet().unwrap();
        let big = num_bigint::BigInt::from(2u8).pow(4000u32);
        let divide = format!(
            "(program 1.1.0 [(builtin divideInteger) (con integer 7) (con integer {big})])"
        );
        assert_eq!(eval_text_with(&divide, 10, &c.plutus_v3).0, 165_948);
        let a = "a".repeat(200);
        let append = format!(
            "(program 1.1.0 [(builtin appendString) (con string \"{a}\") (con string \"{a}\")])"
        );
        let (cpu, mem, _) = eval_text_with(&append, 10, &c.plutus_v3);
        assert_eq!((cpu, mem), (24_063_900, 1_004));
        let case = "(program 1.1.0 (case (con bool True) (con integer 1) (con integer 2)))";
        assert!(eval_text_with(case, 10, &c.plutus_v3)
            .2
            .starts_with("ERROR"));
        let exp =
            "(program 1.1.0 [(builtin expModInteger) (con integer 3) (con integer 5) (con integer 7)])";
        let (_, _, shown) = eval_text_with(exp, 11, &c.plutus_v3[..297]);
        assert!(shown.starts_with("ERROR"), "{shown}");
    }
}
