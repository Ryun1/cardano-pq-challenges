//! `cases`: prints the plutus-ml-dsa-44 cases for a seed, for the Haskell
//! differential (`uplc-judge differential --cases`), and with `--raw` for
//! the Python cross-check (`crosscheck/mldsa_ref.py --check` reads one
//! `{name, pk, msg, sig, expect}` per line: one line per `--raw` case, with
//! `id` as the name and `"false|error"` as false).
//!
//! usage: cases --seed N --set verify|workload [--raw] [--classes a,b,…]
//!
//! - Without `--raw`: the kit's cases file,
//!   `{"cases":[{"id":"<class>.<i>","args":[{"bytes":pk},{"bytes":msg},{"bytes":sig}]}]}`.
//!   An id is `<class>.<i>`, i counting within the class (`salted.0`,
//!   `mutation.17`): the kit's `uplc-judge` accepts only ids of 1 to 64
//!   characters from `A-Z a-z 0-9 . _ -`. (`verify` and `bench` messages
//!   name the same case `<class>[<i>]`.)
//! - With `--raw`: `{"cases":[{"id","pk","msg","sig","expect"}]}`, where
//!   `expect` is `true`, `false`, or `"false|error"` for "False or an
//!   evaluation error" (the `shape` class).
//! - `--classes` keeps only the named classes (ids keep their index within
//!   the class); an unknown name is an error, whose message lists the
//!   set's classes (for `verify`: official, salted, length, edge, shape,
//!   foreign, norm, hint, ctilde, mutation, trap) and states the contract
//!   (`iface::CONTRACT`).
//!
//! Exit 0 with one JSON line on stdout; a usage error is exit 2 with a
//! message on stderr.

use harness::iface::{self, MlDsaCase, CLASSES, CONTRACT, WORKLOAD_CLASS};
use harness::Expect;
use serde_json::{json, Value};
use std::process::exit;

const USAGE: &str = "usage: cases --seed N --set verify|workload [--raw] [--classes a,b,...]";

fn die(msg: &str) -> ! {
    eprintln!("cases: {msg}\n{USAGE}");
    exit(2)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn expect_json(e: &Expect) -> Value {
    match e {
        Expect::Bool(b) => json!(b),
        Expect::BoolOrError(false) => json!("false|error"),
        other => die(&format!("no raw form for {other:?}")),
    }
}

/// `<class>.<i>`, i counting within the class.
fn ids(cases: &[MlDsaCase]) -> Vec<String> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    cases
        .iter()
        .map(|c| {
            let i = match seen.iter_mut().find(|(k, _)| *k == c.class) {
                Some((_, n)) => {
                    *n += 1;
                    *n - 1
                }
                None => {
                    seen.push((c.class, 1));
                    0
                }
            };
            format!("{}.{i}", c.class)
        })
        .collect()
}

fn main() {
    let (mut seed, mut set, mut raw, mut classes) = (None, None, false, None::<Vec<String>>);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seed" => {
                let v = args.next().unwrap_or_else(|| die("--seed needs a value"));
                seed = Some(
                    v.parse::<u64>()
                        .unwrap_or_else(|_| die("--seed is not a u64")),
                );
            }
            "--set" => set = Some(args.next().unwrap_or_else(|| die("--set needs a value"))),
            "--raw" => raw = true,
            "--classes" => {
                let v = args
                    .next()
                    .unwrap_or_else(|| die("--classes needs a value"));
                classes = Some(v.split(',').map(str::to_string).collect());
            }
            _ => die(&format!("unknown argument {a:?}")),
        }
    }
    let seed = seed.unwrap_or_else(|| die("--seed is required"));
    let verify = match set.as_deref() {
        Some("verify") => true,
        Some("workload") => false,
        _ => die("--set must be verify or workload"),
    };
    let known: Vec<&str> = if verify {
        CLASSES.iter().map(|(c, _)| *c).collect()
    } else {
        vec![WORKLOAD_CLASS]
    };
    if let Some(cs) = &classes {
        for c in cs {
            if !known.contains(&c.as_str()) {
                let contract = if verify {
                    format!(" (the contract: {CONTRACT})")
                } else {
                    String::new()
                };
                die(&format!(
                    "unknown class {c:?}; this set has {}{contract}",
                    known.join(",")
                ));
            }
        }
    }
    let all = if verify {
        iface::verify_mldsa_cases(seed)
    } else {
        iface::workload_mldsa_cases(seed)
    };
    let ids = ids(&all);
    let out: Vec<Value> = all
        .iter()
        .zip(&ids)
        .filter(|(c, _)| {
            classes
                .as_ref()
                .is_none_or(|cs| cs.iter().any(|x| x == c.class))
        })
        .map(|(c, id)| {
            if raw {
                json!({"id": id, "pk": hex(&c.pk), "msg": hex(&c.msg), "sig": hex(&c.sig),
                       "expect": expect_json(&c.expect)})
            } else {
                json!({"id": id, "args": [{"bytes": hex(&c.pk)}, {"bytes": hex(&c.msg)},
                                          {"bytes": hex(&c.sig)}]})
            }
        })
        .collect();
    println!("{}", json!({ "cases": out }));
}
