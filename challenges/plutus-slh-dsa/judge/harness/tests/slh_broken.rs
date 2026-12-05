//! The five broken programs in `preflight/broken/` are wrong, and verify says
//! where: each patch's `program.flat.hex` hunks are applied to the baseline
//! here, and verify's `detail` is pinned for seeds 1 and 2. Each is the
//! baseline with one shortcut. `leaf-table-short` reads the keypair address
//! word from a table with no entry for 511, so it fails at the first valid
//! case with a hypertree leaf of 511 at any layer (`edge[1]` at the latest);
//! that case is found here from the cases' own digests.
//!
//! Run with `--release`: one valid case is about 45e9 steps.

use harness::slh::{Digest, N};
use harness::{iface, verify};
use sha2::{Digest as _, Sha256};
use uplc_kit::costs::mainnet;

const BASE: &str = include_str!("../../../baseline/program.flat.hex");

/// Where verify refuses a broken program: a fixed detail, or the first valid
/// case with a 511 hypertree leaf.
#[derive(Clone, Copy)]
enum Refused {
    Detail(&'static str),
    Leaf511,
}

const BROKEN: [(&str, &str, Refused); 5] = [
    (
        "off-by-one",
        include_str!("../../../preflight/broken/off-by-one.patch"),
        Refused::Detail("salted[0]: expected true, got false"),
    ),
    (
        "partial",
        include_str!("../../../preflight/broken/partial.patch"),
        Refused::Detail("trap[8]: expected false, got true"),
    ),
    (
        "constant",
        include_str!("../../../preflight/broken/constant.patch"),
        Refused::Detail("shape[0]: expected false or an error, got true"),
    ),
    (
        "no-length-check",
        include_str!("../../../preflight/broken/no-length-check.patch"),
        Refused::Detail("shape[1]: expected false or an error, got true"),
    ),
    (
        "leaf-table-short",
        include_str!("../../../preflight/broken/leaf-table-short.patch"),
        Refused::Leaf511,
    ),
];

/// Applies the hunks a unified diff holds for `path` to `base`, exactly (no
/// fuzz): every context and removed line must match the base where the hunk
/// says. Hunks for other files are skipped.
fn apply(base: &str, patch: &str, path: &str) -> String {
    let old: Vec<&str> = base.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut at = 0usize; // next unconsumed line of `old`
    let mut in_file = false;
    let mut hunks = 0;
    let mut lines = patch.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            in_file = rest == format!("a/{path} b/{path}");
            continue;
        }
        if !in_file || !line.starts_with("@@ ") {
            continue;
        }
        hunks += 1;
        // "@@ -start[,len] +start[,len] @@"
        let minus = line.split(' ').nth(1).unwrap().trim_start_matches('-');
        let start: usize = minus.split(',').next().unwrap().parse().unwrap();
        let start = start.saturating_sub(1);
        assert!(start >= at, "{path}: hunks out of order");
        out.extend(old[at..start].iter().map(|s| s.to_string()));
        at = start;
        while let Some(body) = lines.peek() {
            let body = *body;
            if body.starts_with("diff --git ") || body.starts_with("@@ ") {
                break;
            }
            lines.next();
            if body.starts_with('\\') {
                continue; // "\ No newline at end of file"
            }
            let (tag, text) = body.split_at(1);
            match tag {
                " " | "-" => {
                    assert_eq!(old.get(at), Some(&text), "{path}: line {} differs", at + 1);
                    if tag == " " {
                        out.push(text.to_string());
                    }
                    at += 1;
                }
                "+" => out.push(text.to_string()),
                _ => panic!("{path}: unexpected hunk line {body:?}"),
            }
        }
    }
    assert!(hunks > 0, "the patch has no hunk for {path}");
    out.extend(old[at..].iter().map(|s| s.to_string()));
    out.join("\n") + "\n"
}

/// The digest of a signature as a verifier computes it: R = sig[..16],
/// H_msg over M′ = 00 00 msg (as in `slh_iface.rs`).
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

/// The label of the first case among `salted`, `length` and `edge` whose
/// digest has 511 among its hypertree leaves.
fn first_leaf_511(seed: u64) -> String {
    let mut seen = std::collections::HashMap::new();
    for c in iface::verify_slh_cases(seed) {
        let i = seen.entry(c.class).or_insert(0usize);
        let label = format!("{}[{}]", c.class, *i);
        *i += 1;
        if !["salted", "length", "edge"].contains(&c.class) {
            break;
        }
        if digest_of(&c.pk, &c.msg, &c.sig).ht_leaves().contains(&511) {
            return label;
        }
    }
    panic!("seed {seed}: no valid case has a 511 leaf");
}

#[test]
fn the_line_diff_helper_applies_and_checks() {
    let base = "a\nb\nc\nd\n";
    let patch =
        "Challenge: x\n\ndiff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -2,2 +2,2 @@\n b\n-c\n+C\n\
                 diff --git a/g b/g\n@@ -1 +1 @@\n-a\n+z\n";
    assert_eq!(apply(base, patch, "f"), "a\nb\nC\nd\n");
    let wrong = "diff --git a/f b/f\n@@ -1 +1 @@\n-x\n+y\n";
    assert!(std::panic::catch_unwind(|| apply(base, wrong, "f")).is_err());
}

#[test]
fn every_broken_patch_carries_its_source_change() {
    for (name, patch, _) in BROKEN {
        assert!(
            patch.contains("diff --git a/src/lib/slh.ak b/src/lib/slh.ak"),
            "{name}: no src/lib/slh.ak change"
        );
        assert!(
            patch.contains("Summary: broken: "),
            "{name}: summary is not `broken: …`"
        );
    }
}

#[test]
fn verify_refuses_every_broken_program_where_the_classes_say() {
    let costs = mainnet().unwrap();
    for seed in [1, 2] {
        let cases = iface::verify_cases(seed);
        for (name, patch, refused) in BROKEN {
            let hex = apply(BASE, patch, "program.flat.hex");
            assert_ne!(hex, BASE, "{name}: the program did not change");
            let want = match refused {
                Refused::Detail(d) => d.to_string(),
                Refused::Leaf511 => format!("{}: expected true, got false", first_leaf_511(seed)),
            };
            let v = verify(hex.as_bytes(), &cases, &costs);
            assert_eq!(v["ok"], false, "{name}, seed {seed}: {v}");
            assert_eq!(v["detail"], want.as_str(), "{name}, seed {seed}: {v}");
            eprintln!("{name}, seed {seed}: {want}");
        }
    }
}
