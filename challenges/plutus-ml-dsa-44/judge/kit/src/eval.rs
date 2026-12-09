//! Evaluating a checked program on Data arguments under the pinned mainnet
//! cost model, with every outcome turned into data.
//!
//! A decoded program may nest some 32,000 terms deep, and decoding, applying,
//! converting, evaluating, rendering and dropping it all recurse once per
//! level; a decoded program is also not `Send`. So a decoded program never
//! exists outside [`with_programs`]: [`evaluate_cases`] makes one call, which
//! re-decodes the [`Checked`] bytes on a guarded big-stack thread, and runs
//! every case there. Each applied term and each result term is dropped there
//! too; only plain owned data (an [`Evaluation`]) comes back.
//!
//! Every result is bounded before it leaves the closure:
//! - a bytestring longer than [`MAX_RESULT_BYTES`] (4,096) bytes, an integer
//!   whose magnitude needs more than 4,096 bytes, or Data whose CBOR is longer
//!   than 4,096 bytes becomes [`Outcome::Digest`]: the length and SHA-256 of
//!   the bytes the full form would print (the bytestring, the integer's
//!   decimal text, the Data's CBOR). Equal values give equal digests, and a
//!   value at or under the bound is never a digest;
//! - Data nested deeper than [`PORTABLE_DATA_DEPTH`] CBOR containers (counted
//!   on its CBOR, as `data::from_json` counts an argument) becomes
//!   `Outcome::Other`, so a Data outcome can be cloned, compared, encoded and
//!   dropped on any thread, and fed back as an argument;
//! - any other result is rendered in at most 200 characters, and an error is
//!   a fixed message chosen by the error's kind: the evaluator's own error
//!   text, which formats whole values and can quote the program's constants,
//!   is never built.

use crate::costs::{Costs, ExUnits};
use crate::data::PORTABLE_DATA_DEPTH;
use crate::program::{with_programs, Checked, Fault};
use crate::text::published;
use crate::watchdog::Progress;
use num_bigint::BigInt;
use pallas_primitives::conway::Language;
use sha2::{Digest as _, Sha256};
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::Arc;
use uplc::ast::{Constant, DeBruijn, NamedDeBruijn, Program, Term};
use uplc::builtins::DefaultFunction;
use uplc::machine::cost_model::ExBudget;
use uplc::machine::Error as MachineError;
use uplc::PlutusData;

/// Error messages and term renderings are public: at most this many characters.
const SHOWN_CHARS: usize = 200;
/// The largest result returned in full: a longer bytestring, an integer whose
/// magnitude needs more bytes, or Data with a longer CBOR becomes a digest.
pub const MAX_RESULT_BYTES: usize = 4096;

/// The code of a program that evaluated `(error)`.
pub const ERROR_TERM: &str = "error-term";
/// The code of a case in which the evaluator panicked: the crate failed,
/// not the program. Never an expected error.
pub const EVALUATOR_PANIC: &str = "evaluator-panic";
/// The code of a case that went over its budget. Never an expected error.
pub const OUT_OF_BUDGET: &str = "out-of-budget";

/// The error codes of genuine evaluation failures: what the program did
/// fails on the node too. A harness that expects "an error" accepts these
/// and only these.
///
/// The rule for the list: a code is on it only if the pinned evaluator
/// raises it exactly where the node's semantics fail, never at a limit of
/// the evaluator's own representation. Not in the list, so never accepted as
/// an expected error: "out-of-budget" (a budget overrun), "evaluator-panic"
/// (the crate failed, not the program), "evaluation-error" (an error kind
/// this list does not know), the machine's own internal states "never-done"
/// and "invalid-step-kind", "overflow" (the crate's own limits:
/// `constrData` on a tag outside 0..2^64, `expModInteger` on a base or
/// exponent outside ±2^8191; the CI Haskell differential, run 47484665294
/// of PR #125 of `Ryun1/auto-research-challenge-builder`, saw the node fail
/// there too, with its own error), and "node-rejects" (the guarded twin run
/// found a call the node rejects; see [`NODE_REJECTS`]).
pub const EVALUATION_ERROR_CODES: &[&str] = &[
    "open-term",
    ERROR_TERM,
    "force-non-delay",
    "apply-non-function",
    "case-non-constr",
    "missing-case-branch",
    "type-mismatch",
    "empty-list",
    "builtin-term-argument",
    "builtin-force-expected",
    "not-a-constant",
    "integer-to-bytestring",
    "replicate-byte",
    "utf8",
    "bytestring-out-of-bounds",
    "cons-not-a-byte",
    "divide-by-zero",
    "expmod-no-inverse",
    "ed25519-key-length",
    "ed25519-signature-length",
    "data-shape",
    "value-builtin",
    "builtin-not-available",
    "value-not-available",
    "outside-natural-bounds",
    "outside-byte-bounds",
    "read-bit-out-of-bounds",
    "write-bits-out-of-bounds",
    "empty-bytestring",
    "bls",
    "hash-to-curve-dst",
    "msm-scalar",
    "secp256k1",
];

/// What an evaluation produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Int(BigInt),
    Bool(bool),
    Unit,
    Bytes(Vec<u8>),
    /// A Data result, nested at most `PORTABLE_DATA_DEPTH` containers deep,
    /// with CBOR of at most `MAX_RESULT_BYTES`.
    Data(PlutusData),
    /// A result too large to return: `kind` is "bytes", "int" or "data";
    /// `len` and `sha256` are of the bytestring, the integer's decimal text,
    /// or the Data's CBOR.
    Digest {
        kind: &'static str,
        len: u64,
        sha256: [u8; 32],
    },
    /// Any other result, rendered (at most 200 printable ASCII characters).
    /// Derived from the submitted program: untrusted text.
    Other(String),
    /// The evaluation failed. `code` names the kind of failure (see
    /// [`EVALUATION_ERROR_CODES`]; also "out-of-budget", "evaluator-panic"
    /// and the catch-all "evaluation-error"). `message` is fixed text chosen
    /// by the kind of error ("<code>: <text>", sometimes with a small
    /// number); it carries nothing from the program.
    Error {
        code: &'static str,
        message: String,
        budget_exceeded: bool,
    },
}

/// An outcome and the execution units the run consumed.
#[derive(Debug, Clone)]
pub struct Evaluation {
    pub outcome: Outcome,
    pub used: ExUnits,
}

/// [[program a1] a2] ...; the result's version is the program's.
///
/// Builds new application nodes over shared (`Rc`) subterms: no recursion.
/// Call it inside [`with_programs`].
pub fn apply(p: &Program<DeBruijn>, args: &[PlutusData]) -> Program<DeBruijn> {
    args.iter()
        .fold(p.clone(), |acc, a| acc.apply_data(a.clone()))
}

/// [[[wrapper program] a1] ...]; version = the higher of the two.
/// Call it inside [`with_programs`].
pub fn apply_wrapped(
    wrapper: &Program<DeBruijn>,
    p: &Program<DeBruijn>,
    args: &[PlutusData],
) -> Program<DeBruijn> {
    let mut inner = wrapper.apply(p);
    inner.version = wrapper.version.max(p.version);
    apply(&inner, args)
}

/// The most cases one [`evaluate_cases`] call takes; more is a
/// [`Fault::TooManyCases`], refused before anything is copied or decoded.
pub const MAX_CASES: usize = 100_000;

/// Evaluates every case — `[[p a1] a2] ...`, or `[[[wrapper p] a1] ...]` —
/// with `eval_as_with_protocol(PlutusV3, costs.protocol_major,
/// &costs.plutus_v3, Some(cap))`, in one [`with_programs`] call: the programs
/// are decoded once, and every term is built, run and dropped on that thread.
///
/// One `Evaluation` per case, in order. An evaluator panic in a case is that
/// case's `Outcome::Error { message: "evaluator-panic: the evaluator panicked",
/// budget_exceeded: false }`, charged the whole `cap` (what it spent is unknown); the other
/// cases still run. `Err` is a judge-side `Fault` only, or more than
/// [`MAX_CASES`] cases.
pub fn evaluate_cases(
    program: &Checked,
    wrapper: Option<&Checked>,
    cases: &[Vec<PlutusData>],
    costs: &Costs,
    cap: ExUnits,
) -> Result<Vec<Evaluation>, Fault> {
    evaluate_cases_watched(program, wrapper, cases, costs, cap, None, |_, _| true)
}

/// [`evaluate_cases`], reporting each case to `progress` (`begin(i)` before
/// it runs, `end()` after) so a [`crate::watchdog`] can see it, and asking
/// `keep_going(i, &evaluation)` after each case: `false` stops there, and the
/// result holds cases `0..=i`.
pub fn evaluate_cases_watched(
    program: &Checked,
    wrapper: Option<&Checked>,
    cases: &[Vec<PlutusData>],
    costs: &Costs,
    cap: ExUnits,
    progress: Option<Arc<Progress>>,
    mut keep_going: impl FnMut(usize, &Evaluation) -> bool + Send + 'static,
) -> Result<Vec<Evaluation>, Fault> {
    if cases.len() > MAX_CASES {
        return Err(Fault::TooManyCases {
            n: cases.len(),
            max: MAX_CASES,
        });
    }
    let cases = cases.to_vec();
    let params = costs.plutus_v3.clone();
    let protocol = costs.protocol_major;
    let wrapped = wrapper.is_some();
    let mut checked = vec![program];
    checked.extend(wrapper);
    with_programs(&checked, move |programs| {
        let p = &programs[0];
        let mut out = Vec::with_capacity(cases.len());
        for (i, args) in cases.iter().enumerate() {
            if let Some(progress) = &progress {
                progress.begin(i);
            }
            let one = panic::catch_unwind(AssertUnwindSafe(|| {
                let applied = if wrapped {
                    apply_wrapped(&programs[1], p, args)
                } else {
                    apply(p, args)
                };
                // A shallow copy (shared `Rc` subterms) for the guarded twin.
                let e = run(applied.clone(), protocol, &params, cap);
                (applied, e)
            }));
            // The panic's own text can quote the program: it is not kept.
            let e = match one {
                // The twin's time is inside this case's progress window, so
                // it counts toward the program's time limit.
                Ok((applied, e)) => match guarded(&applied, e, protocol, &params) {
                    Ok(e) => e,
                    Err(fault) => {
                        if let Some(progress) = &progress {
                            progress.end();
                        }
                        return Err(fault);
                    }
                },
                Err(_) => Evaluation {
                    outcome: Outcome::Error {
                        code: EVALUATOR_PANIC,
                        message: format!("{EVALUATOR_PANIC}: the evaluator panicked"),
                        budget_exceeded: false,
                    },
                    used: cap,
                },
            };
            if let Some(progress) = &progress {
                progress.end();
            }
            let go_on = keep_going(i, &e);
            out.push(e);
            if !go_on {
                break;
            }
        }
        Ok(out)
    })
    .and_then(|r| r)
}

/// `evaluate_cases` for one case without a wrapper.
pub fn evaluate(
    program: &Checked,
    args: &[PlutusData],
    costs: &Costs,
    cap: ExUnits,
) -> Result<Evaluation, Fault> {
    let mut all = evaluate_cases(program, None, &[args.to_vec()], costs, cap)?;
    Ok(all.remove(0))
}

/// The evaluation itself. Runs on the guarded thread; every term is dropped here.
fn run(p: Program<DeBruijn>, protocol: u16, params: &[i64], cap: ExUnits) -> Evaluation {
    run_with(p, protocol, params, cap, outcome_of)
}

/// [`run`], with a successful result turned into an outcome by `convert`.
fn run_with(
    p: Program<DeBruijn>,
    protocol: u16,
    params: &[i64],
    cap: ExUnits,
    convert: fn(&Term<NamedDeBruijn>) -> Outcome,
) -> Evaluation {
    let budget = ExBudget {
        cpu: cap.cpu,
        mem: cap.mem,
    };
    let p: Program<NamedDeBruijn> = p.into();
    let r = p.eval_as_with_protocol(&Language::PlutusV3, protocol, params, Some(&budget));
    // Not r.cost(): a step costed near i64::MAX (dropList's literally-costed
    // count) leaves `remaining` so far below zero that initial - remaining
    // overflows (a panic in a debug build, a negative cost in release). It
    // is past the cap either way: i64::MAX.
    let spent = |initial: i64, remaining: i64| initial.checked_sub(remaining).unwrap_or(i64::MAX);
    let cpu = spent(r.initial_budget.cpu, r.remaining_budget.cpu);
    let mem = spent(r.initial_budget.mem, r.remaining_budget.mem);
    // Converting a successful result is separate from evaluating: a failure
    // while converting or rendering it can never turn it into an error.
    let outcome = match &r.result {
        Ok(t) => converted(t, convert),
        Err(e) => {
            let (code, message) = error_message(e);
            Outcome::Error {
                code,
                message,
                budget_exceeded: matches!(e, MachineError::OutOfExError(_)),
            }
        }
    };
    Evaluation {
        outcome,
        used: ExUnits { cpu, mem },
    }
}

/// A builtin the pinned evaluator accepts more of than the node does, and
/// the closed term that stands in for it in the guarded twin run: the same
/// call where the node accepts it, `(error)` where the node fails.
struct Guard {
    builtin: DefaultFunction,
    /// What the node rejects, for the `node-rejects` message (fixed text).
    rule: &'static str,
    /// A closed program whose term replaces every `(builtin …)` occurrence.
    term: &'static str,
}

/// The node's 64-bit signed `Int` range, as UPLC integer literals.
macro_rules! int_range_check {
    ($var:literal, $then:expr) => {
        concat!(
            "(force [[[(force (builtin ifThenElse)) [[(builtin lessThanEqualsInteger) ",
            "(con integer -9223372036854775808)] ",
            $var,
            "]] (delay (force [[[(force (builtin ifThenElse)) [[(builtin lessThanEqualsInteger) ",
            $var,
            "] (con integer 9223372036854775807)]] (delay ",
            $then,
            ")] (delay (error))]))] (delay (error))])"
        )
    };
}

/// One row per laxer edge the Haskell differential found. The first CI
/// run (run 47484665294 of PR #125 of `Ryun1/auto-research-challenge-builder`)
/// showed the node failing `sliceByteString` on a start or length in
/// [2^63, 2^64) or below -2^63, where the pinned crate clamps a negative to
/// 0 and accepts anything that fits a `usize`.
const GUARDS: &[Guard] = &[Guard {
    builtin: DefaultFunction::SliceByteString,
    rule: "sliceByteString with a start or a length outside [-2^63, 2^63 - 1]",
    term: concat!(
        "(program 1.1.0 (lam s (lam l (lam b ",
        int_range_check!(
            "s",
            int_range_check!("l", "[[[(builtin sliceByteString) s] l] b]")
        ),
        "))))"
    ),
}];

/// The error code of a case the node would reject but the pinned evaluator
/// returned a value for. Never accepted as an expected error.
pub const NODE_REJECTS: &str = "node-rejects";

/// The guards whose builtin `t` contains, each once: an iterative
/// walk (a decoded program may nest some 32,000 terms deep).
fn guarded_builtins_in(t: &Term<DeBruijn>) -> Vec<&'static Guard> {
    let mut found: Vec<&'static Guard> = Vec::new();
    let mut todo = vec![t];
    while let Some(t) = todo.pop() {
        match t {
            Term::Builtin(b) => {
                if let Some(g) = GUARDS.iter().find(|g| g.builtin == *b) {
                    if !found.iter().any(|f| f.builtin == g.builtin) {
                        found.push(g);
                    }
                }
            }
            Term::Delay(b) | Term::Force(b) => todo.push(b),
            Term::Lambda { body, .. } => todo.push(body),
            Term::Apply { function, argument } => {
                todo.push(function);
                todo.push(argument);
            }
            Term::Constr { fields, .. } => todo.extend(fields.iter()),
            Term::Case { constr, branches } => {
                todo.push(constr);
                todo.extend(branches.iter());
            }
            Term::Var(_) | Term::Constant(_) | Term::Error => {}
        }
    }
    found
}

/// `t` with every guarded builtin replaced by its guard term. The guard
/// terms are closed, so no de Bruijn index needs shifting wherever they
/// land. Subterms without a guarded builtin are shared, not copied.
/// Recursive: it runs only on the guarded big-stack thread.
fn substituted(
    t: &Rc<Term<DeBruijn>>,
    guards: &[(DefaultFunction, Rc<Term<DeBruijn>>)],
) -> Option<Rc<Term<DeBruijn>>> {
    let sub = |x: &Rc<Term<DeBruijn>>| substituted(x, guards);
    let keep =
        |x: &Rc<Term<DeBruijn>>, new: Option<Rc<Term<DeBruijn>>>| new.unwrap_or_else(|| x.clone());
    let list = |xs: &Vec<Term<DeBruijn>>| -> Option<Vec<Term<DeBruijn>>> {
        let new: Vec<Option<Rc<Term<DeBruijn>>>> = xs
            .iter()
            .map(|x| substituted(&Rc::new(x.clone()), guards))
            .collect();
        if new.iter().all(Option::is_none) {
            return None;
        }
        Some(
            xs.iter()
                .zip(new)
                .map(|(x, n)| n.map_or_else(|| x.clone(), |n| n.as_ref().clone()))
                .collect(),
        )
    };
    let new = match t.as_ref() {
        Term::Builtin(b) => {
            return guards
                .iter()
                .find(|(g, _)| g == b)
                .map(|(_, term)| term.clone())
        }
        Term::Var(_) | Term::Constant(_) | Term::Error => return None,
        Term::Delay(b) => Term::Delay(sub(b)?),
        Term::Force(b) => Term::Force(sub(b)?),
        Term::Lambda {
            parameter_name,
            body,
        } => Term::Lambda {
            parameter_name: parameter_name.clone(),
            body: sub(body)?,
        },
        Term::Apply { function, argument } => {
            let (f, a) = (sub(function), sub(argument));
            if f.is_none() && a.is_none() {
                return None;
            }
            Term::Apply {
                function: keep(function, f),
                argument: keep(argument, a),
            }
        }
        Term::Constr { tag, fields } => Term::Constr {
            tag: *tag,
            fields: list(fields)?,
        },
        Term::Case { constr, branches } => {
            let (c, b) = (sub(constr), list(branches));
            if c.is_none() && b.is_none() {
                return None;
            }
            Term::Case {
                constr: keep(constr, c),
                branches: b.unwrap_or_else(|| branches.clone()),
            }
        }
    };
    Some(Rc::new(new))
}

/// A guarded twin program and the guards it uses.
type Twin = (Program<DeBruijn>, Vec<&'static Guard>);

/// The guarded twin of `p` and the guards it uses, or None when `p` holds
/// no guarded builtin (then no twin runs). Err: a guard term did not parse
/// (a judge fault).
fn twin_of(p: &Program<DeBruijn>) -> Result<Option<Twin>, Fault> {
    let used = guarded_builtins_in(&p.term);
    if used.is_empty() {
        return Ok(None);
    }
    let mut guards = Vec::with_capacity(used.len());
    for g in &used {
        let term = uplc::parser::program(g.term)
            .ok()
            .and_then(|q| q.to_debruijn().ok())
            .ok_or_else(|| {
                Fault::Guard(format!("the guard term for {} does not parse", g.builtin))
            })?
            .term;
        guards.push((g.builtin, Rc::new(term)));
    }
    let root = Rc::new(p.term.clone());
    let term = substituted(&root, &guards).map_or_else(|| p.term.clone(), |t| t.as_ref().clone());
    Ok(Some((
        Program {
            version: p.version,
            term,
        },
        used,
    )))
}

/// The twin's budget: 100 times `ExBudget::max()` (cpu 10^15, mem 1.4 × 10^15),
/// because this challenge's evaluation cap is 100 times one transaction
/// (`EVAL_CAP_FACTOR`) and the guard's worst overhead measured is about 28x.
fn twin_budget() -> ExUnits {
    let max = ExBudget::max();
    ExUnits {
        cpu: max.cpu * 100,
        mem: max.mem * 100,
    }
}

/// The guarded verdict of one case. When the unguarded run `e`
/// returned a value and `applied` holds a guarded builtin, the twin — every
/// such builtin replaced by its guard — runs under the crate's largest
/// budget, `twin_budget()` (cpu 10^15, mem 1.4 × 10^15; the test
/// `the_twins_budget_covers_the_guards_worst_overhead` keeps it above
/// what any twin of a program within the cap can cost). If the twin fails (a guard's `(error)`), the case's outcome is
/// `node-rejects`; `used` always stays the unguarded run's. A twin that
/// panics, runs out of budget or fails in any other way is a judge `Fault`.
fn guarded(
    applied: &Program<DeBruijn>,
    e: Evaluation,
    protocol: u16,
    params: &[i64],
) -> Result<Evaluation, Fault> {
    if matches!(e.outcome, Outcome::Error { .. }) {
        return Ok(e);
    }
    let Some((twin, used)) = twin_of(applied)? else {
        return Ok(e);
    };
    let largest = twin_budget();
    // Only error versus value matters here: the twin's result is never
    // converted (a huge integer's decimal text would cost as much again).
    let t = panic::catch_unwind(AssertUnwindSafe(|| {
        run_with(twin, protocol, params, largest, not_converted)
    }))
    .map_err(|_| Fault::Guard("the guarded twin run panicked".into()))?;
    match t.outcome {
        Outcome::Error {
            code: ERROR_TERM, ..
        } => {
            let rules: Vec<&str> = used.iter().map(|g| g.rule).collect();
            Ok(Evaluation {
                outcome: Outcome::Error {
                    code: NODE_REJECTS,
                    message: format!(
                        "{NODE_REJECTS}: the program makes a call the node rejects ({})",
                        rules.join("; ")
                    ),
                    budget_exceeded: false,
                },
                used: e.used,
            })
        }
        Outcome::Error { code, .. } => Err(Fault::Guard(format!(
            "the guarded twin run failed with {code}, not at a guard"
        ))),
        _ => Ok(e),
    }
}

/// The outcome of a value the caller does not look at (the twin run's).
fn not_converted(_: &Term<NamedDeBruijn>) -> Outcome {
    Outcome::Other("<not converted>".into())
}

/// `convert(t)` for a successful result; if it panics, still a success:
/// `(con <type> <not printable>)` for a constant, `<not printable>` otherwise.
fn converted(
    t: &Term<NamedDeBruijn>,
    convert: impl FnOnce(&Term<NamedDeBruijn>) -> Outcome,
) -> Outcome {
    panic::catch_unwind(AssertUnwindSafe(|| convert(t))).unwrap_or_else(|_| {
        Outcome::Other(match t {
            Term::Constant(c) => published(
                &format!("(con {} <not printable>)", type_name(c)),
                SHOWN_CHARS,
            ),
            _ => "<not printable>".into(),
        })
    })
}

fn outcome_of(t: &Term<NamedDeBruijn>) -> Outcome {
    match t {
        Term::Constant(c) => match c.as_ref() {
            Constant::Integer(i) => int_outcome(i),
            Constant::Bool(b) => Outcome::Bool(*b),
            Constant::Unit => Outcome::Unit,
            Constant::ByteString(b) if b.len() > MAX_RESULT_BYTES => digest("bytes", b),
            Constant::ByteString(b) => Outcome::Bytes(b.clone()),
            Constant::Data(d) => data_outcome(d),
            _ => Outcome::Other(render(t)),
        },
        Term::Error => Outcome::Error {
            code: ERROR_TERM,
            message: format!("{ERROR_TERM}: the program evaluated (error)"),
            budget_exceeded: false,
        },
        _ => Outcome::Other(render(t)),
    }
}

fn digest(kind: &'static str, bytes: &[u8]) -> Outcome {
    Outcome::Digest {
        kind,
        len: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

fn int_outcome(i: &BigInt) -> Outcome {
    if i.magnitude().bits() > (MAX_RESULT_BYTES as u64) * 8 {
        digest("int", i.to_string().as_bytes())
    } else {
        Outcome::Int(i.clone())
    }
}

/// Hashes everything written to it and keeps the first `keep` bytes.
struct Tee {
    hasher: Sha256,
    len: u64,
    kept: Vec<u8>,
    keep: usize,
}

impl pallas_codec::minicbor::encode::Write for Tee {
    type Error = std::convert::Infallible;
    fn write_all(&mut self, buf: &[u8]) -> Result<(), Self::Error> {
        self.hasher.update(buf);
        self.len += buf.len() as u64;
        let room = self.keep.saturating_sub(self.kept.len());
        self.kept.extend_from_slice(&buf[..room.min(buf.len())]);
        Ok(())
    }
}

/// A Data result: encoded once, streamed through SHA-256, never held in full
/// if it is over the bound.
fn data_outcome(d: &PlutusData) -> Outcome {
    let mut tee = Tee {
        hasher: Sha256::new(),
        len: 0,
        kept: Vec::new(),
        keep: MAX_RESULT_BYTES + 1,
    };
    if pallas_codec::minicbor::Encoder::new(&mut tee)
        .encode(d)
        .is_err()
    {
        return Outcome::Other("(con data ...): could not be encoded".into());
    }
    if tee.len > MAX_RESULT_BYTES as u64 {
        return Outcome::Digest {
            kind: "data",
            len: tee.len,
            sha256: tee.hasher.finalize().into(),
        };
    }
    if crate::data::cbor_depth(&tee.kept).is_err() {
        return Outcome::Other(format!(
            "(con data ...): nested more than {PORTABLE_DATA_DEPTH} containers deep, not shown"
        ));
    }
    Outcome::Data(d.clone())
}

/// Fixed text for an evaluator error, by kind. Never formats the error or
/// anything it carries (the crate's `Display` formats whole values and
/// bytestrings); a kind this list does not know is "evaluation-error".
/// The code and fixed message of an evaluation error: "<code>: <text>".
fn error_message(e: &MachineError) -> (&'static str, String) {
    use MachineError as E;
    let fixed = match e {
        E::OutOfExError(_) => "out-of-budget: execution went over the budget",
        E::InvalidStepKind(n) => {
            return (
                "invalid-step-kind",
                format!("invalid-step-kind: step kind {n}"),
            )
        }
        E::OpenTermEvaluated(_) => "open-term: a free variable was evaluated",
        E::EvaluationFailure => "error-term: the program evaluated (error)",
        E::NonPolymorphicInstantiation(_) => "force-non-delay: forced a value that is not delayed",
        E::NonFunctionalApplication(..) => {
            "apply-non-function: applied an argument to a non-function"
        }
        E::NonConstrScrutinized(_) => "case-non-constr: case on a value that is not a constr",
        E::MissingCaseBranch(..) => "missing-case-branch: no case branch for the constr's tag",
        E::TypeMismatch(..) | E::ListTypeMismatch(_) | E::PairTypeMismatch(_) => {
            "type-mismatch: a builtin got an argument of the wrong type"
        }
        E::EmptyList(_) => "empty-list: a list builtin got an empty list",
        E::UnexpectedBuiltinTermArgument(_) => {
            "builtin-term-argument: a builtin got a term where it expected a value"
        }
        E::BuiltinTermArgumentExpected(_) => {
            "builtin-force-expected: a builtin was forced where it expected an argument"
        }
        E::NotAConstant(_) => "not-a-constant: a builtin got an argument that is not a constant",
        E::MachineNeverReachedDone => "never-done: the machine never reached a final state",
        E::IntegerToByteStringNegativeSize(_)
        | E::IntegerToByteStringNegativeInput(_)
        | E::IntegerToByteStringSizeTooBig(..)
        | E::IntegerToByteStringSizeTooSmall(..) => {
            "integer-to-bytestring: integerToByteString got an argument out of range"
        }
        E::ReplicateByteNegativeSize(_) | E::ReplicateByteSizeTooBig(..) => {
            "replicate-byte: replicateByte got a size out of range"
        }
        E::Utf8(_) => "utf8: decodeUtf8 got bytes that are not UTF-8",
        E::ByteStringOutOfBounds(..) => "bytestring-out-of-bounds: an index outside the bytestring",
        E::ByteStringConsNotAByte(_) => {
            "cons-not-a-byte: consByteString got a value outside 0..255"
        }
        E::DivideByZero(..) => "divide-by-zero: division by zero",
        E::ExpModIntegerNoInverse(..) => "expmod-no-inverse: expModInteger found no inverse",
        E::UnexpectedEd25519PublicKeyLength(n) => {
            return (
                "ed25519-key-length",
                format!("ed25519-key-length: a public key of {n} bytes"),
            )
        }
        E::UnexpectedEd25519SignatureLength(n) => {
            return (
                "ed25519-signature-length",
                format!("ed25519-signature-length: a signature of {n} bytes"),
            )
        }
        E::DeserialisationError(..) => "data-shape: an unData builtin got another kind of Data",
        E::OverflowError => "overflow: a builtin overflowed",
        E::ValueBuiltin(_) => "value-builtin: a Value builtin failed",
        E::BuiltinNotAvailable(_) => "builtin-not-available: the builtin is not available",
        E::ValueConstantNotAvailable => "value-not-available: Value constants are not available",
        E::OutsideNaturalBounds(_) => "outside-natural-bounds: an integer outside the bounds",
        E::OutsideByteBounds(_) => "outside-byte-bounds: an integer outside 0..255",
        E::ReadBitOutOfBounds => "read-bit-out-of-bounds: readBit index out of range",
        E::WriteBitsOutOfBounds => "write-bits-out-of-bounds: writeBits index out of range",
        E::EmptyByteArray => "empty-bytestring: a builtin got an empty bytestring",
        E::Blst(_) => "bls: a BLS12-381 builtin failed",
        E::HashToCurveDstTooBig => "hash-to-curve-dst: the domain separation tag is too long",
        E::MsmScalarOutOfBounds => "msm-scalar: a multi-scalar multiplication scalar out of range",
        E::Secp256k1(_) => "secp256k1: a secp256k1 builtin failed",
        #[allow(unreachable_patterns)]
        _ => "evaluation-error: evaluation failed",
    };
    let code = fixed.split(':').next().unwrap_or("evaluation-error");
    (code, fixed.to_string())
}

/// The start of `t` as `to_pretty` writes it on one line, at most
/// `SHOWN_CHARS` characters. `to_pretty` itself is not used on a whole
/// result: it indents every nested term on a new line, so a result nested
/// n deep renders as O(n²) characters (50,000 closures built at run time take
/// tens of seconds and gigabytes). This walk is iterative and stops as soon
/// as it has enough text; only single constants go through the crate's printer.
fn render(t: &Term<NamedDeBruijn>) -> String {
    enum Item<'a> {
        Term(&'a Term<NamedDeBruijn>),
        Text(String),
    }
    let text = |s: &str| Item::Text(s.to_string());
    let limit = SHOWN_CHARS * 4 + 16;
    let mut out = String::new();
    let mut todo = vec![Item::Term(t)];
    while let Some(item) = todo.pop() {
        if out.len() > limit {
            break;
        }
        // (Item::Text pieces are fixed text or short names and numbers.)
        let t = match item {
            Item::Text(s) => {
                out.push_str(&s);
                continue;
            }
            Item::Term(t) => t,
        };
        // Pushes the parts of a term in reverse, so they pop in order.
        let mut parts: Vec<Item> = Vec::new();
        match t {
            Term::Var(name) => out.push_str(&format!("{}_{}", name.text, name.index)),
            Term::Delay(b) => parts.extend([text("(delay "), Item::Term(b), text(")")]),
            Term::Force(b) => parts.extend([text("(force "), Item::Term(b), text(")")]),
            Term::Lambda {
                parameter_name: p,
                body,
            } => parts.extend([
                text(&format!("(lam {}_{} ", p.text, p.index)),
                Item::Term(body),
                text(")"),
            ]),
            Term::Apply { function, argument } => parts.extend([
                text("["),
                Item::Term(function),
                text(" "),
                Item::Term(argument),
                text("]"),
            ]),
            Term::Constant(c) => out.push_str(&render_constant(c)),
            Term::Error => out.push_str("(error)"),
            Term::Builtin(b) => out.push_str(&format!("(builtin {b})")),
            Term::Constr { tag, fields } => {
                parts.push(text(&format!("(constr {tag}")));
                for f in fields {
                    parts.extend([text(" "), Item::Term(f)]);
                }
                parts.push(text(")"));
            }
            Term::Case { constr, branches } => {
                parts.extend([text("(case "), Item::Term(constr)]);
                for b in branches {
                    parts.extend([text(" "), Item::Term(b)]);
                }
                parts.push(text(")"));
            }
        }
        todo.extend(parts.into_iter().rev());
    }
    published(&out, SHOWN_CHARS)
}

/// One constant as `(con …)`. The crate's printer (`to_pretty`) sees it only
/// when [`constant_too_large`] says it is small: at most `MAX_RESULT_BYTES` of
/// counted size and, for Data, at most `PORTABLE_DATA_DEPTH` containers deep
/// (the printer builds every integer's decimal text and indents each Data
/// level, so its cost grows with the true size, not with the 200 characters
/// kept). Anything larger renders as fixed text naming its type and the
/// bound it passed, e.g. `(con (list data) <over 4096 bytes>)`.
fn render_constant(c: &Constant) -> String {
    match constant_too_large(c, MAX_RESULT_BYTES, PORTABLE_DATA_DEPTH) {
        None => printed(c, |c| format!("(con {})", one_line(&c.to_pretty()))),
        Some(TooLarge::NotPrintable) => format!("(con {} <not printable>)", type_name(c)),
        Some(TooLarge::Bytes) => format!("(con {} <over {MAX_RESULT_BYTES} bytes>)", type_name(c)),
        Some(TooLarge::Deep) => format!(
            "(con {} <over {PORTABLE_DATA_DEPTH} levels deep>)",
            type_name(c)
        ),
    }
}

/// `print(c)` — a call into the crate's printer — or, if it panics,
/// `(con <type> <not printable>)`.
fn printed(c: &Constant, print: impl FnOnce(&Constant) -> String) -> String {
    panic::catch_unwind(AssertUnwindSafe(|| print(c)))
        .unwrap_or_else(|_| format!("(con {} <not printable>)", type_name(c)))
}

/// `s` with every run of whitespace (space, tab, CR, LF) outside string
/// literals collapsed to one space. The printer breaks lines between a type
/// and its value; `published` would turn each break into `?`. Inside a
/// literal the printer writes only printable ASCII (`escape_default` on each
/// byte: `\"`, `\\`, `\n`, `\t`, `\xNN`), so a literal ends at the first `"`
/// not after a backslash, and its contents are kept as they are.
fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let (mut in_string, mut escaped, mut space) = (false, false, false);
    for c in s.chars() {
        if in_string {
            out.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        if matches!(c, ' ' | '\t' | '\r' | '\n') {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    out
}

/// The constant's type, as the printer would write it. A type is part of the
/// program text (run-time constants only combine the program's types), so
/// it is short; `render` cuts the whole rendering to 200 characters anyway.
fn type_name(c: &Constant) -> String {
    match c {
        Constant::Integer(_) => "integer".into(),
        Constant::ByteString(_) => "bytestring".into(),
        Constant::String(_) => "string".into(),
        Constant::Unit => "unit".into(),
        Constant::Bool(_) => "bool".into(),
        Constant::ProtoList(t, _) => format!("(list {t})"),
        Constant::ProtoPair(a, b, _, _) => format!("(pair {a} {b})"),
        Constant::Data(_) => "data".into(),
        Constant::Bls12_381G1Element(_) => "bls12_381_G1_element".into(),
        Constant::Bls12_381G2Element(_) => "bls12_381_G2_element".into(),
        Constant::Bls12_381MlResult(_) => "bls12_381_mlresult".into(),
        Constant::Value(_) => "value".into(),
    }
}

#[derive(Debug, PartialEq)]
enum TooLarge {
    Bytes,
    Deep,
    /// Holds a BLS12-381 Miller-loop result, which the printer cannot show
    /// (it panics).
    NotPrintable,
}

/// Whether `c` is too large to hand the crate's printer: its counted size
/// passes `max`, or Data inside it nests more than `max_depth` CBOR
/// containers (a constr counts 2, as `data::from_json` counts it).
///
/// Counted size: 1 per node, plus every integer's byte length (a constant
/// integer, a Data CBOR integer as 9, a Data bignum by its bytes), every
/// bytestring's and string's length, 576 per BLS element and 80 per Value
/// entry. The walk is iterative and stops as soon as the bound is passed:
/// children are pushed only when the running size, plus one for every node
/// already waiting, plus the children still stays within `max` (each waiting
/// node will count at least 1). So it visits at most `max + 1` nodes and its
/// stack never holds more than `max` entries: O(`max`) time and memory,
/// whatever the constant's true size (a list's length is read in O(1)).
fn constant_too_large(c: &Constant, max: usize, max_depth: usize) -> Option<TooLarge> {
    enum Node<'a> {
        C(&'a Constant),
        D(&'a PlutusData, usize),
    }
    let mut size = 0usize;
    let mut stack = vec![Node::C(c)];
    while let Some(node) = stack.pop() {
        let waiting = stack.len();
        // (payload size, number of children)
        let (payload, children) = match &node {
            Node::C(c) => match c {
                Constant::Integer(i) => ((i.bits() / 8 + 1) as usize, 0),
                Constant::ByteString(b) => (b.len(), 0),
                Constant::String(s) => (s.len(), 0),
                Constant::ProtoList(_, items) => (0, items.len()),
                Constant::ProtoPair(..) => (0, 2),
                Constant::Data(_) => (0, 1),
                Constant::Bls12_381MlResult(_) => return Some(TooLarge::NotPrintable),
                Constant::Bls12_381G1Element(_) | Constant::Bls12_381G2Element(_) => (576, 0),
                Constant::Value(v) => (v.total_size().saturating_mul(80), 0),
                Constant::Unit | Constant::Bool(_) => (0, 0),
            },
            Node::D(d, _) => match d {
                PlutusData::Constr(c) => (0, c.fields.len()),
                PlutusData::Map(pairs) => (0, pairs.len().saturating_mul(2)),
                PlutusData::Array(items) => (0, items.len()),
                PlutusData::BoundedBytes(b) => (b.len(), 0),
                PlutusData::BigInt(uplc::BigInt::Int(_)) => (9, 0),
                PlutusData::BigInt(uplc::BigInt::BigUInt(b) | uplc::BigInt::BigNInt(b)) => {
                    (b.len(), 0)
                }
            },
        };
        size = size.saturating_add(1).saturating_add(payload);
        if size.saturating_add(waiting).saturating_add(children) > max {
            return Some(TooLarge::Bytes);
        }
        match node {
            Node::C(c) => match c {
                Constant::ProtoList(_, items) => {
                    stack.extend(items.iter().rev().map(|i| Node::C(i.as_ref())))
                }
                Constant::ProtoPair(_, _, a, b) => {
                    stack.extend([Node::C(b.as_ref()), Node::C(a.as_ref())])
                }
                Constant::Data(d) => stack.push(Node::D(d, 0)),
                _ => {}
            },
            Node::D(d, depth) => {
                let depth = depth
                    + match d {
                        PlutusData::Constr(_) => 2,
                        PlutusData::Map(_) | PlutusData::Array(_) => 1,
                        _ => 0,
                    };
                if depth > max_depth {
                    return Some(TooLarge::Deep);
                }
                match d {
                    PlutusData::Constr(c) => {
                        stack.extend(c.fields.iter().map(|f| Node::D(f, depth)))
                    }
                    PlutusData::Map(pairs) => stack.extend(
                        pairs
                            .iter()
                            .flat_map(|(k, v)| [Node::D(k, depth), Node::D(v, depth)]),
                    ),
                    PlutusData::Array(items) => {
                        stack.extend(items.iter().map(|i| Node::D(i, depth)))
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

/// {"int": "5"} | {"bool": true} | {"unit": true} | {"bytes": hex} | {"cbor": hex}
/// | {"digest": {"kind": "bytes"|"int"|"data", "len": n, "sha256": hex}}
/// | {"term": <≤ 200 printable ASCII chars>} | {"error": <fixed text>, "budget_exceeded": bool}
pub fn outcome_json(o: &Outcome) -> serde_json::Value {
    use serde_json::json;
    match o {
        Outcome::Int(i) => json!({ "int": i.to_string() }),
        Outcome::Bool(b) => json!({ "bool": b }),
        Outcome::Unit => json!({ "unit": true }),
        Outcome::Bytes(b) => json!({ "bytes": hex::encode(b) }),
        Outcome::Data(d) => json!({ "cbor": crate::data::to_cbor_hex(d) }),
        Outcome::Digest { kind, len, sha256 } => {
            json!({ "digest": { "kind": kind, "len": len, "sha256": hex::encode(sha256) } })
        }
        Outcome::Other(s) => json!({ "term": s }),
        Outcome::Error {
            code,
            message,
            budget_exceeded,
        } => json!({ "error": message, "code": code, "budget_exceeded": budget_exceeded }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use std::rc::Rc;

    const BASE: &str = "01010022337006eb4008cdc01bad00148001";
    const FAST: &str = "01010022337006eb4008dd680081";
    const PARTIAL: &str = "01010022375a0041";
    const CONSTANT: &str = "01010022480001";
    /// What indexByteString on an empty bytestring spends (measured in release).
    const EMPTY_INDEX_USED: ExUnits = ExUnits {
        cpu: 13_269,
        mem: 104,
    };

    fn script(hex_prog: &str) -> Checked {
        crate::program::read_program(hex_prog.as_bytes(), &mainnet().unwrap()).unwrap()
    }

    fn run(hex_prog: &str, a: &str, b: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let p = script(hex_prog);
        let i = |s: &str| data::int(&s.parse().unwrap());
        evaluate(&p, &[i(a), i(b)], &c, c.eval_cap()).unwrap()
    }

    #[test]
    // The toy's budget as a separate evaluator on uplc 1.1.24 (protocol 11,
    // the same 350 parameters) measured it before the kit was written: this
    // judge counts the same steps.
    fn the_toy_costs_what_a_separate_uplc_1_1_24_evaluator_measured() {
        let e = run(BASE, "2", "3");
        assert_eq!(
            (e.outcome.clone(), e.used),
            (
                Outcome::Int(5.into()),
                ExUnits {
                    cpu: 548_004,
                    mem: 2_068
                }
            )
        );
        let e = run(BASE, "-7", "0");
        assert_eq!(
            (e.outcome, e.used),
            (
                Outcome::Int((-7).into()),
                ExUnits {
                    cpu: 548_004,
                    mem: 2_068
                }
            )
        );
        let e = run(BASE, "123456789012345678901234567890", "1");
        assert_eq!(
            e.outcome,
            Outcome::Int("123456789012345678901234567891".parse().unwrap())
        );
        assert_eq!(
            e.used,
            ExUnits {
                cpu: 548_424,
                mem: 2_069
            }
        );
        assert_eq!(
            run(FAST, "2", "3").used,
            ExUnits {
                cpu: 382_796,
                mem: 1_666
            }
        );
        let e = run(PARTIAL, "2", "3");
        assert_eq!(
            (e.outcome, e.used),
            (
                Outcome::Int(2.into()),
                ExUnits {
                    cpu: 164_844,
                    mem: 1_032
                }
            )
        );
        let e = run(CONSTANT, "2", "3");
        assert_eq!(
            (e.outcome, e.used),
            (
                Outcome::Int(0.into()),
                ExUnits {
                    cpu: 112_100,
                    mem: 800
                }
            )
        );
    }

    #[test]
    fn a_failing_case_reports_an_error_and_what_it_spent() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let e = evaluate(
            &p,
            &[data::bytes(&[0]), data::int(&1.into())],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    budget_exceeded: false,
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
        assert_eq!(
            e.used,
            ExUnits {
                cpu: 20_844,
                mem: 132
            }
        );
        let j = outcome_json(&e.outcome);
        assert_eq!(j["budget_exceeded"], false);
        let message = j["error"].as_str().unwrap();
        assert!(!message.is_empty() && message.chars().count() <= 200);
        assert!(!message.chars().any(char::is_control));
    }

    #[test]
    fn the_cap_stops_evaluation() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let e = evaluate(
            &p,
            &[data::int(&2.into()), data::int(&3.into())],
            &c,
            ExUnits {
                cpu: 500_000,
                mem: 165_000_000,
            },
        )
        .unwrap();
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    budget_exceeded: true,
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
        assert!(e.used.cpu > 500_000, "{:?}", e.used);
    }

    /// [(lam x [x x]) (lam x [x x])] in flat: loops forever.
    fn omega() -> String {
        let w = Term::<DeBruijn>::Lambda {
            parameter_name: Rc::new(DeBruijn::new(0)),
            body: Rc::new(Term::Apply {
                function: Rc::new(Term::Var(Rc::new(DeBruijn::new(1)))),
                argument: Rc::new(Term::Var(Rc::new(DeBruijn::new(1)))),
            }),
        };
        let p = Program {
            version: (1, 1, 0),
            term: Term::Apply {
                function: Rc::new(w.clone()),
                argument: Rc::new(w),
            },
        };
        hex::encode(p.to_flat().unwrap())
    }

    #[test]
    fn an_infinite_loop_runs_out_of_budget_promptly() {
        let c = mainnet().unwrap();
        let p = script(&omega());
        let started = std::time::Instant::now();
        let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
        let took = started.elapsed();
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    budget_exceeded: true,
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
        // It stopped at the cap: one of the two limits is (just) exceeded.
        let cap = c.eval_cap();
        assert!(e.used.cpu > cap.cpu || e.used.mem > cap.mem, "{:?}", e.used);
        assert!(took.as_secs() < 60, "took {took:?}");
        // The same loop applied to arguments, and a lower cap, also stop.
        let e = evaluate(
            &p,
            &[data::int(&1.into())],
            &c,
            ExUnits {
                cpu: 1_000_000,
                mem: 1_000_000,
            },
        )
        .unwrap();
        assert!(matches!(
            e.outcome,
            Outcome::Error {
                budget_exceeded: true,
                ..
            }
        ));
    }

    #[test]
    fn results_of_every_kind_become_data() {
        let c = mainnet().unwrap();
        let eval_text = |src: &str| {
            let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
            let s = script(&hex::encode(p.to_flat().unwrap()));
            evaluate(&s, &[], &c, c.eval_cap()).unwrap().outcome
        };
        assert_eq!(
            eval_text("(program 1.1.0 (con bool True))"),
            Outcome::Bool(true)
        );
        assert_eq!(eval_text("(program 1.1.0 (con unit ()))"), Outcome::Unit);
        assert_eq!(
            eval_text("(program 1.1.0 (con bytestring #00ff))"),
            Outcome::Bytes(vec![0, 255])
        );
        assert_eq!(
            eval_text("(program 1.1.0 (con data (Constr 0 [])))"),
            Outcome::Data(data::constr(0, vec![]))
        );
        assert_eq!(
            eval_text("(program 1.1.0 (lam x x))"),
            Outcome::Other("(lam i_0 i_1)".into())
        );
        let e = eval_text("(program 1.1.0 (error))");
        assert!(
            matches!(
                e,
                Outcome::Error {
                    budget_exceeded: false,
                    ..
                }
            ),
            "{e:?}"
        );
        // A long string result is rendered short and printable.
        let long = format!("(program 1.1.0 (con string \"{}\\n\\t\"))", "x".repeat(500));
        let Outcome::Other(shown) = eval_text(&long) else {
            panic!("not Other")
        };
        assert_eq!(shown.len(), 200);
        assert!(shown.ends_with("...") && shown.bytes().all(|b| (0x20..0x7f).contains(&b)));

        use serde_json::json;
        assert_eq!(outcome_json(&Outcome::Int(5.into())), json!({"int": "5"}));
        assert_eq!(outcome_json(&Outcome::Bool(true)), json!({"bool": true}));
        assert_eq!(outcome_json(&Outcome::Unit), json!({"unit": true}));
        assert_eq!(
            outcome_json(&Outcome::Bytes(vec![0, 255])),
            json!({"bytes": "00ff"})
        );
        assert_eq!(
            outcome_json(&Outcome::Data(data::constr(0, vec![]))),
            json!({"cbor": "d87980"})
        );
        assert_eq!(
            outcome_json(&Outcome::Other("(lam i_0 i_0)".into())),
            json!({"term": "(lam i_0 i_0)"})
        );
    }

    /// Evaluates textual UPLC with no arguments.
    fn eval_src(src: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let s = script(&hex::encode(p.to_flat().unwrap()));
        evaluate(&s, &[], &c, c.eval_cap()).unwrap()
    }

    /// A term that builds 2^k copies of the byte `byte` by doubling.
    fn doubled(k: usize, byte: &str) -> String {
        let d = "(lam x [[(builtin appendByteString) x] x])";
        format!(
            "{}(con bytestring #{byte}){}",
            format!("[{d} ").repeat(k),
            "]".repeat(k)
        )
    }

    #[test] // A huge result is reported as a digest, so the output stays bounded
    fn large_results_come_back_as_digests() {
        use sha2::{Digest, Sha256};
        let prog = |t: &str| format!("(program 1.1.0 {t})");
        // 2^20 bytes.
        let e = eval_src(&prog(&doubled(20, "00")));
        let Outcome::Digest { kind, len, sha256 } = e.outcome.clone() else {
            panic!("{:?}", e.outcome)
        };
        assert_eq!((kind, len), ("bytes", 1 << 20));
        assert_eq!(sha256, <[u8; 32]>::from(Sha256::digest(vec![0u8; 1 << 20])));
        let j = outcome_json(&e.outcome);
        assert_eq!(j["digest"]["kind"], "bytes");
        assert_eq!(j["digest"]["len"], 1 << 20);
        assert_eq!(j["digest"]["sha256"].as_str().unwrap().len(), 64);
        // 4,096 bytes are returned in full; 4,097 are a digest.
        let e = eval_src(&prog(&doubled(12, "00")));
        assert_eq!(e.outcome, Outcome::Bytes(vec![0; 4096]));
        let e = eval_src(&prog(&format!(
            "[[(builtin appendByteString) {}] (con bytestring #00)]",
            doubled(12, "00")
        )));
        assert!(matches!(
            e.outcome,
            Outcome::Digest {
                kind: "bytes",
                len: 4097,
                ..
            }
        ));
        // The same big value compares equal; one byte different does not.
        let a = eval_src(&prog(&doubled(13, "00"))).outcome;
        let b = eval_src(&prog(&format!(
            "[(lam y {}) (con unit ())]",
            doubled(13, "00")
        )))
        .outcome;
        // The first byte 01 instead of 00, the same length.
        let one_byte_off = eval_src(&prog(&format!(
            "[[(builtin appendByteString) (con bytestring #01)] \
             [[[(builtin sliceByteString) (con integer 1)] (con integer 8191)] {}]]",
            doubled(13, "00")
        )))
        .outcome;
        assert!(matches!(a, Outcome::Digest { len: 8192, .. }));
        assert_eq!(a, b);
        assert!(matches!(one_byte_off, Outcome::Digest { len: 8192, .. }));
        assert_ne!(a, one_byte_off);

        // Integers: a magnitude of 4,096 bytes is returned; one bit more is a digest.
        let two = num_bigint::BigInt::from(2u8);
        let at = two.pow(32_767u32);
        let e = eval_src(&prog(&format!("(con integer {at})")));
        assert_eq!(e.outcome, Outcome::Int(at.clone()));
        let over = two.pow(32_768u32);
        let e = eval_src(&prog(&format!("(con integer -{over})")));
        let text = format!("-{over}");
        assert_eq!(
            e.outcome,
            Outcome::Digest {
                kind: "int",
                len: text.len() as u64,
                sha256: Sha256::digest(text.as_bytes()).into()
            }
        );
        // Data: CBOR over 4,096 bytes is a digest of the CBOR.
        let e = eval_src(&prog(&format!("(con data (B #{}))", "ab".repeat(5000))));
        let cbor = hex::decode(data::to_cbor_hex(&data::bytes(&[0xab; 5000]))).unwrap();
        assert_eq!(
            e.outcome,
            Outcome::Digest {
                kind: "data",
                len: cbor.len() as u64,
                sha256: Sha256::digest(&cbor).into()
            }
        );
        let e = eval_src(&prog(&format!("(con data (B #{}))", "ab".repeat(3000))));
        assert!(e.outcome == Outcome::Data(data::bytes(&[0xab; 3000])));
    }

    #[test] // The result printer's and the argument reader's depth limits agree
    fn a_data_result_at_the_depth_limit_round_trips_as_an_argument() {
        let nested = |n: usize| {
            format!(
                "(program 1.1.0 (con data ({}I 0{})))",
                "List [".repeat(n),
                "]".repeat(n)
            )
        };
        let Outcome::Data(d) = eval_src(&nested(PORTABLE_DATA_DEPTH)).outcome else {
            panic!("not Data at the limit")
        };
        let back = data::from_json(&serde_json::json!({ "cbor": data::to_cbor_hex(&d) }));
        assert_eq!(back.unwrap(), d);
        let o = eval_src(&nested(PORTABLE_DATA_DEPTH + 1)).outcome;
        assert!(
            matches!(&o, Outcome::Other(s) if s.contains("not shown")),
            "{o:?}"
        );
        // A bignum's tag counts as a level, in both directions.
        let big = num_bigint::BigInt::from(2u8).pow(100u32);
        let with_big = |n: usize| {
            format!(
                "(program 1.1.0 (con data ({}I {big}{})))",
                "List [".repeat(n),
                "]".repeat(n)
            )
        };
        let Outcome::Data(d) = eval_src(&with_big(PORTABLE_DATA_DEPTH - 1)).outcome else {
            panic!("not Data")
        };
        assert!(data::from_json(&serde_json::json!({ "cbor": data::to_cbor_hex(&d) })).is_ok());
        assert!(matches!(
            eval_src(&with_big(PORTABLE_DATA_DEPTH)).outcome,
            Outcome::Other(_)
        ));
    }

    #[test] // An evaluator error is fixed text: the crate's message is never built
    fn error_messages_are_fixed_text() {
        // Applying an integer to an 8 MiB bytestring: the crate's Display
        // would format the whole bytestring.
        let e = eval_src(&format!(
            "(program 1.1.0 [(con integer 0) {}])",
            doubled(23, "41")
        ));
        assert_eq!(
            e.outcome,
            Outcome::Error {
                code: "apply-non-function",
                message: "apply-non-function: applied an argument to a non-function".into(),
                budget_exceeded: false
            }
        );
        // A string constant in the program never reaches the message.
        let e = eval_src(
            "(program 1.1.0 [(builtin unIData) [(builtin bData) [(builtin encodeUtf8) (con string \"<b>MARKER\")]]])",
        );
        let Outcome::Error { message, .. } = &e.outcome else {
            panic!("{:?}", e.outcome)
        };
        assert_eq!(
            message,
            "data-shape: an unData builtin got another kind of Data"
        );
        // indexByteString on an empty bytestring: the crate's Display
        // underflows (a panic in debug builds only). The outcome and the
        // budget are the same in every build profile.
        let e = eval_src(
            "(program 1.1.0 [[(builtin indexByteString) (con bytestring #)] (con integer 0)])",
        );
        assert_eq!(
            e.outcome,
            Outcome::Error {
                code: "bytestring-out-of-bounds",
                message: "bytestring-out-of-bounds: an index outside the bytestring".into(),
                budget_exceeded: false
            }
        );
        assert_eq!(e.used, EMPTY_INDEX_USED);
    }

    #[test]
    fn a_wrapper_is_applied_outside_the_program() {
        let c = mainnet().unwrap();
        // λf. [f (I 2) (I 3)]: the arguments come from the wrapper.
        let w =
            uplc::parser::program("(program 1.0.0 (lam f [f (con data (I 2)) (con data (I 3))]))")
                .unwrap()
                .to_debruijn()
                .unwrap();
        let w = script(&hex::encode(w.to_flat().unwrap()));
        let p = script(BASE);
        let cases = vec![vec![], vec![data::int(&9.into())]];
        let e = evaluate_cases(&p, Some(&w), &cases, &c, c.eval_cap()).unwrap();
        assert_eq!(e[0].outcome, Outcome::Int(5.into()));
        // The wrapper's own lambda and application cost a little more.
        assert!(e[0].used.cpu > 548_004, "{:?}", e[0].used);
        // An extra argument applied to the integer 5 fails; the case before is unaffected.
        assert!(matches!(
            e[1].outcome,
            Outcome::Error {
                budget_exceeded: false,
                ..
            }
        ));
        // apply_wrapped keeps the higher version.
        let versions = with_programs(&[&w, &p], |ps| {
            let (w, p) = (&ps[0], &ps[1]);
            (
                apply_wrapped(w, p, &[]).version,
                apply_wrapped(p, w, &[]).version,
                apply(w, &[data::int(&1.into())]).version,
            )
        })
        .unwrap();
        assert_eq!(versions, ((1, 1, 0), (1, 1, 0), (1, 0, 0)));
    }

    #[test]
    fn many_cases_run_in_one_call_in_order() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let i = |n: i64| data::int(&n.into());
        let cases: Vec<Vec<PlutusData>> = (0..50)
            .map(|n| {
                if n % 7 == 3 {
                    vec![data::bytes(&[0]), i(1)]
                } else {
                    vec![i(n), i(1)]
                }
            })
            .collect();
        let all = evaluate_cases(&p, None, &cases, &c, c.eval_cap()).unwrap();
        assert_eq!(all.len(), 50);
        for (n, e) in all.iter().enumerate() {
            if n % 7 == 3 {
                assert_eq!(
                    e.used,
                    ExUnits {
                        cpu: 20_844,
                        mem: 132
                    }
                );
            } else {
                assert_eq!(e.outcome, Outcome::Int((n as i64 + 1).into()));
            }
        }
        assert!(evaluate_cases(&p, None, &[], &c, c.eval_cap())
            .unwrap()
            .is_empty());
    }

    /// A loop that runs `n` times, `acc := wrap(acc)`, and returns acc.
    fn build_loop(wrap: &str, init: &str, n: u64) -> Checked {
        let src = format!(
            "(program 1.1.0 [[[(lam f [(lam x [f (lam v [[x x] v])]) (lam x [f (lam v [[x x] v])])]) \
             (lam rec (lam n (lam acc (force [[[(force (builtin ifThenElse)) \
             [[(builtin equalsInteger) n] (con integer 0)]] (delay acc)] \
             (delay [[rec [[(builtin subtractInteger) n] (con integer 1)]] {wrap}])]))))] \
             (con integer {n})] {init}])"
        );
        let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
        script(&hex::encode(p.to_flat().unwrap()))
    }

    #[test] // Review Focus 1, at run time
    fn results_built_deep_at_run_time_are_bounded() {
        let c = mainnet().unwrap();
        // ~50,000 closures nested inside one another: the most the mem cap allows.
        let p = build_loop("(lam y acc)", "(con integer 0)", 50_000);
        let started = std::time::Instant::now();
        let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
        // Rendered without the crate's quadratic pretty-printer.
        assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
        assert!(
            matches!(&e.outcome, Outcome::Other(s) if s.starts_with("(lam")),
            "{:?}",
            e.outcome
        );
        assert!(e.used.mem <= c.eval_cap().mem, "{:?}", e.used);
        // Deep Data never comes back as a deep value: a large one is a
        // digest, a small deep one is Other.
        let wrap = "[[(builtin constrData) (con integer 0)] [[(force (builtin mkCons)) acc] (con (list data) [])]]";
        // (Building Data n deep costs the evaluator O(n²) time, as it clones
        // the value at each step, so this stays at 2,000.)
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 2_000),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(
            matches!(&e.outcome, Outcome::Digest { kind: "data", .. }),
            "{:?}",
            e.outcome
        );
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 300),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(
            matches!(&e.outcome, Outcome::Other(s) if s.contains("not shown")),
            "{:?}",
            e.outcome
        );
        // Shallow enough, it is Data: 127 constrs is 254 CBOR containers.
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 127),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(matches!(e.outcome, Outcome::Data(_)), "{:?}", e.outcome);
        let e = evaluate(
            &build_loop(wrap, "(con data (I 0))", 129),
            &[],
            &c,
            c.eval_cap(),
        )
        .unwrap();
        assert!(matches!(e.outcome, Outcome::Other(_)), "{:?}", e.outcome);
    }

    /// `depth` Force around `depth` Delay around (con integer 1).
    fn nested_force_delay(depth: usize) -> Program<DeBruijn> {
        let mut t = Term::Constant(Rc::new(Constant::Integer(1.into())));
        for _ in 0..depth {
            t = Term::Delay(Rc::new(t));
        }
        for _ in 0..depth {
            t = Term::Force(Rc::new(t));
        }
        Program {
            version: (1, 1, 0),
            term: t,
        }
    }

    /// Runs `f` on a thread with a 1 GiB stack: building, encoding and
    /// dropping a deep term recurse.
    fn on_big_stack(f: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test] // Review Focus 1
    fn deeply_nested_terms_do_not_overflow_the_stack() {
        // 15,000 Delay around (con integer 1), inside 15,000 Force: 30,000
        // four-bit tags, under the 16,384-byte cap. Building, encoding and
        // dropping the term recurse too, so the whole body runs on a big stack.
        on_big_stack(|| {
            let c = mainnet().unwrap();
            let hexp = hex::encode(nested_force_delay(15_000).to_flat().unwrap());
            let p = script(&hexp);
            assert!(p.script_bytes <= c.max_script_bytes);
            assert_eq!(
                evaluate(&p, &[], &c, c.eval_cap()).unwrap().outcome,
                Outcome::Int(1.into())
            );
        });
    }

    #[test]
    fn more_than_max_cases_is_a_fault_and_keep_going_stops_early() {
        let c = mainnet().unwrap();
        let p = script(BASE);
        let one = vec![data::int(&2.into()), data::int(&3.into())];
        let too_many = vec![one.clone(); MAX_CASES + 1];
        assert_eq!(
            evaluate_cases(&p, None, &too_many, &c, c.eval_cap()).unwrap_err(),
            Fault::TooManyCases {
                n: 100_001,
                max: 100_000
            }
        );
        // Progress sees every case; keep_going stops after case 2.
        let progress = Progress::new();
        let big = crate::watchdog::Limits {
            case: std::time::Duration::from_secs(1_000),
            total: std::time::Duration::from_secs(1_000),
        };
        progress.new_phase(10, big, std::time::Instant::now());
        let r = evaluate_cases_watched(
            &p,
            None,
            &vec![one; 5],
            &c,
            c.eval_cap(),
            Some(progress.clone()),
            |i, e| {
                assert_eq!(e.outcome, Outcome::Int(5.into()));
                i < 2
            },
        )
        .unwrap();
        assert_eq!(r.len(), 3);
        // Nothing is running; the last case to begin was 10 + 2.
        assert_eq!(
            progress.tripped(std::time::Instant::now() + std::time::Duration::from_secs(1_001)),
            Some(crate::watchdog::Trip { case: Some(12) })
        );
    }

    #[test] // short results are comparable
    fn a_short_result_renders_on_one_line() {
        use uplc::ast::Type;
        let shown = render_constant(&Constant::String("hi there".into()));
        assert_eq!(shown, "(con string \"hi there\")");
        let list = Constant::ProtoList(
            Type::Integer,
            vec![
                Rc::new(Constant::Integer(2.into())),
                Rc::new(Constant::Integer(3.into())),
            ],
        );
        assert_eq!(render_constant(&list), "(con (list integer) [2, 3])");
        // Inside a literal nothing changes: escapes and runs of spaces stay.
        let tricky = Constant::String("a  \"b\n\\ c".into());
        assert_eq!(
            render_constant(&tricky),
            "(con string \"a  \\\"b\\n\\\\ c\")"
        );
        // A non-ASCII character is escaped by the printer, byte by byte.
        let e = render_constant(&Constant::String("caf\u{e9}".into()));
        assert_eq!(e, "(con string \"caf\\xc3\\xa9\")");
        // Through evaluation and `published`: one line, no `?`.
        for (src, want) in [
            ("(program 1.1.0 (con string \"hi\"))", "(con string \"hi\")"),
            (
                "(program 1.1.0 [[(force (builtin mkCons)) (con integer 2)] (con (list integer) [3])])",
                "(con (list integer) [2, 3])",
            ),
            ("(program 1.1.0 (con string \"caf\u{e9}\"))", "(con string \"caf\\xc3\\xa9\")"),
        ] {
            let e = eval_src(src);
            assert_eq!(e.outcome, Outcome::Other(want.into()), "{src}");
        }
        assert_eq!(one_line("a \n\t b\r\n"), "a b");
        // The printer cannot show an ML result: fixed text, no panic.
        let ml = Constant::Bls12_381MlResult(Box::default());
        assert_eq!(
            render_constant(&ml),
            "(con bls12_381_mlresult <not printable>)"
        );
    }

    /// `[mkCons (millerLoop (G1 hash) (G2 hash)) (con (list bls12_381_mlresult) [])]`:
    /// evaluates successfully on mainnet; the crate's printer cannot show the
    /// result.
    fn ml_result_list() -> Program<DeBruijn> {
        let src = "(program 1.1.0 (lam l [[(force (builtin mkCons)) \
            [[(builtin bls12_381_millerLoop) \
              [[(builtin bls12_381_G1_hashToGroup) (con bytestring #00)] (con bytestring #01)]] \
              [[(builtin bls12_381_G2_hashToGroup) (con bytestring #00)] (con bytestring #01)]]] l]))";
        let f = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let empty = Term::Constant(Rc::new(Constant::ProtoList(
            uplc::ast::Type::Bls12_381MlResult,
            vec![],
        )));
        Program {
            version: (1, 1, 0),
            term: Term::Apply {
                function: Rc::new(f.term),
                argument: Rc::new(empty),
            },
        }
    }

    #[test]
    fn a_result_the_printer_cannot_show_is_a_success_never_an_error() {
        let c = mainnet().unwrap();
        // The kit refuses the program at read time: no BLS type may appear
        // in a constant, even an empty list's.
        let flat = ml_result_list().to_flat().unwrap();
        let refused = crate::program::read_program(hex::encode(flat).as_bytes(), &c).unwrap_err();
        assert_eq!(refused.code, "decode");
        // Evaluated anyway (in memory, as `run` does for every case), it
        // succeeds; the crate's printer would panic on the result.
        let e = super::run(
            ml_result_list(),
            c.protocol_major,
            &c.plutus_v3,
            c.eval_cap(),
        );
        assert_eq!(
            e.outcome,
            Outcome::Other("(con (list bls12_381_mlresult) <not printable>)".into())
        );
        // An ML result inside a pair: fixed text, no printer.
        let pair = Constant::ProtoPair(
            uplc::ast::Type::Integer,
            uplc::ast::Type::Bls12_381MlResult,
            Rc::new(Constant::Integer(1.into())),
            Rc::new(Constant::Bls12_381MlResult(Box::default())),
        );
        assert_eq!(
            render_constant(&pair),
            "(con (pair integer bls12_381_mlresult) <not printable>)"
        );
        // It is the size walk that keeps the ML result from the printer,
        // not only the printer's catch.
        assert_eq!(
            constant_too_large(&pair, MAX_RESULT_BYTES, PORTABLE_DATA_DEPTH),
            Some(TooLarge::NotPrintable)
        );
        // Any other printer panic degrades to the same text.
        assert_eq!(
            printed(&Constant::Integer(1.into()), |_| panic!("printer")),
            "(con integer <not printable>)"
        );
        // A panic while converting a successful result is a success too.
        assert_eq!(
            converted(&Term::Constant(Rc::new(Constant::Unit)), |_| panic!(
                "convert"
            )),
            Outcome::Other("(con unit <not printable>)".into())
        );
        assert_eq!(
            converted(&Term::Error, |_| panic!("convert")),
            Outcome::Other("<not printable>".into())
        );
    }

    #[test]
    fn an_evaluator_panic_keeps_its_own_code() {
        let c = mainnet().unwrap();
        // sliceByteString with a start of 2^64 panics inside the crate
        // (measured in release and debug); the node returns an empty bytestring.
        let src =
            "(program 1.1.0 [[[(builtin sliceByteString) (con integer 18446744073709551616)] \
                   (con integer 1)] (con bytestring #0000)])";
        let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let p = script(&hex::encode(p.to_flat().unwrap()));
        let e = evaluate(&p, &[], &c, c.eval_cap()).unwrap();
        assert_eq!(
            e.outcome,
            Outcome::Error {
                code: "evaluator-panic",
                message: "evaluator-panic: the evaluator panicked".into(),
                budget_exceeded: false
            }
        );
        assert!(!EVALUATION_ERROR_CODES.contains(&"evaluator-panic"));
    }

    #[test]
    fn every_error_code_is_the_start_of_its_message() {
        for src in [
            "(program 1.1.0 (error))",
            "(program 1.1.0 [(builtin unIData) (con data (B #00))])",
            "(program 1.1.0 [[(builtin divideInteger) (con integer 1)] (con integer 0)])",
        ] {
            let Outcome::Error { code, message, .. } = eval_src(src).outcome else {
                panic!("{src}")
            };
            assert!(message.starts_with(&format!("{code}: ")), "{message}");
            assert!(EVALUATION_ERROR_CODES.contains(&code), "{code}");
        }
        // The constants other modules match on are the codes the machine's
        // errors map to.
        assert_eq!(
            error_message(&MachineError::EvaluationFailure).0,
            ERROR_TERM
        );
        let over = MachineError::OutOfExError(ExBudget { cpu: -1, mem: 0 });
        assert_eq!(error_message(&over).0, OUT_OF_BUDGET);
        for code in [
            OUT_OF_BUDGET,
            EVALUATOR_PANIC,
            "evaluation-error",
            "never-done",
            "invalid-step-kind",
            "overflow",
            NODE_REJECTS,
        ] {
            assert!(!EVALUATION_ERROR_CODES.contains(&code), "{code}");
        }
        // The crate's own limits raise "overflow": constrData
        // with a tag outside 0..2^64, expModInteger with a base outside
        // ±2^8191 (the node fails there too: the CI differential, PR #125
        // of Ryun1/auto-research-challenge-builder).
        for src in [
            "(program 1.1.0 [[(builtin constrData) (con integer -1)] (con (list data) [])])",
            "(program 1.1.0 [[(builtin constrData) (con integer 18446744073709551616)] (con (list data) [])])",
        ] {
            let Outcome::Error { code, .. } = eval_src(src).outcome else {
                panic!("{src}")
            };
            assert_eq!(code, "overflow", "{src}");
        }
        let base = BigInt::from(1u8) << 8192u32;
        let e = eval_src(&format!(
            "(program 1.1.0 [[[(builtin expModInteger) (con integer {base})] (con integer 1)] (con integer 7)])"
        ));
        assert!(
            matches!(
                e.outcome,
                Outcome::Error {
                    code: "overflow",
                    ..
                }
            ),
            "{:?}",
            e.outcome
        );
    }

    /// The rows of THREAT_MODEL.md's "Known divergences", as the judge
    /// behaves: each row's program and outcome. The node's side
    /// of every row was observed by the CI Haskell differential (run
    /// 47484665294 of PR #125 of `Ryun1/auto-research-challenge-builder`,
    /// Haskell uplc 1.65.0.0; probes in
    /// `differential/divergence/`): rows 1, 2, 6 and row 3 at 2^64 or more
    /// fail on both evaluators; rows 4 and 5 agree; row 3 below -2^63 or in
    /// [2^63, 2^64) returned a value here where the node failed, which the
    /// guard now turns into "node-rejects".
    #[test]
    fn the_documented_divergences_are_what_the_evaluator_does() {
        let code = |src: &str| match eval_src(src).outcome {
            Outcome::Error { code, .. } => code,
            other => panic!("{src}: {other:?}"),
        };
        let two64 = BigInt::from(1u8) << 64u32;
        let neg64 = -two64.clone();
        // Row 1: a constrData tag below 0 or of 2^64 or more is "overflow".
        for n in [&BigInt::from(-1), &two64] {
            assert_eq!(
                code(&format!(
                    "(program 1.1.0 [[(builtin constrData) (con integer {n})] (con (list data) [])])"
                )),
                "overflow",
                "{n}"
            );
        }
        // Row 3: a start or a length of 2^64 or more panics; below -2^63
        // (the crate clamps it to 0) it is "node-rejects", as the node fails
        // there; the guard's own bounds are tested in
        // `slice_outside_the_nodes_int_range_is_node_rejects_and_inside_is_unchanged`.
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer {two64})] \
                 (con integer 1)] (con bytestring #0000)])"
            )),
            "evaluator-panic"
        );
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer 0)] \
                 (con integer {neg64})] (con bytestring #0000)])"
            )),
            NODE_REJECTS
        );
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer 0)] \
                 (con integer {two64})] (con bytestring #0000)])"
            )),
            "evaluator-panic"
        );
        assert_eq!(
            code(&format!(
                "(program 1.1.0 [[[(builtin sliceByteString) (con integer {neg64})] \
                 (con integer 1)] (con bytestring #0000)])"
            )),
            NODE_REJECTS
        );
        // Row 4: a shift or rotation amount outside the signed 64-bit range
        // is an evaluation failure ("error-term"); just inside it is a value.
        let i64_over = BigInt::from(1u8) << 63u32;
        let i64_under = -(BigInt::from(1u8) << 63u32) - 1;
        for b in ["shiftByteString", "rotateByteString"] {
            for n in [&i64_over, &i64_under, &two64, &neg64] {
                assert_eq!(
                    code(&format!(
                        "(program 1.1.0 [[(builtin {b}) (con bytestring #00)] (con integer {n})])"
                    )),
                    "error-term",
                    "{b} {n}"
                );
            }
            for n in [i64::MAX, i64::MIN] {
                let inside = format!(
                    "(program 1.1.0 [[(builtin {b}) (con bytestring #00)] (con integer {n})])"
                );
                assert!(
                    matches!(eval_src(&inside).outcome, Outcome::Bytes(_)),
                    "{inside}"
                );
            }
        }
        // Row 2: a base or an exponent outside [-2^8191, 2^8191 - 1] is
        // "overflow" when the modulus is in [2, 2^8191 - 1]; modulus 1
        // returns 0 first, and a modulus outside [1, 2^8191 - 1] is row 5.
        let ub = (BigInt::from(1u8) << 8191u32) - 1;
        let lb = -(BigInt::from(1u8) << 8191u32);
        let expmod = |b: &BigInt, e: &BigInt, m: &BigInt| {
            format!(
                "(program 1.1.0 [[[(builtin expModInteger) (con integer {b})] \
                 (con integer {e})] (con integer {m})])"
            )
        };
        let (two, seven) = (BigInt::from(2u8), BigInt::from(7u8));
        for (b, e) in [
            (&ub + 1, BigInt::from(1u8)),
            (&lb - 1, BigInt::from(1u8)),
            (two.clone(), &ub + 1),
            (two.clone(), &lb - 1),
        ] {
            assert_eq!(code(&expmod(&b, &e, &seven)), "overflow", "{b} {e}");
        }
        assert_eq!(code(&expmod(&(&ub + 1), &two, &ub)), "overflow");
        assert_eq!(
            eval_src(&expmod(&(&ub + 1), &two, &BigInt::from(1u8))).outcome,
            Outcome::Int(BigInt::from(0u8))
        );
        assert!(matches!(
            eval_src(&expmod(&ub, &ub, &seven)).outcome,
            Outcome::Int(_)
        ));
        // Row 5: a modulus above 2^8191 - 1 is "outside-natural-bounds", an
        // accepted code (also raised for a modulus of 0 or less, where the
        // node fails too).
        let over = &ub + 1;
        assert_eq!(
            code(&expmod(&two, &BigInt::from(1u8), &over)),
            "outside-natural-bounds"
        );
        assert!(EVALUATION_ERROR_CODES.contains(&"outside-natural-bounds"));
        // Row 6: an indexByteString index outside the signed 128-bit range
        // [-2^127, 2^127 - 1] panics; at the range's ends it is the ordinary
        // out-of-bounds error.
        let i128_over = BigInt::from(1u8) << 127u32;
        let i128_under = -(BigInt::from(1u8) << 127u32) - 1;
        let index = |n: &BigInt| {
            format!("(program 1.1.0 [[(builtin indexByteString) (con bytestring #00)] (con integer {n})])")
        };
        for n in [&i128_over, &i128_under] {
            assert_eq!(code(&index(n)), "evaluator-panic", "{n}");
        }
        for n in [i128::MAX, i128::MIN] {
            assert_eq!(
                code(&index(&BigInt::from(n))),
                "bytestring-out-of-bounds",
                "{n}"
            );
        }
        assert!(EVALUATION_ERROR_CODES.contains(&"bytestring-out-of-bounds"));
        assert!(EVALUATION_ERROR_CODES.contains(&"error-term"));
    }

    /// The unguarded evaluation (what the judge returned before the guard).
    fn unguarded_src(src: &str) -> Evaluation {
        let c = mainnet().unwrap();
        let src = src.to_string();
        let params = c.plutus_v3.clone();
        let (protocol, cap) = (c.protocol_major, c.eval_cap());
        let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
        let s = script(&hex::encode(p.to_flat().unwrap()));
        with_programs(&[&s], move |ps| {
            super::run(ps[0].clone(), protocol, &params, cap)
        })
        .unwrap()
    }

    fn slice_src(start: &BigInt, len: &BigInt) -> String {
        format!(
            "(program 1.1.0 [[[(builtin sliceByteString) (con integer {start})] \
             (con integer {len})] (con bytestring #0102)])"
        )
    }

    #[test] // the guard sits exactly at the node's Int bounds
    fn slice_outside_the_nodes_int_range_is_node_rejects_and_inside_is_unchanged() {
        let max = BigInt::from(i64::MAX);
        let min = BigInt::from(i64::MIN);
        let one = BigInt::from(1u8);
        let zero = BigInt::from(0u8);
        let inside = [
            (max.clone(), one.clone()),
            (min.clone(), one.clone()),
            (zero.clone(), max.clone()),
            (zero.clone(), min.clone()),
            (one.clone(), one.clone()),
        ];
        for (start, len) in &inside {
            let src = slice_src(start, len);
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert!(
                matches!(g.outcome, Outcome::Bytes(_)),
                "{src}: {:?}",
                g.outcome
            );
            assert_eq!(g.outcome, u.outcome, "{src}");
            assert_eq!(g.used, u.used, "{src}");
        }
        let outside = [
            (&max + 1, one.clone()),
            (&min - 1, one.clone()),
            (zero.clone(), &max + 1),
            (zero.clone(), &min - 1),
            // The run's other edges: 2^64 - 1 and -2^64 (both returned a
            // value before the guard; the node failed on all four).
            ((BigInt::from(1u8) << 64u32) - 1, one.clone()),
            (zero.clone(), (BigInt::from(1u8) << 64u32) - 1),
            (-(BigInt::from(1u8) << 64u32), one.clone()),
            (zero.clone(), -(BigInt::from(1u8) << 64u32)),
        ];
        for (start, len) in &outside {
            let src = slice_src(start, len);
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert!(
                matches!(u.outcome, Outcome::Bytes(_)),
                "{src}: {:?}",
                u.outcome
            );
            let Outcome::Error {
                code,
                message,
                budget_exceeded,
            } = &g.outcome
            else {
                panic!("{src}: {:?}", g.outcome)
            };
            assert_eq!((*code, *budget_exceeded), (NODE_REJECTS, false), "{src}");
            assert!(message.contains("sliceByteString"), "{message}");
            assert_eq!(g.used, u.used, "cost comes from the unguarded run: {src}");
        }
        assert!(!EVALUATION_ERROR_CODES.contains(&NODE_REJECTS));
    }

    #[test] // dropList at a count near 2^63 (divergence row 14)
    fn a_step_costed_past_i64_max_reports_i64_max_not_a_negative_cost() {
        for n in [
            "9223372036854775807",
            "-9223372036854775809",
            "18446744073709551616",
        ] {
            let src = format!(
                "(program 1.1.0 [(force (builtin nullList)) [[(force (builtin dropList)) \
                 (con integer {n})] (con (list integer) [1, 2, 3])]])"
            );
            let e = eval_src(&src);
            assert!(
                matches!(
                    e.outcome,
                    Outcome::Error {
                        budget_exceeded: true,
                        ..
                    }
                ),
                "{n}: {:?}",
                e.outcome
            );
            assert_eq!(e.used.cpu, i64::MAX, "{n}");
            assert!(e.used.mem >= 0, "{n}: {:?}", e.used);
        }
        // A small count still costs what it costs.
        let e = eval_src(
            "(program 1.1.0 [(force (builtin nullList)) [[(force (builtin dropList)) \
             (con integer 1)] (con (list integer) [1, 2, 3])]])",
        );
        assert_eq!((e.used.cpu, e.used.mem), (337_201, 1_036));
    }

    #[test] // no twin without the builtin, nor after an error
    fn the_twin_runs_only_for_a_value_from_a_program_holding_a_guarded_builtin() {
        let parse = |src: &str| uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        // No sliceByteString anywhere: no twin, for the toy programs too.
        for hex_prog in [BASE, FAST, PARTIAL, CONSTANT] {
            let s = script(hex_prog);
            let none = with_programs(&[&s], |ps| twin_of(&ps[0]).unwrap().is_none()).unwrap();
            assert!(none, "{hex_prog}");
        }
        assert!(twin_of(&parse(
            "(program 1.1.0 [(builtin indexByteString) (con bytestring #00)])"
        ))
        .unwrap()
        .is_none());
        assert!(
            twin_of(&parse(&slice_src(&BigInt::from(0u8), &BigInt::from(1u8))))
                .unwrap()
                .is_some()
        );
        // The unguarded run errors: that error stands, no twin, no
        // node-rejects (the slice call in it would be rejected).
        let src = "(program 1.1.0 [(lam x (error)) [[[(builtin sliceByteString) \
                   (con integer 9223372036854775808)] (con integer 1)] (con bytestring #0102)]])";
        let g = eval_src(src);
        assert!(
            matches!(
                g.outcome,
                Outcome::Error {
                    code: "error-term",
                    ..
                }
            ),
            "{src}: {:?}",
            g.outcome
        );
        assert_eq!(g.used, unguarded_src(src).used);
    }

    #[test] // the guard term is closed, so it may land anywhere
    fn the_guard_holds_under_binders_passed_around_and_partially_applied() {
        let two63 = BigInt::from(1u8) << 63u32;
        // The builtin passed as a value, partially applied, then saturated
        // under two binders whose variables it receives.
        for (start, rejected) in [(BigInt::from(1u8), false), (two63, true)] {
            let src = format!(
                "(program 1.1.0 [[[(lam f [(lam g (lam x (lam y [[g x] y]))) \
                 [f (con integer {start})]]) (builtin sliceByteString)] (con integer 1)] \
                 (con bytestring #010203)])"
            );
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert_eq!(g.used, u.used, "{src}");
            if rejected {
                assert!(
                    matches!(
                        g.outcome,
                        Outcome::Error {
                            code: NODE_REJECTS,
                            ..
                        }
                    ),
                    "{src}: {:?}",
                    g.outcome
                );
            } else {
                assert_eq!(g.outcome, Outcome::Bytes(vec![2]), "{src}");
                assert_eq!(g.outcome, u.outcome);
            }
        }
        // Inside a case branch over a constr, its arguments the variables of
        // the enclosing lambdas (de Bruijn indices left unshifted).
        for (start, rejected) in [(1i128, false), (-(1i128 << 63) - 1, true)] {
            let src = format!(
                "(program 1.1.0 [[(lam a (lam b (case (constr 0 a) \
                 (lam v [[[(builtin sliceByteString) v] b] (con bytestring #0a0b0c)])))) \
                 (con integer {start})] (con integer 2)])"
            );
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert_eq!(g.used, u.used, "{src}");
            if rejected {
                assert!(
                    matches!(
                        g.outcome,
                        Outcome::Error {
                            code: NODE_REJECTS,
                            ..
                        }
                    ),
                    "{src}: {:?}",
                    g.outcome
                );
            } else {
                assert_eq!(g.outcome, Outcome::Bytes(vec![0x0b, 0x0c]), "{src}");
                assert_eq!(g.outcome, u.outcome);
            }
        }
    }

    #[test] // A guarded builtin returned unsaturated is a value, as on the node
    fn a_partially_applied_out_of_range_slice_returned_as_the_result_is_a_value() {
        // The node, too, returns the partial application: its arguments are
        // only converted when the call is saturated.
        for args in [
            "(con integer 9223372036854775808)",
            "(con integer 9223372036854775808)] (con integer 1)",
        ] {
            let open = "[".repeat(args.matches("(con").count());
            let src = format!("(program 1.1.0 {open}(builtin sliceByteString) {args}])");
            let (g, u) = (eval_src(&src), unguarded_src(&src));
            assert!(
                !matches!(g.outcome, Outcome::Error { .. }),
                "{src}: {:?}",
                g.outcome
            );
            assert_eq!((&g.outcome, g.used), (&u.outcome, u.used), "{src}");
        }
    }

    #[test] // The guard's substitution holds on a term nested near the reader's limit
    fn the_guard_holds_on_a_deeply_nested_term() {
        let c = mainnet().unwrap();
        let build = |start: &'static str| {
            std::thread::Builder::new()
                .stack_size(512 << 20)
                .spawn(move || {
                    let src = format!(
                        "(program 1.1.0 [[[(builtin sliceByteString) (con integer {start})] \
                         (con integer 1)] (con bytestring #0102)])"
                    );
                    let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
                    let mut t = p.term;
                    // 12,000 force/delay pairs: 24,000 levels, under the
                    // reader's 32,768.
                    for _ in 0..12_000 {
                        t = Term::Force(Rc::new(Term::Delay(Rc::new(t))));
                    }
                    let hex = hex::encode(
                        Program {
                            version: p.version,
                            term: t,
                        }
                        .to_flat()
                        .unwrap(),
                    );
                    script(&hex)
                })
                .unwrap()
                .join()
                .unwrap()
        };
        let inside = evaluate(&build("0"), &[], &c, c.eval_cap()).unwrap();
        assert_eq!(inside.outcome, Outcome::Bytes(vec![1]));
        let outside = evaluate(&build("9223372036854775808"), &[], &c, c.eval_cap()).unwrap();
        assert!(
            matches!(
                outside.outcome,
                Outcome::Error {
                    code: NODE_REJECTS,
                    ..
                }
            ),
            "{:?}",
            outside.outcome
        );
        assert_eq!(inside.used, outside.used);
    }

    #[test] // The twin's budget can never be what stops it
    fn the_twins_budget_covers_the_guards_worst_overhead() {
        // Derivation. A twin costs what the unguarded run cost (at most
        // eval_cap, or the twin would not run) plus the guard's own steps,
        // once per call of a guarded builtin. The cheapest call a program can
        // make is a variable bound to the partially applied builtin, applied
        // to one more argument: [f b]. So the worst ratio twin/unguarded is a
        // program made of nothing but such calls, (guarded call)/(plain call),
        // measured here as the cost of 10 extra calls in each run. The twin's
        // budget must exceed eval_cap times that ratio, for cpu and for mem.
        let c = mainnet().unwrap();
        let params = c.plutus_v3.clone();
        let (protocol, cap) = (c.protocol_major, c.eval_cap());
        let costs = |calls: usize| {
            let src = format!(
                "(program 1.1.0 [(lam f {}(con bytestring #00){}) \
                 [[(builtin sliceByteString) (con integer 0)] (con integer 1)]])",
                "[f ".repeat(calls),
                "]".repeat(calls)
            );
            let p = uplc::parser::program(&src).unwrap().to_debruijn().unwrap();
            let s = script(&hex::encode(p.to_flat().unwrap()));
            let params = params.clone();
            with_programs(&[&s], move |ps| {
                let plain = super::run(ps[0].clone(), protocol, &params, cap).used;
                let (twin, _) = twin_of(&ps[0]).unwrap().unwrap();
                let largest = twin_budget();
                let twin = super::run(twin, protocol, &params, largest).used;
                (plain, twin)
            })
            .unwrap()
        };
        let ((p1, t1), (p11, t11)) = (costs(1), costs(11));
        let ratio = |plain: i64, twin: i64| twin as f64 / plain as f64;
        let cpu = ratio(p11.cpu - p1.cpu, t11.cpu - t1.cpu);
        let mem = ratio(p11.mem - p1.mem, t11.mem - t1.mem);
        assert!(cpu > 1.0 && mem > 1.0, "{cpu} {mem}");
        let max = twin_budget();
        // Twice the worst ratio, for the twin's fixed overhead and margin.
        assert!(
            max.cpu as f64 >= 2.0 * cpu * cap.cpu as f64,
            "cpu ratio {cpu}"
        );
        assert!(
            max.mem as f64 >= 2.0 * mem * cap.mem as f64,
            "mem ratio {mem}"
        );
        eprintln!(
            "guard overhead: cpu x{cpu:.2}, mem x{mem:.2}; budget/cap: cpu x{}, mem x{}",
            max.cpu / cap.cpu,
            max.mem / cap.mem
        );
    }

    /// The longest run of decimal digits in `s`.
    fn longest_digit_run(s: &str) -> usize {
        s.split(|c: char| !c.is_ascii_digit())
            .map(str::len)
            .max()
            .unwrap_or(0)
    }

    #[test] // a result with many 400-digit integers
    fn a_large_constant_is_rendered_without_the_printer() {
        use pallas_primitives::conway::PlutusData as Pd;
        use uplc::ast::Type;
        // 400 references to one Data integer of 128 KiB, in a (list data).
        let big: BigInt = BigInt::from(1u8) << (8 * 128 * 1024);
        let d = Rc::new(Constant::Data(uplc::ast::Data::integer(big.clone())));
        assert!(matches!(
            &*d,
            Constant::Data(Pd::BigInt(uplc::BigInt::BigUInt(_)))
        ));
        let list = Constant::ProtoList(Type::Data, vec![d.clone(); 400]);
        let shown = render_constant(&list);
        assert_eq!(shown, "(con (list data) <over 4096 bytes>)");
        // Had the printer run, the integer's 315,653 digits would be in it.
        assert!(longest_digit_run(&shown) <= 4, "{shown}");
        // One such integer alone, inside Data or as a constant, and a negative one.
        assert_eq!(render_constant(&d), "(con data <over 4096 bytes>)");
        assert_eq!(
            render_constant(&Constant::Integer(big.clone())),
            "(con integer <over 4096 bytes>)"
        );
        let neg = Constant::Data(uplc::ast::Data::integer(-big));
        assert_eq!(render_constant(&neg), "(con data <over 4096 bytes>)");
        // A long list of small items stops at the bound, as do pairs and strings.
        let seven = Rc::new(Constant::Integer(7.into()));
        let many = Constant::ProtoList(Type::Integer, vec![seven; 1_000_000]);
        assert_eq!(
            render_constant(&many),
            "(con (list integer) <over 4096 bytes>)"
        );
        let s = Rc::new(Constant::String("9".repeat(5_000)));
        let pair = Constant::ProtoPair(Type::String, Type::String, s.clone(), s);
        let shown = render_constant(&pair);
        assert_eq!(shown, "(con (pair string string) <over 4096 bytes>)");
        // Data nested past the portable depth is named as such.
        let mut deep = uplc::ast::Data::integer(1.into());
        for _ in 0..300 {
            deep = uplc::ast::Data::list(vec![deep]);
        }
        let deep = Constant::Data(deep);
        assert_eq!(render_constant(&deep), "(con data <over 256 levels deep>)");
        // Small constants still go through the printer.
        let five = Rc::new(Constant::Data(data::int(&5.into())));
        let small = Constant::ProtoList(Type::Data, vec![five; 3]);
        assert_eq!(render_constant(&small), "(con (list data) [I 5, I 5, I 5])");
        assert!(render_constant(&small).contains('5'));
    }

    #[test]
    fn the_size_walk_counts_every_integer_by_its_length() {
        use uplc::ast::Type;
        let data_int = |bytes: u32| {
            Rc::new(Constant::Data(uplc::ast::Data::integer(
                BigInt::from(1u8) << (8 * bytes as usize),
            )))
        };
        // 1 node for the list, 1 for each item's Data, 1 for each integer
        // node plus its bytes: 2 items of 2,000-byte bignums (2,001 bytes
        // each) fit; 3 do not.
        let two = Constant::ProtoList(Type::Data, vec![data_int(2_000); 2]);
        assert_eq!(constant_too_large(&two, MAX_RESULT_BYTES, 256), None);
        let three = Constant::ProtoList(Type::Data, vec![data_int(2_000); 3]);
        assert_eq!(
            constant_too_large(&three, MAX_RESULT_BYTES, 256),
            Some(TooLarge::Bytes)
        );
        // Exactly at the bound is shown; one more is not.
        let b = |n: usize| Constant::ByteString(vec![0; n]);
        assert_eq!(constant_too_large(&b(4_095), 4_096, 256), None);
        assert_eq!(
            constant_too_large(&b(4_096), 4_096, 256),
            Some(TooLarge::Bytes)
        );
    }
}
