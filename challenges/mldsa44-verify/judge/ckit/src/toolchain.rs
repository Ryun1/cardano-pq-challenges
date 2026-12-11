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
//! **Units.** The portable units (top-level `.c` of `src/`) compile with
//! the build's flags. The host architecture's directory (`src/x86_64/` or
//! `src/aarch64/`, [`policy::ARCH_DIRS`]), if present, compiles its units
//! (top-level `.c` and `.S`) with the same flags plus [`isa_flags`]
//! (x86_64: `-mavx2 -mpopcnt -mbmi -mbmi2 -madx`; aarch64: nothing), a `.S`
//! through the same compiler (and `-Wa,--noexecstack`). The other
//! architecture's directory is never linked: it is policy-scanned
//! (preprocessed for its architecture by clang-18) and cross-compiled
//! ([`cross_check`]).
//!
//! **Checks, in order.** Cross-compilation of every architecture directory
//! for [`CROSS_TARGETS`]. Every host unit preprocessed under each build
//! ([`scan_build`]): the preprocessed pass of the policy, and the `gcc`,
//! `asan` and `ct` builds must see the same tokens from the tree
//! ([`SAME_CODE`], [`policy::first_difference`]); the `clang` build is not
//! compared (clang's own `<stdint.h>` and predefined macros legitimately
//! expand differently). Then per build: each unit's object, its entry
//! symbols ([`entry_symbols`]: `mldsa44_verify` only from the portable part,
//! `mldsa44_verify_<arch>` only from that directory) and its machine code
//! ([`crate::machine`], every build); the portable objects linked alone
//! may call nothing but the allowed C functions (the portable part stands
//! alone); all objects linked into one relocatable object (`ld -r`),
//! checked ([`check_object`]) and made to export only the entry symbols
//! (`objcopy --keep-global-symbol`). The runner links against it.
//!
//! **Layout phases.** The scored (`gcc`) runner is linked once per
//! [`Kit::layout_phases`] entry, with a judge-owned padding object of that
//! many bytes of code placed just before the tree's object, so all of the
//! tree's code moves by that much: `gcc` (phase 0) and `gcc-<bytes>`. Bench
//! times every phase, so a candidate's score does not depend on where its
//! code happens to fall against 64-byte boundaries.

use crate::machine;
use crate::policy::{self, Part};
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
/// The scored compiler and flags on the portable part alone (no
/// architecture directory, only `mldsa44_verify` kept): the portable path is
/// judged on this build, so it cannot reach the architecture code.
pub const PORTABLE_RUNNER: &str = "gcc-portable";

/// The ISA an x86_64 directory is compiled for (the Contract): AVX2 and
/// POPCNT (mldsa-native's backend), BMI1, BMI2 and ADX (as blst).
pub const ISA_X86_64: [&str; 5] = ["-mavx2", "-mpopcnt", "-mbmi", "-mbmi2", "-madx"];

/// The targets each architecture directory is cross-compiled for, object
/// only, with clang-18: cardano-node's platforms.
pub const CROSS_TARGETS: [(&str, &str); 5] = [
    ("x86_64", "x86_64-linux-gnu"),
    ("x86_64", "x86_64-apple-darwin"),
    ("x86_64", "x86_64-windows-gnu"),
    ("aarch64", "aarch64-linux-gnu"),
    ("aarch64", "aarch64-apple-darwin"),
];

/// What a challenge tells the kit.
pub struct Kit<'a> {
    /// The portable interface function, e.g. `mldsa44_verify`; an
    /// architecture directory may define `<symbol>_<arch>`.
    pub symbol: &'a str,
    /// The directory holding the frozen interface header.
    pub include: &'a Path,
    /// The frozen driver.
    pub runner_c: &'a Path,
    /// The stack a verify may use, in bytes: the scored (`gcc`) runner is
    /// built with `-DPQV_STACK_LIMIT=<this>` and faults below it (runner.c).
    pub stack_limit: u64,
    /// The code shifts (bytes) the scored runner is linked at; the first
    /// is the runner `gcc`, each other `gcc-<bytes>`.
    pub layout_phases: &'a [u32],
}

/// The architecture the judge runs on.
pub fn host_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "other"
    }
}

/// The native entry's name for `arch`: `<symbol>_<arch>`.
pub fn native_symbol(symbol: &str, arch: &str) -> String {
    format!("{symbol}_{arch}")
}

/// The scored runner's file name for a layout phase: `gcc`, `gcc-16`, ...
pub fn phase_runner(phase: u32, first: bool) -> String {
    if first {
        "gcc".into()
    } else {
        format!("gcc-{phase}")
    }
}

/// The extra flags of an architecture directory's units.
pub fn isa_flags(arch: &str) -> Vec<&'static str> {
    match arch {
        "x86_64" => ISA_X86_64.to_vec(),
        _ => Vec::new(),
    }
}

/// The flags every scored build uses: C99, pedantic, warnings are errors,
/// -O2, baseline x86-64 (SSE2) on x86_64, no stack protector, no fortify,
/// no CET instrumentation, and stack-clash protection (pinned: Ubuntu's gcc
/// turns it on by default, clang does not), so a frame larger than a page is
/// probed page by page and cannot step over the runner's stack guard.
pub fn common_flags() -> Vec<&'static str> {
    common_flags_for(host_arch())
}

/// [`common_flags`] for architecture `arch`.
pub fn common_flags_for(arch: &str) -> Vec<&'static str> {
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
    if arch == "x86_64" {
        f.extend(["-march=x86-64", "-mtune=generic", "-fcf-protection=none"]);
    }
    f
}

fn variant(name: &str) -> (&'static str, Vec<&'static str>) {
    match name {
        "gcc" | "gcc-portable" => (GCC, common_flags()),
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

/// One unit the host builds compile.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub rel: PathBuf,
    pub part: Part,
    pub asm: bool,
}

/// The units a build on this host compiles: the portable ones, then the
/// host architecture directory's.
pub fn host_units(report: &policy::Report) -> Vec<Unit> {
    let mut v: Vec<Unit> = report
        .units
        .iter()
        .map(|u| Unit {
            rel: u.clone(),
            part: Part::Portable,
            asm: false,
        })
        .collect();
    let arch = host_arch();
    if let Some(a) = policy::ARCH_DIRS.iter().find(|a| **a == arch) {
        v.extend(report.arch(a).iter().map(|u| Unit {
            rel: u.clone(),
            part: Part::Arch(a),
            asm: u.extension().is_some_and(|x| x == "S"),
        }));
    }
    v
}

/// The compiler and flags of unit `u` in build `r`: the build's, plus the
/// architecture's ISA flags in its directory, plus for a `.S` the
/// non-executable-stack note.
fn unit_flags(r: &str, u: &Unit) -> (&'static str, Vec<String>) {
    let (cc, flags) = variant(r);
    let mut f: Vec<String> = flags.iter().map(|x| x.to_string()).collect();
    if let Part::Arch(a) = u.part {
        f.extend(isa_flags(a).iter().map(|x| x.to_string()));
    }
    if u.asm {
        f.push("-Wa,--noexecstack".into());
    }
    (cc, f)
}

/// What preprocessing the units under one build found.
pub struct Scan {
    /// The tree's `pqv_declassify` call sites ([`policy::declassify_sites`]).
    pub sites: Vec<String>,
    /// Per host unit ([`host_units`]), the tree's tokens, `PQV_DECLASSIFY`
    /// normalised ([`policy::normalise_declassify`]), file names relative to
    /// `src`.
    pub tokens: Vec<Vec<policy::Tok>>,
}

/// The preprocessed pass of the policy over every host unit, with runner
/// `r`'s compiler and flags (so code that only one compiler sees is scanned
/// too). Returns the tree's `pqv_declassify` call sites in this build (only
/// the `ct` build has any: [`policy::declassify_sites`]).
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
        for (k, u) in host_units(report).iter().enumerate() {
            if let Some(d) =
                policy::first_difference(SAME_CODE[0], &base.tokens[k], other, &o.tokens[k])
            {
                problems.push(format!("{d} [unit {}]", u.rel.display()));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// `a/../b/c.h:3` as `b/c.h:3`: a path inside the tree with `.` and `..`
/// collapsed (an architecture unit includes the portable files as
/// `../mldsa_native/...`), so a site or token is named the same from every
/// unit.
pub fn collapse(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "." | "" => {}
            ".." if parts.last().is_some_and(|l| *l != "..") => {
                parts.pop();
            }
            _ => parts.push(c),
        }
    }
    parts.join("/")
}

/// The preprocessed pass of one unit's `cc -E` output `text`.
fn scan_text(u: &Unit, text: &str, inside: &dyn Fn(&str) -> bool) -> Vec<String> {
    let name = s(&u.rel);
    if u.asm {
        policy::scan_preprocessed_asm(&name, text, inside)
    } else {
        policy::scan_preprocessed_part(&name, text, inside, u.part)
    }
}

/// [`scan_units`], keeping the tokens.
pub fn scan_build(
    kit: &Kit,
    r: &str,
    src: &Path,
    report: &policy::Report,
) -> Result<Scan, Vec<String>> {
    let mut problems = Vec::new();
    let mut sites = Vec::new();
    let mut tokens = Vec::new();
    let prefix = format!("{}/", s(src));
    for u in host_units(report) {
        let (cc, mut args) = unit_flags(r, &u);
        args.extend([
            "-E".into(),
            "-I".into(),
            s(kit.include),
            s(&src.join(&u.rel)),
        ]);
        match step(cc, &args, src) {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout);
                let inside = |f: &str| f.starts_with(&prefix);
                problems.extend(
                    scan_text(&u, &text, &inside)
                        .into_iter()
                        .map(|p| format!("{r}: {}", p.replace(&prefix, ""))),
                );
                for site in policy::declassify_sites(&text, inside, &prefix) {
                    let site = collapse(&site);
                    if !sites.contains(&site) {
                        sites.push(site);
                    }
                }
                let mut t = policy::normalise_declassify(&policy::tree_tokens(&text, inside));
                for tok in &mut t {
                    if let Some(rel) = tok.file.strip_prefix(&prefix) {
                        tok.file = collapse(rel);
                    }
                }
                tokens.push(t);
            }
            Err(e) => problems.push(format!("{r}: preprocessing {}: {e}", u.rel.display())),
        }
    }
    if problems.is_empty() {
        Ok(Scan { sites, tokens })
    } else {
        Err(problems)
    }
}

/// `string.h` for the cross-compiles (`-ffreestanding -nostdlibinc`): the
/// four functions the tree may call. clang's own `stdint.h`, `stddef.h`,
/// `immintrin.h` and `arm_neon.h` serve every target freestanding; the
/// host's C library headers serve none but the host's.
const CROSS_STRING_H: &str = "#ifndef PQV_CROSS_STRING_H\n#define PQV_CROSS_STRING_H\n\
#include <stddef.h>\n\
void *memcpy(void *, const void *, size_t);\n\
void *memset(void *, int, size_t);\n\
void *memmove(void *, const void *, size_t);\n\
int memcmp(const void *, const void *, size_t);\n#endif\n";

/// clang-18's flags for cross-compiling a unit of `arch`'s directory to
/// `triple`: the scored flags for that architecture and its ISA flags,
/// freestanding with the judge's `string.h` (`stub`), and no
/// `-fstack-clash-protection` off Linux (clang implements it only there).
pub fn cross_flags(arch: &str, triple: &str, stub: &Path, asm: bool) -> Vec<String> {
    let mut f: Vec<String> = vec!["-target".into(), triple.into()];
    f.extend(
        common_flags_for(arch)
            .into_iter()
            .filter(|x| triple.contains("linux") || *x != "-fstack-clash-protection")
            .map(String::from),
    );
    f.extend(isa_flags(arch).iter().map(|x| x.to_string()));
    f.extend([
        "-ffreestanding".into(),
        "-nostdlibinc".into(),
        "-isystem".into(),
        s(stub),
    ]);
    if asm && triple.contains("linux") {
        f.push("-Wa,--noexecstack".into());
    }
    f
}

/// Every architecture directory's units, cross-compiled to objects with
/// clang-18 for each of its [`CROSS_TARGETS`], and the units of the
/// directory that is not the host's preprocessed for its Linux target and
/// put through the preprocessed pass of the policy (the host's own go
/// through it in [`scan_build`]).
pub fn cross_check(
    kit: &Kit,
    src: &Path,
    tmp: &Path,
    report: &policy::Report,
) -> Result<(), Vec<String>> {
    let stub = tmp.join("cross-include");
    std::fs::create_dir_all(&stub).map_err(|e| vec![e.to_string()])?;
    std::fs::write(stub.join("string.h"), CROSS_STRING_H).map_err(|e| vec![e.to_string()])?;
    let prefix = format!("{}/", s(src));
    let mut problems = Vec::new();
    for (arch, units) in &report.arch_units {
        for (k, rel) in units.iter().enumerate() {
            let u = Unit {
                rel: rel.clone(),
                part: Part::Arch(arch),
                asm: rel.extension().is_some_and(|x| x == "S"),
            };
            for (a, triple) in CROSS_TARGETS {
                if a != *arch {
                    continue;
                }
                let mut args = cross_flags(arch, triple, &stub, u.asm);
                args.extend(["-I".into(), s(kit.include)]);
                if *arch != host_arch() && triple.contains("linux") {
                    let mut e = args.clone();
                    e.extend(["-E".into(), s(&src.join(rel))]);
                    match step(CLANG, &e, src) {
                        Ok(o) => {
                            let text = String::from_utf8_lossy(&o.stdout);
                            let inside = |f: &str| f.starts_with(&prefix);
                            problems.extend(
                                scan_text(&u, &text, &inside)
                                    .into_iter()
                                    .map(|p| format!("{triple}: {}", p.replace(&prefix, ""))),
                            );
                        }
                        Err(e) => problems.push(format!(
                            "cross-compile {} for {triple}: {}",
                            rel.display(),
                            e.replace(&prefix, "")
                        )),
                    }
                }
                let o = tmp.join(format!("x-{triple}-{arch}-{k}.o"));
                args.extend(["-c".into(), s(&src.join(rel)), "-o".into(), s(&o)]);
                if let Err(e) = step(CLANG, &args, src) {
                    problems.push(format!(
                        "cross-compile {} for {triple}: {}",
                        rel.display(),
                        e.replace(&prefix, "")
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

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

/// `nm -P` of `obj`: (name, type letter, value) per symbol.
fn nm(obj: &Path, dir: &Path) -> Result<Vec<(String, String, u64)>, String> {
    let o = step(NM, &["-P".into(), s(obj)], dir)?;
    Ok(String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (n, k) = (it.next()?, it.next()?);
            let v = it
                .next()
                .and_then(|v| u64::from_str_radix(v, 16).ok())
                .unwrap_or(0);
            Some((n.to_string(), k.to_string(), v))
        })
        .collect())
}

/// The address of `name` in `exe` (`nm`), if it is defined there.
pub fn symbol_address(exe: &Path, name: &str, dir: &Path) -> Option<u64> {
    nm(exe, dir)
        .ok()?
        .into_iter()
        .find(|(n, k, _)| n == name && k != "U")
        .map(|(_, _, v)| v)
}

/// The entry symbols one unit's object defines (global): the portable entry
/// only from the portable part, `<symbol>_<arch>` only from that
/// architecture's directory. `names` is the object's `nm -P`.
pub fn entry_symbols(
    symbol: &str,
    unit: &Path,
    part: Part,
    names: &[(String, String, u64)],
) -> Vec<String> {
    let mut problems = Vec::new();
    for (n, k, _) in names {
        let global = k.len() == 1 && k.chars().all(|c| c.is_ascii_uppercase()) && k != "U";
        if !global {
            continue;
        }
        if n == symbol && part != Part::Portable {
            problems.push(format!(
                "{}: defines {symbol}, the portable entry: it must come from the portable part \
                 (outside src/x86_64/ and src/aarch64/)",
                unit.display()
            ));
        }
        for a in policy::ARCH_DIRS {
            if *n == native_symbol(symbol, a) && part != Part::Arch(a) {
                problems.push(format!(
                    "{}: defines {n}: only a unit of src/{a}/ may",
                    unit.display()
                ));
            }
        }
    }
    problems
}

/// The calls (undefined symbols) of `obj` that build `r` may not make.
fn bad_calls(obj: &Path, r: &str, dir: &Path) -> Result<Vec<String>, String> {
    Ok(nm(obj, dir)?
        .into_iter()
        .filter(|(n, k, _)| matches!(k.as_str(), "U" | "w" | "v") && !may_call(r, n))
        .map(|(n, _, _)| n)
        .collect())
}

/// Checks the tree's linked object: no undefined symbol outside
/// [`LIBC_ALLOWED`] and [`LIBGCC_ALLOWED`], no writable data (`.data`,
/// `.bss`, TLS, constructors), and `symbol` defined.
pub fn check_object(obj: &Path, r: &str, symbol: &str, dir: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    let sanitizer = |name: &str| sanitizer_symbol(r, name);
    let allowed = |name: &str| may_call(r, name);
    let syms = nm(obj, dir).map_err(|e| vec![e])?;
    let mut defined = false;
    for (name, kind, _) in &syms {
        match kind.as_str() {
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

/// The machine-code check of one unit's object ([`crate::machine`]).
fn machine_check(obj: &Path, r: &str, unit: &Path, dir: &Path) -> Result<(), Vec<String>> {
    let arch = host_arch();
    let mut args: Vec<String> = machine::objdump_args(arch)
        .iter()
        .map(|x| x.to_string())
        .collect();
    args.push(s(obj));
    let o = step(OBJDUMP, &args, dir).map_err(|e| vec![format!("{r}: {e}")])?;
    let p = machine::check_disassembly(arch, &String::from_utf8_lossy(&o.stdout));
    if p.is_empty() {
        Ok(())
    } else {
        Err(p
            .into_iter()
            .map(|p| format!("{r}: {}: {p}", unit.display()))
            .collect())
    }
}

/// Callgrind counts the function named `pqv_measured` (runner.c): the
/// scored runner must define it under exactly that name, not as a clone
/// (`pqv_measured.constprop.0` and the like) that the toggle would miss.
fn measured_frame(exe: &Path, dir: &Path) -> Result<(), Vec<String>> {
    let syms = nm(exe, dir).map_err(|e| vec![e])?;
    let names: Vec<&str> = syms
        .iter()
        .map(|(n, _, _)| n.as_str())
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

/// The judge's padding object for a layout phase: `bytes` of code that is
/// never executed (`int3` on x86_64, `brk` on aarch64), alignment 1, in
/// `.text`.
fn padding_source(bytes: u32) -> String {
    let fill = if host_arch() == "aarch64" {
        format!("\t.fill {}, 4, 0xd4200000\n", bytes / 4)
    } else {
        format!("\t.fill {bytes}, 1, 0xcc\n")
    };
    format!(
        "\t.text\n\t.p2align 0\n\t.globl pqv_layout_pad\npqv_layout_pad:\n{fill}\
         \t.section .note.GNU-stack,\"\",%progbits\n"
    )
}

/// Copies `exe` over `dst` (the CI sandbox bind-mounts the outputs: they
/// cannot be replaced, only written), mode 755.
fn install(exe: &Path, dst: &Path) -> Result<(), Vec<String>> {
    let bytes = std::fs::read(exe).map_err(|e| vec![e.to_string()])?;
    std::fs::write(dst, bytes).map_err(|e| vec![format!("{}: {e}", dst.display())])?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| vec![format!("{}: {e}", dst.display())])?;
    }
    Ok(())
}

/// What a successful build reports.
#[derive(Debug, Default)]
pub struct Built {
    /// The constant-time build's `pqv_declassify` sites.
    pub declassify: Vec<String>,
    /// The host's native entry, if the tree defines it.
    pub native: Option<String>,
}

/// The runner files a build writes: the four runners, and the scored one at
/// every other layout phase.
pub fn outputs(kit: &Kit) -> Vec<String> {
    let mut v: Vec<String> = RUNNERS.iter().map(|r| r.to_string()).collect();
    v.extend(
        kit.layout_phases
            .iter()
            .skip(1)
            .map(|p| phase_runner(*p, false)),
    );
    v.push(PORTABLE_RUNNER.into());
    v
}

/// Builds the runners ([`outputs`]) for the tree at `src` into `out`,
/// working in `tmp`. Policy problems and compiler errors are Err.
pub fn build_runners(
    kit: &Kit,
    src: &Path,
    tmp: &Path,
    out: &Path,
    report: &policy::Report,
) -> Result<Built, Vec<String>> {
    std::fs::create_dir_all(tmp).map_err(|e| vec![format!("{}: {e}", tmp.display())])?;
    // The architecture directories for every platform, then every build's
    // preprocessed pass, then the same-code check, then the compiles.
    cross_check(kit, src, tmp, report)?;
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
    let units = host_units(report);
    let native_name = native_symbol(kit.symbol, host_arch());
    let mut native = None;
    for r in RUNNERS.into_iter().chain([PORTABLE_RUNNER]) {
        let dir = tmp.join(r);
        std::fs::create_dir_all(&dir).map_err(|e| vec![e.to_string()])?;
        let mut objs: Vec<PathBuf> = Vec::new();
        let mut portable: Vec<PathBuf> = Vec::new();
        let mut problems = Vec::new();
        let mut defines_native = false;
        let only_portable = |u: &&Unit| r != PORTABLE_RUNNER || u.part == Part::Portable;
        for (k, u) in units.iter().filter(only_portable).enumerate() {
            let o = dir.join(format!("u{k}.o"));
            let (cc, mut a) = unit_flags(r, u);
            a.extend([
                "-I".into(),
                s(kit.include),
                "-c".into(),
                s(&src.join(&u.rel)),
                "-o".into(),
                s(&o),
            ]);
            step(cc, &a, src).map_err(|e| vec![format!("{r} build: {e}")])?;
            let syms = nm(&o, src).map_err(|e| vec![e])?;
            problems.extend(
                entry_symbols(kit.symbol, &u.rel, u.part, &syms)
                    .into_iter()
                    .map(|p| format!("{r}: {p}")),
            );
            defines_native |= syms.iter().any(|(n, k, _)| *n == native_name && k == "T");
            if let Err(p) = machine_check(&o, r, &u.rel, src) {
                problems.extend(p);
            }
            if u.part == Part::Portable {
                portable.push(o.clone());
            }
            objs.push(o);
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        if portable.len() < objs.len() {
            // The portable part must stand alone: linked without the
            // architecture directory, it calls nothing else.
            let p = dir.join("portable.o");
            let mut a = vec!["-r".to_string(), "-o".into(), s(&p)];
            a.extend(portable.iter().map(|o| s(o)));
            step(LD, &a, src).map_err(|e| vec![format!("{r} ld -r: {e}")])?;
            let bad = bad_calls(&p, r, src).map_err(|e| vec![e])?;
            if !bad.is_empty() {
                return Err(vec![format!(
                    "{r}: the portable part calls {}: it must not depend on src/{}/",
                    bad.join(", "),
                    host_arch()
                )]);
            }
        }
        let tree = dir.join("tree.o");
        let mut a = vec!["-r".to_string(), "-o".into(), s(&tree)];
        a.extend(objs.iter().map(|o| s(o)));
        step(LD, &a, src).map_err(|e| vec![format!("{r} ld -r: {e}")])?;
        check_object(&tree, r, kit.symbol, src)?;
        let mut keep = vec![format!("--keep-global-symbol={}", kit.symbol)];
        if defines_native {
            keep.push(format!("--keep-global-symbol={native_name}"));
        }
        keep.push(s(&tree));
        step(OBJCOPY, &keep, src).map_err(|e| vec![format!("{r} objcopy: {e}")])?;
        if r == "gcc" {
            native = defines_native.then(|| native_name.clone());
        } else if r != PORTABLE_RUNNER && defines_native != native.is_some() {
            return Err(vec![format!(
                "{r}: the {r} build {} {native_name} and the gcc build {}: every build must \
                 compile the same code",
                if defines_native {
                    "defines"
                } else {
                    "does not define"
                },
                if native.is_some() { "does" } else { "does not" }
            )]);
        }
        // The runner: judge code, so not -pedantic -Werror against the tree's
        // rules, but the same optimisation and sanitizer flags.
        let (cc, flags) = variant(r);
        let runner_o = dir.join("runner.o");
        let mut a: Vec<String> = flags
            .iter()
            .filter(|f| !matches!(**f, "-pedantic" | "-Werror"))
            .map(|x| x.to_string())
            .collect();
        a.push("-D_POSIX_C_SOURCE=200809L".into());
        // The stack limit is enforced on the scored build only (RULES.md):
        // the sanitizer build's frames are larger by design.
        if r == "gcc" || r == PORTABLE_RUNNER {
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
        let phases: Vec<Option<u32>> = if r == "gcc" {
            kit.layout_phases.iter().map(|p| Some(*p)).collect()
        } else {
            vec![None]
        };
        for (k, phase) in phases.iter().enumerate() {
            let exe = dir.join(format!("run{k}"));
            let mut a: Vec<String> = flags
                .iter()
                .filter(|f| f.starts_with("-fsanitize") || **f == "-fno-sanitize-recover=all")
                .map(|x| x.to_string())
                .collect();
            a.push(s(&runner_o));
            if let Some(p) = phase {
                // The padding goes right before the tree in the link, so the
                // tree's .text follows it.
                let pad_s = dir.join(format!("pad{p}.S"));
                let pad_o = dir.join(format!("pad{p}.o"));
                std::fs::write(&pad_s, padding_source(*p)).map_err(|e| vec![e.to_string()])?;
                step(cc, &["-c".into(), s(&pad_s), "-o".into(), s(&pad_o)], src)
                    .map_err(|e| vec![format!("{r} layout padding: {e}")])?;
                a.push(s(&pad_o));
            }
            a.extend([s(&tree), "-o".into(), s(&exe), "-lpthread".into()]);
            step(cc, &a, src).map_err(|e| vec![format!("{r} link: {e}")])?;
            if r == "gcc" {
                measured_frame(&exe, src)?;
            }
            let name = match phase {
                Some(p) => phase_runner(*p, k == 0),
                None => r.to_string(),
            };
            install(&exe, &out.join(name))?;
        }
    }
    Ok(Built { declassify, native })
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

    #[test]
    fn arch_units_get_the_isa_flags() {
        let u = |part, asm| Unit {
            rel: PathBuf::from("x"),
            part,
            asm,
        };
        let (_, p) = unit_flags("gcc", &u(Part::Portable, false));
        assert!(!p.iter().any(|f| f == "-mavx2"));
        let (_, x) = unit_flags("gcc", &u(Part::Arch("x86_64"), true));
        for f in ISA_X86_64 {
            assert!(x.iter().any(|g| g == f), "{f}");
        }
        assert!(x.iter().any(|g| g == "-Wa,--noexecstack"));
        let (_, a) = unit_flags("ct", &u(Part::Arch("aarch64"), false));
        let (_, c) = unit_flags("ct", &u(Part::Portable, false));
        assert_eq!(a, c, "aarch64 adds nothing");
        let f = cross_flags("x86_64", "x86_64-apple-darwin", Path::new("/s"), true);
        assert!(f.iter().any(|g| g == "-march=x86-64") && f.iter().any(|g| g == "-mavx2"));
        assert!(!f.iter().any(|g| g == "-fstack-clash-protection"));
        let f = cross_flags("aarch64", "aarch64-linux-gnu", Path::new("/s"), false);
        assert!(f.iter().any(|g| g == "-fstack-clash-protection"));
        assert!(!f.iter().any(|g| g.starts_with("-m")));
    }

    #[test]
    fn entry_symbols_come_from_their_part() {
        let t = |n: &str| vec![(n.to_string(), "T".to_string(), 0u64)];
        let x = Part::Arch("x86_64");
        let a = Part::Arch("aarch64");
        let p = Path::new("u");
        let sym = "mldsa44_verify";
        assert!(entry_symbols(sym, p, Part::Portable, &t(sym)).is_empty());
        assert!(entry_symbols(sym, p, x, &t("mldsa44_verify_x86_64")).is_empty());
        assert!(entry_symbols(sym, p, a, &t("mldsa44_verify_aarch64")).is_empty());
        assert_eq!(entry_symbols(sym, p, x, &t(sym)).len(), 1);
        assert_eq!(
            entry_symbols(sym, p, Part::Portable, &t("mldsa44_verify_x86_64")).len(),
            1
        );
        assert_eq!(
            entry_symbols(sym, p, a, &t("mldsa44_verify_x86_64")).len(),
            1
        );
        // A local (static) symbol of that name is not an entry.
        let local = vec![(sym.to_string(), "t".to_string(), 0u64)];
        assert!(entry_symbols(sym, p, x, &local).is_empty());
    }

    #[test]
    fn collapsed_paths() {
        assert_eq!(
            collapse("x86_64/../mldsa_native/src/sign.c:1308"),
            "mldsa_native/src/sign.c:1308"
        );
        assert_eq!(collapse("./a/./b.h"), "a/b.h");
        assert_eq!(collapse("../x.h"), "../x.h");
    }

    #[test]
    fn outputs_name_every_phase() {
        let k = Kit {
            symbol: "f",
            include: Path::new("."),
            runner_c: Path::new("."),
            stack_limit: 1,
            layout_phases: &[0, 16, 32, 48],
        };
        assert_eq!(
            outputs(&k),
            [
                "gcc",
                "clang",
                "asan",
                "ct",
                "gcc-16",
                "gcc-32",
                "gcc-48",
                "gcc-portable"
            ]
        );
    }
}
