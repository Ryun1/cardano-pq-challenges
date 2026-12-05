//! The SLH-DSA-SHA2-128s test-case generator (`harness::slh`): the six
//! official vectors are the vendored ones and the crate gives their
//! answers, ACVP tc159 is reproduced byte for byte from its secret key,
//! `spike_cases` reproduces the spike's `gen.rs` exactly, the digest helper
//! predicts what signing will use, each signing mode binds its own M′, and
//! an independent Python implementation of FIPS 205
//! (`crosscheck/slh_ref.py`, stdlib only) agrees with the crate.
//!
//! The ignored `write_openssl_inputs` writes the inputs of
//! `crosscheck/openssl-check.sh` (local only, OpenSSL 3.5 or later).

use harness::slh::{spike_cases, vectors, verify, Digest, Key, Signed, N, PK_LEN, SIG_LEN};
use rand_chacha::ChaCha20Rng;
use rand_core::{RngCore, SeedableRng};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

fn sha256_hex(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

fn slh_ref() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crosscheck/slh_ref.py")
}

/// Runs `python3 -I -B slh_ref.py <mode> <file>` (no bytecode written) on
/// `{"cases": cases}` and returns its exit code and its JSON line.
fn python(mode: &str, name: &str, cases: Vec<Value>) -> (i32, Value) {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.json"));
    std::fs::write(&file, json!({ "cases": cases }).to_string()).unwrap();
    let out = Command::new("python3")
        .args(["-I", "-B"])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(slh_ref())
        .arg(mode)
        .arg(&file)
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let report: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "slh_ref.py printed no JSON ({e}): {stdout}\nstderr: {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code().unwrap_or(-1), report)
}

fn case(pk: &[u8], msg: &[u8], sig: &[u8], expect: bool) -> Value {
    json!({
        "pk": hex::encode(pk),
        "msg": hex::encode(msg),
        "sig": hex::encode(sig),
        "expect": expect,
    })
}

#[test]
fn official_vectors_are_the_vendored_six() {
    let v = vectors();
    assert_eq!(
        v.iter().map(|x| x.name).collect::<Vec<_>>(),
        [
            "acvp-siggen-159",
            "acvp-siggen-471",
            "acvp-sigver-266",
            "cip0206-0",
            "cip0206-1",
            "cip0206-2"
        ]
    );
    assert_eq!(
        v.iter().map(|x| x.msg.len()).collect::<Vec<_>>(),
        [1143, 6704, 2176, 47, 47, 47]
    );
    assert_eq!(
        v.iter().map(|x| x.valid).collect::<Vec<_>>(),
        [true, true, false, true, false, false]
    );
    for x in &v {
        assert_eq!((x.pk.len(), x.sig.len()), (PK_LEN, SIG_LEN), "{}", x.name);
    }
    assert_eq!(
        v.iter().map(|x| x.sk.is_some()).collect::<Vec<_>>(),
        [true, true, true, false, false, false]
    );
    assert_eq!(
        sha256_hex(include_bytes!("../../../vectors/official.json")),
        "d25671efca89c268f7868e93a743d04c72813bd55bd5182000f09fbbaade13e3"
    );
}

#[test]
fn the_crate_gives_the_official_answers() {
    for v in vectors() {
        assert_eq!(verify(&v.pk, &v.msg, &v.sig), v.valid, "{}", v.name);
    }
    let v = &vectors()[0];
    assert!(verify(&v.pk, &v.msg, &v.sig));
    assert!(!verify(&v.pk[..31], &v.msg, &v.sig));
    assert!(!verify(&v.pk, &v.msg, &v.sig[..SIG_LEN - 1]));
}

#[test]
fn tc159_is_reproduced_from_its_secret_key() {
    let v = vectors().into_iter().next().unwrap();
    assert_eq!(v.name, "acvp-siggen-159");
    let sk = v.sk.unwrap();
    let k = Key::from_seeds(
        sk[0..16].try_into().unwrap(),
        sk[16..32].try_into().unwrap(),
        sk[32..48].try_into().unwrap(),
    );
    assert_eq!(k.pk.as_slice(), &sk[32..64]);
    assert_eq!(k.pk.as_slice(), v.pk.as_slice());
    let sig = k.sign(&v.msg);
    assert_eq!(sig.len(), SIG_LEN);
    assert!(sig == v.sig, "tc159's signature is not reproduced");
}

#[test]
fn spike_cases_reproduce_gen_rs() {
    let (pk, cs) = spike_cases(1000, 64);
    assert_eq!(
        hex::encode(pk),
        "a10c424caeed842f9ed67035659573d768d79cec776a5f9aacd6fc755da2cef2"
    );
    assert_eq!(
        cs.iter().take(6).map(|c| c.msg.len()).collect::<Vec<_>>(),
        [32, 603, 32, 290, 32, 949]
    );
    assert_eq!(
        sha256_hex(&cs[0].sig),
        "3971abca431e408b779eb8ac8084b118c16e6f9c0e1cf7f9879adb6e4d50543c"
    );
    assert!(cs.iter().all(|c| c.sig.len() == SIG_LEN));
    // All 64 cases: sha256 over, for each case in order,
    //   u32 BE len(msg) || msg || sig.
    // The expected value was computed from the spike's own output
    // (`data/seed1000.jsonl`, written by its `gen 1000 64`), not from this
    // generator.
    let mut all = Sha256::new();
    for c in &cs {
        all.update((c.msg.len() as u32).to_be_bytes());
        all.update(&c.msg);
        all.update(&c.sig);
    }
    assert_eq!(
        hex::encode(all.finalize()),
        "f068cde310895b41d420ac2037ef46edf4d444bf70930bfa9395879e29bacd93"
    );
}

#[test]
fn digest_indices_follow_fips205_bit_order() {
    let mut raw = [0u8; 30];
    for (i, b) in raw.iter_mut().enumerate() {
        *b = i as u8;
    }
    let d = Digest { r: [0; N], raw };
    assert_eq!(d.fors_indices()[..4], [0, 258, 48, 1029]);
    assert_eq!(d.idx_tree(), 0x0015_1617_1819_1a1b);
    assert_eq!(d.idx_leaf(), 29);
    assert_eq!(d.ht_leaves()[..2], [29, 27]);
    assert!(!d.unused_bits_all_set());

    let d = Digest {
        r: [0; N],
        raw: [0xff; 30],
    };
    assert_eq!(d.fors_indices(), [4095; 14]);
    assert_eq!(d.idx_tree(), (1 << 54) - 1);
    assert_eq!(d.idx_leaf(), 511);
    assert_eq!(d.ht_leaves(), [511; 7]);
    assert!(d.unused_bits_all_set());

    let d = Digest {
        r: [0; N],
        raw: [0; 30],
    };
    assert_eq!(d.fors_indices(), [0; 14]);
    assert_eq!(d.idx_tree(), 0);
    assert_eq!(d.idx_leaf(), 0);
    assert_eq!(d.ht_leaves(), [0; 7]);
    assert!(!d.unused_bits_all_set());
}

#[test]
fn digest_predicts_the_signature() {
    let k = Key::generate(&mut ChaCha20Rng::seed_from_u64(3));
    let mut rng = ChaCha20Rng::seed_from_u64(4);
    let mut cases = Vec::new();
    let mut want = Vec::new();
    for len in [0usize, 1, 32, 1000] {
        let mut m = vec![0u8; len];
        rng.fill_bytes(&mut m);
        let d = k.digest(&m);
        let sig = k.sign(&m);
        assert_eq!(d.r, sig[..N], "R of a {len}-byte message");
        cases.push(json!({
            "pk": hex::encode(k.pk),
            "msg": hex::encode(&m),
            "sig": hex::encode(&sig),
        }));
        want.push(json!(hex::encode(d.raw)));
    }
    let (code, report) = python("--digest", "slh_gen_digest", cases);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["digests"], json!(want), "{report}");
}

#[test]
fn each_signing_mode_binds_its_m_prime() {
    let k = Key::generate(&mut ChaCha20Rng::seed_from_u64(11));
    let m = [0x5au8; 32];
    let s = k.sign(&m);
    assert!(verify(&k.pk, &m, &s));
    let h = k.sign_hedged(&m, &[7; N]);
    assert!(verify(&k.pk, &m, &h));
    assert_ne!(h[..N], s[..N], "the hedged R equals the deterministic one");
    assert!(!verify(&k.pk, &m, &k.sign_ctx(&m, &[1])));
    assert!(!verify(&k.pk, &m, &k.sign_internal(&[&m])));
    let mut root: [u8; N] = k.pk[N..].try_into().unwrap();
    root[8] ^= 1;
    let w = k.sign_with_root(&m, &root);
    assert_eq!(w.len(), SIG_LEN);
    assert!(!verify(&k.pk, &m, &w));
    assert!(!verify(&[&k.pk[..N], &root[..]].concat(), &m, &w));
}

#[test]
fn the_python_reference_agrees_on_twenty_signatures_and_twenty_flips() {
    let (pk, cs) = spike_cases(7, 20);
    let mut cases: Vec<Value> = cs
        .iter()
        .map(|s: &Signed| case(&pk, &s.msg, &s.sig, true))
        .collect();
    for (i, s) in cs.iter().enumerate() {
        let mut sig = s.sig.clone();
        sig[(i * 389) % SIG_LEN] ^= 1;
        cases.push(case(&pk, &s.msg, &sig, false));
    }
    let (code, report) = python("--check", "slh_gen_crosscheck", cases);
    assert_eq!(report["ok"], json!(true), "{report}");
    assert_eq!(report["n"], json!(40), "{report}");
    assert_eq!(code, 0, "{report}");
}

#[test]
fn the_python_reference_gives_the_official_answers() {
    let cases = vectors()
        .iter()
        .map(|v| {
            let mut c = case(&v.pk, &v.msg, &v.sig, v.valid);
            c["id"] = json!(v.name);
            c
        })
        .collect();
    let (code, report) = python("--check", "slh_gen_official", cases);
    assert_eq!(
        (code, &report["ok"], &report["n"]),
        (0, &json!(true), &json!(6)),
        "{report}"
    );
}

/// The inputs of `crosscheck/openssl-check.sh`: 20 keys from ChaCha20(7),
/// each with one deterministic signature, written to `$SLH_OPENSSL_OUT` as
/// `{"cases": [{"sk", "pk", "msg", "sig"}]}` (sk the 64-byte FIPS 205 key).
#[test]
#[ignore = "run by crosscheck/openssl-check.sh"]
fn write_openssl_inputs() {
    let out = std::env::var("SLH_OPENSSL_OUT").expect("SLH_OPENSSL_OUT names the output file");
    let mut rng = ChaCha20Rng::seed_from_u64(7);
    let mut cases = Vec::new();
    for i in 0..20 {
        let mut seeds = [0u8; 3 * N];
        rng.fill_bytes(&mut seeds);
        let k = Key::from_seeds(
            seeds[0..16].try_into().unwrap(),
            seeds[16..32].try_into().unwrap(),
            seeds[32..48].try_into().unwrap(),
        );
        let len = if i % 2 == 0 {
            32
        } else {
            (rng.next_u32() % 1025) as usize
        };
        let mut msg = vec![0u8; len];
        rng.fill_bytes(&mut msg);
        let sig = k.sign(&msg);
        cases.push(json!({
            "sk": hex::encode([&seeds[..], &k.pk[N..]].concat()),
            "pk": hex::encode(k.pk),
            "msg": hex::encode(&msg),
            "sig": hex::encode(&sig),
        }));
    }
    std::fs::write(out, json!({ "cases": cases }).to_string()).unwrap();
}
