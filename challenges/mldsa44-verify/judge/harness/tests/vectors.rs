//! vectors/official.json is the file vectors/SOURCE.md names: its sha256,
//! the five cases' names, order and expected answers, their lengths, and both
//! the crate and the FIPS 204 module agreeing with each expectation.
use harness::mldsa::{vectors, verify, verify_fips, PK_LEN, SIG_LEN};
use sha2::{Digest, Sha256};
use std::path::Path;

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
    let json =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vectors/official.json"))
            .unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(json)),
        "9f348c2d60cf1169d37d324012ffabcd32cc627e4f3de822bf4761555d1340bc",
        "official.json is not the one SOURCE.md names"
    );
}
