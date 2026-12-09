//! The ML-DSA-44 test-case generator (`harness::mldsa`): the FIPS 204 module is byte-identical to the
//! crate on keygen and honest signing, the generation is a function of its seed, the five official vectors are the
//! vendored ones and both verifiers give their answers, each patched signer hits the shape it names, every
//! malformed hint and every c̃-prefix signature is accepted by the Python reference with exactly that check
//! relaxed (and rejected by it, by the crate and by the FIPS 204 module as it stands), and the Python
//! reference (`crosscheck/mldsa_ref.py`, stdlib only) agrees with the crate on every ACVP ML-DSA-44 case.
//!
//! The ignored `write_openssl_inputs` writes the inputs of `crosscheck/openssl-check.sh` (local only,
//! OpenSSL 3.5 or later).

use harness::mldsa::fips::{self, EdgeKind, Lax, NormShape};
use harness::mldsa::{
    grind_ctilde_prefix, maul_hint, prehash_sha512_m_prime, sig_off, vectors, verify, verify_ctx,
    verify_fips, verify_internal, HintMaul, Key, BETA, GAMMA1, OMEGA, PK_LEN, SIG_LEN,
};
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

fn mldsa_ref() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crosscheck/mldsa_ref.py")
}

/// Runs `python3 -I -B mldsa_ref.py <args>` (no bytecode written); returns the exit code and stdout.
fn run_python(args: &[&str]) -> (i32, String) {
    let out = Command::new("python3")
        .args(["-I", "-B"])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(mldsa_ref())
        .args(args)
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8(out.stdout).unwrap();
    if out.status.code().is_none() {
        panic!(
            "mldsa_ref.py was killed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    (out.status.code().unwrap(), stdout)
}

fn last_json(stdout: &str) -> Value {
    let last = stdout.lines().last().unwrap_or("");
    serde_json::from_str(last)
        .unwrap_or_else(|e| panic!("mldsa_ref.py printed no JSON ({e}): {stdout}"))
}

type Case = (String, Vec<u8>, Vec<u8>, Vec<u8>, bool);

/// Writes `cases` (name, pk, msg, sig, expect) as JSON lines and runs `mldsa_ref.py --check` on them, with
/// `--lax <lax>` when given. Returns the per-case `ref` verdicts and the summary.
fn python_check(file: &str, cases: &[Case], lax: Option<&str>) -> (Vec<bool>, Value) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{file}.jsonl"));
    let text: String = cases
        .iter()
        .map(|(n, pk, m, s, e)| {
            format!(
                "{}\n",
                json!({"name": n, "pk": hex::encode(pk), "msg": hex::encode(m), "sig": hex::encode(s), "expect": e})
            )
        })
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut args = vec!["--check", path.to_str().unwrap()];
    if let Some(l) = lax {
        args.extend(["--lax", l]);
    }
    let (_, stdout) = run_python(&args);
    let mut verdicts = Vec::new();
    let mut summary = Value::Null;
    for l in stdout.lines() {
        let v: Value = serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {stdout}"));
        if v["summary"] == json!(true) {
            summary = v;
        } else {
            verdicts.push(v["ref"].as_bool().unwrap());
        }
    }
    (verdicts, summary)
}

fn rnd_from(rng: &mut ChaCha20Rng) -> [u8; 32] {
    let mut r = [0u8; 32];
    rng.fill_bytes(&mut r);
    r
}

fn message(rng: &mut ChaCha20Rng, i: usize) -> Vec<u8> {
    let len = if i.is_multiple_of(2) {
        32
    } else {
        (rng.next_u32() % 1025) as usize
    };
    let mut m = vec![0u8; len];
    rng.fill_bytes(&mut m);
    m
}

fn z_coefs(sig: &[u8]) -> Vec<i64> {
    fips::z_decode(&sig[sig_off::Z..sig_off::H])
        .iter()
        .flatten()
        .copied()
        .collect()
}

fn hint_weight(sig: &[u8]) -> usize {
    let h = fips::hint_unpack(&sig[sig_off::H..], false).expect("a valid hint");
    h.iter().flatten().filter(|&&b| b).count()
}

/// The crate and the FIPS 204 module on one pure, empty-context case.
fn both(pk: &[u8], msg: &[u8], sig: &[u8]) -> (bool, bool) {
    (verify(pk, msg, sig), verify_fips(pk, msg, sig))
}

#[test]
fn constants_match_the_parameter_set() {
    assert_eq!((PK_LEN, SIG_LEN, OMEGA), (1312, 2420, 80));
    assert_eq!((GAMMA1, BETA), (131072, 78));
    assert_eq!(sig_off::Z + 4 * sig_off::Z_POLY, sig_off::H);
    assert_eq!(sig_off::H + OMEGA + 4, SIG_LEN);
    assert_eq!((fips::PK_LEN, fips::SIG_LEN), (PK_LEN, SIG_LEN));
}

#[test]
fn keygen_and_signing_match_the_crate() {
    for seed in 1..=8u64 {
        let mut rng = ChaCha20Rng::seed_from_u64(seed);
        let key = Key::generate(&mut rng);
        let fsk = fips::keygen(&key.xi);
        assert_eq!(key.pk[..], fsk.pk[..], "keygen, seed {seed}");
        for i in 0..4 {
            let msg = message(&mut rng, i);
            let rnd = rnd_from(&mut rng);
            let sig = key.sign_hedged(&msg, &rnd);
            assert_eq!(sig.len(), SIG_LEN);
            assert_eq!(
                sig,
                fips::sign_internal(&fsk, &[&[0, 0], &msg], &rnd),
                "hedged signing, seed {seed} case {i}"
            );
            assert_eq!(
                key.sign(&msg),
                fips::sign_internal(&fsk, &[&[0, 0], &msg], &[0u8; 32]),
                "deterministic signing, seed {seed} case {i}"
            );
            assert_eq!(
                both(&key.pk, &msg, &sig),
                (true, true),
                "seed {seed} case {i}"
            );
        }
    }
}

#[test]
fn deterministic() {
    let make = || {
        let mut rng = ChaCha20Rng::seed_from_u64(7);
        let key = Key::generate(&mut rng);
        let msg = message(&mut rng, 1);
        let rnd = rnd_from(&mut rng);
        (
            key.pk.to_vec(),
            msg.clone(),
            key.sign_hedged(&msg, &rnd),
            key.sign(&msg),
        )
    };
    assert_eq!(make(), make());
    let (_, _, hedged, det) = make();
    assert_ne!(hedged, det, "hedged and deterministic signatures differ");
}

/// The generation is the spike's `gen 1000`: one ChaCha20 stream from the seed, ξ first, then per case a
/// message (32 B for even i, else a length in [0, 1024]) and the hedging randomness. Pinned by hashes of the
/// spike's first two cases, so a change of the draw order or of the crate shows here.
#[test]
fn seed_1000_is_the_spike_generator() {
    let mut rng = ChaCha20Rng::seed_from_u64(1000);
    let key = Key::generate(&mut rng);
    let h = |b: &[u8]| hex::encode(Sha256::digest(b));
    assert_eq!(
        h(&key.pk),
        "26b8385b5b4c7b8a8c13a64d2a008751e479e57984aefc46564a23c647ce460b"
    );
    let want = [
        "d019bec9e9c385cfafd0aea78305ca0fee51230acaa13d6c6c160f18ff842507",
        "d02944c74f925869114759d85da036f8af822959d1a81f4900d96a901fe32ccc",
    ];
    for (i, w) in want.iter().enumerate() {
        let msg = message(&mut rng, i);
        assert_eq!(msg.len(), [32, 603][i]);
        assert_eq!(
            h(&key.sign_hedged(&msg, &rnd_from(&mut rng))),
            *w,
            "case {i}"
        );
    }
}

#[test]
fn the_signing_modes_bind_their_m_prime() {
    let mut rng = ChaCha20Rng::seed_from_u64(11);
    let key = Key::generate(&mut rng);
    let msg = message(&mut rng, 0);
    let ctx = key.sign_ctx(&msg, &[0x01]);
    assert!(verify_ctx(&key.pk, &msg, &[0x01], &ctx));
    assert!(
        !verify(&key.pk, &msg, &ctx),
        "a context signature is not a pure one"
    );
    assert_eq!(
        key.sign_ctx(&msg, &[]),
        key.sign(&msg),
        "an empty context is the pure mode"
    );
    let ph = key.sign_prehash_sha512(&msg);
    assert!(verify_internal(&key.pk, &prehash_sha512_m_prime(&msg), &ph));
    assert!(!verify(&key.pk, &msg, &ph));
    let raw = key.sign_internal(&[&msg]);
    assert!(verify_internal(&key.pk, &msg, &raw));
    assert!(!verify(&key.pk, &msg, &raw));
    assert_eq!(key.sign_internal(&[&[0, 0], &msg]), key.sign(&msg));
}

#[test]
fn official_vectors() {
    let v = vectors();
    assert_eq!(
        v.iter().map(|x| x.name).collect::<Vec<_>>(),
        ["acvp2", "acvp6", "cip0206.v0", "cip0206.v1", "cip0206.v2"]
    );
    assert_eq!(
        v.iter().map(|x| x.valid).collect::<Vec<_>>(),
        [false, false, true, false, false]
    );
    for x in &v {
        assert_eq!((x.pk.len(), x.sig.len()), (PK_LEN, SIG_LEN), "{}", x.name);
        assert_eq!(
            both(&x.pk, &x.msg, &x.sig),
            (x.valid, x.valid),
            "crate and FIPS 204 module on {}",
            x.name
        );
    }
    let json =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vectors/official.json"))
            .unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(json)),
        "9f348c2d60cf1169d37d324012ffabcd32cc627e4f3de822bf4761555d1340bc",
        "official.json is not the one SOURCE.md names"
    );
    let cases: Vec<Case> = v
        .iter()
        .map(|x| {
            (
                x.name.to_string(),
                x.pk.clone(),
                x.msg.clone(),
                x.sig.clone(),
                x.valid,
            )
        })
        .collect();
    let (verdicts, summary) = python_check("mldsa_gen_official", &cases, None);
    assert_eq!(verdicts, [false, false, true, false, false]);
    assert_eq!(summary["mismatches"], json!(0), "{summary}");
}

#[test]
fn the_python_reference_gives_all_sixty_acvp_answers() {
    let (code, stdout) = run_python(&["--acvp"]);
    let report = last_json(&stdout);
    assert_eq!(code, 0, "{stdout}");
    assert_eq!(report["python_ref_agrees"], json!("60/60"), "{report}");
    assert_eq!(
        report["raw_interface_cases"],
        json!([["acvp2", false], ["acvp6", false]]),
        "{report}"
    );
}

#[test]
fn the_python_reference_agrees_on_valid_signatures_and_flips() {
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let key = Key::generate(&mut rng);
    let mut cases: Vec<Case> = Vec::new();
    for i in 0..16 {
        let msg = message(&mut rng, i);
        let sig = key.sign_hedged(&msg, &rnd_from(&mut rng));
        let mut bad = sig.clone();
        bad[(i * 389) % SIG_LEN] ^= 1 << (i % 8);
        cases.push((format!("valid{i}"), key.pk.to_vec(), msg.clone(), sig, true));
        cases.push((format!("flip{i}"), key.pk.to_vec(), msg, bad, false));
    }
    let (verdicts, summary) = python_check("mldsa_gen_valid_flips", &cases, None);
    assert_eq!(summary["mismatches"], json!(0), "{summary}");
    for ((n, pk, m, s, e), v) in cases.iter().zip(&verdicts) {
        assert_eq!((*v, both(pk, m, s)), (*e, (*e, *e)), "{n}");
    }
}

#[test]
fn patched_signers_hit_their_shapes() {
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let key = Key::generate(&mut rng);
    let zb = (GAMMA1 - BETA) as i64;
    let fsk = key.fips();

    type Pred = Box<dyn Fn(&[u8], &[u8]) -> bool>;
    let edges: Vec<(EdgeKind, Pred)> = vec![
        (
            EdgeKind::ZMax,
            Box::new(move |_, s| z_coefs(s).contains(&(zb - 1))),
        ),
        (
            EdgeKind::ZMin,
            Box::new(move |_, s| z_coefs(s).contains(&-(zb - 1))),
        ),
        (
            EdgeKind::HintHeaviest,
            Box::new(|_, s| hint_weight(s) == OMEGA),
        ),
        (
            EdgeKind::HintLightest,
            Box::new(|_, s| hint_weight(s) <= 50),
        ),
        (
            EdgeKind::DecomposeWrap,
            Box::new(|pk, s| fips::wrap_hinted_coefs(pk, s) >= 1),
        ),
    ];
    for (kind, pred) in edges {
        let (msg, sig) = fsk.search_edge(kind, &mut rng);
        assert_eq!(sig.len(), SIG_LEN, "{kind:?}");
        assert!(pred(&key.pk, &sig), "{kind:?} does not have its shape");
        assert_eq!(
            both(&key.pk, &msg, &sig),
            (true, true),
            "{kind:?} must verify"
        );
        assert!(z_coefs(&sig).iter().all(|x| x.abs() < zb), "{kind:?}");
    }

    let msg = vec![0x42u8; 32];
    let sig = fsk.sign_no_norm_check(&msg, &mut rng);
    assert_eq!(sig.len(), SIG_LEN);
    assert!(
        z_coefs(&sig).iter().map(|x| x.abs()).max().unwrap() >= zb,
        "the norm check would not have rejected it"
    );
    assert_eq!(both(&key.pk, &msg, &sig), (false, false));
    let no_norm = Lax {
        no_norm: true,
        ..Default::default()
    };
    assert!(
        fips::verify(&key.pk, &msg, &[], &sig, no_norm),
        "accepted once the norm check is off"
    );

    type ZPred = Box<dyn Fn(&[i64]) -> bool>;
    let norms: Vec<(NormShape, ZPred)> = vec![
        (
            NormShape::ExactPos,
            Box::new(move |z| z.contains(&zb) && z.iter().all(|x| x.abs() <= zb)),
        ),
        (
            NormShape::ExactNeg,
            Box::new(move |z| z.contains(&-zb) && z.iter().all(|x| x.abs() <= zb)),
        ),
        (
            NormShape::FarPos,
            Box::new(|z| z.iter().any(|&x| x >= GAMMA1 as i64 - 8)),
        ),
        (
            NormShape::FarNeg,
            Box::new(|z| z.iter().any(|&x| x <= -(GAMMA1 as i64 - 8))),
        ),
    ];
    for (shape, pred) in norms {
        let (m, s) = fsk.search_norm(shape, &mut rng);
        assert!(pred(&z_coefs(&s)), "{shape:?}");
        assert_eq!(both(&key.pk, &m, &s), (false, false), "{shape:?}");
        assert!(fips::verify(&key.pk, &m, &[], &s, no_norm), "{shape:?}");
    }
}

#[test]
fn hint_mauls_are_lax_only() {
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let key = Key::generate(&mut rng);
    let msg = message(&mut rng, 0);
    let sig = key.sign_hedged(&msg, &rnd_from(&mut rng));
    assert!(
        hint_weight(&sig) < OMEGA - 1,
        "the base has room for the tail mauls"
    );
    let (obase_msg, obase) = key.fips().search_count_over_omega_base(&mut rng);
    assert_eq!(both(&key.pk, &obase_msg, &obase), (true, true));

    let kinds = [
        HintMaul::UnorderedA,
        HintMaul::UnorderedB,
        HintMaul::Repeat,
        HintMaul::TailA,
        HintMaul::TailB,
        HintMaul::CountAboveOmega,
    ];
    let mut cases: Vec<Case> = Vec::new();
    for kind in kinds {
        let (m, base) = if kind == HintMaul::CountAboveOmega {
            (&obase_msg, &obase)
        } else {
            (&msg, &sig)
        };
        let bad = maul_hint(base, kind);
        assert_eq!(bad.len(), SIG_LEN, "{kind:?}");
        assert_ne!(&bad, base, "{kind:?}");
        assert_eq!(
            both(&key.pk, m, &bad),
            (false, false),
            "{kind:?} is rejected by both strict verifiers"
        );
        assert!(
            fips::hint_unpack(&bad[sig_off::H..], false).is_none(),
            "{kind:?}: the strict decoder returns bottom"
        );
        assert_eq!(
            fips::hint_unpack(&bad[sig_off::H..], true),
            fips::hint_unpack(&base[sig_off::H..], false),
            "{kind:?}: the lax decoder reads the original hint vector"
        );
        let lax_hint = Lax {
            hint: true,
            ..Default::default()
        };
        assert!(
            fips::verify(&key.pk, m, &[], &bad, lax_hint),
            "{kind:?}: the lax FIPS verifier accepts it"
        );
        cases.push((format!("{kind:?}"), key.pk.to_vec(), m.clone(), bad, false));
    }
    let (strict, s) = python_check("mldsa_gen_hint_strict", &cases, None);
    assert_eq!(
        (strict, &s["mismatches"]),
        (vec![false; 6], &json!(0)),
        "{s}"
    );
    let (lax, s) = python_check("mldsa_gen_hint_lax", &cases, Some("hint"));
    assert_eq!(
        lax,
        vec![true; 6],
        "the Python reference with a lax hint decoder accepts every maul: {s}"
    );
    // Only that check: with the norm check off, or a prefix compare, the mauls stay rejected.
    for other in ["norm", "prefix1"] {
        let (v, _) = python_check("mldsa_gen_hint_other", &cases, Some(other));
        assert_eq!(
            v,
            vec![false; 6],
            "--lax {other} must not accept a hint maul"
        );
    }
}

#[test]
fn ctilde_prefix() {
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let key = Key::generate(&mut rng);
    let p = fips::pk_expand(&key.pk);
    let mut cases: Vec<Case> = Vec::new();
    for prefix in [1usize, 2] {
        let (msg, sig) = grind_ctilde_prefix(&key, prefix, &mut rng);
        assert_eq!(sig.len(), SIG_LEN);
        // c~' as the verifier recomputes it
        let mu = fips::mu_of(&p.tr, &[&[0, 0], &msg]);
        let z = fips::z_decode(&sig[sig_off::Z..sig_off::H]);
        let h = fips::hint_unpack(&sig[sig_off::H..], false).expect("a canonical hint");
        let ctp = fips::ct_prime(&p, &mu, &sig[..32], &fips::az_hat(&p, &z), &h);
        let matched = sig[..32]
            .iter()
            .zip(&ctp)
            .take_while(|(a, b)| a == b)
            .count();
        assert_eq!(
            matched, prefix,
            "c~ and c~' agree in exactly {prefix} leading bytes"
        );
        assert!(
            z.iter().flatten().all(|x| x.abs() < (GAMMA1 - BETA) as i64),
            "z passes the norm check"
        );
        assert_eq!(both(&key.pk, &msg, &sig), (false, false), "prefix{prefix}");
        let lax = Lax {
            prefix: Some(prefix),
            ..Default::default()
        };
        assert!(fips::verify(&key.pk, &msg, &[], &sig, lax));
        cases.push((format!("prefix{prefix}"), key.pk.to_vec(), msg, sig, false));
    }
    let (strict, s) = python_check("mldsa_gen_ctilde_strict", &cases, None);
    assert_eq!(strict, [false, false], "{s}");
    let (p1, _) = python_check("mldsa_gen_ctilde_p1", &cases, Some("prefix1"));
    assert_eq!(
        p1,
        [true, true],
        "a 1-byte compare accepts both (the 2-byte match includes the 1-byte one)"
    );
    let (p2, _) = python_check("mldsa_gen_ctilde_p2", &cases, Some("prefix2"));
    assert_eq!(
        p2,
        [false, true],
        "a 2-byte compare accepts only the 2-byte grind"
    );
}

/// The inputs of `crosscheck/openssl-check.sh`: 20 keys from ChaCha20(7), each with one deterministic
/// signature, written to `$MLDSA_OPENSSL_OUT` as `{"cases": [{"xi", "pk", "msg", "sig"}]}` (xi the 32-byte
/// seed, which is OpenSSL's seed-only private key).
#[test]
#[ignore = "run by crosscheck/openssl-check.sh"]
fn write_openssl_inputs() {
    let out = std::env::var("MLDSA_OPENSSL_OUT").expect("MLDSA_OPENSSL_OUT names the output file");
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let mut cases = Vec::new();
    for i in 0..20 {
        let key = Key::generate(&mut rng);
        let msg = message(&mut rng, i);
        cases.push(json!({
            "xi": hex::encode(key.xi),
            "pk": hex::encode(key.pk),
            "msg": hex::encode(&msg),
            "sig": hex::encode(key.sign(&msg)),
        }));
    }
    std::fs::write(out, json!({ "cases": cases }).to_string()).unwrap();
}

/// Preflight's cross-check step, as `scripts/ci/preflight.sh` runs it:
/// `cases --seed 7 --set verify --raw | python3 -I mldsa_ref.py --check -`. The reference reads the kit's
/// `{"cases": [...]}` document from stdin, allows the `"false|error"` expectations, agrees on all 94, and
/// fails (exit 1) on a flipped expectation.
#[test]
fn preflight_crosscheck_pipe() {
    let raw = Command::new(env!("CARGO_BIN_EXE_cases"))
        .args(["--seed", "7", "--set", "verify", "--raw"])
        .output()
        .expect("cases runs");
    assert!(raw.status.success(), "cases --raw failed");
    let run = |input: &[u8]| {
        use std::io::Write as _;
        let mut child = Command::new("python3")
            .args(["-I", "-B"])
            .arg(mldsa_ref())
            .args(["--check", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("python3 runs");
        child.stdin.take().unwrap().write_all(input).unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.code(),
            last_json(&String::from_utf8(out.stdout).unwrap()),
        )
    };
    let (code, summary) = run(&raw.stdout);
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["n"], 94);
    assert_eq!(summary["mismatches"], 0);
    let flipped =
        String::from_utf8(raw.stdout)
            .unwrap()
            .replacen("\"expect\":true", "\"expect\":false", 1);
    let (code, summary) = run(flipped.as_bytes());
    assert_eq!(code, Some(1), "{summary}");
    assert_eq!(summary["mismatches"], 1);
}
