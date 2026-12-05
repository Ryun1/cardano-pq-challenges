//! The mutant suite: every wrong verifier modelled by
//! `crosscheck/slh_mutants.py` (a second FIPS 205 verifier, stdlib only,
//! with switches that each take one shortcut a cheaper verifier might take)
//! fails at least one verify case on every seed 1..=8, and the unmutated
//! model passes every case.
//!
//! The `skip_if_*` mutants answer True without verifying when some test of
//! the key, the message or the signature passes. They are caught by the
//! `mutation` twin of the first workload case they skip, so on a seed whose
//! workload has no such case they may survive: each, on every seed, is
//! either caught or skips no workload case of that seed.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const CASES: &str = env!("CARGO_BIN_EXE_cases");

/// Every mutant `slh_mutants.py` runs (its `MUTANTS`), compared exactly,
/// sorted.
const MUTANTS: [&str; 40] = [
    "also_context",
    "also_internal",
    "also_prehash",
    "bottom_leaf_8bit",
    "constant_true",
    "csum_8bit",
    "error_not_false",
    "fors_digits_lsb_first",
    "fors_table_no_0",
    "fors_table_no_4095",
    "fors_w3_no_0",
    "fors_w3_no_57343",
    "idx_leaf_unmasked",
    "idx_tree_unmasked",
    "keypair_table_no_0",
    "keypair_table_no_511",
    "leaf_1byte",
    "memorise",
    "msg_first_1024",
    "msg_first_4096",
    "no_pk_len",
    "no_prefix",
    "no_sig_len",
    "root_prefix1",
    "root_prefix15",
    "root_prefix8",
    "root_suffix8",
    "skip_checksum",
    "skip_fors_tree_13",
    "skip_if_msg0_lt_64",
    "skip_if_msglen_odd",
    "skip_if_pk0_lt_85",
    "skip_if_r0_lt_64",
    "skip_root",
    "stop_one_layer_early",
    "swap_merkle_level_4",
    "top_leaf_8bit",
    "trailing_pk",
    "trailing_sig",
    "tree_address_32bit",
];

/// Mutants that answer every input as the contract does, so no case can
/// catch them (they are not wrong verifiers), with the reason. None.
const NOT_WRONG: [(&str, &str); 0] = [];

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

/// Every wrong verifier in `slh_mutants.py` fails at least one case on
/// every seed 1..=8 (the `skip_if_*` ones: or skip no workload case of that
/// seed), and the unmutated model passes them all. Prints, per mutant, the
/// class that caught it first on each seed.
#[test]
fn every_shortcut_fails_a_case_on_every_seed() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("slh-mutants");
    std::fs::create_dir_all(&dir).unwrap();
    let files = write_sets(&dir, "verify", "seed");
    let wfiles = write_sets(&dir, "workload", "workload");
    let mut py = Command::new("python3");
    py.args(["-I", "-B"])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(crosscheck("slh_mutants.py"));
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
    let not_wrong: Vec<&str> = NOT_WRONG.iter().map(|(n, _)| *n).collect();
    let mut survivors = Vec::new();
    for (name, per) in mutants {
        let first: Vec<Option<&str>> = files
            .iter()
            .map(|f| per[f.to_str().unwrap()].as_str())
            .collect();
        if not_wrong.contains(&name.as_str()) {
            if first.iter().all(Option::is_none) {
                survivors.push(name.as_str());
            }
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
        let classes: Vec<&str> = first
            .iter()
            .map(|id| id.map_or("-", |id| id.split('.').next().unwrap()))
            .collect();
        let ids: Vec<&str> = first.iter().map(|id| id.unwrap_or("-")).collect();
        println!(
            "mutant {name:<22} first caught by {}  ({})",
            classes.join(" "),
            ids.join(" ")
        );
    }
    assert_eq!(survivors, not_wrong);
}
