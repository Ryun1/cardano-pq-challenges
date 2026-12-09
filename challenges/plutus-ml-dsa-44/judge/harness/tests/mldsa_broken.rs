//! The seven broken programs in `preflight/broken/` are wrong, and verify says
//! where: each patch's `program.flat.hex` hunks are applied to the baseline
//! here, and verify's `detail` is pinned for seed 1. Each is the baseline
//! with one shortcut, in the source the patch also carries:
//! - `no-norm-check` drops ‖z‖∞ < γ1−β: `norm[0]`.
//! - `lax-hint` drops HintBitUnpack's three malformed-encoding checks:
//!   `hint[0]`.
//! - `off-by-one` accepts ‖z‖∞ = γ1−β (`<=` for `<`): `norm[0]`, the case
//!   exactly at the bound.
//! - `partial` compares only c̃'s first two bytes: `ctilde[1]`
//!   (`ctilde[0]` agrees in one byte only).
//! - `tr-of-rho` hashes ρ for tr: the first valid case, `official[2]`
//!   (cip0206.v0; the official vectors come before `salted`).
//! - `msg-prefix32` computes μ over the message's first 32 bytes: the first
//!   valid case with a longer message, `official[2]` again (47 bytes).
//! - `constant` returns True: the first case expecting False, `official[0]`.
//!
//! `crosscheck/mldsa_mutants.py` models the same shortcuts (`skip_norm`,
//! `hint_lax`, `norm_le`, `ctilde_prefix2`, `tr_of_rho`, `msg_first_32`,
//! `constant_true`) and stops first at the same cases on seed 1.
//!
//! The verify run is slow (each valid case takes seconds; `no-norm-check` and
//! `lax-hint` run some 40 cases before they are refused), so it is ignored by
//! default: `cargo test --release -p harness --test mldsa_broken -- --ignored`.

use harness::{iface, verify};
use uplc_kit::costs::mainnet;

const BASE: &str = include_str!("../../../baseline/program.flat.hex");

/// (name, patch, the program `differential/programs/<name>.flat.hex`,
/// verify's detail on seed 1)
const BROKEN: [(&str, &str, &str, &str); 7] = [
    (
        "no-norm-check",
        include_str!("../../../preflight/broken/no-norm-check.patch"),
        include_str!("../../differential/programs/no-norm-check.flat.hex"),
        "norm[0]: expected false, got true",
    ),
    (
        "lax-hint",
        include_str!("../../../preflight/broken/lax-hint.patch"),
        include_str!("../../differential/programs/lax-hint.flat.hex"),
        "hint[0]: expected false, got true",
    ),
    (
        "off-by-one",
        include_str!("../../../preflight/broken/off-by-one.patch"),
        include_str!("../../differential/programs/off-by-one.flat.hex"),
        "norm[0]: expected false, got true",
    ),
    (
        "partial",
        include_str!("../../../preflight/broken/partial.patch"),
        include_str!("../../differential/programs/partial.flat.hex"),
        "ctilde[1]: expected false, got true",
    ),
    (
        "tr-of-rho",
        include_str!("../../../preflight/broken/tr-of-rho.patch"),
        include_str!("../../differential/programs/tr-of-rho.flat.hex"),
        "official[2]: expected true, got false",
    ),
    (
        "msg-prefix32",
        include_str!("../../../preflight/broken/msg-prefix32.patch"),
        include_str!("../../differential/programs/msg-prefix32.flat.hex"),
        "official[2]: expected true, got false",
    ),
    (
        "constant",
        include_str!("../../../preflight/broken/constant.patch"),
        include_str!("../../differential/programs/constant.flat.hex"),
        "official[0]: expected false, got true",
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

/// Each patch changes the program and the source, says what it breaks, and
/// its program is the one the differential runs.
#[test]
fn every_broken_patch_carries_its_program_and_source_change() {
    for (name, patch, program, _) in BROKEN {
        assert!(
            patch
                .starts_with("Challenge: plutus-ml-dsa-44\nBuilds-on: baseline\nSummary: broken: "),
            "{name}: header"
        );
        assert!(
            patch.contains("diff --git a/src/lib/"),
            "{name}: no src/lib change"
        );
        let hex = apply(BASE, patch, "program.flat.hex");
        assert_ne!(hex, BASE, "{name}: the program did not change");
        assert_eq!(
            hex, program,
            "{name}: differential/programs/{name}.flat.hex is not the patched program"
        );
    }
}

#[test]
#[ignore = "slow: about 40 valid cases per patch; run with --release -- --ignored"]
fn verify_refuses_every_broken_program_where_the_classes_say() {
    let costs = mainnet().unwrap();
    let cases = iface::verify_cases(1);
    for (name, patch, _, want) in BROKEN {
        let hex = apply(BASE, patch, "program.flat.hex");
        let v = verify(hex.as_bytes(), &cases, &costs);
        assert_eq!(v["ok"], false, "{name}: {v}");
        assert_eq!(v["detail"], want, "{name}: {v}");
        eprintln!("{name}, seed 1: {want}");
    }
}
