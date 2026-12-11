//! The frozen files agree: the interface header the judge compiles against
//! (judge/c/include/pqverify.h) is the one participants see in baseline/ and
//! reference/, and reference/ (the scored reference, never edited) is a byte
//! copy of baseline/ (src/ and include/).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn challenge() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every file under `root`, by relative path, with its bytes.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        for e in std::fs::read_dir(root.join(&rel))
            .unwrap_or_else(|e| panic!("{}: {e}", root.join(&rel).display()))
        {
            let e = e.unwrap();
            let r = rel.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                stack.push(r);
            } else {
                out.insert(r.clone(), std::fs::read(root.join(&r)).unwrap());
            }
        }
    }
    out
}

#[test]
fn interface_headers_are_identical() {
    let c = challenge();
    let judge = std::fs::read(c.join("judge/c/include/pqverify.h")).unwrap();
    for other in [
        "baseline/include/pqverify.h",
        "reference/include/pqverify.h",
    ] {
        assert!(
            std::fs::read(c.join(other)).unwrap() == judge,
            "{other} differs from judge/c/include/pqverify.h"
        );
    }
}

#[test]
fn reference_is_a_copy_of_baseline() {
    let c = challenge();
    for dir in ["src", "include"] {
        let (b, r) = (
            tree(&c.join("baseline").join(dir)),
            tree(&c.join("reference").join(dir)),
        );
        assert!(!b.is_empty(), "baseline/{dir} is empty");
        let names = |t: &BTreeMap<PathBuf, Vec<u8>>| t.keys().cloned().collect::<Vec<_>>();
        assert_eq!(
            names(&b),
            names(&r),
            "baseline/{dir} and reference/{dir} hold different files"
        );
        for (k, v) in &b {
            assert!(
                r[k] == *v,
                "{dir}/{} differs between baseline/ and reference/",
                k.display()
            );
        }
    }
}
