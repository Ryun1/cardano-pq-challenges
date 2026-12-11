//! `build.sh`: the only step that compiles submission bytes.
//!
//!   cbuild                      candidate/src -> .bin/{gcc,clang,asan,ct}
//!   cbuild <src> <out>          another tree (setup.sh builds the reference)
//!
//! Run from the challenge directory. The source policy first (nothing is
//! compiled if it fails), then each runner: the preprocessed scan, the
//! compile, the object checks, the link (ckit::toolchain). Prints one line of
//! JSON, {"ok": true, "declassify": [...]} (the constant-time build's
//! PQV_DECLASSIFY sites, file:line, through any macro) or {"ok": false, "detail": "..."},
//! and exits 0 or 1. A panic (a judge bug) prints
//! {"ok": false, "infra": true, "detail": "..."} and exits 2; cb 0.6.3 reads
//! only the build's exit status, so it still counts that build as failed.
use ckit::{policy, toolchain};
use harness::judge::{self, json_str};
use std::path::PathBuf;

fn main() {
    judge::on_panic(judge::Shape::Verdict);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (src, out) = match args.as_slice() {
        [] => (
            PathBuf::from(judge::CANDIDATE_SRC),
            PathBuf::from(judge::CANDIDATE_BIN),
        ),
        [s, o] => (PathBuf::from(s), PathBuf::from(o)),
        _ => {
            eprintln!("usage: cbuild [<src> <out>]");
            std::process::exit(2);
        }
    };
    let root = std::env::current_dir().expect("cwd");
    let src = root.join(src);
    let out = root.join(out);
    let fail = |problems: Vec<String>| -> ! {
        let detail = problems.join("\n");
        eprintln!("{detail}");
        println!("{{\"ok\": false, \"detail\": {}}}", json_str(&detail));
        std::process::exit(1);
    };
    let report = policy::scan_tree(&src).unwrap_or_else(|p| fail(p));
    let (include, runner_c) = judge::kit(&root);
    let kit = toolchain::Kit {
        symbol: judge::SYMBOL,
        include: &include,
        runner_c: &runner_c,
        stack_limit: judge::STACK_LIMIT,
    };
    if let Err(e) = std::fs::create_dir_all(&out) {
        fail(vec![format!("{}: {e}", out.display())]);
    }
    let tmp = judge::scratch("build");
    let r = toolchain::build_runners(&kit, &src, &tmp, &out, &report);
    let _ = std::fs::remove_dir_all(&tmp);
    let sites = r.unwrap_or_else(|p| fail(p));
    let d: Vec<String> = sites.iter().map(|s| json_str(s)).collect();
    println!("{{\"ok\": true, \"declassify\": [{}]}}", d.join(", "));
}
