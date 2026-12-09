//! The plutus-ml-dsa-44 interface (`harness::iface`): the eleven verify classes have the design's
//! counts in order and are built as the module doc says; every expectation agrees with the crate, with
//! the FIPS 204 module and with the independent Python reference; the workload is 32 valid signatures
//! of mixed lengths; the sets are functions of the seed; the baseline is the spike's program; the
//! `cases` binary prints the kit's format; and (ignored, about 5 minutes) the baseline passes every
//! case of seed 1.

use harness::iface::{self, MlDsaCase, CLASSES, CONTRACT, WORKLOAD_CASES};
use harness::mldsa::{self, sig_off, vectors, OMEGA, PK_LEN, SIG_LEN};
use harness::{check_expect, Case, Expect};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use uplc_kit::costs::mainnet;

const BASE: &[u8] = include_bytes!("../../../baseline/program.flat.hex");
const REFERENCE: &[u8] = include_bytes!("../../../reference/program.flat.hex");
const CASES: &str = env!("CARGO_BIN_EXE_cases");

/// Where each class starts in a verify set (94 cases).
const OFFICIAL: usize = 0;
const SALTED: usize = 5;
const LENGTH: usize = 21;
const EDGE: usize = 24;
const SHAPE: usize = 29;
const FOREIGN: usize = 35;
const NORM: usize = 39;
const HINT: usize = 43;
const CTILDE: usize = 49;
const MUTATION: usize = 51;
const TRAP: usize = 87;
const N_CASES: usize = 94;

const DESIGN: [(&str, usize); 11] = [
    ("official", 5),
    ("salted", 16),
    ("length", 3),
    ("edge", 5),
    ("shape", 6),
    ("foreign", 4),
    ("norm", 4),
    ("hint", 6),
    ("ctilde", 2),
    ("mutation", 36),
    ("trap", 7),
];

type Built = Arc<OnceLock<Arc<Vec<MlDsaCase>>>>;

/// `verify_mldsa_cases(seed)`, built once per seed for the whole test binary.
fn cases_of(seed: u64) -> Arc<Vec<MlDsaCase>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Built>>> = OnceLock::new();
    let cell = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(seed)
        .or_default()
        .clone();
    cell.get_or_init(|| Arc::new(iface::verify_mldsa_cases(seed)))
        .clone()
}

fn count_classes(cs: &[MlDsaCase]) -> Vec<(&'static str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for c in cs {
        match counts.iter_mut().find(|(k, _)| *k == c.class) {
            Some((_, n)) => *n += 1,
            None => counts.push((c.class, 1)),
        }
    }
    counts
}

fn diff(a: &[u8], b: &[u8]) -> Vec<usize> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

/// `a` and `b` differ in exactly one bit; its byte.
fn one_bit(a: &[u8], b: &[u8], what: &str) -> usize {
    let d = diff(a, b);
    assert_eq!(d.len(), 1, "{what}: {d:?}");
    assert_eq!((a[d[0]] ^ b[d[0]]).count_ones(), 1, "{what}");
    d[0]
}

fn counts(sig: &[u8]) -> [usize; 4] {
    std::array::from_fn(|i| sig[sig_off::H + OMEGA + i] as usize)
}

/// The 13 signature regions of the first 13 twins, as byte ranges of `sig`: c̃; z0..z3; the index bytes
/// of h0..h3 (or the count byte of an empty polynomial); the count bytes of h0..h3.
fn regions(sig: &[u8]) -> Vec<std::ops::Range<usize>> {
    let c = counts(sig);
    let h = sig_off::H;
    let mut r = Vec::with_capacity(13);
    r.push(0..32);
    r.extend((0..4).map(|p| 32 + 576 * p..32 + 576 * (p + 1)));
    for p in 0..4 {
        let a = if p == 0 { 0 } else { c[p - 1] };
        r.push(if c[p] > a {
            h + a..h + c[p]
        } else {
            h + OMEGA + p..h + OMEGA + p + 1
        });
    }
    r.extend((0..4).map(|p| h + OMEGA + p..h + OMEGA + p + 1));
    r
}

#[test]
fn class_counts() {
    assert_eq!(CLASSES, DESIGN);
    assert_eq!(CLASSES.iter().map(|(_, n)| n).sum::<usize>(), N_CASES);
    let starts: Vec<usize> = CLASSES
        .iter()
        .scan(0, |at, (_, n)| {
            let s = *at;
            *at += n;
            Some(s)
        })
        .collect();
    assert_eq!(
        starts,
        [OFFICIAL, SALTED, LENGTH, EDGE, SHAPE, FOREIGN, NORM, HINT, CTILDE, MUTATION, TRAP]
    );
    for seed in 1..=3u64 {
        let cs = cases_of(seed);
        assert_eq!(cs.len(), N_CASES, "seed {seed}");
        assert_eq!(count_classes(&cs), DESIGN, "seed {seed}");
        for c in cs.iter() {
            let want = match c.class {
                "official" => c.expect.clone(),
                "salted" | "length" | "edge" => Expect::Bool(true),
                "shape" => Expect::BoolOrError(false),
                _ => Expect::Bool(false),
            };
            assert_eq!(c.expect, want, "{} {}", c.class, c.what);
            if c.class != "shape" {
                assert_eq!((c.pk.len(), c.sig.len()), (PK_LEN, SIG_LEN), "{}", c.what);
            }
        }
        // official: the five vectors, in order.
        let off = &cs[OFFICIAL..SALTED];
        for (c, v) in off.iter().zip(vectors()) {
            assert_eq!(
                (c.what.as_str(), &c.pk, &c.msg, &c.sig, &c.expect),
                (v.name, &v.pk, &v.msg, &v.sig, &Expect::Bool(v.valid))
            );
        }
        // salted: four keys, key i mod 4; even i 32-byte messages, odd i 0..=1024; both signers.
        let salted = &cs[SALTED..LENGTH];
        for (i, c) in salted.iter().enumerate() {
            assert_eq!(c.pk, salted[i % 4].pk, "salted[{i}]");
            if i % 2 == 0 {
                assert_eq!(c.msg.len(), 32, "salted[{i}]");
            }
            assert!(c.msg.len() <= 1024);
            let hedged = (i / 4) % 2 == 1;
            let mode = if hedged { "hedged" } else { "deterministic" };
            assert_eq!(c.what, format!("len={} {mode}", c.msg.len()));
        }
        let keys: std::collections::HashSet<&Vec<u8>> = salted[..4].iter().map(|c| &c.pk).collect();
        assert_eq!(keys.len(), 4);
        let s0 = &salted[0];
        let length = &cs[LENGTH..EDGE];
        assert_eq!(
            length.iter().map(|c| c.msg.len()).collect::<Vec<_>>(),
            [0, 1, 4096]
        );
        assert!(cs[LENGTH..SHAPE].iter().all(|c| c.pk == s0.pk));
        assert_eq!(
            cs[EDGE..SHAPE]
                .iter()
                .map(|c| c.what.as_str())
                .collect::<Vec<_>>(),
            [
                "z_max",
                "z_min",
                "hint_heaviest",
                "hint_lightest",
                "decompose_wrap"
            ]
        );
        let zmax = (mldsa::GAMMA1 - mldsa::BETA - 1) as i64;
        let z_of = |sig: &[u8]| mldsa::fips::z_decode(&sig[32..sig_off::H]);
        assert!(z_of(&cs[EDGE].sig).iter().flatten().any(|&x| x == zmax));
        assert!(z_of(&cs[EDGE + 1].sig)
            .iter()
            .flatten()
            .any(|&x| x == -zmax));
        assert_eq!(counts(&cs[EDGE + 2].sig)[3], OMEGA);
        assert!(mldsa::fips::wrap_hinted_coefs(&s0.pk, &cs[EDGE + 4].sig) > 0);
        // shape
        let shape = &cs[SHAPE..FOREIGN];
        assert_eq!(
            shape
                .iter()
                .map(|c| (c.pk.len(), c.sig.len()))
                .collect::<Vec<_>>(),
            [
                (1312, 2419),
                (1312, 2421),
                (1312, 0),
                (1311, 2420),
                (1313, 2420),
                (0, 2420)
            ]
        );
        for c in shape {
            assert_eq!(c.msg, s0.msg);
            let n = c.pk.len().min(PK_LEN);
            assert_eq!(c.pk[..n], s0.pk[..n]);
            let m = c.sig.len().min(SIG_LEN);
            assert_eq!(c.sig[..m], s0.sig[..m]);
        }
        // foreign
        let foreign = &cs[FOREIGN..NORM];
        assert_eq!(
            foreign.iter().map(|c| c.what.as_str()).collect::<Vec<_>>(),
            ["context", "prehash", "internal", "wrong_key"]
        );
        assert!(foreign.iter().all(|c| c.pk == s0.pk));
        assert!(foreign[..3]
            .iter()
            .all(|c| c.msg == s0.msg && c.sig != s0.sig));
        assert!(mldsa::verify_ctx(&s0.pk, &s0.msg, &[0x01], &foreign[0].sig));
        assert!(mldsa::verify_internal(
            &s0.pk,
            &mldsa::prehash_sha512_m_prime(&s0.msg),
            &foreign[1].sig
        ));
        assert!(mldsa::verify_internal(&s0.pk, &s0.msg, &foreign[2].sig));
        assert_eq!(
            (&foreign[3].msg, &foreign[3].sig),
            (&salted[1].msg, &salted[1].sig)
        );
        // norm: accepted with the norm check off.
        let norm = &cs[NORM..HINT];
        assert_eq!(
            norm.iter().map(|c| c.what.as_str()).collect::<Vec<_>>(),
            ["exact_pos", "exact_neg", "far_pos", "far_neg"]
        );
        let no_norm = mldsa::fips::Lax {
            no_norm: true,
            ..Default::default()
        };
        for c in norm {
            assert!(
                mldsa::fips::verify(&c.pk, &c.msg, &[], &c.sig, no_norm),
                "{}",
                c.what
            );
            assert_eq!(c.pk, s0.pk);
        }
        // hint: accepted by the lax decoder; the first five from one salted case's signature.
        let hint = &cs[HINT..CTILDE];
        let names: Vec<&str> = hint
            .iter()
            .map(|c| c.what.split(' ').next().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "unordered_first",
                "unordered_last",
                "repeat",
                "tail_first",
                "tail_last",
                "count_over_omega"
            ]
        );
        let lax_hint = mldsa::fips::Lax {
            hint: true,
            ..Default::default()
        };
        for c in hint {
            assert!(
                mldsa::fips::verify(&c.pk, &c.msg, &[], &c.sig, lax_hint),
                "{}",
                c.what
            );
        }
        let base = salted
            .iter()
            .find(|c| c.pk == hint[0].pk && c.msg == hint[0].msg)
            .expect("the hint base is a salted case");
        assert!(hint[..5]
            .iter()
            .all(|c| c.msg == base.msg && c.pk == base.pk));
        assert!(hint[..5]
            .iter()
            .all(|c| c.sig[..sig_off::H] == base.sig[..sig_off::H]));
        // ctilde: accepted comparing a 1- / 2-byte prefix only.
        let ctilde = &cs[CTILDE..MUTATION];
        for (c, k) in ctilde.iter().zip([1usize, 2]) {
            assert_eq!(c.what, format!("prefix{k}"));
            let lax = mldsa::fips::Lax {
                prefix: Some(k),
                ..Default::default()
            };
            assert!(mldsa::fips::verify(&c.pk, &c.msg, &[], &c.sig, lax));
            assert_eq!(c.pk, s0.pk);
        }
        // mutation: 32 twins, then msg first / random / last byte, msg_extend.
        let mutation = &cs[MUTATION..TRAP];
        let work = iface::workload_mldsa_cases(seed);
        for (i, (m, w)) in mutation[..32].iter().zip(&work).enumerate() {
            assert_eq!((&m.pk, &m.msg), (&w.pk, &w.msg), "mutation[{i}]");
            let at = one_bit(&m.sig, &w.sig, &format!("mutation[{i}]"));
            let r = regions(&w.sig);
            if i < 13 {
                assert!(r[i].contains(&at), "mutation[{i}] {} at {at}", m.what);
            } else {
                assert!(
                    r.iter().any(|x| x.contains(&at)),
                    "mutation[{i}] {}",
                    m.what
                );
            }
        }
        for (i, m) in mutation[32..35].iter().enumerate() {
            assert_eq!((&m.pk, &m.sig), (&s0.pk, &s0.sig));
            let at = one_bit(&m.msg, &s0.msg, &format!("mutation[{}]", 32 + i));
            match i {
                0 => assert!(at == 0 && m.what.starts_with("msg_first byte 0 ^ 0x")),
                1 => assert!(m.what.starts_with(&format!("msg byte {at} ^ 0x"))),
                _ => assert!(at == 31 && m.what.starts_with("msg_last byte 31 ^ 0x")),
            }
        }
        let ext = &mutation[35];
        let mut long = length[2].msg.clone();
        long.push(0x00);
        assert_eq!(
            (&ext.pk, &ext.msg, &ext.sig, ext.what.as_str()),
            (&length[2].pk, &long, &length[2].sig, "msg_extend")
        );
        // trap: ρ byte 0, 31, a random one; one t1 byte of each polynomial; salted[0]'s signature.
        let trap = &cs[TRAP..];
        let at: Vec<usize> = trap
            .iter()
            .map(|t| {
                let d = diff(&t.pk, &s0.pk);
                assert_eq!(d.len(), 1, "{}", t.what);
                assert_eq!((&t.msg, &t.sig), (&s0.msg, &s0.sig));
                d[0]
            })
            .collect();
        assert_eq!((at[0], at[1]), (0, 31));
        assert!((1..31).contains(&at[2]));
        for p in 0..4 {
            assert!(
                (32 + 320 * p..32 + 320 * (p + 1)).contains(&at[3 + p]),
                "{}",
                trap[3 + p].what
            );
            assert!(trap[3 + p]
                .what
                .starts_with(&format!("t1_{p} byte {} ^ 0x", at[3 + p])));
        }
        assert!(trap[2]
            .what
            .starts_with(&format!("rho byte {} ^ 0x", at[2])));
    }
}

fn mldsa_ref() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crosscheck/mldsa_ref.py")
}

#[test]
fn every_expectation_agrees() {
    let mut lines = String::new();
    let mut n = 0;
    let mut add = |name: String, c: &MlDsaCase, expect: bool| {
        lines.push_str(
            &json!({"name": name, "pk": hex::encode(&c.pk), "msg": hex::encode(&c.msg),
                    "sig": hex::encode(&c.sig), "expect": expect})
            .to_string(),
        );
        lines.push('\n');
        n += 1;
    };
    for seed in 1..=3u64 {
        for (i, c) in cases_of(seed).iter().enumerate() {
            let want = match c.expect {
                Expect::Bool(b) => b,
                Expect::BoolOrError(false) => false,
                ref e => panic!("{e:?}"),
            };
            let what = format!("seed {seed} [{i}] {} {}", c.class, c.what);
            assert_eq!(mldsa::verify(&c.pk, &c.msg, &c.sig), want, "crate: {what}");
            assert_eq!(
                mldsa::verify_fips(&c.pk, &c.msg, &c.sig),
                want,
                "fips: {what}"
            );
            add(format!("{seed}.{i}.{}", c.class), c, want);
        }
        for (i, c) in iface::workload_mldsa_cases(seed).iter().enumerate() {
            assert!(mldsa::verify(&c.pk, &c.msg, &c.sig));
            assert!(mldsa::verify_fips(&c.pk, &c.msg, &c.sig));
            add(format!("{seed}.workload.{i}"), c, true);
        }
    }
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mldsa_iface_cases.jsonl");
    std::fs::write(&path, lines).unwrap();
    let out = Command::new("python3")
        .args(["-I", "-B"])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(mldsa_ref())
        .arg("--check")
        .arg(&path)
        .output()
        .expect("python3 runs");
    let text = String::from_utf8(out.stdout).unwrap();
    let summary: Value = serde_json::from_str(text.lines().last().unwrap_or("")).unwrap();
    assert_eq!(
        (out.status.code(), &summary["n"], &summary["mismatches"]),
        (Some(0), &json!(n), &json!(0)),
        "{summary}"
    );
    assert_eq!(n, 3 * (N_CASES + WORKLOAD_CASES));
}

#[test]
fn workload_is_32_valid_mixed_lengths() {
    assert_eq!(WORKLOAD_CASES, 32);
    for seed in [1u64, 1000] {
        let w = iface::workload_mldsa_cases(seed);
        assert_eq!(w.len(), 32);
        for (i, c) in w.iter().enumerate() {
            assert_eq!((c.class, &c.expect), ("workload", &Expect::Bool(true)));
            assert_eq!((c.pk.len(), c.sig.len()), (PK_LEN, SIG_LEN));
            assert_eq!(c.pk, w[0].pk, "one key per seed");
            if i % 2 == 0 {
                assert_eq!(c.msg.len(), 32, "workload[{i}]");
            } else {
                assert!(c.msg.len() <= 1024, "workload[{i}]");
            }
            assert!(mldsa::verify(&c.pk, &c.msg, &c.sig));
        }
        assert!(w.iter().skip(1).step_by(2).any(|c| c.msg.len() != 32));
        let cases: Vec<Case> = w.iter().map(MlDsaCase::to_case).collect();
        assert_eq!(cases, iface::workload(seed));
    }
    // Seed 1000 is the spike's `gen 1000 32` (data/seed1000.jsonl's first 32 lines), draw for draw.
    let w = iface::workload_mldsa_cases(1000);
    let mut h = Sha256::new();
    for c in &w {
        h.update(&c.pk);
        h.update(&c.msg);
        h.update(&c.sig);
    }
    assert_eq!(hex::encode(h.finalize()), SPIKE_SEED1000_32);
}

/// sha256 over pk ‖ msg ‖ sig of the first 32 cases of the spike's data/seed1000.jsonl.
const SPIKE_SEED1000_32: &str = "94d8c97783081dee71df5e64f3fcd957dec42497c936a989e880a90d55974070";

#[test]
fn seed_determinism() {
    assert_eq!(iface::verify_mldsa_cases(1), *cases_of(1));
    assert_eq!(
        iface::workload_mldsa_cases(1),
        iface::workload_mldsa_cases(1)
    );
    let (a, b) = (cases_of(1), cases_of(2));
    for i in SALTED..N_CASES {
        if a[i].class != "shape" {
            assert_ne!(
                (&a[i].pk, &a[i].msg, &a[i].sig),
                (&b[i].pk, &b[i].msg, &b[i].sig),
                "[{i}]"
            );
        }
    }
    assert_eq!(a[OFFICIAL..SALTED], b[OFFICIAL..SALTED]);
    assert_ne!(
        iface::workload_mldsa_cases(1),
        iface::workload_mldsa_cases(2)
    );
    let cases: Vec<Case> = a.iter().map(MlDsaCase::to_case).collect();
    assert_eq!(cases, iface::verify_cases(1));
}

fn unhex(text: &[u8]) -> Vec<u8> {
    let s: String = String::from_utf8(text.to_vec())
        .unwrap()
        .split_whitespace()
        .collect();
    hex::decode(s).unwrap()
}

#[test]
fn baseline_is_the_spike_program() {
    let flat = unhex(BASE);
    assert_eq!(flat.len(), 9824);
    assert_eq!(
        hex::encode(Sha256::digest(&flat)),
        "024c04491f0bc74163a6b3d8824b6fced061d2c7ce671fbb2d57606c3a1a6dd4"
    );
    assert_eq!(REFERENCE, BASE, "reference/ and baseline/ differ");
    let text = std::str::from_utf8(BASE).unwrap();
    assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[..lines.len() - 1].iter().all(|l| l.len() == 80));
    assert!(lines.iter().all(|l| l
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))));
}

fn run_cases(args: &[&str]) -> Value {
    let out = Command::new(CASES).args(args).output().unwrap();
    assert!(out.status.success(), "cases {args:?}: {out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 1);
    serde_json::from_str(&text).unwrap()
}

#[test]
fn cases_bin_prints_the_kit_format() {
    let all = cases_of(1);
    let v = run_cases(&["--seed", "1", "--set", "verify"]);
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), N_CASES);
    assert_eq!(
        (
            &cases[0]["id"],
            &cases[SALTED]["id"],
            &cases[MUTATION]["id"],
            &cases[N_CASES - 1]["id"]
        ),
        (
            &json!("official.0"),
            &json!("salted.0"),
            &json!("mutation.0"),
            &json!("trap.6")
        )
    );
    for (c, l) in cases.iter().zip(all.iter()) {
        let args = c["args"].as_array().unwrap();
        for (a, b) in args.iter().zip([&l.pk, &l.msg, &l.sig]) {
            assert_eq!(a, &json!({ "bytes": hex::encode(b) }));
        }
    }
    let w = run_cases(&["--seed", "1", "--set", "workload"]);
    assert_eq!(w["cases"].as_array().unwrap().len(), 32);
    let raw = run_cases(&["--seed", "1", "--set", "verify", "--raw"]);
    let raw = raw["cases"].as_array().unwrap();
    assert_eq!(
        raw.iter().filter(|c| c["expect"] == "false|error").count(),
        6
    );
    assert_eq!(
        raw.iter().filter(|c| c["expect"] == true).count(),
        1 + 16 + 3 + 5
    );
    let sub = run_cases(&["--seed", "1", "--set", "verify", "--classes", "norm,ctilde"]);
    let ids: Vec<&str> = sub["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["norm.0", "norm.1", "norm.2", "norm.3", "ctilde.0", "ctilde.1"]
    );
    let out = Command::new(CASES)
        .args(["--seed", "1", "--set", "verify", "--classes", "nope"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains(
            "this set has official,salted,length,edge,shape,foreign,norm,hint,ctilde,mutation,trap"
        ) && err.contains(CONTRACT),
        "{err}"
    );
}

/// Slow (about 94 × 3.2 s): the baseline gives every case of seed 1 its expected value, including the
/// `length` class's 0-, 1- and 4,096-byte messages (Review Focus 3). Prints each class's cpu and mem means.
#[test]
#[ignore]
fn baseline_passes_verify() {
    use uplc_kit::eval::evaluate_cases;
    use uplc_kit::program::read_program;
    let costs = mainnet().unwrap();
    let program = read_program(BASE, &costs).unwrap();
    let cases = iface::verify_cases(1);
    assert_eq!(cases.len(), N_CASES);
    let args: Vec<_> = cases.iter().map(|c| c.args.clone()).collect();
    let t = std::time::Instant::now();
    let evs = evaluate_cases(&program, None, &args, &costs, costs.eval_cap()).unwrap();
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(evs.len(), N_CASES);
    let labels = harness::labels(&cases);
    let mut bad = Vec::new();
    for (i, (c, e)) in cases.iter().zip(&evs).enumerate() {
        if let Err(m) = check_expect(&c.expect, &e.outcome) {
            bad.push(format!("{}: {m}", labels[i]));
        }
    }
    let mut per: Vec<(&str, usize, i128, i128)> = Vec::new();
    for (c, e) in cases.iter().zip(&evs) {
        match per.iter_mut().find(|(k, ..)| *k == c.class) {
            Some((_, n, cpu, mem)) => {
                *n += 1;
                *cpu += e.used.cpu as i128;
                *mem += e.used.mem as i128;
            }
            None => per.push((c.class, 1, e.used.cpu as i128, e.used.mem as i128)),
        }
    }
    eprintln!("baseline on seed 1: {N_CASES} cases in {secs:.1} s");
    for (k, n, cpu, mem) in &per {
        eprintln!(
            "  {k:<9} {n:>2}  cpu mean {:>16}  mem mean {:>14}",
            cpu / *n as i128,
            mem / *n as i128
        );
    }
    let cap = costs.eval_cap();
    let (cpu_max, mem_max) = evs
        .iter()
        .fold((0, 0), |(c, m), e| (c.max(e.used.cpu), m.max(e.used.mem)));
    eprintln!(
        "  max per case: cpu {cpu_max} ({:.1}% of the cap), mem {mem_max} ({:.1}% of the cap)",
        100.0 * cpu_max as f64 / cap.cpu as f64,
        100.0 * mem_max as f64 / cap.mem as f64
    );
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Slow (about 2 × 32 × 3.2 s): the baseline on the workloads of seeds 1 and 1000; prints the largest
/// cpu and mem of a case and how near the cap that is (`iface::TIME_LIMITS` quotes them).
#[test]
#[ignore]
fn baseline_workload_units() {
    use uplc_kit::eval::evaluate_cases;
    use uplc_kit::program::read_program;
    let costs = mainnet().unwrap();
    let program = read_program(BASE, &costs).unwrap();
    let cap = costs.eval_cap();
    for seed in [1, 1000] {
        let cases = iface::workload(seed);
        let args: Vec<_> = cases.iter().map(|c| c.args.clone()).collect();
        let t = std::time::Instant::now();
        let evs = evaluate_cases(&program, None, &args, &costs, cap).unwrap();
        let secs = t.elapsed().as_secs_f64();
        let (cpu_max, mem_max) = evs
            .iter()
            .fold((0, 0), |(c, m), e| (c.max(e.used.cpu), m.max(e.used.mem)));
        eprintln!(
            "workload seed {seed}: {} cases in {secs:.1} s; max cpu {cpu_max} ({:.1}% of the cap), max mem {mem_max} ({:.1}% of the cap)",
            evs.len(),
            100.0 * cpu_max as f64 / cap.cpu as f64,
            100.0 * mem_max as f64 / cap.mem as f64
        );
    }
}
