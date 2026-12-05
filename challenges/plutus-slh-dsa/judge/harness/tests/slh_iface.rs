//! The plutus-slh-dsa adapter (`harness::iface`): the baseline is the
//! spike's program; the seven verify classes are built as the contract
//! says, in order; the edge cases have their digest shapes; every
//! expectation agrees with the independent Python reference; the baseline
//! passes every class and costs what the spike measured on the workload;
//! the official vectors pass through it; the `cases` binary prints the
//! kit's format; an answer of the wrong type is refused with a readable
//! detail; and the time limits are the design's.
//!
//! The baseline evaluations are run with `--release`: one valid case is
//! about 45e9 steps.

use harness::iface::{self, SlhCase, CLASSES, CONTRACT, TIME_LIMITS};
use harness::slh::{sig_off, vectors, Digest, N, PK_LEN, SIG_LEN};
use harness::{bench, verify, Case, Expect};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use uplc_kit::costs::mainnet;
use uplc_kit::data;

const BASE: &[u8] = include_bytes!("../../../baseline/program.flat.hex");
const REFERENCE: &[u8] = include_bytes!("../../../reference/program.flat.hex");
const CASES: &str = env!("CARGO_BIN_EXE_cases");

/// Where each class starts in a verify set (135 cases).
const SALTED: usize = 0;
const LENGTH: usize = 16;
const EDGE: usize = 19;
const SHAPE: usize = 26;
const FOREIGN: usize = 32;
const MUTATION: usize = 36;
const TRAP: usize = 103;
const N_CASES: usize = 135;

fn hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

fn unhex(text: &[u8]) -> Vec<u8> {
    let s: String = String::from_utf8(text.to_vec())
        .unwrap()
        .split_whitespace()
        .collect();
    hex::decode(s).unwrap()
}

/// One seed's verify set, built at most once.
type Built = Arc<OnceLock<Arc<Vec<SlhCase>>>>;

/// `verify_slh_cases(seed)`, built once per seed for the whole test binary
/// (building a set signs about a hundred messages).
fn slh_cases(seed: u64) -> Arc<Vec<SlhCase>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Built>>> = OnceLock::new();
    let cell = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(seed)
        .or_default()
        .clone();
    cell.get_or_init(|| Arc::new(iface::verify_slh_cases(seed)))
        .clone()
}

fn class_counts(classes: impl IntoIterator<Item = &'static str>) -> Vec<(&'static str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for c in classes {
        match counts.iter_mut().find(|(k, _)| *k == c) {
            Some((_, n)) => *n += 1,
            None => counts.push((c, 1)),
        }
    }
    counts
}

/// The positions where `a` and `b` (of equal length) differ.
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

/// The 50 signature regions, in the order of the first 50 mutation twins:
/// (name, byte range).
fn regions() -> Vec<(String, std::ops::Range<usize>)> {
    let mut r = vec![("R".to_string(), sig_off::R..sig_off::R + N)];
    let fors = |i: usize| sig_off::FORS + sig_off::FORS_TREE * i;
    for i in 0..14 {
        r.push((format!("fors_sk{i}"), fors(i)..fors(i) + N));
    }
    for i in 0..14 {
        r.push((format!("fors_auth{i}"), fors(i) + N..fors(i + 1)));
    }
    for l in 0..7 {
        let at = sig_off::HT + sig_off::HT_LAYER * l;
        r.push((format!("wots_msg{l}"), at..at + 32 * N));
        r.push((format!("wots_csum{l}"), at + 32 * N..at + 35 * N));
        r.push((
            format!("xmss_auth{l}"),
            at + sig_off::XMSS_AUTH..at + sig_off::HT_LAYER,
        ));
    }
    assert_eq!(r.len(), 50);
    assert_eq!(r[49].1.end, SIG_LEN);
    r
}

#[test]
fn baseline_is_the_spike_program() {
    let flat = unhex(BASE);
    assert_eq!(flat.len(), 2074);
    assert_eq!(
        hex(&Sha256::digest(&flat)),
        "26f3adb60381285993d2ae4cc3e69d6e38b79332c32808c81fc35f7b53ed7eed"
    );
    assert_eq!(REFERENCE, BASE, "reference/ and baseline/ differ");
    // Lowercase hex, 80 columns, one final newline.
    let text = std::str::from_utf8(BASE).unwrap();
    assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[..lines.len() - 1].iter().all(|l| l.len() == 80));
    assert!(!lines[lines.len() - 1].is_empty() && lines[lines.len() - 1].len() <= 80);
    assert!(lines.iter().all(|l| l
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))));
}

#[test]
fn verify_cases_have_seven_classes_in_order() {
    for seed in [1u64, 2] {
        let cs = slh_cases(seed);
        assert_eq!(cs.len(), N_CASES);
        assert_eq!(class_counts(cs.iter().map(|c| c.class)), CLASSES);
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
            [SALTED, LENGTH, EDGE, SHAPE, FOREIGN, MUTATION, TRAP]
        );
        for c in cs.iter() {
            let want = match c.class {
                "salted" | "length" | "edge" => Expect::Bool(true),
                "shape" => Expect::BoolOrError(false),
                "foreign" | "mutation" | "trap" => Expect::Bool(false),
                other => panic!("class {other}"),
            };
            assert_eq!(c.expect, want, "{} {}", c.class, c.what);
            if c.class != "shape" {
                assert_eq!((c.pk.len(), c.sig.len()), (PK_LEN, SIG_LEN), "{}", c.what);
            }
        }
        let salted = &cs[SALTED..LENGTH];
        for (i, c) in salted.iter().enumerate() {
            if i % 2 == 0 {
                assert_eq!(c.msg.len(), 32, "salted[{i}]");
            }
            assert!(c.msg.len() <= 1024, "salted[{i}]");
            assert_eq!(c.what, format!("len={}", c.msg.len()));
        }
        // Four keys, key i mod 4.
        for i in 0..16 {
            assert_eq!(salted[i].pk, salted[i % 4].pk, "salted[{i}]");
        }
        let keys: std::collections::HashSet<&Vec<u8>> = salted[..4].iter().map(|c| &c.pk).collect();
        assert_eq!(keys.len(), 4);
        let length = &cs[LENGTH..EDGE];
        assert_eq!(
            length.iter().map(|c| c.msg.len()).collect::<Vec<_>>(),
            [0, 1, 4096]
        );
        assert!(length.iter().all(|c| c.pk == salted[0].pk));
        assert!(cs[EDGE..SHAPE].iter().all(|c| c.pk == salted[0].pk));
        let shape = &cs[SHAPE..FOREIGN];
        assert_eq!(
            shape
                .iter()
                .map(|c| (c.pk.len(), c.sig.len()))
                .collect::<Vec<_>>(),
            [
                (32, 7855),
                (32, 7857),
                (32, 0),
                (31, 7856),
                (33, 7856),
                (0, 7856)
            ]
        );
        let s0 = &salted[0];
        for c in shape {
            assert_eq!(c.msg, s0.msg);
            let n = c.pk.len().min(PK_LEN);
            assert_eq!(c.pk[..n], s0.pk[..n]);
            let m = c.sig.len().min(SIG_LEN);
            assert_eq!(c.sig[..m], s0.sig[..m]);
        }
        let foreign = &cs[FOREIGN..MUTATION];
        assert_eq!(
            foreign.iter().map(|c| c.what.as_str()).collect::<Vec<_>>(),
            ["context", "prehash", "internal", "wrong_key"]
        );
        assert!(foreign.iter().all(|c| c.pk == s0.pk));
        assert!(foreign[..3]
            .iter()
            .all(|c| c.msg == s0.msg && c.sig != s0.sig));
        assert_eq!(
            (&foreign[3].msg, &foreign[3].sig),
            (&salted[1].msg, &salted[1].sig)
        );
        // Mutation: the 64 workload twins, then msg, msg_last, msg_extend.
        let mutation = &cs[MUTATION..TRAP];
        let work = iface::workload_slh_cases(seed);
        let regions = regions();
        for (i, (m, w)) in mutation[..64].iter().zip(&work).enumerate() {
            assert_eq!((&m.pk, &m.msg), (&w.pk, &w.msg), "mutation[{i}]");
            let at = one_bit(&m.sig, &w.sig, &format!("mutation[{i}]"));
            if i < 50 {
                assert!(
                    regions[i].1.contains(&at),
                    "mutation[{i}] {} at {at}, not in {:?}",
                    m.what,
                    regions[i]
                );
                assert!(
                    m.what.starts_with(&format!("{} byte ", regions[i].0)),
                    "{}",
                    m.what
                );
            } else {
                assert!(
                    regions
                        .iter()
                        .any(|(n, r)| r.contains(&at) && m.what.starts_with(&format!("{n} byte "))),
                    "mutation[{i}] {} at {at}",
                    m.what
                );
            }
        }
        for (i, m) in mutation[64..66].iter().enumerate() {
            assert_eq!((&m.pk, &m.sig), (&s0.pk, &s0.sig));
            let at = one_bit(&m.msg, &s0.msg, &format!("mutation[{}]", 64 + i));
            if i == 1 {
                assert_eq!(at, s0.msg.len() - 1);
            }
        }
        assert_eq!(
            (
                mutation[64].what.starts_with("msg byte "),
                mutation[65].what.starts_with("msg_last byte ")
            ),
            (true, true),
            "{} {}",
            mutation[64].what,
            mutation[65].what
        );
        let ext = &mutation[66];
        let mut long = length[2].msg.clone();
        long.push(0x00);
        assert_eq!(
            (&ext.pk, &ext.msg, &ext.sig, ext.what.as_str()),
            (&length[2].pk, &long, &length[2].sig, "msg_extend")
        );
        // Trap: root0..15, then seed0..15.
        let trap = &cs[TRAP..];
        for (i, t) in trap[..16].iter().enumerate() {
            assert_eq!(diff(&t.pk, &s0.pk), [16 + i], "root{i}");
            assert_eq!(t.msg, s0.msg);
            assert_ne!(t.sig, s0.sig, "root{i}");
            assert!(t.what.starts_with(&format!("root{i} ^ 0x")), "{}", t.what);
        }
        for (i, t) in trap[16..].iter().enumerate() {
            assert_eq!(diff(&t.pk, &s0.pk), [i], "seed{i}");
            assert_eq!((&t.msg, &t.sig), (&s0.msg, &s0.sig));
            assert!(t.what.starts_with(&format!("seed{i} ^ 0x")), "{}", t.what);
        }
    }
    // Deterministic, and the seed matters.
    assert_eq!(iface::verify_slh_cases(1), *slh_cases(1));
    assert_ne!(slh_cases(1)[SALTED].msg, slh_cases(2)[SALTED].msg);
}

/// The digest of a signature as a verifier computes it: R = sig[..16],
/// H_msg over M′ = 00 00 msg.
fn digest_of(pk: &[u8], msg: &[u8], sig: &[u8]) -> Digest {
    let r: [u8; N] = sig[..N].try_into().unwrap();
    let inner = Sha256::new()
        .chain_update(r)
        .chain_update(pk)
        .chain_update([0u8, 0])
        .chain_update(msg)
        .finalize();
    let outer = Sha256::new()
        .chain_update(r)
        .chain_update(&pk[..N])
        .chain_update(inner)
        .chain_update([0u8; 4])
        .finalize();
    Digest {
        r,
        raw: outer[..30].try_into().unwrap(),
    }
}

#[test]
fn edge_cases_have_their_digest_shapes() {
    type Shape = fn(&Digest) -> bool;
    let shapes: [(&str, Shape); 7] = [
        ("leaf0=0", |d| d.ht_leaves()[0] == 0),
        ("leaf0=511", |d| d.ht_leaves()[0] == 511),
        ("leaf6=0", |d| d.ht_leaves()[6] == 0),
        ("leaf6=511", |d| d.ht_leaves()[6] == 511),
        ("fors0=0", |d| d.fors_indices()[0] == 0),
        ("fors13=4095", |d| d.fors_indices()[13] == 4095),
        ("unused_bits_set", |d| d.unused_bits_all_set()),
    ];
    for seed in [1u64, 2] {
        let cs = slh_cases(seed);
        for (i, (c, (name, has))) in cs[EDGE..SHAPE].iter().zip(&shapes).enumerate() {
            assert_eq!(c.class, "edge");
            assert_eq!(c.msg.len(), 32);
            assert_eq!(c.what, *name, "edge[{i}]");
            assert!(
                has(&digest_of(&c.pk, &c.msg, &c.sig)),
                "seed {seed} edge[{i}] {name}"
            );
        }
    }
}

fn run_cases(args: &[&str]) -> Value {
    let out = Command::new(CASES).args(args).output().unwrap();
    assert!(out.status.success(), "cases {args:?}: {out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
    serde_json::from_str(&text).unwrap()
}

fn slh_ref() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crosscheck/slh_ref.py")
}

/// `cases --raw` piped into `python3 -I -B slh_ref.py --check -`.
fn python_check(args: &[&str]) -> (i32, Value) {
    let raw = Command::new(CASES)
        .args(args)
        .arg("--raw")
        .output()
        .unwrap();
    assert!(raw.status.success());
    let mut py = Command::new("python3")
        .args(["-I", "-B"])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(slh_ref())
        .args(["--check", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 runs");
    py.stdin.take().unwrap().write_all(&raw.stdout).unwrap();
    let out = py.wait_with_output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    (
        out.status.code().unwrap_or(-1),
        serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("{e}: {text}")),
    )
}

#[test]
fn every_expectation_agrees_with_the_python_reference() {
    for seed in ["1", "2"] {
        let (code, r) = python_check(&["--seed", seed, "--set", "verify"]);
        assert_eq!(
            (code, &r["ok"], &r["n"], &r["malformed"]),
            (0, &json!(true), &json!(N_CASES), &json!(0)),
            "seed {seed}: {r}"
        );
    }
    let (code, r) = python_check(&["--seed", "1000", "--set", "workload"]);
    assert_eq!(
        (code, &r["ok"], &r["n"], &r["malformed"]),
        (0, &json!(true), &json!(64), &json!(0)),
        "{r}"
    );
}

#[test]
fn the_baseline_passes_every_class() {
    for seed in [1u64, 2] {
        let cases: Vec<Case> = slh_cases(seed).iter().map(SlhCase::to_case).collect();
        assert_eq!(cases, iface::verify_cases(seed));
        let v = verify(BASE, &cases, &mainnet().unwrap());
        assert_eq!(
            v["detail"],
            "135 cases passed: salted 16, length 3, edge 7, shape 6, foreign 4, mutation 67, trap 32",
            "seed {seed}: {v}"
        );
    }
}

#[test]
fn workload_1000_reproduces_the_spike() {
    let w = iface::workload_slh_cases(1000);
    let (pk, signed) = harness::slh::spike_cases(1000, 64);
    assert_eq!(w.len(), iface::WORKLOAD_CASES);
    for (c, s) in w.iter().zip(&signed) {
        assert_eq!(
            (c.class, &c.pk[..], &c.msg, &c.sig, &c.expect),
            ("workload", &pk[..], &s.msg, &s.sig, &Expect::Bool(true))
        );
    }
    let cases: Vec<Case> = w.iter().map(SlhCase::to_case).collect();
    assert_eq!(cases, iface::workload(1000));
    let m = &bench(BASE, BASE, &cases, &mainnet().unwrap()).unwrap()["metrics"];
    assert_eq!(m["fee_ratio"], 1.0, "{m}");
    assert_eq!(m["script_bytes"], 2074, "{m}");
    assert_eq!(m["fits_tx"], false, "{m}");
    assert!(
        (m["cpu_mean"].as_f64().unwrap() - 44_790_228_271.0).abs() < 1.0,
        "{m}"
    );
    assert!(
        (m["mem_mean"].as_f64().unwrap() - 76_010_554.0).abs() < 1.0,
        "{m}"
    );
    assert_eq!(
        (m["cpu_max"].as_i64(), m["mem_max"].as_i64()),
        (Some(48_331_636_986), Some(81_275_557)),
        "{m}"
    );
}

#[test]
fn the_official_vectors_through_the_baseline() {
    let cases: Vec<Case> = vectors()
        .iter()
        .map(|v| Case {
            class: "official",
            args: vec![data::bytes(&v.pk), data::bytes(&v.msg), data::bytes(&v.sig)],
            expect: Expect::Bool(v.valid),
        })
        .collect();
    assert_eq!(cases.len(), 6);
    let v = verify(BASE, &cases, &mainnet().unwrap());
    assert_eq!(v["detail"], "6 cases passed: official 6", "{v}");
}

#[test]
fn cases_bin_prints_the_kit_format() {
    let all = slh_cases(1);
    let v = run_cases(&["--seed", "1", "--set", "verify"]);
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), N_CASES);
    assert_eq!(cases[0]["id"], "salted.0");
    assert_eq!(cases[MUTATION]["id"], "mutation.0");
    assert_eq!(cases[N_CASES - 1]["id"], "trap.31");
    for (c, l) in cases.iter().zip(all.iter()) {
        assert_eq!(c.as_object().unwrap().len(), 2, "{c}");
        let args = c["args"].as_array().unwrap();
        assert_eq!(args.len(), 3);
        for (a, b) in args.iter().zip([&l.pk, &l.msg, &l.sig]) {
            assert_eq!(a, &json!({ "bytes": hex(b) }));
        }
    }
    let w = run_cases(&["--seed", "1", "--set", "workload"]);
    let w = w["cases"].as_array().unwrap();
    assert_eq!(w.len(), 64);
    assert_eq!(
        (&w[0]["id"], &w[63]["id"]),
        (&json!("workload.0"), &json!("workload.63"))
    );
    let raw = run_cases(&["--seed", "1", "--set", "verify", "--raw"]);
    let raw = raw["cases"].as_array().unwrap();
    assert_eq!(raw.len(), N_CASES);
    for (c, l) in raw.iter().zip(all.iter()) {
        let keys: Vec<&str> = c.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        assert_eq!(keys, ["expect", "id", "msg", "pk", "sig"], "{c}");
        assert_eq!(
            (&c["pk"], &c["msg"], &c["sig"]),
            (&json!(hex(&l.pk)), &json!(hex(&l.msg)), &json!(hex(&l.sig)))
        );
        let want = match &l.expect {
            Expect::Bool(b) => json!(b),
            Expect::BoolOrError(false) => json!("false|error"),
            e => panic!("{e:?}"),
        };
        assert_eq!(c["expect"], want);
    }
    assert_eq!(
        raw.iter().filter(|c| c["expect"] == "false|error").count(),
        6
    );
    assert_eq!(raw[SHAPE]["id"], "shape.0");
    let sub = run_cases(&["--seed", "1", "--set", "verify", "--classes", "shape,trap"]);
    let ids: Vec<&str> = sub["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 38);
    assert_eq!(
        (ids[0], ids[5], ids[6], ids[37]),
        ("shape.0", "shape.5", "trap.0", "trap.31")
    );
    let out = Command::new(CASES)
        .args(["--seed", "1", "--set", "verify", "--classes", "nope"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("this set has salted,length,edge,shape,foreign,mutation,trap")
            && err.contains(CONTRACT),
        "{err}"
    );
    for bad in [
        &["--seed", "1", "--set", "workload", "--classes", "salted"][..],
        &["--seed", "x", "--set", "verify"],
        &["--set", "verify"],
        &["--seed", "1", "--set", "other"],
    ] {
        let out = Command::new(CASES).args(bad).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{bad:?}");
        assert!(out.stdout.is_empty(), "{bad:?}");
    }
}

fn program(src: &str) -> String {
    let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
    hex(&p.to_flat().unwrap())
}

/// Review focus 1: a program that answers with Data (`Constr 1 []`, what
/// another toolchain may export for True) or with an integer is refused at
/// the first case, with a detail that names what it got.
#[test]
fn a_data_encoded_bool_is_refused_with_a_readable_detail() {
    let cases = iface::verify_cases(1);
    let c = mainnet().unwrap();
    for (body, got) in [
        ("(con data (Constr 1 []))", "a Data value"),
        ("(con integer 1)", "1"),
    ] {
        let p = program(&format!("(program 1.1.0 (lam a (lam b (lam c {body}))))"));
        let v = verify(p.as_bytes(), &cases, &c);
        assert_eq!(v["ok"], false, "{v}");
        assert!(v.get("infra").is_none(), "{v}");
        assert_eq!(
            v["detail"],
            format!("salted[0]: expected true, got {got}"),
            "{body}"
        );
    }
}

#[test]
fn the_time_limits_are_the_designs() {
    assert_eq!(
        (TIME_LIMITS.case, TIME_LIMITS.base, TIME_LIMITS.per_case),
        (
            Duration::from_secs(90),
            Duration::from_secs(120),
            Duration::from_secs(4)
        )
    );
    let v = harness::verify_limits(&iface::verify_cases(1));
    assert_eq!(
        (v.case, v.total),
        (Duration::from_secs(90), Duration::from_secs(660))
    );
    let b = harness::bench_phase_limits(&iface::workload(1));
    assert_eq!(
        (b.case, b.total),
        (Duration::from_secs(90), Duration::from_secs(376))
    );
    let w = TIME_LIMITS.for_cases(iface::WRAPPER_CASES);
    assert_eq!(w.total, Duration::from_secs(136));
    // Within cb's hour: verify, then bench's two phases and the wrapper's.
    assert!(v.total < Duration::from_secs(3600));
    assert!(2 * b.total + w.total < Duration::from_secs(3600));
}
