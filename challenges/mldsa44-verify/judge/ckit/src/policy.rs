//! The C source policy (RULES.md), checked before anything is compiled and
//! again on the preprocessed output.
//!
//! **Source pass** ([`scan_tree`]), on every file of the editable tree after
//! line splicing and with comments removed:
//! - only `.c`, `.h` and `.inc` files (and files named `LICENSE`, which are
//!   neither scanned nor includable), at most [`MAX_FILES`], no symlinks, and
//!   no file named [`INTERFACE_HEADER`] (it would shadow the frozen one for
//!   `#include "pqverify.h"` from its directory);
//! - no trigraph (`??=` and friends: C99 turns them into `#`, `\`, ...) and no
//!   `%:` digraph (another spelling of `#`) anywhere outside comments and
//!   literals;
//! - directives only from [`DIRECTIVES`] (no `pragma`, `line`, `embed`,
//!   `include_next`, `import`, `warning`, `ident`, `assert`, no GNU line
//!   markers `# 33 "file"`);
//! - `#include <h>` only for [`ANGLE_HEADERS`]; `#include "p"` only for a file
//!   that exists inside the tree, resolved from the including file's
//!   directory, or for `pqverify.h` (the frozen interface); never a macro;
//! - none of [`BUILD_DETECTION`] (names that tell the builds apart) and none
//!   of [`FILE_PROBES`] (`__has_include` and `__has_include_next`, evaluated
//!   inside `#if`, so they never reach the preprocessed output).
//!
//! **Preprocessed pass** ([`scan_preprocessed`]), on `cc -E` of each top-level
//! `.c`, counting only tokens whose line markers say they come from the tree
//! (so token pasting and macros cannot assemble a refused word, and the
//! system headers' own extensions are not counted):
//! - no `asm`, `__asm`, `__asm__`, `_Pragma`, `#pragma`, `__declspec`,
//!   `__extension__`, `__thread`, `_Thread_local`, `__has_include`,
//!   `__has_include_next`, `__builtin_*` outside [`BUILTINS`], no `__int128`;
//! - `__attribute__((...))` only with names from [`ATTRIBUTES`].
//!
//! **Same code in every checked build** ([`tree_tokens`],
//! [`first_difference`]): the tokens from the tree in the `cc -E` output of
//! the `gcc`, `asan` and `ct` builds (literal contents included) must be
//! identical, once the `ct` build's expansion of `PQV_DECLASSIFY` is written
//! back in the scored build's form ([`normalise_declassify`]). So no
//! predefined macro, stringified expansion or file probe can make the checked
//! builds compile other code than the scored one.
//!
//! Every `PQV_DECLASSIFY` in the source is reported (file:line) for review.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

pub const ANGLE_HEADERS: [&str; 3] = ["stdint.h", "stddef.h", "string.h"];
pub const DIRECTIVES: [&str; 9] = [
    "include", "define", "undef", "if", "ifdef", "ifndef", "elif", "else", "endif",
];
/// `#error` is allowed too (configuration checks); it only stops a build.
pub const DIRECTIVE_ERROR: &str = "error";
pub const BUILTINS: [&str; 18] = [
    "__builtin_expect",
    "__builtin_unreachable",
    "__builtin_memcpy",
    "__builtin_memset",
    "__builtin_memmove",
    "__builtin_memcmp",
    "__builtin_offsetof",
    "__builtin_bswap16",
    "__builtin_bswap32",
    "__builtin_bswap64",
    "__builtin_clz",
    "__builtin_clzl",
    "__builtin_clzll",
    "__builtin_ctz",
    "__builtin_ctzl",
    "__builtin_ctzll",
    "__builtin_popcount",
    "__builtin_popcountll",
];
pub const ATTRIBUTES: [&str; 9] = [
    "unused",
    "always_inline",
    "noinline",
    "aligned",
    "const",
    "pure",
    "warn_unused_result",
    "noreturn",
    "nonnull",
];
const REFUSED_WORDS: [&str; 13] = [
    // The judge's measured frame: Callgrind toggles collection on any
    // function of this name, so a function of the tree with it could switch
    // counting off inside a verify.
    "pqv_measured",
    "asm",
    "__asm",
    "__asm__",
    "_Pragma",
    "__declspec",
    "__extension__",
    "__thread",
    "_Thread_local",
    "__has_include",
    "__has_include_next",
    "__int128",
    "__int128_t",
];
/// Identifiers that would let the tree compile differently in the
/// constant-time or sanitizer builds than in the scored one (RULES.md: every
/// build compiles the same code). Refused anywhere in the source.
pub const BUILD_DETECTION: [&str; 9] = [
    "PQV_CT",
    "pqv_declassify",
    "__SANITIZE_ADDRESS__",
    "__SANITIZE_THREAD__",
    "__has_feature",
    "__has_extension",
    "__OPTIMIZE__",
    "__OPTIMIZE_SIZE__",
    "__NO_INLINE__",
];
/// Preprocessor operators that look at files at build time. They are
/// evaluated inside `#if` and never reach the `cc -E` output, so the
/// preprocessed pass cannot see them: refused in the source.
pub const FILE_PROBES: [&str; 2] = ["__has_include", "__has_include_next"];
pub const MAX_FILES: usize = 512;
pub const INTERFACE_HEADER: &str = "pqverify.h";
/// The one other file name allowed in the tree (a vendored licence).
pub const LICENSE_FILE: &str = "LICENSE";

/// What the source pass found: the top-level `.c` files to compile and the
/// `PQV_DECLASSIFY` uses to list for review.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub units: Vec<PathBuf>,
    pub declassify: Vec<String>,
}

/// Joins lines ending in a backslash (translation phase 2), keeping the line
/// count: each spliced newline is re-emitted after the joined line, so
/// reported line numbers stay those of the file.
fn splice(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let mut ahead = chars.clone();
            if ahead.peek() == Some(&'\r') {
                ahead.next();
            }
            if ahead.peek() == Some(&'\n') {
                ahead.next();
                chars = ahead;
                pending += 1;
                continue;
            }
        }
        if c == '\n' {
            out.push('\n');
            for _ in 0..pending {
                out.push('\n');
            }
            pending = 0;
        } else {
            out.push(c);
        }
    }
    out
}

/// Comments become one space; string and character literals are kept when
/// `keep_literals`, else their contents become spaces. Newlines are kept.
/// An unterminated comment or literal is an error.
fn strip(text: &str, keep_literals: bool) -> Result<String, String> {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '/' && b.get(i + 1) == Some(&'*') {
            let mut j = i + 2;
            loop {
                if j + 1 >= b.len() {
                    return Err("unterminated comment".into());
                }
                if b[j] == '*' && b[j + 1] == '/' {
                    break;
                }
                j += 1;
            }
            out.push(' ');
            for &k in &b[i..j] {
                if k == '\n' {
                    out.push('\n');
                }
            }
            i = j + 2;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            out.push(' ');
        } else if c == '"' || c == '\'' {
            let mut j = i + 1;
            loop {
                match b.get(j) {
                    None | Some('\n') => return Err("unterminated literal".into()),
                    Some('\\') => j += 2,
                    Some(&d) if d == c => break,
                    _ => j += 1,
                }
            }
            if keep_literals {
                out.extend(&b[i..=j]);
            } else {
                out.push(c);
                out.extend(std::iter::repeat_n(' ', j - i - 1));
                out.push(c);
            }
            i = j + 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    Ok(out)
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Identifiers in `line`, with their byte offsets.
fn idents(line: &str) -> Vec<(usize, &str)> {
    let mut v = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if is_ident_start(c) && (i == 0 || !is_ident(bytes[i - 1] as char)) {
            let start = i;
            while i < bytes.len() && is_ident(bytes[i] as char) {
                i += 1;
            }
            // Not part of a number (1e10, 0x1fULL).
            let in_number = start > 0 && {
                let mut k = start;
                while k > 0 && (is_ident(bytes[k - 1] as char) || bytes[k - 1] == b'.') {
                    k -= 1;
                }
                bytes[k].is_ascii_digit()
            };
            if !in_number {
                v.push((start, &line[start..i]));
            }
        } else {
            i += 1;
        }
    }
    v
}

/// Normalises `dir/rel` without touching the filesystem; None if it leaves
/// the tree (a `..` above the root) or is absolute.
fn resolve(dir: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.contains('\\') || Path::new(rel).is_absolute() {
        return None;
    }
    let mut parts: Vec<String> = dir
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    Some(parts.iter().collect())
}

/// Checks one file's text (`rel`: its path inside the tree, `files`: every
/// file of the tree). Appends problems and declassify uses.
pub fn scan_source(
    rel: &Path,
    text: &str,
    files: &BTreeSet<PathBuf>,
    problems: &mut Vec<String>,
    declassify: &mut Vec<String>,
) {
    let name = rel.display();
    let spliced = splice(text);
    let (stripped, blanked) = match (strip(&spliced, true), strip(&spliced, false)) {
        (Ok(s), Ok(b)) => (s, b),
        (Err(e), _) | (_, Err(e)) => {
            problems.push(format!("{name}: {e}"));
            return;
        }
    };
    let dir = rel.parent().unwrap_or(Path::new(""));
    // Both keep every newline, so their lines pair up.
    for (n, (line, code)) in stripped.lines().zip(blanked.lines()).enumerate() {
        let at = format!("{name}:{}", n + 1);
        for tri in [
            "??=", "??(", "??/", "??)", "??'", "??<", "??!", "??>", "??-",
        ] {
            if line.contains(tri) {
                problems.push(format!("{at}: trigraph {tri}"));
            }
        }
        let t = line.trim_start();
        // `%:` is always the digraph (`#`, and `%:%:` is `##`): there is no
        // other C token it can be part of.
        if code.contains("%:") {
            problems.push(format!("{at}: the %: digraph"));
        }
        if let Some(rest) = t.strip_prefix('#') {
            let rest = rest.trim_start();
            let word: String = rest.chars().take_while(|&c| is_ident(c)).collect();
            if word.is_empty() {
                if !rest.is_empty() {
                    problems.push(format!(
                        "{at}: a directive that is not a name (line markers are refused)"
                    ));
                }
            } else if word == "include" {
                let arg = rest[word.len()..].trim();
                if let Some(h) = arg.strip_prefix('<') {
                    match h.strip_suffix('>') {
                        Some(h) if ANGLE_HEADERS.contains(&h) => {}
                        _ => problems.push(format!(
                            "{at}: #include {arg}: only <stdint.h>, <stddef.h> and <string.h>"
                        )),
                    }
                } else if let Some(p) = arg.strip_prefix('"').and_then(|a| a.strip_suffix('"')) {
                    let found = resolve(dir, p).filter(|r| files.contains(r));
                    if found.is_none() && p != INTERFACE_HEADER {
                        problems.push(format!(
                            "{at}: #include \"{p}\": not a file of src/ (quoted includes resolve inside src/, or name pqverify.h)"
                        ));
                    }
                } else {
                    problems.push(format!("{at}: #include {arg}: a computed include"));
                }
            } else if !DIRECTIVES.contains(&word.as_str()) && word != DIRECTIVE_ERROR {
                problems.push(format!("{at}: #{word} is refused"));
            }
        }
        for (_, w) in idents(line) {
            if BUILD_DETECTION.contains(&w) {
                problems.push(format!("{at}: {w}: the builds must compile the same code"));
            }
            if FILE_PROBES.contains(&w) {
                problems.push(format!(
                    "{at}: {w}: refused (it probes files at build time, inside #if, where the preprocessed check cannot see it)"
                ));
            }
            if w == "PQV_DECLASSIFY" && !t.starts_with('#') {
                declassify.push(at.clone());
            }
        }
    }
}

/// The source pass over the tree at `root` (the candidate's `src/`).
pub fn scan_tree(root: &Path) -> Result<Report, Vec<String>> {
    let mut files = BTreeSet::new();
    let mut problems = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let dir = root.join(&rel);
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => return Err(vec![format!("{}: {e}", dir.display())]),
        };
        for e in entries {
            let e = e.map_err(|e| vec![e.to_string()])?;
            let r = rel.join(e.file_name());
            let ft = e.file_type().map_err(|e| vec![e.to_string()])?;
            if e.file_name() == INTERFACE_HEADER {
                // `#include "pqverify.h"` looks in the including file's
                // directory first: anything of this name in the tree (a
                // file, a directory or a link) would stand in for the frozen
                // interface, or break the include.
                problems.push(format!(
                    "{}: named {INTERFACE_HEADER} (it would shadow the frozen interface header)",
                    r.display()
                ));
            } else if ft.is_symlink() {
                problems.push(format!("{}: a symlink", r.display()));
            } else if ft.is_dir() {
                stack.push(r);
            } else if e.file_name() == LICENSE_FILE && ft.is_file() {
                // A vendored library's licence text: kept beside its code, never
                // scanned and never includable (it is not in `files`).
                continue;
            } else {
                let ext = r.extension().and_then(|x| x.to_str()).unwrap_or("");
                if !matches!(ext, "c" | "h" | "inc") {
                    problems.push(format!("{}: only .c, .h and .inc files", r.display()));
                }
                files.insert(r);
            }
        }
    }
    if files.len() > MAX_FILES {
        problems.push(format!("{} files: at most {MAX_FILES}", files.len()));
    }
    let mut report = Report::default();
    for f in &files {
        let text = match std::fs::read(root.join(f)) {
            Ok(b) => match String::from_utf8(b) {
                Ok(t) if t.is_ascii() => t,
                _ => {
                    problems.push(format!("{}: not ASCII text", f.display()));
                    continue;
                }
            },
            Err(e) => {
                problems.push(format!("{}: {e}", f.display()));
                continue;
            }
        };
        scan_source(f, &text, &files, &mut problems, &mut report.declassify);
        if f.components().count() == 1 && f.extension().is_some_and(|x| x == "c") {
            report.units.push(f.clone());
        }
    }
    if report.units.is_empty() {
        problems.push("no top-level .c file in src/".into());
    }
    if problems.is_empty() {
        Ok(report)
    } else {
        Err(problems)
    }
}

/// The preprocessed pass: `pre` is `cc -E` output of one unit; `inside`
/// says whether a line marker's file name is part of the tree. Tokens are
/// counted only between markers of tree files that are not system headers
/// (flag 3).
pub fn scan_preprocessed(unit: &str, pre: &str, inside: impl Fn(&str) -> bool) -> Vec<String> {
    let mut problems = BTreeSet::new();
    let mut counting = false;
    let mut file = String::new();
    let text = match strip(pre, false) {
        Ok(t) => t,
        Err(e) => return vec![format!("{unit}: preprocessed output: {e}")],
    };
    // Stripping keeps every newline, so the lines pair up with the original's.
    for (line, orig) in text.lines().zip(pre.lines()) {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix('#') {
            let rest = rest.trim_start();
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                // # <line> "<file>" <flags>: the literal's contents were blanked,
                // so read the name from the original output line.
                let name = orig.split('"').nth(1).unwrap_or("").to_string();
                let flags: Vec<&str> = orig
                    .rsplit('"')
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect();
                counting = inside(&name) && !flags.contains(&"3");
                file = name;
            } else if counting && rest.starts_with("pragma") {
                problems.insert(format!("{file}: #pragma (or _Pragma)"));
            }
            continue;
        }
        if !counting {
            continue;
        }
        let ids = idents(line);
        for &(off, w) in &ids {
            if REFUSED_WORDS.contains(&w) {
                problems.insert(format!("{file}: {w}"));
            } else if w.starts_with("__builtin") && !BUILTINS.contains(&w) {
                problems.insert(format!("{file}: {w} (allowed builtins: RULES.md)"));
            } else if w == "__attribute__" || w == "__attribute" {
                for a in attribute_names(&line[off + w.len()..]) {
                    let bare = a.trim_matches('_');
                    if !ATTRIBUTES.contains(&bare) {
                        problems
                            .insert(format!("{file}: __attribute__(({a})) (allowed: RULES.md)"));
                    }
                }
            }
        }
    }
    problems.into_iter().collect()
}

/// Where the constant-time build calls `pqv_declassify` (what
/// `PQV_DECLASSIFY` expands to under `PQV_CT`), as `file:line` of the tree
/// (`file` with `prefix` taken off), from `cc -E` output `pre` of one unit:
/// every use, through any macro that wraps it, at the line it is expanded on.
pub fn declassify_sites(pre: &str, inside: impl Fn(&str) -> bool, prefix: &str) -> Vec<String> {
    let mut sites = Vec::new();
    let (mut file, mut line, mut counting) = (String::new(), 0usize, false);
    let text = strip(pre, false).unwrap_or_default();
    for (l, orig) in text.lines().zip(pre.lines()) {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix('#') {
            let rest = rest.trim_start();
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                file = orig.split('"').nth(1).unwrap_or("").to_string();
                let flags: Vec<&str> = orig
                    .rsplit('"')
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect();
                counting = inside(&file) && !flags.contains(&"3");
                line = n.parse().unwrap_or(0);
                continue;
            }
        }
        if counting && idents(l).iter().any(|&(_, w)| w == "pqv_declassify") {
            sites.push(format!(
                "{}:{line}",
                file.strip_prefix(prefix).unwrap_or(&file)
            ));
        }
        line += 1;
    }
    sites
}

/// One token from the tree in `cc -E` output: where it was expanded and its
/// text (a literal with its contents).
#[derive(Clone, Debug, PartialEq)]
pub struct Tok {
    pub file: String,
    pub line: usize,
    pub text: String,
}

/// The tokens of one line of `cc -E` output: identifiers, pp-numbers, whole
/// string and character literals, and every other character on its own.
fn lex(line: &str) -> Vec<String> {
    let b: Vec<char> = line.chars().collect();
    let mut v = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        if c == '"' || c == '\'' {
            i += 1;
            while i < b.len() && b[i] != c {
                if b[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
        } else if is_ident_start(c) {
            while i < b.len() && is_ident(b[i]) {
                i += 1;
            }
        } else if c.is_ascii_digit() || (c == '.' && b.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            i += 1;
            while i < b.len() {
                let d = b[i];
                if is_ident(d)
                    || d == '.'
                    || (matches!(d, '+' | '-') && matches!(b[i - 1], 'e' | 'E' | 'p' | 'P'))
                {
                    i += 1;
                } else {
                    break;
                }
            }
        } else {
            i += 1;
        }
        v.push(b[start..i].iter().collect());
    }
    v
}

/// Every token from the tree in `cc -E` output `pre`, in order: those
/// between line markers whose file `inside` accepts and that are not system
/// headers (flag 3), as [`scan_preprocessed`] counts them, with string and
/// character literals whole.
pub fn tree_tokens(pre: &str, inside: impl Fn(&str) -> bool) -> Vec<Tok> {
    let mut toks = Vec::new();
    let (mut file, mut line, mut counting) = (String::new(), 0usize, false);
    for l in pre.lines() {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix('#') {
            let rest = rest.trim_start();
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                file = l.split('"').nth(1).unwrap_or("").to_string();
                let flags: Vec<&str> = l
                    .rsplit('"')
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect();
                counting = inside(&file) && !flags.contains(&"3");
                line = n.parse().unwrap_or(0);
                continue;
            }
            // Any other directive (a #pragma, refused by scan_preprocessed)
            // is a line, not tokens.
            line += 1;
            continue;
        }
        if counting {
            toks.extend(lex(l).into_iter().map(|text| Tok {
                file: file.clone(),
                line,
                text,
            }));
        }
        line += 1;
    }
    toks
}

/// The end (one past the closing parenthesis) of the parenthesised group
/// that starts at `toks[at]`, if one does.
fn group_end(toks: &[Tok], at: usize) -> Option<usize> {
    if toks.get(at)?.text != "(" {
        return None;
    }
    let mut depth = 0usize;
    for (k, t) in toks.iter().enumerate().skip(at) {
        match t.text.as_str() {
            "(" => depth += 1,
            ")" => {
                depth -= 1;
                if depth == 0 {
                    return Some(k + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// The constant-time build's expansion of `PQV_DECLASSIFY(p, n)`,
/// `pqv_declassify((p), (n))`, written back as the other builds expand it,
/// `((void)(p), (void)(n))` (pqverify.h), so that the builds' tokens can be
/// compared. Nothing else changes; a string literal is never rewritten.
pub fn normalise_declassify(toks: &[Tok]) -> Vec<Tok> {
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        if toks[i].text == "pqv_declassify" && toks.get(i + 1).is_some_and(|t| t.text == "(") {
            let a = i + 2;
            let shape = group_end(toks, a).and_then(|a_end| {
                (toks.get(a_end)?.text == ",").then_some(())?;
                let b_end = group_end(toks, a_end + 1)?;
                (toks.get(b_end)?.text == ")").then_some((a_end, b_end))
            });
            if let Some((a_end, b_end)) = shape {
                let at = &toks[i];
                let mk = |s: &str| Tok {
                    file: at.file.clone(),
                    line: at.line,
                    text: s.to_string(),
                };
                out.extend(["(", "(", "void", ")"].map(mk));
                out.extend_from_slice(&toks[a..a_end]);
                out.extend([",", "(", "void", ")"].map(mk));
                out.extend_from_slice(&toks[a_end + 1..b_end]);
                out.push(mk(")"));
                i = b_end + 1;
                continue;
            }
        }
        out.push(toks[i].clone());
        i += 1;
    }
    out
}

/// Where two builds' tree tokens (`a` from build `an`, `b` from build `bn`,
/// both through [`normalise_declassify`]) first differ, as a message; None
/// if they are the same code.
pub fn first_difference(an: &str, a: &[Tok], bn: &str, b: &[Tok]) -> Option<String> {
    let short = |t: Option<&Tok>| match t {
        Some(t) if t.text.chars().count() > 60 => {
            format!("`{}...`", t.text.chars().take(60).collect::<String>())
        }
        Some(t) => format!("`{}`", t.text),
        None => "the end of the unit".to_string(),
    };
    let k = (0..a.len().max(b.len())).find(|&k| match (a.get(k), b.get(k)) {
        (Some(x), Some(y)) => x.text != y.text || x.file != y.file,
        _ => true,
    })?;
    let at = a.get(k).or(b.get(k)).or(a.last()).or(b.last())?;
    Some(format!(
        "{}:{}: the {an} and {bn} builds preprocess src/ differently ({} in {an}, {} in {bn}): \
         every build must compile the same code, and only PQV_DECLASSIFY may expand differently \
         (RULES.md)",
        at.file,
        at.line,
        short(a.get(k)),
        short(b.get(k))
    ))
}

/// The attribute names in `((a, b(1), c))` at the start of `s` (the rest of
/// the line after `__attribute__`). Unbalanced or not on one line: `"?"`.
fn attribute_names(s: &str) -> Vec<String> {
    let s = s.trim_start();
    let Some(inner) = s.strip_prefix("((") else {
        return vec!["?".into()];
    };
    let mut depth = 0i32;
    let mut names = Vec::new();
    let mut cur = String::new();
    let mut taking = true;
    for c in inner.chars() {
        match c {
            '(' => {
                depth += 1;
                taking = false;
            }
            ')' if depth == 0 => {
                if !cur.trim().is_empty() {
                    names.push(cur.trim().to_string());
                }
                return names;
            }
            ')' => depth -= 1,
            ',' if depth == 0 => {
                if !cur.trim().is_empty() {
                    names.push(cur.trim().to_string());
                }
                cur.clear();
                taking = true;
            }
            _ if depth == 0 && taking => cur.push(c),
            _ => {}
        }
    }
    vec!["?".into()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(text: &str) -> Vec<String> {
        let files: BTreeSet<PathBuf> = ["a.c", "inc/x.h", "y.h"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let (mut p, mut d) = (Vec::new(), Vec::new());
        scan_source(Path::new("a.c"), text, &files, &mut p, &mut d);
        p
    }

    fn pre(text: &str) -> Vec<String> {
        let out = format!("# 1 \"src/a.c\"\n{text}\n");
        scan_preprocessed("a.c", &out, |f| f.starts_with("src/"))
    }

    #[test]
    fn includes() {
        assert!(src("#include <stdint.h>\n#include <string.h>\n#include \"y.h\"\n#include \"inc/x.h\"\n#include \"pqverify.h\"\n").is_empty());
        assert_eq!(src("#include <stdio.h>\n").len(), 1);
        assert_eq!(src("#  include <stdlib.h>\n").len(), 1);
        assert_eq!(
            src("#include \"stdio.h\"\n").len(),
            1,
            "falls back to the system header"
        );
        assert_eq!(src("#include \"../judge/x.h\"\n").len(), 1);
        assert_eq!(src("#include \"/etc/passwd\"\n").len(), 1);
        assert_eq!(src("#include HDR\n").len(), 1);
        assert_eq!(src("#inc\\\nlude <stdio.h>\n").len(), 1, "spliced");
        assert_eq!(src("/* x */ # /* y */ include <stdio.h>\n").len(), 1);
        assert!(src("// #include <stdio.h>\n/* #include <stdio.h> */\nconst char *s = \"#include <stdio.h>\";\n").is_empty());
    }

    #[test]
    fn directives() {
        for bad in [
            "#pragma once",
            "#line 3",
            "# 33 \"x\" 3",
            "#embed \"y.h\"",
            "#include_next <stdint.h>",
            "#warning x",
            "#ident \"x\"",
            "#import \"y.h\"",
        ] {
            assert_eq!(src(bad).len(), 1, "{bad}");
        }
        assert_eq!(src("??=include <stdio.h>\n").len(), 1);
        assert_eq!(src("%:include <stdio.h>\n").len(), 1);
        // The digraph anywhere outside comments and literals, as RULES.md says.
        assert_eq!(src("#define S(x) %:x\n").len(), 1);
        assert_eq!(src("#define P(a, b) a %:%: b\n").len(), 1);
        assert_eq!(src("int x = 1; %:define Y\n").len(), 1);
        assert!(src("const char *s = \"%:\"; /* %: */ // %:\nint m = 7 % 3;\n").is_empty());
        assert!(
            src("#if X\n#elif Y\n#else\n#endif\n#error no\n#define A 1\n#undef A\n#\n").is_empty()
        );
    }

    #[test]
    fn build_detection_is_refused() {
        assert_eq!(src("#ifdef PQV_CT\n#endif\n").len(), 1);
        assert_eq!(src("#if defined(__SANITIZE_ADDRESS__)\n#endif\n").len(), 1);
        assert_eq!(
            src("#if __has_feature(address_sanitizer)\n#endif\n").len(),
            1
        );
        assert_eq!(src("int x = __OPTIMIZE__;\n").len(), 1);
        assert!(src("#if defined(__GNUC__) || defined(__clang__)\n#endif\n").is_empty());
    }

    #[test]
    fn file_probes_are_refused() {
        // Evaluated inside #if, they never reach the -E output.
        assert_eq!(
            src("#if __has_include(<valgrind/memcheck.h>)\n#endif\n").len(),
            1
        );
        assert_eq!(src("#if defined(__has_include_next)\n#endif\n").len(), 1);
        assert_eq!(
            src("#define P __has_include\n#if P(\"x.h\")\n#endif\n").len(),
            1
        );
    }

    fn tree(files: &[(&str, &str)]) -> Result<Report, Vec<String>> {
        let root = std::env::temp_dir().join(format!(
            "ckit-policy-{}-{}",
            std::process::id(),
            files.len() + files.iter().map(|f| f.0.len() * 31).sum::<usize>()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for (name, text) in files {
            let p = root.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let r = scan_tree(&root);
        let _ = std::fs::remove_dir_all(&root);
        r
    }

    #[test]
    fn no_file_named_like_the_interface() {
        let main = "#include \"pqverify.h\"\nint f(void) { return 0; }\n";
        assert!(tree(&[("a.c", main)]).is_ok());
        for shadow in ["pqverify.h", "sub/pqverify.h"] {
            let e = tree(&[("a.c", main), (shadow, "#define X 1\n")]).unwrap_err();
            assert_eq!(e.len(), 1, "{shadow}: {e:?}");
            assert!(e[0].contains("shadow"), "{e:?}");
        }
    }

    fn toks(pre: &str) -> Vec<Tok> {
        tree_tokens(pre, |f| f.starts_with("src/"))
    }

    fn texts(t: &[Tok]) -> Vec<&str> {
        t.iter().map(|t| t.text.as_str()).collect()
    }

    #[test]
    fn tree_tokens_keep_literals_and_skip_system_headers() {
        let out = "# 1 \"src/a.c\"\nint x = 0x1fULL + 1e+5;\n# 1 \"/usr/include/stdint.h\" 1 3 4\ntypedef int y;\n\
                   # 3 \"src/a.c\" 2\nconst char *s = \"a \\\" b\"; char c = '\\'';\n";
        let t = toks(out);
        assert_eq!(
            texts(&t),
            [
                "int",
                "x",
                "=",
                "0x1fULL",
                "+",
                "1e+5",
                ";",
                "const",
                "char",
                "*",
                "s",
                "=",
                "\"a \\\" b\"",
                ";",
                "char",
                "c",
                "=",
                "'\\''",
                ";"
            ]
        );
        assert_eq!((t[0].line, t[7].line), (1, 3));
    }

    /// pqverify.h's two expansions of `PQV_DECLASSIFY(p, n)`, as gcc -E
    /// writes them.
    const SCORED: &str =
        "# 1 \"src/a.c\"\nvoid f(const int *p) { ((void)(p + (1, 2)), (void)(sizeof *p)); }\n";
    const CT: &str =
        "# 1 \"src/a.c\"\nvoid f(const int *p) { pqv_declassify((p + (1, 2)), (sizeof *p)); }\n";

    #[test]
    fn declassify_expansions_are_the_same_code() {
        let (a, b) = (
            normalise_declassify(&toks(SCORED)),
            normalise_declassify(&toks(CT)),
        );
        assert_eq!(texts(&a), texts(&b));
        assert_eq!(first_difference("gcc", &a, "ct", &b), None);
    }

    #[test]
    fn builds_that_differ_are_refused() {
        // The stringified expansion tells the builds apart (finding: a loop
        // over pk[0] only where the expansion is the scored build's).
        let g = "# 1 \"src/a.c\"\nint n = sizeof(\"((void)(0), (void)(0))\") > 20;\n";
        let c = "# 1 \"src/a.c\"\nint n = sizeof(\"pqv_declassify((0), (0))\") > 20;\n";
        let (a, b) = (
            normalise_declassify(&toks(g)),
            normalise_declassify(&toks(c)),
        );
        let d = first_difference("gcc", &a, "ct", &b).expect("refused");
        assert!(d.starts_with("src/a.c:1: the gcc and ct builds"), "{d}");
        // Code only one build has, and a shorter unit.
        let extra = format!("{CT}int z;\n");
        let (a, b) = (
            normalise_declassify(&toks(SCORED)),
            normalise_declassify(&toks(&extra)),
        );
        assert!(first_difference("gcc", &a, "ct", &b).is_some());
        let (a, b) = (
            toks("# 1 \"src/a.c\"\nint a;\n"),
            toks("# 1 \"src/a.c\"\nint b;\n"),
        );
        assert!(first_difference("gcc", &a, "asan", &b)
            .unwrap()
            .contains("`a` in gcc, `b` in asan"));
        // A system header's tokens may differ.
        let (a, b) = (
            toks("# 1 \"/usr/include/x.h\" 1 3\nint a;\n# 1 \"src/a.c\" 2\nint c;\n"),
            toks("# 1 \"/usr/include/x.h\" 1 3\nint b;\n# 1 \"src/a.c\" 2\nint c;\n"),
        );
        assert_eq!(first_difference("gcc", &a, "asan", &b), None);
    }

    #[test]
    fn declassify_uses_are_listed() {
        let files: BTreeSet<PathBuf> = BTreeSet::new();
        let (mut p, mut d) = (Vec::new(), Vec::new());
        scan_source(
            Path::new("a.c"),
            "int f(int x) {\n  PQV_DECLASSIFY(&x, 4);\n  return x; }\n",
            &files,
            &mut p,
            &mut d,
        );
        assert_eq!(d, vec!["a.c:2"]);
    }

    #[test]
    fn preprocessed_words() {
        assert!(pre("int f(void) { return __builtin_expect(1, 1); }").is_empty());
        assert_eq!(pre("void f(void) { __asm__ volatile(\"\"); }").len(), 1);
        assert_eq!(pre("void f(void) { asm(\"nop\"); }").len(), 1);
        assert_eq!(pre("int x = __builtin_ia32_rdtsc();").len(), 1);
        assert_eq!(pre("#pragma GCC optimize(\"O3\")").len(), 1);
        assert_eq!(pre("static __thread int x;").len(), 1);
        assert_eq!(pre("static int pqv_measured(void) { return 0; }").len(), 1);
        assert_eq!(
            pre("#define M(a, b) a##b\nstatic int pqv_measured(void);").len(),
            1,
            "after pasting"
        );
        assert!(pre("static int f(void) __attribute__((always_inline, unused));").is_empty());
        assert!(pre("static int a[4] __attribute__((aligned(32)));").is_empty());
        assert_eq!(
            pre("int f(void) __attribute__((target(\"avx2\")));").len(),
            1
        );
        assert_eq!(
            pre("typedef int v __attribute__((vector_size(32)));").len(),
            1
        );
        assert_eq!(pre("void f(void) __attribute__((constructor));").len(), 1);
        assert_eq!(pre("int x = 0x1asm;").len(), 0, "inside a number");
        assert!(pre("const char *s = \"asm __asm__ #pragma\";").is_empty());
    }

    #[test]
    fn system_header_tokens_do_not_count() {
        let out = "# 1 \"/usr/include/stdint.h\" 1 3 4\n__extension__ typedef long long x;\n# 2 \"src/a.c\" 2\nint y;\n";
        assert!(scan_preprocessed("a.c", out, |f| f.starts_with("src/")).is_empty());
        let out = "# 1 \"src/a.c\"\n__extension__ int y;\n";
        assert_eq!(
            scan_preprocessed("a.c", out, |f| f.starts_with("src/")).len(),
            1
        );
    }

    #[test]
    fn declassify_sites_through_macros() {
        let out = "# 1 \"src/a.c\"\nint x;\n# 7 \"src/b.h\" 1\nvoid g(void) { pqv_declassify(p, 4); }\nint y;\n\
                   # 1 \"/usr/include/x.h\" 1 3\npqv_declassify(q, 1);\n# 3 \"src/a.c\" 2\n\npqv_declassify(r, 2);\n";
        assert_eq!(
            declassify_sites(out, |f| f.starts_with("src/"), "src/"),
            vec!["b.h:7", "a.c:4"]
        );
    }

    #[test]
    fn resolve_stays_inside() {
        assert_eq!(
            resolve(Path::new("a/b"), "../c.h"),
            Some(PathBuf::from("a/c.h"))
        );
        assert_eq!(resolve(Path::new(""), "../c.h"), None);
        assert_eq!(
            resolve(Path::new("a"), "./x/../y.h"),
            Some(PathBuf::from("a/y.h"))
        );
    }
}
