//! The emulated run's launcher (judge/c/emubox.c): what it allows and what
//! its filter kills, natively and, where the cross tools are installed, as
//! a static aarch64 guest of qemu-aarch64-static (the way verify uses it).
//! Linux x86_64 only (the launcher's filter is for x86_64); elsewhere the
//! test passes without running anything, and says so.
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn c_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../c")
}

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn build(cc: &str, src: &str, out: &Path, extra: &[&str]) {
    let s = Command::new(cc)
        .args(["-std=c99", "-O2", "-Wall", "-Wextra", "-Werror"])
        .args(extra)
        .arg(c_dir().join(src))
        .arg("-o")
        .arg(out)
        .arg("-lpthread")
        .status()
        .expect("compiler");
    assert!(s.success(), "{cc} {src}");
}

/// (exit code, signal, stdout) of `emubox <prog...> <mode>`.
fn run(emubox: &Path, prog: &[&str], mode: &str) -> (Option<i32>, Option<i32>, String) {
    let o = Command::new(emubox)
        .args(prog)
        .arg(mode)
        .stdin(Stdio::null())
        .output()
        .expect("emubox");
    (
        o.status.code(),
        o.status.signal(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    )
}

fn check(emubox: &Path, prog: &[&str], what: &str) {
    for mode in ["ok", "thread"] {
        let (code, sig, out) = run(emubox, prog, mode);
        assert_eq!(
            (code, sig, out.as_str()),
            (Some(0), None, "ok\n"),
            "{what} {mode}"
        );
    }
    for mode in [
        "fork", "write", "socket", "signal", "nice", "ptrace", "ioctl",
    ] {
        let (code, sig, out) = run(emubox, prog, mode);
        // qemu answers a guest's ptrace with ENOSYS itself: no host call.
        if mode == "ptrace" && what == "emulated" && (code, out.as_str()) == (Some(0), "") {
            continue;
        }
        assert_eq!(
            (sig, out.as_str()),
            (Some(31), ""),
            "{what} {mode}: exit {code:?}"
        );
    }
    // A guest's own crash stays a crash (the emulator re-raises it on
    // itself), so the judge can tell it from the filter's kill.
    let (code, sig, _) = run(emubox, prog, "crash");
    assert_eq!(sig, Some(11), "{what} crash: exit {code:?}");
    assert!(
        !Path::new("/tmp/emubox-test-written").exists(),
        "{what}: a file was written"
    );
}

#[test]
fn the_launcher_kills_what_the_run_must_not_do() {
    if !(cfg!(target_os = "linux") && cfg!(target_arch = "x86_64") && have("gcc-13")) {
        eprintln!("emubox: not Linux x86_64 with gcc-13: nothing run");
        return;
    }
    let dir = std::env::temp_dir().join(format!("emubox-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let emubox = dir.join("emubox");
    build("gcc-13", "emubox.c", &emubox, &[]);
    let native = dir.join("native");
    build("gcc-13", "emubox_test.c", &native, &["-static"]);
    // Native (static, like the emulated guest, so no dynamic loader's
    // calls): the filter's logic on the host's own calls.
    check(&emubox, &[native.to_str().unwrap()], "native");
    // A relative emulator path is the launcher's own failure.
    assert_eq!(run(&emubox, &["emubox_test"], "ok").0, Some(125));
    // Emulated, as verify runs it.
    let qemu = "/usr/bin/qemu-aarch64-static";
    if have("aarch64-linux-gnu-gcc-13") && Path::new(qemu).is_file() {
        let guest = dir.join("guest");
        build(
            "aarch64-linux-gnu-gcc-13",
            "emubox_test.c",
            &guest,
            &["-static"],
        );
        check(&emubox, &[qemu, guest.to_str().unwrap()], "emulated");
    } else {
        eprintln!("emubox: no aarch64-linux-gnu-gcc-13 or {qemu}: the emulated half not run");
    }
}
