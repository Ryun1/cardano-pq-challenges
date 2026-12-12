//! bench checks the reference's answers on the workload before anything is
//! counted: a reference that disagrees with the generator is the judge's
//! failure (infra), as SCORING.md says, whatever the candidate answers.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
fn a_reference_that_disagrees_on_the_workload_is_infra() {
    let dir = std::env::temp_dir().join(format!("pqv-bench-ref-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // A stand-in runner that answers 0 to every case: the workload's valid
    // cases expect 1.
    let zeros =
        "#!/bin/sh\ncat >/dev/null\necho sandbox\nfor i in $(seq 1024); do echo 0; done\necho 'stack 1'\n";
    for bin in [
        "judge/bin/ref/gcc",
        "judge/bin/ref/gcc-portable",
        ".bin/gcc",
        ".bin/gcc-portable",
    ] {
        let p = dir.join(bin);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, zeros).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let o = Command::new(env!("CARGO_BIN_EXE_bench"))
        .env("CB_SEED", "1")
        .current_dir(&dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let out = String::from_utf8_lossy(&o.stdout);
    let v: serde_json::Value =
        serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{out:?}: {e}"));
    assert_eq!(o.status.code(), Some(2), "{v}");
    assert_eq!(v["infra"].as_bool(), Some(true), "{v}");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("disagrees with the generator"),
        "{v}"
    );
}
