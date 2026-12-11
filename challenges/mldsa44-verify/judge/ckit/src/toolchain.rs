//! The pinned compilers, the frozen flags and the build of one tree
//! (candidate or reference) into the four runners:
//!
//! | runner  | compiler | flags                                            | used for |
//! |---------|----------|--------------------------------------------------|----------|
//! | `gcc`   | gcc-13   | [`common_flags`]                                 | answers, memcheck, stack, Callgrind, wall time |
//! | `clang` | clang-18 | [`common_flags`]                                 | answers (a second compiler) |
//! | `asan`  | gcc-13   | `-O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all` | answers under the sanitizers |
//! | `ct`    | gcc-13   | [`common_flags`], `-g -DPQV_CT`                  | the constant-time check |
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
}

/// The flags every scored build uses: C99, pedantic, warnings are errors,
/// -O2, baseline x86-64 (SSE2) on x86_64, no stack protector, no fortify,
/// no CET instrumentation.
pub fn common_flags() -> Vec<&'static str> {
    let mut f = vec![
        "-std=c99",
        "-pedantic",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-O2",
        "-fno-stack-protector",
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
    let (cc, flags) = variant(r);
    let mut problems = Vec::new();
    let mut sites = Vec::new();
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
            }
            Err(e) => problems.push(format!("{r}: preprocessing {}: {e}", u.display())),
        }
    }
    if problems.is_empty() {
        Ok(sites)
    } else {
        Err(problems)
    }
}

/// Checks the tree's linked object: no undefined symbol outside
/// [`LIBC_ALLOWED`], no writable data (`.data`, `.bss`, TLS, constructors),
/// and `symbol` defined.
pub fn check_object(obj: &Path, r: &str, symbol: &str, dir: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    // What the sanitizer and constant-time builds add on their own.
    let sanitizer = |name: &str| {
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
    };
    let allowed = |name: &str| {
        LIBC_ALLOWED.contains(&name) || sanitizer(name) || (r == "ct" && name == "pqv_declassify")
    };
    let nm = step(NM, &["-P".into(), s(obj)], dir).map_err(|e| vec![e])?;
    let mut defined = false;
    for line in String::from_utf8_lossy(&nm.stdout).lines() {
        let mut it = line.split_whitespace();
        let (Some(name), Some(kind)) = (it.next(), it.next()) else {
            continue;
        };
        match kind {
            "U" | "w" | "v" if !allowed(name) => problems.push(format!(
                "{r}: calls {name}: only {} may be called",
                LIBC_ALLOWED.join(", ")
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
    let mut declassify = Vec::new();
    for r in RUNNERS {
        let sites = scan_units(kit, r, src, report)?;
        if r == "ct" {
            declassify = sites;
        }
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
        a.extend([
            "-D_POSIX_C_SOURCE=200809L".into(),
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
