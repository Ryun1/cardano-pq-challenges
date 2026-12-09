//! The Haskell differential: the same applied program run through the
//! official Haskell `uplc` executable (Plutus 1.65.0.0, the evaluator the
//! node runs at protocol 11) and compared with the judge, budget for budget
//! and result for result.
//!
//! The executable exists only for x86_64 Linux, so the differential runs only
//! there, in CI; everywhere else the CLI says plainly that it did not run.
//!
//! The executable is third-party code fed a stranger's program. It is run
//! from a private copy whose sha256 was checked against `uplc.pin`, in a
//! fresh temp directory, with an empty environment (only `LC_ALL`), no
//! shell, its own process group, a wall-clock timeout per case (the whole
//! group is killed on expiry) and a bounded capture of its output. A
//! timeout, a crash or an unexpected exit status is an infra failure of that
//! case, never a disagreement and never an agreement.
//!
//! What the executable prints (read in `plutus-executables` `uplc/Main.hs`
//! and `PlutusCore/Executable/Common.hs` at tag 1.65.0.0, not run): on
//! success the result in the classic textual syntax on stdout, then
//! `CPU budget:    N` and `Memory budget: N` on stdout, exit 0; on an
//! evaluation failure the error on stderr, the budget lines on stdout, exit
//! 1; a program it cannot read fails before evaluating (no budget lines),
//! exit 1.
//!
//! ## When a case agrees
//!
//! "Evaluated" means Haskell printed exactly one `CPU budget:` and one
//! `Memory budget:` line; a run that fails without them (it could not read
//! the program, or its command line) never agrees.
//!
//! | ours \ Haskell | succeeded | failed, evaluated | failed, not evaluated |
//! |---|---|---|---|
//! | succeeded | agree if cpu, mem and result are equal; not compared if our result is not exact | disagree | disagree |
//! | error (not budget) | disagree | agree if cpu and mem are equal | disagree |
//! | out of budget | agree if Haskell evaluated and its cpu or mem is above the cap | agree | disagree |
//!
//! Results compare exactly by value: integers, bools, unit, bytestrings,
//! Data, and digests of results over 4,096 bytes. Any other result (strings,
//! lists, pairs, arrays, BLS points, terms) reaches the judge only as a
//! rendering cut to 200 characters with non-ASCII replaced by `?`; it is
//! compared only when the rendering is shorter than the cut and has no `?`,
//! and is otherwise "not compared" (exit 2). So a challenge whose results
//! are differential-checked returns an integer, bool, unit, bytestring or
//! Data. A timeout, a crash or an unexpected exit status is "not compared"
//! too, and the first timeout ends the run (the rest are not run).

use crate::costs::{Costs, ExUnits};
use crate::eval::{apply, apply_wrapped, evaluate_cases, outcome_json, Evaluation, Outcome};
use crate::program::{with_programs, Checked};
use crate::text::published;
use num_bigint::BigInt;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use uplc::PlutusData;

/// The pin, compiled in.
const PIN_TEXT: &str = include_str!("../../differential/uplc.pin");

/// The wall-clock limit on one case's Haskell run, as the CLI uses it.
pub const CASE_TIMEOUT: Duration = Duration::from_secs(120);

/// The largest executable read for hashing (the pinned one is 9.3 MB).
const MAX_EXE_BYTES: u64 = 64 << 20;
/// The start of each output stream kept for parsing (the rest is counted,
/// and its last `CAPTURE_TAIL` bytes kept for the budget lines).
const CAPTURE_HEAD: usize = 4 << 20;
const CAPTURE_TAIL: usize = 4096;
/// `--raw`: at most this many bytes of stdout + stderr per case.
const RAW_BYTES: usize = 2048;
/// Displayed results and case ids are cut to these many characters.
const SHOWN_RESULT: usize = 200;
const SHOWN_IN_WHY: usize = 100;
const SHOWN_ID: usize = 64;
/// Nesting accepted when reading a Haskell Data result.
const MAX_DATA_NESTING: usize = 300;
/// The length at which the evaluator cuts an `Outcome::Other` rendering
/// (`eval::SHOWN_CHARS`, private there).
const OTHER_CUT: usize = 200;

/// `differential/uplc.pin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub version: String,
    pub asset: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// differential/uplc.pin, compiled in.
pub fn pinned() -> Pin {
    parse_pin(PIN_TEXT).expect("differential/uplc.pin is compiled in and checked by a test")
}

/// `key=value` lines; `version`, `asset`, `url`, `size`, `sha256` required,
/// `source` allowed, nothing else.
fn parse_pin(text: &str) -> Result<Pin, String> {
    let mut fields = std::collections::BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| format!("not key=value: {line}"))?;
        if !["version", "asset", "url", "size", "sha256", "source"].contains(&k) {
            return Err(format!("unknown key {k}"));
        }
        if fields.insert(k, v).is_some() {
            return Err(format!("{k} given twice"));
        }
    }
    let get = |k: &str| {
        fields
            .get(k)
            .map(|v| v.to_string())
            .ok_or_else(|| format!("{k} is missing"))
    };
    let pin = Pin {
        version: get("version")?,
        asset: get("asset")?,
        url: get("url")?,
        size: get("size")?.parse().map_err(|_| "size is not a number")?,
        sha256: get("sha256")?,
    };
    let hex64 = pin.sha256.len() == 64
        && pin
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !hex64 {
        return Err("sha256 is not 64 lowercase hex digits".into());
    }
    let url = format!(
        "https://github.com/IntersectMBO/plutus/releases/download/{}/{}",
        pin.version, pin.asset
    );
    if pin.url != url {
        return Err(format!("url is not {url}"));
    }
    Ok(pin)
}

/// Whether the pinned executable can run here.
pub fn platform_supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

/// The platform `uplc-judge differential` acts on: [`platform_supported`],
/// unless `UPLC_KIT_TEST_PLATFORM` (tests only) names one. `other` takes the
/// "not run" path (exit 3) anywhere; `linux-x86_64` takes the Linux path
/// anywhere, where the executable must still be the pinned one, which runs
/// only on x86_64 Linux. Neither can make a run succeed that would not: "not
/// run" is never success, and off Linux the Linux path ends in a refusal or
/// a failed run. Any other value is ignored.
pub fn platform_supported_for_this_run() -> bool {
    match std::env::var("UPLC_KIT_TEST_PLATFORM").as_deref() {
        Ok("other") => false,
        Ok("linux-x86_64") => true,
        _ => platform_supported(),
    }
}

/// What the CLI prints, with exit 3, where the executable cannot run.
pub fn not_run_report() -> Value {
    json!({
        "ran": false,
        "ok": null,
        "detail": format!(
            "not run: the pinned Haskell uplc {} exists only for x86_64 Linux; the differential runs in CI",
            pinned().version
        ),
    })
}

/// One run of the Haskell executable, parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct HaskellRun {
    pub ok: bool,
    pub cpu: Option<i64>,
    pub mem: Option<i64>,
    pub result: Option<String>,
    pub raw: String,
}

/// Budget lines are found in either stream: trimmed lines starting "CPU
/// budget:" / "Memory budget:" followed by an integer, exactly one of each
/// in the two streams together (else None). result = stdout without its trailing budget lines, from the first
/// trimmed line starting with "(", its lines joined by one space (the
/// printer wraps long terms). ok = the exit status was success.
pub fn parse_haskell_output(exit_ok: bool, stdout: &str, stderr: &str) -> HaskellRun {
    // Exactly one line of each, across both streams; anything else (none,
    // or two: say trace output, or a result that prints such a line) is
    // "not parsed", which never agrees.
    let budget = |prefix: &str| {
        let mut found = stdout
            .lines()
            .chain(stderr.lines())
            .filter(|l| l.trim().starts_with(prefix));
        match (found.next(), found.next()) {
            (Some(line), None) => budget_value(line, prefix),
            _ => None,
        }
    };
    let mut lines: Vec<&str> = stdout.lines().map(str::trim).collect();
    while let Some(l) = lines.last() {
        let is_budget =
            budget_value(l, "CPU budget:").is_some() || budget_value(l, "Memory budget:").is_some();
        if !(l.is_empty() || is_budget) {
            break;
        }
        lines.pop();
    }
    let result = lines.iter().position(|l| l.starts_with('(')).map(|i| {
        lines[i..]
            .iter()
            .filter(|l| !l.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    });
    HaskellRun {
        ok: exit_ok,
        cpu: budget("CPU budget:"),
        mem: budget("Memory budget:"),
        result,
        raw: raw_text(stdout.as_bytes(), stderr.as_bytes()),
    }
}

fn budget_value(line: &str, prefix: &str) -> Option<i64> {
    let rest = line.trim().strip_prefix(prefix)?.trim();
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

/// How one case compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Agree,
    /// The evaluators differ: what, with both budgets and both results.
    Disagree(String),
    /// Both ran, but the result cannot be compared exactly (why).
    NotCompared(String),
}

/// Detail of a result that cannot be compared exactly.
pub const NOT_COMPARABLE: &str = "result is too long or not plain ASCII to compare exactly \
     (results should be an integer, bool, unit, bytestring or Data)";

/// The rules (the module doc has them as a table):
/// - both succeed: cpu and mem printed and equal, and the same result;
///   integers, bools, unit and bytestrings by value ("(con integer N)",
///   "(con bool True|False)", "(con unit ())", "(con bytestring #hex)"),
///   Data by value ("(con data …)"), a digest (a result over 4,096 bytes)
///   against the same digest of their value, and any other result only when
///   our rendering is complete and lossless (else `NotCompared`), token by
///   token;
/// - both fail: Haskell must have evaluated (printed both budget lines);
///   when ours failed with an error other than running out of budget or
///   `node-rejects` (ours then carries the unguarded run's cost,
///   the node stops at the rejected call), the budgets must also be equal;
/// - ours ran out of budget: Haskell evaluated and either failed or
///   succeeded above the cap;
/// - one succeeds, the other fails: disagree.
pub fn verdict(ours: &Evaluation, theirs: &HaskellRun, cap: ExUnits) -> Verdict {
    let both = || {
        let opt = |v: Option<i64>| v.map_or("none".to_string(), |v| v.to_string());
        let their_result = match (&theirs.result, theirs.ok) {
            (_, false) => "failed".to_string(),
            (Some(r), true) => published(r, SHOWN_IN_WHY),
            (None, true) => "none".to_string(),
        };
        format!(
            "ours vs Haskell: cpu {} vs {}, mem {} vs {}, result {} vs {}",
            ours.used.cpu,
            opt(theirs.cpu),
            ours.used.mem,
            opt(theirs.mem),
            published(&ours_display(&ours.outcome), SHOWN_IN_WHY),
            their_result
        )
    };
    let disagree = |what: &str| Verdict::Disagree(format!("{what}; {}", both()));
    let evaluated = theirs.cpu.is_some() && theirs.mem.is_some();
    let same_budget = theirs.cpu == Some(ours.used.cpu) && theirs.mem == Some(ours.used.mem);
    let budget_diff = || {
        let mut what = Vec::new();
        if theirs.cpu != Some(ours.used.cpu) {
            what.push("cpu differs");
        }
        if theirs.mem != Some(ours.used.mem) {
            what.push("mem differs");
        }
        what
    };
    match (&ours.outcome, theirs.ok) {
        (Outcome::Error { .. }, false) if !evaluated => {
            disagree("Haskell failed without evaluating (no budget lines)")
        }
        (
            Outcome::Error {
                budget_exceeded: true,
                ..
            },
            false,
        ) => Verdict::Agree,
        (Outcome::Error { .. }, false) if same_budget => Verdict::Agree,
        // node-rejects: ours carries the whole unguarded run's cost, while the
        // node stops at the call it rejects. Both fail: agreement, cost not
        // compared.
        (Outcome::Error { code, .. }, false) if *code == crate::eval::NODE_REJECTS => {
            Verdict::Agree
        }
        (Outcome::Error { .. }, false) => {
            disagree(&format!("both failed, {}", budget_diff().join(", ")))
        }
        (
            Outcome::Error {
                budget_exceeded: true,
                ..
            },
            true,
        ) => {
            let above =
                theirs.cpu.is_some_and(|c| c > cap.cpu) || theirs.mem.is_some_and(|m| m > cap.mem);
            if !evaluated {
                disagree("ours ran out of budget, Haskell succeeded without both budget lines")
            } else if above {
                Verdict::Agree
            } else {
                disagree("ours ran out of budget, Haskell succeeded within the cap")
            }
        }
        (Outcome::Error { .. }, true) => disagree("ours failed, Haskell succeeded"),
        (_, false) => disagree("ours succeeded, Haskell failed"),
        (o, true) => {
            let mut what = budget_diff();
            match &theirs.result {
                None => what.push("Haskell printed no result"),
                Some(_) if what.is_empty() && !comparable(o) => {
                    return Verdict::NotCompared(NOT_COMPARABLE.into())
                }
                Some(r) if !same_result(o, r) => what.push("results differ"),
                Some(_) => {}
            }
            if what.is_empty() {
                Verdict::Agree
            } else {
                disagree(&what.join(", "))
            }
        }
    }
}

/// [`verdict`], with "not compared" counted as a disagreement: Ok only when
/// the evaluators were compared and agree. Err names the disagreement and
/// shows both budgets and both results (bounded), e.g. "cpu differs; ours vs
/// Haskell: cpu 548004 vs 548005, …".
pub fn compare(ours: &Evaluation, theirs: &HaskellRun, cap: ExUnits) -> Result<(), String> {
    match verdict(ours, theirs, cap) {
        Verdict::Agree => Ok(()),
        Verdict::Disagree(why) | Verdict::NotCompared(why) => Err(why),
    }
}

/// Whether our result can be compared exactly. `Outcome::Other` is a
/// rendering cut to 200 characters with every character outside printable
/// ASCII replaced by `?`: it is exact only when shorter than the cut and
/// free of `?`.
fn comparable(o: &Outcome) -> bool {
    match o {
        Outcome::Other(s) => s.chars().count() < OTHER_CUT && !s.contains('?'),
        _ => true,
    }
}

/// Our outcome in the executable's syntax, for display.
fn ours_display(o: &Outcome) -> String {
    match o {
        Outcome::Int(i) => format!("(con integer {i})"),
        Outcome::Bool(b) => format!("(con bool {})", if *b { "True" } else { "False" }),
        Outcome::Unit => "(con unit ())".into(),
        Outcome::Bytes(b) => format!("(con bytestring #{})", hex::encode(b)),
        Outcome::Data(d) => match canonical(d, 0) {
            Some(d) => format!("(con data {})", d.render()),
            None => "(con data <unreadable>)".into(),
        },
        Outcome::Digest { kind, len, sha256 } => format!(
            "({kind} of {len} bytes, sha256 {}...)",
            &hex::encode(sha256)[..16]
        ),
        Outcome::Other(s) => s.clone(),
        Outcome::Error {
            budget_exceeded: true,
            ..
        } => "error: out of budget".into(),
        Outcome::Error { .. } => "error".into(),
    }
}

/// A Data value as both sides print it: integers and constructor indices as
/// decimal text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum D {
    I(String),
    B(Vec<u8>),
    List(Vec<D>),
    Map(Vec<(D, D)>),
    Constr(String, Vec<D>),
}

impl D {
    fn render(&self) -> String {
        let list = |items: Vec<String>| format!("[{}]", items.join(", "));
        match self {
            D::I(i) => format!("I {i}"),
            D::B(b) => format!("B #{}", hex::encode(b)),
            D::List(items) => format!("List {}", list(items.iter().map(D::render).collect())),
            D::Map(pairs) => format!(
                "Map {}",
                list(
                    pairs
                        .iter()
                        .map(|(k, v)| format!("({}, {})", k.render(), v.render()))
                        .collect()
                )
            ),
            D::Constr(i, fields) => format!(
                "Constr {i} {}",
                list(fields.iter().map(D::render).collect())
            ),
        }
    }
}

/// Our Data, as `D` (None if malformed or nested past the limit).
fn canonical(d: &PlutusData, depth: usize) -> Option<D> {
    if depth > MAX_DATA_NESTING {
        return None;
    }
    let all = |items: &[PlutusData]| {
        items
            .iter()
            .map(|i| canonical(i, depth + 1))
            .collect::<Option<Vec<_>>>()
    };
    Some(match d {
        PlutusData::BigInt(i) => D::I(match i {
            pallas_primitives::BigInt::Int(i) => i128::from(*i).to_string(),
            pallas_primitives::BigInt::BigUInt(b) => {
                BigInt::from_bytes_be(num_bigint::Sign::Plus, b).to_string()
            }
            pallas_primitives::BigInt::BigNInt(b) => {
                (-BigInt::from_bytes_be(num_bigint::Sign::Plus, b) - BigInt::from(1)).to_string()
            }
        }),
        PlutusData::BoundedBytes(b) => D::B(b.to_vec()),
        PlutusData::Array(items) => D::List(all(items)?),
        PlutusData::Map(pairs) => D::Map(
            pairs
                .iter()
                .map(|(k, v)| Some((canonical(k, depth + 1)?, canonical(v, depth + 1)?)))
                .collect::<Option<Vec<_>>>()?,
        ),
        PlutusData::Constr(c) => {
            let index = match c.tag {
                121..=127 => c.tag - 121,
                1280..=1400 => c.tag - 1280 + 7,
                102 => c.any_constructor?,
                _ => return None,
            };
            D::Constr(index.to_string(), all(&c.fields)?)
        }
    })
}

/// The executable's result text, read as a value where it is one.
#[derive(Debug, PartialEq)]
enum Theirs {
    Int(String),
    Bool(bool),
    Unit,
    Bytes(Vec<u8>),
    Data(D),
    Text(Vec<String>),
}

/// Whether our outcome and the executable's printed result are the same value.
fn same_result(ours: &Outcome, theirs: &str) -> bool {
    match (ours, read_theirs(theirs)) {
        (Outcome::Int(a), Theirs::Int(b)) => a.to_string() == b,
        (Outcome::Bool(a), Theirs::Bool(b)) => *a == b,
        (Outcome::Unit, Theirs::Unit) => true,
        (Outcome::Bytes(a), Theirs::Bytes(b)) => *a == b,
        (Outcome::Data(a), Theirs::Data(b)) => canonical(a, 0).is_some_and(|a| a == b),
        (Outcome::Digest { kind, len, sha256 }, t) => {
            let bytes = match (*kind, t) {
                ("bytes", Theirs::Bytes(b)) => b,
                ("int", Theirs::Int(i)) => i.into_bytes(),
                ("data", Theirs::Data(d)) => match cbor(&d) {
                    Some(b) => b,
                    None => return false,
                },
                _ => return false,
            };
            bytes.len() as u64 == *len && Sha256::digest(&bytes)[..] == sha256[..]
        }
        (Outcome::Other(s), _) => same_text(s, theirs),
        _ => false,
    }
}

/// The Haskell side's Data as the judge encodes Data (for a digest): built
/// with the same constructors the evaluator's builtins use. An evaluator
/// result that kept another encoding of the same value (say, an argument's
/// definite-length list) hashes differently: a false disagreement, never a
/// false agreement.
fn cbor(d: &D) -> Option<Vec<u8>> {
    fn plutus(d: &D) -> Option<PlutusData> {
        let all = |items: &[D]| items.iter().map(plutus).collect::<Option<Vec<_>>>();
        Some(match d {
            D::I(i) => crate::data::int(&i.parse().ok()?),
            D::B(b) => crate::data::bytes(b),
            D::List(items) => crate::data::list(all(items)?),
            D::Map(pairs) => crate::data::map(
                pairs
                    .iter()
                    .map(|(k, v)| Some((plutus(k)?, plutus(v)?)))
                    .collect::<Option<Vec<_>>>()?,
            ),
            D::Constr(i, fields) => crate::data::constr(i.parse().ok()?, all(fields)?),
        })
    }
    hex::decode(crate::data::to_cbor_hex(&plutus(d)?)).ok()
}

/// Our (complete, lossless) rendering against theirs, token by token.
fn same_text(ours: &str, theirs: &str) -> bool {
    comparable(&Outcome::Other(ours.to_string())) && tokens(ours) == tokens(theirs)
}

fn read_theirs(text: &str) -> Theirs {
    let t = tokens(text);
    let s: Vec<&str> = t.iter().map(String::as_str).collect();
    let is_int = |n: &str| {
        let digits = n.strip_prefix('-').unwrap_or(n);
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
    };
    match s.as_slice() {
        ["(", "con", "integer", n, ")"] if is_int(n) => Theirs::Int(n.to_string()),
        ["(", "con", "bool", "True", ")"] => Theirs::Bool(true),
        ["(", "con", "bool", "False", ")"] => Theirs::Bool(false),
        ["(", "con", "unit", "(", ")", ")"] => Theirs::Unit,
        ["(", "con", "bytestring", h, ")"] => match h.strip_prefix('#').map(hex::decode) {
            Some(Ok(b)) => Theirs::Bytes(b),
            _ => Theirs::Text(t),
        },
        ["(", "con", "data", inner @ .., ")"] => {
            let mut p = DataParser { t: inner, at: 0 };
            match p.data(0) {
                Some(d) if p.at == inner.len() => Theirs::Data(d),
                _ => Theirs::Text(t),
            }
        }
        _ => Theirs::Text(t),
    }
}

/// `( ) [ ] ,`, string literals whole (escapes kept), and runs of anything
/// else; whitespace separates and is dropped.
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if "()[],".contains(c) {
            out.push(c.to_string());
            chars.next();
        } else if c == '"' {
            let mut lit = String::from(chars.next().unwrap_or('"'));
            let mut escaped = false;
            for c in chars.by_ref() {
                lit.push(c);
                match (escaped, c) {
                    (true, _) => escaped = false,
                    (false, '\\') => escaped = true,
                    (false, '"') => break,
                    _ => {}
                }
            }
            out.push(lit);
        } else {
            let mut atom = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || "()[],\"".contains(c) {
                    break;
                }
                atom.push(c);
                chars.next();
            }
            out.push(atom);
        }
    }
    out
}

/// The textual Data syntax: `I n`, `B #hex`, `List [d, …]`,
/// `Map [(d, d), …]`, `Constr n [d, …]`, any of them in parentheses.
struct DataParser<'a> {
    t: &'a [&'a str],
    at: usize,
}

impl DataParser<'_> {
    fn next(&mut self) -> Option<&str> {
        let t = self.t.get(self.at).copied();
        self.at += 1;
        t
    }
    fn eat(&mut self, want: &str) -> Option<()> {
        (self.next()? == want).then_some(())
    }
    fn peek_is(&self, want: &str) -> bool {
        self.t.get(self.at) == Some(&want)
    }
    fn data(&mut self, depth: usize) -> Option<D> {
        if depth > MAX_DATA_NESTING {
            return None;
        }
        let digits = |n: &str, signed: bool| {
            let d = if signed {
                n.strip_prefix('-').unwrap_or(n)
            } else {
                n
            };
            (!d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then(|| n.to_string())
        };
        match self.next()? {
            "(" => {
                let d = self.data(depth + 1)?;
                self.eat(")")?;
                Some(d)
            }
            "I" => Some(D::I(digits(self.next()?, true)?)),
            "B" => Some(D::B(hex::decode(self.next()?.strip_prefix('#')?).ok()?)),
            "List" => Some(D::List(self.list(depth, |p, d| p.data(d))?)),
            "Constr" => {
                let i = digits(self.next()?, false)?;
                Some(D::Constr(i, self.list(depth, |p, d| p.data(d))?))
            }
            "Map" => Some(D::Map(self.list(depth, |p, d| {
                p.eat("(")?;
                let k = p.data(d)?;
                p.eat(",")?;
                let v = p.data(d)?;
                p.eat(")")?;
                Some((k, v))
            })?)),
            _ => None,
        }
    }
    fn list<T>(
        &mut self,
        depth: usize,
        item: impl Fn(&mut Self, usize) -> Option<T>,
    ) -> Option<Vec<T>> {
        self.eat("[")?;
        let mut out = Vec::new();
        if self.peek_is("]") {
            self.next();
            return Some(out);
        }
        loop {
            out.push(item(self, depth + 1)?);
            match self.next()? {
                "," => continue,
                "]" => return Some(out),
                _ => return None,
            }
        }
    }
}

/// stdout and stderr for `--raw`: at most `RAW_BYTES` in all.
fn raw_text(stdout: &[u8], stderr: &[u8]) -> String {
    let half = RAW_BYTES / 2 - 16;
    let part = |b: &[u8]| {
        let s = String::from_utf8_lossy(b);
        if s.len() <= half {
            return s.into_owned();
        }
        // The start and the end (where the budget lines are).
        let start: String = s.chars().take(half * 3 / 4 / 4).collect();
        let tail: Vec<char> = s.chars().rev().take(half / 4 / 4).collect();
        let end: String = tail.into_iter().rev().collect();
        format!("{start} ... {end}")
    };
    let text = format!("stdout:\n{}\nstderr:\n{}", part(stdout), part(stderr));
    let mut cut: String = text
        .chars()
        .map(|c| match c {
            ' '..='~' | '\n' => c,
            _ => '?',
        })
        .collect();
    cut.truncate(RAW_BYTES);
    cut
}

/// A process's output stream: its start, its end, and how long it was.
#[derive(Default)]
struct Captured {
    head: Vec<u8>,
    tail: Vec<u8>,
    total: u64,
}

impl Captured {
    fn cut(&self) -> bool {
        self.total > self.head.len() as u64
    }
    /// The text to parse: all of it, or, when cut, the whole lines of its end.
    fn text(&self) -> String {
        if !self.cut() {
            return String::from_utf8_lossy(&self.head).into_owned();
        }
        let tail = String::from_utf8_lossy(&self.tail).into_owned();
        tail.split_once('\n')
            .map_or(String::new(), |(_, rest)| rest.to_string())
    }
}

fn capture(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Captured> {
    std::thread::spawn(move || {
        let mut c = Captured::default();
        let mut buf = vec![0u8; 64 << 10];
        loop {
            match r.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    c.total += n as u64;
                    let room = CAPTURE_HEAD - c.head.len();
                    c.head.extend_from_slice(&buf[..n.min(room)]);
                    c.tail.extend_from_slice(&buf[..n]);
                    if c.tail.len() > 2 * CAPTURE_TAIL {
                        c.tail.drain(..c.tail.len() - CAPTURE_TAIL);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if c.tail.len() > CAPTURE_TAIL {
            c.tail.drain(..c.tail.len() - CAPTURE_TAIL);
        }
        c
    })
}

/// A private temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<TempDir, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let path = std::env::temp_dir().join(format!(
            "uplc-differential-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(|e| format!("cannot create a temp directory: {e}"))?;
        Ok(TempDir(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes `bytes` to a new file `name` in `dir` with `mode`.
fn write_new(dir: &Path, name: &str, bytes: &[u8], mode: u32) -> Result<PathBuf, String> {
    use std::io::Write;
    let path = dir.join(name);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&path)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// The executable's bytes, if no larger than `MAX_EXE_BYTES`.
fn read_exe(exe: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(exe)
        .map_err(|e| format!("cannot read the executable {}: {e}", exe.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_EXE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read the executable {}: {e}", exe.display()))?;
    if bytes.len() as u64 > MAX_EXE_BYTES {
        return Err(format!(
            "the executable {} is over {MAX_EXE_BYTES} bytes",
            exe.display()
        ));
    }
    Ok(bytes)
}

/// Whether `pid` has exited, without reaping it (so its process group id
/// cannot be reused before the group is killed).
fn exited(pid: i32) -> std::io::Result<bool> {
    // SAFETY: a zeroed siginfo_t is a valid out-parameter for waitid.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: waitid only writes `info`; WNOWAIT leaves the child waitable.
    let r = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if r == -1 {
        let e = std::io::Error::last_os_error();
        return if e.kind() == std::io::ErrorKind::Interrupted {
            Ok(false)
        } else {
            Err(e)
        };
    }
    // SAFETY: waitid filled `info` (or left it zeroed: no child changed state).
    Ok(unsafe { info.si_pid() } == pid)
}

/// Kills `child`'s whole process group, then reaps it.
fn kill_and_reap(child: &mut Child) -> std::io::Result<std::process::ExitStatus> {
    // SAFETY: kill has no memory effects. The child (its group's leader) is
    // not reaped yet, so the group id is still its own.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    child.wait()
}

/// Spawns `cmd`, retrying while the copied executable is still busy (Linux
/// gives ETXTBSY while another thread's fork holds a write handle).
fn spawn(cmd: &mut Command) -> std::io::Result<Child> {
    let mut tries = 0;
    loop {
        match cmd.spawn() {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) && tries < 50 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
}

/// Runs the executable on one applied program. Err is an infra failure:
/// (whether it was the timeout, what happened).
fn run_haskell(
    exe: &Path,
    dir: &Path,
    file: &str,
    timeout: Duration,
) -> Result<HaskellRun, (bool, String)> {
    let mut cmd = Command::new(exe);
    cmd.args([
        "evaluate",
        "-i",
        file,
        "--if",
        "flat",
        "--counting",
        "--builtin-semantics-variant",
        "E",
    ])
    .env_clear()
    .env("LC_ALL", "C.UTF-8")
    .current_dir(dir)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .process_group(0);
    let mut child =
        spawn(&mut cmd).map_err(|e| (false, format!("cannot start the Haskell uplc: {e}")))?;
    let out = child.stdout.take().map(capture);
    let err = child.stderr.take().map(capture);
    let start = Instant::now();
    let mut pause = Duration::from_millis(1);
    let timed_out = loop {
        match exited(child.id() as i32) {
            Ok(true) => break false,
            Ok(false) => {}
            Err(e) => {
                let _ = kill_and_reap(&mut child);
                return Err((false, format!("cannot wait for the Haskell uplc: {e}")));
            }
        }
        if start.elapsed() >= timeout {
            break true;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    // Kills anything the run left in its group, so the pipes close.
    let status = kill_and_reap(&mut child);
    let join = |h: Option<std::thread::JoinHandle<Captured>>| {
        h.and_then(|h| h.join().ok()).unwrap_or_default()
    };
    let (out, err) = (join(out), join(err));
    if timed_out {
        return Err((
            true,
            format!(
                "the Haskell uplc ran past the {}-second timeout and was killed",
                timeout.as_secs_f64()
            ),
        ));
    }
    let status = status.map_err(|e| (false, format!("cannot wait for the Haskell uplc: {e}")))?;
    let ok = match (status.code(), status.signal()) {
        (Some(0), _) => true,
        (Some(1), _) => false,
        (Some(c), _) => {
            return Err((
                false,
                format!("the Haskell uplc exited with status {c} (0 is a result, 1 a failure)"),
            ))
        }
        (None, s) => {
            return Err((
                false,
                format!("the Haskell uplc was killed by signal {}", s.unwrap_or(0)),
            ))
        }
    };
    let mut run = parse_haskell_output(ok, &out.text(), &err.text());
    if out.cut() {
        run.result = None;
    }
    let head = |c: &Captured| c.head[..c.head.len().min(RAW_BYTES)].to_vec();
    run.raw = raw_text(&head(&out), &head(&err));
    Ok(run)
}

/// Ours as JSON: the outcome (every text cut to 200 printable characters)
/// with cpu and mem.
fn ours_json(e: &Evaluation) -> Value {
    let mut o = outcome_json(&e.outcome);
    if let Some(map) = o.as_object_mut() {
        for v in map.values_mut() {
            if let Some(s) = v.as_str() {
                *v = json!(published(s, SHOWN_RESULT));
            }
        }
        map.insert("cpu".into(), json!(e.used.cpu));
        map.insert("mem".into(), json!(e.used.mem));
    }
    o
}

/// Refuses (Err) an executable whose sha256 differs from pin.sha256, and an
/// empty case list. Evaluates every case with the judge, writes each applied
/// program as flat to a private temp directory, runs a private copy of the
/// checked executable on it — `evaluate -i <file> --if flat --counting
/// --builtin-semantics-variant E` — killed after `timeout`, and compares.
///
/// The report: `{"ran": true, "ok", "uplc": {"version", "sha256"}, "cases":
/// [{"id", "ours", "haskell": {"ok", "cpu", "mem", "result", "raw"},
/// "agree": true | false | null, "why"?}], "detail"}`. `agree` is null when
/// the case could not be compared (an infra failure, named in `why`).
pub fn run(
    p: &Checked,
    wrapper: Option<&Checked>,
    cases: &[(String, Vec<PlutusData>)],
    exe: &Path,
    pin: &Pin,
    costs: &Costs,
    timeout: Duration,
) -> Result<Value, String> {
    if cases.is_empty() {
        return Err("no cases: the differential compares at least one case".into());
    }
    let bytes = read_exe(exe)?;
    let sha = hex::encode(Sha256::digest(&bytes));
    if sha != pin.sha256 {
        return Err(format!(
            "the executable's sha256 is {sha}, the pin says {} (Haskell uplc {})",
            pin.sha256, pin.version
        ));
    }
    let dir = TempDir::new()?;
    let exe = write_new(&dir.0, "uplc", &bytes, 0o700)?;
    drop(bytes);

    let cap = costs.eval_cap();
    let args: Vec<Vec<PlutusData>> = cases.iter().map(|(_, a)| a.clone()).collect();
    let fault = |what: &str, f: crate::program::Fault| {
        // A fault's text may quote the submission: stderr only.
        eprintln!("judge fault while {what}: {f:?}");
        format!("a failure of the judge while {what}, not of the submission (details on stderr)")
    };
    let ours = evaluate_cases(p, wrapper, &args, costs, cap).map_err(|f| fault("evaluating", f))?;
    let mut checked = vec![p];
    checked.extend(wrapper);
    let wrapped = wrapper.is_some();
    let flats: Vec<Option<Vec<u8>>> = with_programs(&checked, move |ps| {
        args.iter()
            .map(|a| {
                let applied = if wrapped {
                    apply_wrapped(&ps[1], &ps[0], a)
                } else {
                    apply(&ps[0], a)
                };
                applied.to_flat().ok()
            })
            .collect()
    })
    .map_err(|f| fault("encoding the applied programs", f))?;

    let mut out = Vec::with_capacity(cases.len());
    let (mut agreed, mut first_problem) = (0usize, None::<String>);
    // After one timeout the rest are not run: a looping program would
    // otherwise cost the whole timeout on every case.
    let mut timed_out = false;
    for (i, ((id, _), ours)) in cases.iter().zip(&ours).enumerate() {
        let id = published(id, SHOWN_ID);
        let file = format!("case-{i}.flat");
        let theirs = match &flats[i] {
            _ if timed_out => Err("not run: an earlier case timed out".to_string()),
            None => Err("the judge could not encode the applied program as flat".to_string()),
            Some(flat) => write_new(&dir.0, &file, flat, 0o600).and_then(|_| {
                run_haskell(&exe, &dir.0, &file, timeout).map_err(|(timeout, why)| {
                    timed_out |= timeout;
                    why
                })
            }),
        };
        let mut case = json!({"id": id, "ours": ours_json(ours)});
        let why = match &theirs {
            Err(infra) => {
                case["haskell"] = Value::Null;
                case["agree"] = Value::Null;
                Some(format!("not compared (infra): {infra}"))
            }
            Ok(h) => {
                case["haskell"] = json!({
                    "ok": h.ok,
                    "cpu": h.cpu,
                    "mem": h.mem,
                    "result": h.result.as_deref().map(|r| published(r, SHOWN_RESULT)),
                    "raw": h.raw,
                });
                match verdict(ours, h, cap) {
                    Verdict::Agree => {
                        case["agree"] = json!(true);
                        None
                    }
                    Verdict::Disagree(why) => {
                        case["agree"] = json!(false);
                        Some(why)
                    }
                    Verdict::NotCompared(why) => {
                        case["agree"] = Value::Null;
                        Some(format!("not compared: {why}"))
                    }
                }
            }
        };
        match why {
            None => agreed += 1,
            Some(why) => {
                if first_problem.is_none() {
                    first_problem = Some(format!("case {id}: {why}"));
                }
                case["why"] = json!(why);
            }
        }
        out.push(case);
    }
    let ok = agreed == cases.len();
    Ok(json!({
        "ran": true,
        "ok": ok,
        "uplc": {"version": pin.version, "sha256": sha},
        "cases": out,
        "detail": first_problem.unwrap_or_else(|| format!("{agreed} cases agree")),
    }))
}

/// The CLI's exit code for a report from [`run`]: 0 every case agrees; 1 a
/// case disagrees; 2 no case disagrees but one could not be compared.
pub fn exit_code(report: &Value) -> u8 {
    let cases = report["cases"].as_array();
    let any = |v: Value| cases.is_some_and(|c| c.iter().any(|c| c["agree"] == v));
    if report["ok"] == json!(true) && cases.is_some_and(|c| !c.is_empty()) {
        0
    } else if any(json!(false)) {
        1
    } else {
        2
    }
}

/// Removes every case's `haskell.raw` (kept only with `--raw`).
pub fn strip_raw(report: &mut Value) {
    if let Some(cases) = report["cases"].as_array_mut() {
        for c in cases {
            if let Some(h) = c["haskell"].as_object_mut() {
                h.remove("raw");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use crate::eval::evaluate;
    use crate::program::read_program;

    const BASE: &str = "01010022337006eb4008cdc01bad00148001";

    #[test]
    fn the_pin_is_the_one_in_the_plan() {
        let p = pinned();
        assert_eq!(p.version, "1.65.0.0");
        assert_eq!(p.asset, "uplc-x86_64-linux-ghc96");
        assert_eq!(p.size, 9_299_444);
        assert_eq!(
            p.sha256,
            "8a994a18a0b270ff03d01fa1c55421eba798174cd7cdc9d76089e97949f66633"
        );
        assert!(parse_pin(&PIN_TEXT.replace("size=", "sise=")).is_err());
        assert!(parse_pin(&PIN_TEXT.replace("1.65.0.0/", "1.70.0.0/")).is_err());
        assert!(parse_pin(&format!("{PIN_TEXT}size=1\n")).is_err());
        assert!(parse_pin(&PIN_TEXT.replace("=8a99", "=8A99")).is_err());
    }

    #[test]
    fn haskell_counting_output_is_parsed() {
        let h = parse_haskell_output(
            true,
            "(con integer 5)\n",
            "CPU budget:    548004\nMemory budget: 2068\n",
        );
        assert_eq!(
            (h.ok, h.cpu, h.mem, h.result.as_deref()),
            (true, Some(548_004), Some(2_068), Some("(con integer 5)"))
        );
        let h = parse_haskell_output(
            false,
            "",
            "An error has occurred:\nCould not convert\nCPU budget: 20844\nMemory budget: 132\n",
        );
        assert!(!h.ok);
        // As Common.hs@1.65.0.0 prints it: everything on stdout, budgets last.
        let h = parse_haskell_output(
            true,
            "(con integer 5)\nCPU budget:    548004\nMemory budget: 2068\n",
            "",
        );
        assert_eq!(
            (h.cpu, h.mem, h.result.as_deref()),
            (Some(548_004), Some(2_068), Some("(con integer 5)"))
        );
        // A wrapped result is joined.
        let h = parse_haskell_output(
            true,
            "(con (list integer)\n  [1, 2]\n)\nCPU budget:    7\nMemory budget: 8\n",
            "",
        );
        assert_eq!((h.cpu, h.mem), (Some(7), Some(8)));
        assert_eq!(h.result.as_deref(), Some("(con (list integer) [1, 2] )"));
        // Two budget lines of a kind, in one stream or across both, are not parsed.
        let h = parse_haskell_output(
            true,
            "(con integer 5)\nCPU budget: 1\nCPU budget:    7\nMemory budget: 8\n",
            "",
        );
        assert_eq!((h.cpu, h.mem), (None, Some(8)));
        let two = "CPU budget: 7\nMemory budget: 8\n";
        let h = parse_haskell_output(true, &format!("(con integer 5)\n{two}"), two);
        assert_eq!((h.cpu, h.mem), (None, None));
        // No budget, or a malformed one, is None.
        let h = parse_haskell_output(false, "", "uplc: flat decoding failed\n");
        assert_eq!((h.cpu, h.mem, h.result), (None, None, None));
        let h = parse_haskell_output(true, "CPU budget: 12x\nMemory budget: -1\n", "");
        assert_eq!((h.cpu, h.mem), (None, None));
    }

    #[test] // Review Focus 4
    fn compare_requires_identical_budgets_and_results() {
        let cap = ExUnits {
            cpu: 100_000_000_000,
            mem: 165_000_000,
        };
        let ours = Evaluation {
            outcome: Outcome::Int(5.into()),
            used: ExUnits {
                cpu: 548_004,
                mem: 2_068,
            },
        };
        let theirs = |ok, cpu, mem, r: &str| HaskellRun {
            ok,
            cpu: Some(cpu),
            mem: Some(mem),
            result: Some(r.into()),
            raw: String::new(),
        };
        assert!(compare(&ours, &theirs(true, 548_004, 2_068, "(con integer 5)"), cap).is_ok());
        assert!(
            compare(&ours, &theirs(true, 548_005, 2_068, "(con integer 5)"), cap)
                .unwrap_err()
                .contains("cpu 548004 vs 548005")
        );
        assert!(
            compare(&ours, &theirs(true, 548_004, 2_069, "(con integer 5)"), cap)
                .unwrap_err()
                .contains("mem")
        );
        assert!(compare(&ours, &theirs(true, 548_004, 2_068, "(con integer 6)"), cap).is_err());
        assert!(compare(&ours, &theirs(false, 1, 1, ""), cap).is_err());
        let failed = Evaluation {
            outcome: Outcome::Error {
                code: "error-term",
                message: "x".into(),
                budget_exceeded: false,
            },
            used: ExUnits { cpu: 1, mem: 1 },
        };
        // Both failed: agree only when Haskell evaluated, with equal budgets
        // (Fix round 1; the brief's test had 9/9 against our 1/1 here).
        assert!(compare(&failed, &theirs(false, 1, 1, ""), cap).is_ok());
        assert!(compare(&failed, &theirs(false, 9, 9, ""), cap)
            .unwrap_err()
            .contains("both failed, cpu differs, mem differs"));
        let not_evaluated = HaskellRun {
            ok: false,
            cpu: None,
            mem: None,
            result: None,
            raw: String::new(),
        };
        assert!(compare(&failed, &not_evaluated, cap)
            .unwrap_err()
            .contains("Haskell failed without evaluating (no budget lines)"));
        let half = HaskellRun {
            cpu: Some(1),
            ..not_evaluated.clone()
        };
        assert!(compare(&failed, &half, cap).is_err());
        assert!(compare(&failed, &theirs(true, 9, 9, "(con integer 1)"), cap).is_err());
        let over = Evaluation {
            outcome: Outcome::Error {
                code: "out-of-budget",
                message: "budget".into(),
                budget_exceeded: true,
            },
            used: cap,
        };
        assert!(compare(&over, &theirs(true, cap.cpu + 1, 5, "(con integer 1)"), cap).is_ok());
        // Out of budget on ours, failed on theirs: budgets differ by
        // construction (theirs has no cap), but Haskell must have evaluated.
        assert!(compare(&over, &theirs(false, 9, 9, ""), cap).is_ok());
        assert!(compare(&over, &not_evaluated, cap)
            .unwrap_err()
            .contains("without evaluating"));
        // Over budget on our side but within the cap on theirs is a disagreement.
        assert!(compare(&over, &theirs(true, cap.cpu, 5, "(con integer 1)"), cap).is_err());
        // Over budget on ours, a success on theirs above the cap: Haskell
        // must have evaluated (both budget lines), as everywhere else.
        for missing in ["cpu", "mem"] {
            let mut half = theirs(true, cap.cpu + 1, cap.mem + 1, "(con integer 1)");
            match missing {
                "cpu" => half.cpu = None,
                _ => half.mem = None,
            }
            assert!(
                compare(&over, &half, cap).is_err(),
                "{missing} missing: {half:?}"
            );
        }
        // node-rejects: ours has the unguarded run's cost, the
        // node stops at the rejected call. Against a Haskell failure that
        // evaluated: agreement, whatever the budgets; never against a value,
        // nor against a failure without budget lines.
        let rejected = Evaluation {
            outcome: Outcome::Error {
                code: crate::eval::NODE_REJECTS,
                message: "node-rejects".into(),
                budget_exceeded: false,
            },
            used: ExUnits {
                cpu: 132_568,
                mem: 804,
            },
        };
        assert!(compare(&rejected, &theirs(false, 100, 100, ""), cap).is_ok());
        assert!(compare(&rejected, &theirs(false, 132_568, 804, ""), cap).is_ok());
        assert!(compare(
            &rejected,
            &theirs(true, 132_568, 804, "(con bytestring #)"),
            cap
        )
        .is_err());
        assert!(compare(&rejected, &not_evaluated, cap).is_err());
        // Missing budgets never agree.
        let mut none = theirs(true, 548_004, 2_068, "(con integer 5)");
        none.cpu = None;
        assert!(compare(&ours, &none, cap).is_err());
        let mut none = theirs(true, 548_004, 2_068, "(con integer 5)");
        none.result = None;
        assert!(compare(&ours, &none, cap).is_err());
    }

    #[test]
    fn results_are_compared_by_value_not_by_layout() {
        let used = ExUnits { cpu: 1, mem: 1 };
        let cap = used;
        let same = |o: Outcome, r: &str| {
            let h = HaskellRun {
                ok: true,
                cpu: Some(1),
                mem: Some(1),
                result: Some(r.into()),
                raw: String::new(),
            };
            compare(&Evaluation { outcome: o, used }, &h, cap).is_ok()
        };
        assert!(same(Outcome::Int((-7).into()), "(con integer -7)"));
        assert!(same(Outcome::Int(5.into()), "( con  integer 5 )"));
        assert!(!same(Outcome::Int(5.into()), "(con integer 05)"));
        assert!(!same(Outcome::Int(5.into()), "(con data (I 5))"));
        assert!(same(Outcome::Bool(true), "(con bool True)"));
        assert!(!same(Outcome::Bool(true), "(con bool False)"));
        assert!(same(Outcome::Unit, "(con unit ())"));
        assert!(same(
            Outcome::Bytes(vec![0, 0xab]),
            "(con bytestring #00AB)"
        ));
        assert!(!same(Outcome::Bytes(vec![0]), "(con bytestring #0000)"));
        let d = data::constr(
            0,
            vec![
                data::int(&(-3).into()),
                data::bytes(&[1]),
                data::list(vec![]),
                data::map(vec![(data::int(&1.into()), data::constr(130, vec![]))]),
                data::int(&"123456789012345678901234567890".parse().unwrap()),
            ],
        );
        let text = "(con data (Constr 0 [I -3, B #01, List [], Map [(I 1, Constr 130 [])], I 123456789012345678901234567890]))";
        assert!(same(Outcome::Data(d.clone()), text));
        assert!(same(
            Outcome::Data(d.clone()),
            &text
                .replace(", ", ",")
                .replace("(con data (", "(con data ")
                .replace("]))", "])")
        ));
        assert!(!same(
            Outcome::Data(d.clone()),
            &text.replace("I -3", "I 3")
        ));
        assert!(!same(
            Outcome::Data(d),
            &text.replace("Constr 130", "Constr 131")
        ));
        assert!(same(
            Outcome::Other("(con (list integer) [2, 3])".into()),
            "(con (list integer) [2,3])"
        ));
        assert!(!same(
            Outcome::Other("(con (list integer) [2, 3])".into()),
            "(con (list integer) [2,3,4])"
        ));
        assert!(!same(
            Outcome::Other(r#"(con string "a b")"#.into()),
            r#"(con string "ab")"#
        ));
        // A digest (a result over 4,096 bytes) against the same digest of theirs.
        let big = vec![7u8; 5000];
        let digest = |kind, b: &[u8]| Outcome::Digest {
            kind,
            len: b.len() as u64,
            sha256: Sha256::digest(b).into(),
        };
        let text = format!("(con bytestring #{})", hex::encode(&big));
        assert!(same(digest("bytes", &big), &text));
        assert!(!same(digest("bytes", &big[1..]), &text));
        assert!(!same(digest("int", &big), &text));
        let n = format!("-{}", "9".repeat(10_000));
        assert!(same(
            digest("int", n.as_bytes()),
            &format!("(con integer {n})")
        ));
        assert!(!same(
            digest("int", n.as_bytes()),
            &format!("(con integer {})", &n[1..])
        ));
        let d = data::list(vec![data::bytes(&big)]);
        let cbor = hex::decode(data::to_cbor_hex(&d)).unwrap();
        let text = format!("(con data (List [B #{}]))", hex::encode(&big));
        assert!(same(digest("data", &cbor), &text));
        assert!(!same(
            digest("data", &cbor),
            &text.replace("List", "Constr 0")
        ));
        // A cut or lossy rendering is not compared: never agree, never disagree.
        let not_compared = |o: Outcome, r: &str| {
            let h = HaskellRun {
                ok: true,
                cpu: Some(1),
                mem: Some(1),
                result: Some(r.into()),
                raw: String::new(),
            };
            verdict(&Evaluation { outcome: o, used }, &h, cap)
                == Verdict::NotCompared(NOT_COMPARABLE.into())
        };
        let long = format!("(con string \"{}\")", "a".repeat(500));
        let cut = format!("(con string \"{}...", "a".repeat(185));
        assert!(not_compared(Outcome::Other(cut.clone()), &long));
        assert!(not_compared(Outcome::Other(cut), "(con string \"aaa\")"));
        // Ours had a non-ASCII character (now `?`); theirs a literal `?`.
        assert!(not_compared(
            Outcome::Other("(con string \"?\")".into()),
            "(con string \"?\")"
        ));
        assert!(!same(
            Outcome::Other("(con string \"?\")".into()),
            "(con string \"?\")"
        ));
        // A budget difference is still a disagreement, whatever the result.
        let h = HaskellRun {
            ok: true,
            cpu: Some(2),
            mem: Some(1),
            result: Some(long.clone()),
            raw: String::new(),
        };
        let o = Outcome::Other(format!("(con string \"{}...", "a".repeat(185)));
        assert!(matches!(
            verdict(&Evaluation { outcome: o, used }, &h, cap),
            Verdict::Disagree(_)
        ));
        // A complete rendering of exactly 199 characters is compared.
        let s199 = format!("(con string \"{}\")", "b".repeat(199 - 15));
        assert_eq!(s199.len(), 199);
        assert!(same(Outcome::Other(s199.clone()), &s199));
    }

    #[test]
    fn disagreements_are_bounded_and_printable() {
        let used = ExUnits { cpu: 1, mem: 1 };
        let ours = Evaluation {
            outcome: Outcome::Other(format!("(con string \"{}\")", "\u{202e}x".repeat(300))),
            used,
        };
        let theirs = HaskellRun {
            ok: true,
            cpu: Some(2),
            mem: Some(1),
            result: Some(format!("(con string \"{}\")", "\nz\u{7}".repeat(100_000))),
            raw: String::new(),
        };
        let why = compare(&ours, &theirs, used).unwrap_err();
        assert!(why.len() < 400, "{}", why.len());
        assert!(why.chars().all(|c| (' '..='~').contains(&c)), "{why}");
        let raw = raw_text("a\u{1b}".repeat(10_000).as_bytes(), b"err\n");
        assert!(raw.len() <= RAW_BYTES && raw.ends_with("err\n"), "{raw}");
        assert!(raw.chars().all(|c| (' '..='~').contains(&c) || c == '\n'));
    }

    /// Every test here that runs a fake executable holds this lock for its whole run. On Linux,
    /// `execve` of a file that some process still has open for writing fails
    /// with ETXTBSY ("Text file busy"). A test writes its stand-in executables
    /// and then runs them; if another test thread forks (any `Command::spawn`)
    /// while the file is open for writing, the child holds a copy of that
    /// descriptor until its own exec, and an exec of the stand-in in that window
    /// fails. Writing to a temp name and renaming does not help: the inherited
    /// descriptor is on the same inode. Holding one lock from before the first
    /// write until every spawned process has exited means no fork in this
    /// binary can overlap a write. (macOS has no ETXTBSY for scripts, so this
    /// showed only on Linux CI.)
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A `#!/bin/sh` executable with `body`, in its own directory; (path, sha256).
    fn fake_uplc(body: &str) -> (PathBuf, String) {
        let dir = TempDir::new().unwrap();
        let path = dir.0.join("uplc");
        let text = format!("#!/bin/sh\n{body}\n");
        std::fs::write(&path, &text).unwrap();
        std::mem::forget(dir); // kept for the test's lifetime
        (path, hex::encode(Sha256::digest(text.as_bytes())))
    }

    fn base_cases() -> (Checked, Costs, Vec<(String, Vec<PlutusData>)>) {
        let c = mainnet().unwrap();
        let p = read_program(BASE.as_bytes(), &c).unwrap();
        let cases = vec![(
            "a".to_string(),
            vec![data::int(&2.into()), data::int(&3.into())],
        )];
        (p, c, cases)
    }

    const TEN: Duration = Duration::from_secs(10);

    #[test]
    fn the_executable_must_match_the_pin_and_its_output_is_compared() {
        let _serial = serial();
        let (exe, sha) = fake_uplc(
            "echo '(con integer 5)'; echo 'CPU budget: 548004' >&2; echo 'Memory budget: 2068' >&2",
        );
        let (p, c, cases) = base_cases();
        let pin = Pin {
            sha256: sha.clone(),
            ..pinned()
        };
        let r = run(&p, None, &cases, &exe, &pin, &c, TEN).unwrap();
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["detail"], "1 cases agree");
        assert_eq!(exit_code(&r), 0);
        assert!(run(&p, None, &cases, &exe, &pinned(), &c, TEN)
            .unwrap_err()
            .contains("sha256"));
        let (exe2, sha2) = fake_uplc(
            "echo '(con integer 5)'; echo 'CPU budget: 548005' >&2; echo 'Memory budget: 2068' >&2",
        );
        let pin2 = Pin {
            sha256: sha2,
            ..pinned()
        };
        let r = run(&p, None, &cases, &exe2, &pin2, &c, TEN).unwrap();
        assert_eq!(r["ok"], false);
        assert_eq!(r["cases"][0]["agree"], false);
        assert!(r["detail"]
            .as_str()
            .unwrap()
            .contains("case a: cpu differs; ours vs Haskell: cpu 548004 vs 548005"));
        assert_eq!(exit_code(&r), 1);
        assert!(run(&p, None, &[], &exe, &pin, &c, TEN).is_err());
    }

    #[test]
    fn the_executable_runs_bare_on_the_applied_program() {
        let _serial = serial();
        // It gets exactly these arguments, an empty environment but LC_ALL,
        // a private directory holding only its copy and the case file; and
        // the file is the applied program: evaluated with no arguments it
        // costs what BASE costs on (2, 3).
        let (exe, sha) = fake_uplc(
            r#"[ "$*" = "evaluate -i case-0.flat --if flat --counting --builtin-semantics-variant E" ] || { echo "args: $*" >&2; exit 1; }
[ -z "$(env | grep -v -e '^LC_ALL=C.UTF-8$' -e '^PWD=' -e '^SHLVL=' -e '^_=' -e '^OLDPWD=')" ] || { env >&2; exit 1; }
[ "$(echo * .[!.]*)" = "case-0.flat uplc .[!.]*" ] || { echo * .[!.]* >&2; exit 1; }
od -An -v -tx1 case-0.flat | tr -d ' \n'"#,
        );
        let (p, c, cases) = base_cases();
        let pin = Pin {
            sha256: sha,
            ..pinned()
        };
        let mut r = run(&p, None, &cases, &exe, &pin, &c, TEN).unwrap();
        let h = &r["cases"][0]["haskell"];
        assert_eq!(h["ok"], true, "{r}");
        let raw = h["raw"].as_str().unwrap();
        let hex = raw
            .strip_prefix("stdout:\n")
            .and_then(|s| s.split('\n').next())
            .unwrap();
        let applied = read_program(hex.as_bytes(), &c).unwrap();
        let e = evaluate(&applied, &[], &c, c.eval_cap()).unwrap();
        assert_eq!(e.outcome, Outcome::Int(5.into()));
        assert_eq!((e.used.cpu, e.used.mem), (548_004, 2_068));
        strip_raw(&mut r);
        assert!(r["cases"][0]["haskell"].get("raw").is_none());
        assert!(r["cases"][0]["haskell"].get("ok").is_some());
    }

    #[test]
    fn hangs_crashes_and_floods_are_infra_failures_not_verdicts() {
        let _serial = serial();
        let (p, c, cases) = base_cases();
        let run_fake = |body: &str, timeout| {
            let (exe, sha) = fake_uplc(body);
            let pin = Pin {
                sha256: sha,
                ..pinned()
            };
            run(&p, None, &cases, &exe, &pin, &c, timeout).unwrap()
        };
        // A hang, with a child holding the pipes: killed with its group,
        // promptly (shell builtins only: no external `sleep`).
        let (tx, rx) = std::sync::mpsc::channel();
        let (exe, sha) = fake_uplc("( while :; do :; done ) & while :; do :; done");
        // Two cases: the first timeout ends the run, the second is not run.
        let mut two = cases.clone();
        two.push(("b".to_string(), cases[0].1.clone()));
        let (p2, c2, cases2) = (p.clone(), c.clone(), two);
        let running = std::thread::spawn(move || {
            let pin = Pin {
                sha256: sha,
                ..pinned()
            };
            let _ = tx.send(run(
                &p2,
                None,
                &cases2,
                &exe,
                &pin,
                &c2,
                Duration::from_millis(500),
            ));
        });
        let r = match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(r) => r.unwrap(),
            // The run's thread may still spawn its stand-in: a panic here
            // would release the serial lock while it can, so another test
            // could write an executable as it forks. End the binary instead.
            Err(_) => {
                eprintln!("a hung run was not killed at its timeout");
                std::process::abort();
            }
        };
        // Its last act was sending: once joined, nothing of it can exec.
        running.join().unwrap();
        assert_eq!(r["cases"][0]["agree"], Value::Null, "{r}");
        assert!(r["detail"].as_str().unwrap().contains("timeout"), "{r}");
        assert_eq!(r["cases"][1]["agree"], Value::Null, "{r}");
        assert!(r["cases"][1]["why"]
            .as_str()
            .unwrap()
            .contains("not run: an earlier case timed out"));
        assert_eq!(exit_code(&r), 2);
        // A crash.
        let r = run_fake("kill -9 $$", TEN);
        assert!(r["detail"].as_str().unwrap().contains("signal 9"), "{r}");
        assert_eq!(exit_code(&r), 2);
        // An unexpected exit status.
        let r = run_fake("exit 251", TEN);
        assert!(r["detail"].as_str().unwrap().contains("status 251"), "{r}");
        // Refusing to read the program is a failure: ours succeeded, so a disagreement.
        let r = run_fake("echo 'uplc: flat decoding failed' >&2; exit 1", TEN);
        assert_eq!(r["cases"][0]["agree"], false, "{r}");
        assert!(r["detail"].as_str().unwrap().contains("Haskell failed"));
        // A flood: read bounded, the budget lines at the end still found,
        // the result not trusted.
        let start = Instant::now();
        let r = run_fake(
            "yes '(con integer 5)' | head -c 30000000; echo; echo 'CPU budget: 548004'; echo 'Memory budget: 2068'",
            Duration::from_secs(60),
        );
        assert!(start.elapsed() < Duration::from_secs(60));
        let h = &r["cases"][0]["haskell"];
        assert_eq!(
            (h["cpu"].as_i64(), h["mem"].as_i64()),
            (Some(548_004), Some(2_068))
        );
        assert_eq!(h["result"], Value::Null);
        assert_eq!(r["cases"][0]["agree"], false);
        assert!(serde_json::to_string(&r).unwrap().len() < 8_000);
    }

    #[test]
    fn the_probes_cost_what_uplc_1_1_24_measured_at_protocol_11() {
        // The budgets a separate evaluator on uplc 1.1.24 measured before the
        // kit was written (its results.tsv, rows "1.1.24 with_protocol(11)"),
        // so the differential's own runs are checked against an independent
        // count, except p05 and p11,
        // which Fix round 1 changed so their results compare in full (string
        // and list results render with a `?` and are never compared): p05
        // appends two 40-character strings and encodes the result to a
        // bytestring; p11 takes headList of the dropList result, an integer.
        // Their budgets were measured with this judge, not by that evaluator.
        let expected = [
            ("p01_divideInteger_small_by_big", 604_529, 601),
            ("p03_quotientInteger_small_by_big", 165_948, 601),
            ("p05_appendString_ascii", 2_171_660, 868),
            ("p09_case_on_bool", 48_100, 400),
            ("p10_expModInteger", 1_004_094, 801),
            ("p11_dropList", 345_918, 1_036),
        ];
        let c = mainnet().unwrap();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../differential/probes");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        let want: Vec<String> = expected.iter().map(|e| format!("{}.uplc", e.0)).collect();
        assert_eq!(names, want);
        for (name, cpu, mem) in expected {
            let text = std::fs::read_to_string(format!("{dir}/{name}.uplc")).unwrap();
            let flat = uplc::parser::program(&text)
                .unwrap()
                .to_debruijn()
                .unwrap()
                .to_flat()
                .unwrap();
            let p = read_program(hex::encode(flat).as_bytes(), &c).unwrap();
            let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
            assert!(!matches!(e.outcome, Outcome::Error { .. }), "{name}");
            assert!(comparable(&e.outcome), "{name}: {:?}", e.outcome);
            assert_eq!((e.used.cpu, e.used.mem), (cpu, mem), "{name}");
        }
    }

    #[test]
    fn the_toy_files_are_the_plan_table() {
        // A maker replaces programs/ and toy-cases.json (README item 7): each
        // is checked only while it is still the toy's (the toy's six program
        // names; case ids a to e), so the kit's tests stay green after.
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../differential");
        let toy = [
            ("base", "01010022337006eb4008cdc01bad00148001"),
            ("fast", "01010022337006eb4008dd680081"),
            ("off-by-one", "01010022337006eb4008cdc01bad00148009"),
            ("partial", "01010022375a0041"),
            ("constant", "01010022480001"),
            ("lut", "01010022337006eb4008cdc29bad0014820225e9"),
        ];
        let mut names: Vec<String> = std::fs::read_dir(format!("{dir}/programs"))
            .map(|d| {
                d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        let mut toy_names: Vec<String> = toy.iter().map(|t| format!("{}.flat.hex", t.0)).collect();
        toy_names.sort();
        if names == toy_names {
            for (name, hex) in toy {
                let text =
                    std::fs::read_to_string(format!("{dir}/programs/{name}.flat.hex")).unwrap();
                assert_eq!(text, format!("{hex}\n"));
            }
        }
        let Ok(text) = std::fs::read_to_string(format!("{dir}/toy-cases.json")) else {
            return;
        };
        let cases: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let ids: Vec<&str> = cases["cases"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c["id"].as_str()).collect())
            .unwrap_or_default();
        if ids == ["a", "b", "c", "d", "e"] {
            assert_eq!(
                cases["cases"][4]["args"],
                json!([{"bytes": "00"}, {"int": "1"}])
            );
        }
    }
}
