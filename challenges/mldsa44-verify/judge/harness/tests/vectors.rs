//! vectors/official.json and the trimmed Wycheproof file are the ones
//! vectors/SOURCE.md names: their sha256, the fifteen cases' names, order,
//! comments and expected answers, their lengths (every message 32 bytes),
//! and both the crate and the FIPS 204 module agreeing with each expectation.
use harness::mldsa::{vectors, verify, verify_fips, MSG_LEN, PK_LEN, SIG_LEN};
use sha2::{Digest, Sha256};
use std::path::Path;

fn sha256_of(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vectors")
        .join(name);
    hex::encode(Sha256::digest(std::fs::read(path).unwrap()))
}

#[test]
fn official_vectors() {
    let v = vectors();
    let ids = [15, 16, 17, 18, 19, 56, 57, 58, 59, 60, 61, 62, 63, 79, 80];
    assert_eq!(
        v.iter().map(|x| x.name.to_string()).collect::<Vec<_>>(),
        ids.map(|i| format!("wycheproof.{i}"))
    );
    assert_eq!(
        v.iter().map(|x| x.valid).collect::<Vec<_>>(),
        ids.map(|i| i >= 56)
    );
    assert_eq!(
        v.iter().map(|x| x.comment).collect::<Vec<_>>(),
        [
            "signature with hints in reverse order",
            "signature with too many hints (causing a buffer overflow)",
            "signature with non-zero padding in hints",
            "signature with a repeated hint",
            "signature with omega+1 hints (causing a buffer overflow)",
            "z_max below the limit",
            "z_max above the limit",
            "r0_max below the limit",
            "r0_max above the limit",
            "h_ones below the limit",
            "h_ones above the limit",
            "high_bits called on the edge case",
            "low_bits called on the edge case",
            "ct0_max below the limit",
            "ct0_max above the limit",
        ]
    );
    for x in &v {
        assert_eq!(
            (x.pk.len(), x.msg.len(), x.sig.len()),
            (PK_LEN, MSG_LEN, SIG_LEN),
            "{}",
            x.name
        );
        assert_eq!(
            verify(&x.pk, &x.msg, &x.sig),
            x.valid,
            "crate on {}",
            x.name
        );
        assert_eq!(
            verify_fips(&x.pk, &x.msg, &x.sig),
            x.valid,
            "FIPS 204 module on {}",
            x.name
        );
    }
    // Two keys: tcId 15-63 share one test group, 79 and 80 another.
    assert!(v[..13].iter().all(|x| x.pk == v[0].pk));
    assert!(v[13].pk == v[14].pk && v[13].pk != v[0].pk);
    assert_eq!(
        sha256_of("official.json"),
        "3b960abeeed73a81cf6b48e26365dbb7711237313a5dcaf8724725fb8fc0b363",
        "official.json is not the one SOURCE.md names"
    );
    assert_eq!(
        sha256_of("wycheproof-mldsa-44-verify.json"),
        "5a6d941f84eb55948dd0a6530227804da84cb67c1349c1f6fcb58a4988c4dabc",
        "wycheproof-mldsa-44-verify.json is not the one SOURCE.md names"
    );
}
