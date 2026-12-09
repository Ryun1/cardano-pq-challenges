//! The mutant suite: every wrong verifier modelled by
//! `crosscheck/mldsa_mutants.py` (a second FIPS 204 verifier, stdlib only,
//! sharing no code with `mldsa_ref.py`, with switches that each take one
//! shortcut a cheaper verifier might take) fails at least one verify case on
//! every seed 1..=8, and the unmutated model passes every case.
//!
//! The `skip_if_*` mutants answer True without verifying when some test of
//! the key, the message or the signature passes. They are caught by the
//! `mutation` twin of the first workload case they skip, so on a seed whose
//! workload has no such case they may survive: each, on every seed, is
//! either caught or skips no workload case of that seed.
//!
//! [`NOT_CAUGHT`] lists the wrong verifiers no class catches, and why;
//! [`NOT_WRONG`] the switches that change nothing a verdict depends on. Both
//! are checked: each must survive every seed, so a class that starts
//! catching one fails this test until the list is updated.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const CASES: &str = env!("CARGO_BIN_EXE_cases");

/// Every mutant `mldsa_mutants.py` runs (its `MUTANTS`), compared exactly,
/// sorted.
const MUTANTS: [&str; 32] = [
    "also_context",
    "also_internal",
    "also_prehash",
    "constant_true",
    "ctilde_prefix1",
    "ctilde_prefix2",
    "ctilde_prefix3",
    "ctilde_prefix4",
    "error_not_false",
    "expand_a_5_blocks",
    "hint_lax",
    "hint_no_count_max",
    "hint_no_count_min",
    "hint_no_order",
    "hint_no_tail",
    "memorise",
    "msg_first_1024",
    "msg_first_32",
    "no_prefix",
    "norm_le",
    "norm_pos_only",
    "sample_in_ball_1_block",
    "skip_if_ctilde0_lt_64",
    "skip_if_msg0_lt_64",
    "skip_if_msglen_odd",
    "skip_if_pk0_lt_64",
    "skip_norm",
    "skip_wrap",
    "tr_of_rho",
    "trailing_pk",
    "trailing_sig",
    "wrap_r0_unshifted",
];

/// Wrong verifiers that no verify class catches, with the reason. Each
/// survives every seed (checked).
const NOT_CAUGHT: [(&str, &str); 6] = [
    (
        "ctilde_prefix3",
        "a c~ that agrees with c~' in 3 bytes costs about 2^24 signing attempts to \
         grind, and a random case agrees with P = 2^-24",
    ),
    ("ctilde_prefix4", "as ctilde_prefix3, at 2^32"),
    (
        "expand_a_5_blocks",
        "a RejNTTPoly that needs a sixth SHAKE128 block (over 24 rejections in 280 \
         draws, each with P = 8191/2^23) never occurs at random",
    ),
    (
        "sample_in_ball_1_block",
        "SampleInBall uses about 42 of the first block's 128 index bytes; needing \
         more than 128 never occurs at random",
    ),
    (
        "hint_no_count_min",
        "a decreasing count reads as an empty polynomial, so a mauled encoding keeps \
         the hint vector only if the signer's vector has an empty polynomial: about \
         2^-21 to 2^-22 of honest signatures (0 in 480k polynomials measured). Such a \
         signature has a second valid encoding under this mutant, so catching it \
         needs a pre-ground static vector, not a per-run case; until there is one, a \
         record's verifier must keep the count-min check (a review item)",
    ),
    (
        "hint_no_count_max",
        "with the order and count-min checks kept, the decoded weight is the last \
         count, so any count over omega gives a weight over omega = 80, which no \
         honest signature has; any change to the hint vector changes w1', so c~ \
         fails (hint's count_over_omega isolates the fully lax decoder)",
    ),
];

/// Switches that answer every input as the contract does, so no case can
/// catch them (they are not wrong verifiers), with the reason. Each
/// survives every seed (checked).
const NOT_WRONG: [(&str, &str); 1] = [(
    "wrap_r0_unshifted",
    "where Decompose wraps, r0 is at most 0 with or without the -1, and UseHint \
     reads only its sign",
)];

fn crosscheck(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crosscheck")
        .join(file)
}

/// `cases --seed s --set <set> --raw` for s in 1..=8, written in parallel.
fn write_sets(dir: &Path, set: &str, stem: &str) -> Vec<PathBuf> {
    let files: Vec<PathBuf> = (1..=8)
        .map(|s| dir.join(format!("{stem}{s}.json")))
        .collect();
    let children: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let seed = (i + 1).to_string();
            Command::new(CASES)
                .args(["--seed", &seed, "--set", set, "--raw"])
                .stdout(std::fs::File::create(f).unwrap())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut c in children {
        assert!(c.wait().unwrap().success());
    }
    files
}

/// Every wrong verifier in `mldsa_mutants.py` fails at least one case on
/// every seed 1..=8 (the `skip_if_*` ones: or skip no workload case of that
/// seed), apart from the listed survivors, which survive every seed; and the
/// unmutated model passes them all. Prints, per mutant, the case that caught
/// it first on each seed.
#[test]
fn every_shortcut_fails_a_case_on_every_seed() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mldsa-mutants");
    std::fs::create_dir_all(&dir).unwrap();
    let files = write_sets(&dir, "verify", "seed");
    let wfiles = write_sets(&dir, "workload", "workload");
    let mut py = Command::new("python3");
    py.args(["-I", "-B"])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(crosscheck("mldsa_mutants.py"));
    for w in &wfiles {
        py.arg("--workload").arg(w);
    }
    let out = py.args(&files).output().expect("python3 runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    for f in &files {
        let key = f.to_str().unwrap();
        assert_eq!(r["model"][key], json!([]), "the model fails {key}");
    }
    let mutants = r["mutants"].as_object().unwrap();
    let names: Vec<&str> = mutants.keys().map(|k| k.as_str()).collect();
    let mut want = MUTANTS.to_vec();
    want.sort_unstable();
    assert_eq!(names, want, "the mutant list changed");
    let survivors: Vec<&str> = NOT_CAUGHT
        .iter()
        .chain(NOT_WRONG.iter())
        .map(|(n, _)| *n)
        .collect();
    for (name, per) in mutants {
        let first: Vec<Option<&str>> = files
            .iter()
            .map(|f| per[f.to_str().unwrap()].as_str())
            .collect();
        let ids: Vec<&str> = first.iter().map(|id| id.unwrap_or("-")).collect();
        println!("mutant {name:<24} first caught by {}", ids.join(" "));
        if survivors.contains(&name.as_str()) {
            assert!(
                first.iter().all(Option::is_none),
                "{name} is listed as surviving but is caught: {ids:?}; update the list"
            );
            continue;
        }
        let missed: Vec<usize> = (0..first.len()).filter(|&i| first[i].is_none()).collect();
        if name.starts_with("skip_if_") {
            for &i in &missed {
                let skipped = &r["skipped"][name][wfiles[i].to_str().unwrap()];
                assert_eq!(
                    skipped,
                    &json!([]),
                    "{name} survives seed {} but skips workload cases",
                    i + 1
                );
            }
        } else {
            assert!(
                missed.is_empty(),
                "{name} survives seeds {:?}",
                missed.iter().map(|i| i + 1).collect::<Vec<_>>()
            );
        }
    }
}
