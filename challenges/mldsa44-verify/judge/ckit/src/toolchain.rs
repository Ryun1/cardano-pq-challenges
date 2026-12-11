//! The pinned compilers, the frozen flags and the build of one tree
//! (candidate or reference) into the four runners:
//!
//! | runner  | compiler | flags                                            | used for |
//! |---------|----------|--------------------------------------------------|----------|
//! | `gcc`   | gcc-13   | [`common_flags`]                                 | answers, memcheck, stack, Callgrind, wall time |
//! | `clang` | clang-18 | [`common_flags`]                                 | answers (a second compiler) |
//! | `asan`  | gcc-13   | `-O1 -g -fstack-clash-protection -fsanitize=address,undefined -fno-sanitize-recover=all` | answers under the sanitizers |
//! | `ct`    | gcc-13   | [`common_flags`], `-g -DPQV_CT`                  | the constant-time check |
//!
//! Before anything compiles, every unit is preprocessed under each build
//! ([`scan_units`]) and the `gcc`, `asan` and `ct` builds must see the same
//! tokens from the tree ([`SAME_CODE`], [`policy::first_difference`]). The
//! `clang` build is not compared: clang's own `<stdint.h>` and predefined
//! macros (`__clang__`, `__GNUC__` = 4) legitimately expand differently, and
//! that build only checks answers from a second compiler.
//!
//! Each top-level `.c` of the tree compiles on its own. The tree's objects
//! are then linked into one relocatable object (`ld -r`), checked
//! ([`check_object`]) and made to export only the interface symbol
//! (`objcopy --keep-global-symbol`), so nothing in the tree can stand in for
//! a C library function the runner calls. The runner links against it.

use crate::policy;
use crate::proc;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const GCC: &str = "gcc-13";
pub const CLANG: &str = "clang-18";
pub const LD: &str = "ld";
pub const OBJCOPY: &str = "objcopy";
pub const NM: &str = "nm";
pub const OBJDUMP: &str = "objdump";
/// The C library functions the tree's code may call (compilers emit some of
/// these for struct copies and zeroing on their own).
pub const LIBC_ALLOWED: [&str; 4] = ["memcpy", "memset", "memmove", "memcmp"];
/// The libgcc helpers gcc-13 calls for `__builtin_popcount` and
/// `__builtin_popcountll` (allowed builtins) where the target has no popcount
/// instruction: x86_64 at `-march=x86-64`. The runner links libgcc (the
/// compiler driver's default), so they resolve there.
pub const LIBGCC_ALLOWED: [&str; 2] = ["__popcountdi2", "__popcountsi2"];
/// The builds whose tree tokens must be identical (the scored build and the
/// two that check it); see the module documentation for `clang`.
pub const SAME_CODE: [&str; 3] = ["gcc", "asan", "ct"];
/// Per compiler or tool invocation.
pub const STEP_LIMIT: Duration = Duration::from_secs(180);

pub const RUNNERS: [&str; 4] = ["gcc", "clang", "asan", "ct"];

/// What a challenge tells the kit.
pub struct Kit<'a> {
    /// The interface function, e.g. `mldsa44_verify`.
    pub symbol: &'a str,
    /// The directory holding the frozen interface header.
    pub include: &'a Path,
    /// The frozen driver.
    pub runner_c: &'a Path,
    /// The stack a verify may use, in bytes: the scored (`gcc`) runner is
    /// built with `-DPQV_STACK_LIMIT=<this>` and faults below it (runner.c).
    pub stack_limit: u64,
}

/// The flags every scored build uses: C99, pedantic, warnings are errors,
/// -O2, baseline x86-64 (SSE2) on x86_64, no stack protector, no fortify,
/// no CET instrumentation, and stack-clash protection (pinned: Ubuntu's gcc
/// turns it on by default, clang does not), so a frame larger than a page is
/// probed page by page and cannot step over the runner's stack guard.
pub fn common_flags() -> Vec<&'static str> {
    let mut f = vec![
        "-std=c99",
        "-pedantic",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-O2",
        "-fno-stack-protector",
        "-fstack-clash-protection",
        "-D_FORTIFY_SOURCE=0",
    ];
    if cfg!(target_arch = "x86_64") {
        f.extend(["-march=x86-64", "-mtune=generic", "-fcf-protection=none"]);
    }
    f
}

fn variant(name: &str) -> (&'static str, Vec<&'static str>) {
    match name {
        "gcc" => (GCC, common_flags()),
        "clang" => (CLANG, common_flags()),
        // gcc-13's sanitizer runtimes come with the compiler (libgcc-13-dev);
        // clang-18's are a separate package (libclang-rt-18-dev) that the
        // runner image does not carry.
        "asan" => (
            GCC,
            vec![
                "-std=c99",
                "-pedantic",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-O1",
                "-g",
                "-fno-omit-frame-pointer",
                "-fno-stack-protector",
                "-fstack-clash-protection",
                "-D_FORTIFY_SOURCE=0",
                "-fsanitize=address,undefined",
                "-fno-sanitize-recover=all",
            ],
        ),
        "ct" => {
            let mut f = common_flags();
            f.extend(["-g", "-DPQV_CT"]);
            (GCC, f)
        }
        _ => unreachable!("runner {name}"),
    }
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn step(cmd: &str, args: &[String], dir: &Path) -> Result<proc::Out, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let o = proc::run(cmd, &a, dir, &[], STEP_LIMIT)?;
    if o.ok() {
        Ok(o)
    } else {
        Err(format!(
            "{cmd} {}: {}\n{}",
            a.iter()
                .rev()
                .take(1)
                .copied()
                .collect::<Vec<_>>()
                .join(" "),
            o.how(),
            o.stderr_tail(4000)
        ))
    }
}

/// What preprocessing the units under one build found.
pub struct Scan {
    /// The tree's `pqv_declassify` call sites ([`policy::declassify_sites`]).
    pub sites: Vec<String>,
    /// Per unit, the tree's tokens, `PQV_DECLASSIFY` normalised
    /// ([`policy::normalise_declassify`]), file names relative to `src`.
    pub tokens: Vec<Vec<policy::Tok>>,
}

/// The preprocessed pass of the policy over every unit, with runner `r`'s
/// compiler and flags (so code that only one compiler sees is scanned too).
/// Returns the tree's `pqv_declassify` call sites in this build (only the
/// `ct` build has any: [`policy::declassify_sites`]).
pub fn scan_units(
    kit: &Kit,
    r: &str,
    src: &Path,
    report: &policy::Report,
) -> Result<Vec<String>, Vec<String>> {
    scan_build(kit, r, src, report).map(|s| s.sites)
}

/// Refuses builds of [`SAME_CODE`] that preprocess the tree to different
/// tokens; `scans` holds each runner's [`Scan`] by name.
pub fn same_code(scans: &[(&str, Scan)], report: &policy::Report) -> Result<(), Vec<String>> {
    let get = |r: &str| scans.iter().find(|(n, _)| *n == r).map(|(_, s)| s);
    let Some(base) = get(SAME_CODE[0]) else {
        return Ok(());
    };
    let mut problems = Vec::new();
    for other in &SAME_CODE[1..] {
        let Some(o) = get(other) else { continue };
        for (k, u) in report.units.iter().enumerate() {
            if let Some(d) =
                policy::first_difference(SAME_CODE[0], &base.tokens[k], other, &o.tokens[k])
            {
                problems.push(format!("{d} [unit {}]", u.display()));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// [`scan_units`], keeping the tokens.
pub fn scan_build(
    kit: &Kit,
    r: &str,
    src: &Path,
    report: &policy::Report,
) -> Result<Scan, Vec<String>> {
    let (cc, flags) = variant(r);
    let mut problems = Vec::new();
    let mut sites = Vec::new();
    let mut tokens = Vec::new();
    let prefix = format!("{}/", s(src));
    for u in &report.units {
        let mut args: Vec<String> = flags.iter().map(|x| x.to_string()).collect();
        args.extend(["-E".into(), "-I".into(), s(kit.include), s(&src.join(u))]);
        match step(cc, &args, src) {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout);
                let inside = |f: &str| f.starts_with(&prefix);
                problems.extend(
                    policy::scan_preprocessed(&s(u), &text, inside)
                        .into_iter()
                        .map(|p| format!("{r}: {}", p.replace(&prefix, ""))),
                );
                sites.extend(policy::declassify_sites(&text, inside, &prefix));
                let mut t = policy::normalise_declassify(&policy::tree_tokens(&text, inside));
                for tok in &mut t {
                    if let Some(rel) = tok.file.strip_prefix(&prefix) {
                        tok.file = rel.to_string();
                    }
                }
                tokens.push(t);
            }
            Err(e) => problems.push(format!("{r}: preprocessing {}: {e}", u.display())),
        }
    }
    if problems.is_empty() {
        Ok(Scan { sites, tokens })
    } else {
        Err(problems)
    }
}

/// Checks the tree's linked object: no undefined symbol outside
/// [`LIBC_ALLOWED`] and [`LIBGCC_ALLOWED`], no writable data (`.data`, `.bss`, TLS, constructors),
/// and `symbol` defined.
/// What the sanitizer build adds on its own.
fn sanitizer_symbol(r: &str, name: &str) -> bool {
    r == "asan"
        && [
            "__asan",
            "___asan",
            "__ubsan",
            "__sanitizer",
            "__start_asan",
            "__stop_asan",
        ]
        .iter()
        .any(|p| name.starts_with(p))
}

/// Whether build `r`'s tree may leave `name` undefined (call it).
pub fn may_call(r: &str, name: &str) -> bool {
    LIBC_ALLOWED.contains(&name)
        || LIBGCC_ALLOWED.contains(&name)
        || sanitizer_symbol(r, name)
        || (r == "ct" && name == "pqv_declassify")
}

pub fn check_object(obj: &Path, r: &str, symbol: &str, dir: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    let sanitizer = |name: &str| sanitizer_symbol(r, name);
    let allowed = |name: &str| may_call(r, name);
    let nm = step(NM, &["-P".into(), s(obj)], dir).map_err(|e| vec![e])?;
    let mut defined = false;
    for line in String::from_utf8_lossy(&nm.stdout).lines() {
        let mut it = line.split_whitespace();
        let (Some(name), Some(kind)) = (it.next(), it.next()) else {
            continue;
        };
        match kind {
            "U" | "w" | "v" if !allowed(name) => problems.push(format!(
                "{r}: calls {name}: only {} (and libgcc's {} for __builtin_popcount) may be called",
                LIBC_ALLOWED.join(", "),
                LIBGCC_ALLOWED.join(", ")
            )),
            "T" if name == symbol => defined = true,
            "C" if !sanitizer(name) => {
                problems.push(format!("{r}: {name}: a common (mutable global) symbol"))
            }
            _ => {}
        }
    }
    if !defined {
        problems.push(format!(
            "{r}: {symbol} is not defined (with external linkage)"
        ));
    }
    // objdump -h: per section a header line then a flags line.
    let h = step(OBJDUMP, &["-h".into(), s(obj)], dir).map_err(|e| vec![e])?;
    let text = String::from_utf8_lossy(&h.stdout).to_string();
    let lines: Vec<&str> = text.lines().collect();
    for w in lines.windows(2) {
        let cols: Vec<&str> = w[0].split_whitespace().collect();
        if cols.len() < 3 || cols[0].parse::<u32>().is_err() {
            continue;
        }
        let (name, size) = (
            cols[1],
            u64::from_str_radix(cols[2], 16).unwrap_or(u64::MAX),
        );
        let flags = w[1];
        let writable =
            flags.contains("ALLOC") && !flags.contains("READONLY") && !flags.contains("CODE");
        let ctor = name.starts_with(".init_array")
            || name.starts_with(".fini_array")
            || name.starts_with(".ctors")
            || name.starts_with(".dtors");
        // The sanitizers keep their own writable metadata; the other builds
        // see the same code, so they are checked.
        if size > 0 && r != "asan" && (ctor || (writable && !name.starts_with(".data.rel.ro"))) {
            problems.push(format!(
                "{r}: section {name} ({size} bytes): writable or constructor data (no mutable static or global state)"
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Callgrind counts the function named `pqv_measured` (runner.c): the
/// scored runner must define it under exactly that name, not as a clone
/// (`pqv_measured.constprop.0` and the like) that the toggle would miss.
fn measured_frame(exe: &Path, dir: &Path) -> Result<(), Vec<String>> {
    let nm = step(NM, &["-P".into(), s(exe)], dir).map_err(|e| vec![e])?;
    let text = String::from_utf8_lossy(&nm.stdout);
    let names: Vec<&str> = text
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| n.starts_with("pqv_measured"))
        .collect();
    if names == ["pqv_measured"] {
        Ok(())
    } else {
        Err(vec![format!(
            "judge: the scored runner's measured frame is {names:?}, not one pqv_measured \
             (judge/c/runner.c: noipa)"
        )])
    }
}

/// Builds the four runners for the tree at `src` into `out/<runner>`,
/// working in `tmp`. Each runner is written by copying its bytes over the
/// output file (the CI sandbox bind-mounts the outputs: they cannot be
/// replaced, only written). Policy problems and compiler errors are Err;
/// Ok holds the `pqv_declassify` sites of the constant-time build.
pub fn build_runners(
    kit: &Kit,
    src: &Path,
    tmp: &Path,
    out: &Path,
    report: &policy::Report,
) -> Result<Vec<String>, Vec<String>> {
    std::fs::create_dir_all(tmp).map_err(|e| vec![format!("{}: {e}", tmp.display())])?;
    // Every build's preprocessed pass first, then the same-code check, then
    // the compiles.
    let mut scans = Vec::new();
    for r in RUNNERS {
        scans.push((r, scan_build(kit, r, src, report)?));
    }
    same_code(&scans, report)?;
    let declassify = scans
        .iter_mut()
        .find(|(r, _)| *r == "ct")
        .map(|(_, s)| std::mem::take(&mut s.sites))
        .unwrap_or_default();
    drop(scans);
    for r in RUNNERS {
        let (cc, flags) = variant(r);
        let dir = tmp.join(r);
        std::fs::create_dir_all(&dir).map_err(|e| vec![e.to_string()])?;
        let mut objs: Vec<PathBuf> = Vec::new();
        for (k, u) in report.units.iter().enumerate() {
            let o = dir.join(format!("u{k}.o"));
            let mut a: Vec<String> = flags.iter().map(|x| x.to_string()).collect();
            a.extend([
                "-I".into(),
                s(kit.include),
                "-c".into(),
                s(&src.join(u)),
                "-o".into(),
                s(&o),
            ]);
            step(cc, &a, src).map_err(|e| vec![format!("{r} build: {e}")])?;
            objs.push(o);
        }
        let tree = dir.join("tree.o");
        let mut a = vec!["-r".to_string(), "-o".into(), s(&tree)];
        a.extend(objs.iter().map(|o| s(o)));
        step(LD, &a, src).map_err(|e| vec![format!("{r} ld -r: {e}")])?;
        check_object(&tree, r, kit.symbol, src)?;
        step(
            OBJCOPY,
            &[format!("--keep-global-symbol={}", kit.symbol), s(&tree)],
            src,
        )
        .map_err(|e| vec![format!("{r} objcopy: {e}")])?;
        // The runner: judge code, so not -pedantic -Werror against the tree's
        // rules, but the same optimisation and sanitizer flags.
        let runner_o = dir.join("runner.o");
        let mut a: Vec<String> = flags
            .iter()
            .filter(|f| !matches!(**f, "-pedantic" | "-Werror"))
            .map(|x| x.to_string())
            .collect();
        a.push("-D_POSIX_C_SOURCE=200809L".into());
        // The stack limit is enforced on the scored build only (RULES.md):
        // the sanitizer build's frames are larger by design.
        if r == "gcc" {
            a.push(format!("-DPQV_STACK_LIMIT={}", kit.stack_limit));
        }
        a.extend([
            "-I".into(),
            s(kit.include),
            "-c".into(),
            s(kit.runner_c),
            "-o".into(),
            s(&runner_o),
        ]);
        step(cc, &a, src).map_err(|e| vec![format!("{r} runner: {e}")])?;
        let exe = dir.join("run");
        let mut a: Vec<String> = flags
            .iter()
            .filter(|f| f.starts_with("-fsanitize") || **f == "-fno-sanitize-recover=all")
            .map(|x| x.to_string())
            .collect();
        a.extend([
            s(&runner_o),
            s(&tree),
            "-o".into(),
            s(&exe),
            "-lpthread".into(),
        ]);
        step(cc, &a, src).map_err(|e| vec![format!("{r} link: {e}")])?;
        if r == "gcc" {
            measured_frame(&exe, src)?;
        }
        let bytes = std::fs::read(&exe).map_err(|e| vec![e.to_string()])?;
        let dst = out.join(r);
        std::fs::write(&dst, bytes).map_err(|e| vec![format!("{}: {e}", dst.display())])?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| vec![format!("{}: {e}", dst.display())])?;
        }
    }
    Ok(declassify)
}

/// The compilers' version lines, for the score's record.
pub fn versions() -> Vec<String> {
    [GCC, CLANG, "valgrind"]
        .iter()
        .map(|c| {
            proc::run(
                c,
                &["--version"],
                Path::new("."),
                &[],
                Duration::from_secs(20),
            )
            .ok()
            .filter(|o| o.ok())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
            .unwrap_or_else(|| format!("{c}: missing"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callable_symbols() {
        for r in RUNNERS {
            for f in ["memcpy", "memset", "memmove", "memcmp"] {
                assert!(may_call(r, f), "{r} {f}");
            }
            // gcc-13 at -march=x86-64 lowers __builtin_popcount{,ll} to these.
            assert!(
                may_call(r, "__popcountdi2") && may_call(r, "__popcountsi2"),
                "{r}"
            );
            for f in [
                "malloc",
                "printf",
                "__popcountti2",
                "__divti3",
                "getenv",
                "pqv_measured",
            ] {
                assert!(!may_call(r, f), "{r} {f}");
            }
        }
        assert!(may_call("ct", "pqv_declassify") && !may_call("gcc", "pqv_declassify"));
        assert!(may_call("asan", "__asan_report_load1") && !may_call("gcc", "__asan_report_load1"));
    }

    #[test]
    fn stack_clash_protection_is_pinned_everywhere() {
        assert!(common_flags().contains(&"-fstack-clash-protection"));
        for r in RUNNERS {
            assert!(variant(r).1.contains(&"-fstack-clash-protection"), "{r}");
        }
    }
}
