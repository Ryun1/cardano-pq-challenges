//! Reading a submitted program: hex text to flat bytes to a decoded Plutus V3
//! program that passes the static checks the Cardano node makes at protocol
//! version 11, or a precise refusal.
//!
//! The rules, and the plutus 1.65.0.0 source lines they come from, are in
//! `cost-model/NODE_LIMITS.md`. In short, the `uplc` crate's decoder accepts
//! programs the node refuses, so the judge adds the node's checks:
//! - before the crate decodes anything, a hand-written, bounds-checked reading
//!   of the flat bytes (module `wire`) refuses builtin tags the node or the
//!   evaluator lacks, numbers that do not fit 64 bits, constant type headers
//!   that are too long or have tags left over, and `Data` constants whose CBOR
//!   the node's `Data` decoder refuses;
//! - after decoding, `check_program` checks the version, `constr`/`case` in
//!   1.0.0, the builtin allowlist, `constr` widths, type headers, free
//!   variables and the integer and bytestring bounds of every constant.
//!
//! The crate's decoder indexes its buffer without bounds checks and recurses
//! once per nested term, and dropping a decoded tree recurses too. So the
//! crate only ever decodes inside [`guarded`] (a thread with a 1 GiB stack,
//! under `catch_unwind`), the `wire` reading first refuses programs nested
//! deeper than [`MAX_TERM_DEPTH`] terms or [`MAX_DATA_DEPTH`] Data containers,
//! and no decoded tree ever leaves the guarded thread: [`Checked`] holds the
//! bytes, and [`with_programs`] re-decodes them on a guarded thread, runs the
//! caller's closure there and drops the trees there.
//!
//! A refusal's detail is public. It is built only from fixed text in this
//! file, numbers and single bytes shown as hex: never from text a crate error,
//! a pretty-printer or a panic produced, which can quote the submission.

use crate::costs::Costs;
use pallas_codec::flat::de::{Decoder, Error as FlatError};
use pallas_codec::flat::filler::Filler;
use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use uplc::ast::{Constant, DeBruijn, Program, Term, Type};
use uplc::PlutusData;

/// The most fields a `constr` may have from protocol version 11.
pub const MAX_CONSTR_FIELDS: usize = 1024;
/// The most type tags a constant's type may have from protocol version 11.
pub const MAX_TYPE_TAGS: usize = 32;
/// Integers lie in [−2^262143, 2^262143 − 1].
pub const INTEGER_BOUND_BITS: u32 = 262_143;
/// The longest bytestring a builtin accepts.
pub const MAX_BYTESTRING: usize = 65_536;

/// The deepest term nesting the judge reads (the top term is depth 1): a
/// judge rule, stricter than the node. The 16,384-byte cap already implies it
/// (four bits per level at least: 2 × 16,384); the `wire` reading enforces it
/// anyway, in case the cap changes. Measured in a debug build on a 1 GiB
/// stack, decoding first overflows at about 168,000 nested `constr`s, the
/// drop and a trivial evaluation deeper still: this is under a quarter of
/// that. See `cost-model/NODE_LIMITS.md`.
pub const MAX_TERM_DEPTH: usize = 32_768;
/// The deepest nesting of arrays, maps and constructor fields inside one
/// `Data` constant the judge reads: a judge rule, stricter than the node.
/// Implied by the cap too (one byte per level at least); measured in a debug
/// build on a 1 GiB stack, decoding first overflows at about 104,000 nested
/// maps.
pub const MAX_DATA_DEPTH: usize = 16_384;

/// The stack of the thread [`guarded`] runs its closure on. Reserved lazily:
/// only the pages a deep program touches are ever committed.
const GUARDED_STACK_BYTES: usize = 1 << 30;
/// Refusal details are public: at most this many characters.
const DETAIL_CHARS: usize = 200;

/// Why a program is refused: a stable code and a short, printable detail.
///
/// Details appear next to a stranger's submission in public, so they never
/// hold control characters, are at most 200 characters long, and are built
/// only from fixed text, numbers and single bytes shown as hex.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub code: &'static str,
    pub detail: String,
}

impl Refusal {
    fn new(code: &'static str, detail: impl AsRef<str>) -> Refusal {
        Refusal {
            code,
            detail: printable(detail.as_ref()),
        }
    }
}

/// `s` as published text (`text::published`), cut to `DETAIL_CHARS`.
fn printable(s: &str) -> String {
    crate::text::published(s, DETAIL_CHARS)
}

/// A program that passed every check. Holds bytes, not a tree: cheap to clone, Send, safe to drop anywhere.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The bare flat bytes the hex text holds.
    pub flat: Vec<u8>,
    /// `flat.len()`.
    pub script_bytes: usize,
    pub version: (usize, usize, usize),
}

/// A judge-side failure — never the submission's fault.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// The guarded thread could not be started.
    Spawn(String),
    /// Code on the guarded thread panicked: the panic's first line, at most
    /// 200 printable characters. It may quote a submission: never publish it.
    Panicked(String),
    /// `eval::evaluate_cases` was given more than `eval::MAX_CASES` cases
    /// (`n` of them): the caller's error. Numbers only: safe to publish.
    TooManyCases { n: usize, max: usize },
    /// The guarded twin run (`eval`'s GUARDS) did something other than return a
    /// value or fail at a guard: it panicked, ran out of its budget, failed
    /// elsewhere, or a guard term did not parse. Fixed text only.
    Guard(String),
}

/// Hex text → bytes. Accepts [0-9a-fA-F] and ASCII space, \t, \n, \r anywhere; refuses a UTF-8 BOM ("bom"), any other byte ("hex", detail names the byte offset and the byte as 0xNN), an odd digit count ("hex") and no digits ("empty").
pub fn parse_hex(text: &[u8]) -> Result<Vec<u8>, Refusal> {
    if text.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(Refusal::new(
            "bom",
            "the file starts with a UTF-8 byte-order mark (bytes EF BB BF); save it without one",
        ));
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let mut high: Option<u8> = None;
    let mut digits = 0usize;
    for (offset, &b) in text.iter().enumerate() {
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            b' ' | b'\t' | b'\n' | b'\r' => continue,
            _ => {
                return Err(Refusal::new(
                    "hex",
                    format!("byte 0x{b:02x} at offset {offset} is not a hex digit or whitespace"),
                ))
            }
        };
        digits += 1;
        match high.take() {
            None => high = Some(nibble),
            Some(h) => out.push((h << 4) | nibble),
        }
    }
    if digits == 0 {
        return Err(Refusal::new("empty", "the file holds no hex digits"));
    }
    if high.is_some() {
        return Err(Refusal::new(
            "hex",
            format!("the file holds an odd number of hex digits ({digits})"),
        ));
    }
    Ok(out)
}

/// The refusal code of a failure of the judge itself while reading a
/// program (a panic, or no thread): never the program's fault. Callers
/// turn it into an infrastructure failure.
pub const JUDGE_FAULT: &str = "judge-fault";
/// The refusal code of a program over the size cap, or of a program file
/// over [`MAX_PROGRAM_FILE`].
pub const TOO_LARGE: &str = "too-large";
/// A program file larger than this cannot hold 16,384 bytes of flat in any
/// sane layout; it is refused without being read in full.
pub const MAX_PROGRAM_FILE: u64 = 1 << 20;

/// The refusal of a program file over [`MAX_PROGRAM_FILE`] bytes, for a
/// program cap of `max_script_bytes` bytes of flat.
pub fn file_too_large(max_script_bytes: usize) -> Refusal {
    Refusal::new(
        TOO_LARGE,
        format!(
            "the file is over {MAX_PROGRAM_FILE} bytes; a program is at most {max_script_bytes} bytes of flat"
        ),
    )
}

/// parse_hex, then in order: CBOR bytestring header (first byte 0x40..=0x5f: "cbor-wrapped", pointing at `uplc-judge import`), size cap
/// (> max_script_bytes: "too-large", checked before decoding), decode ("decode"), bytes left after the flat filler ("trailing-bytes"), check_program.
///
/// Before the crate decodes, the `wire` reading refuses what the node's
/// decoder refuses and the crate's does not ("builtin", "type-header" or
/// "decode") and programs nested too deep ("too-deep"). A failure of the
/// judge itself (a panic, or no thread) is "judge-fault". Everything after
/// the size cap runs on a guarded thread, and the decoded tree is dropped there.
pub fn read_program(text: &[u8], costs: &Costs) -> Result<Checked, Refusal> {
    let flat = parse_hex(text)?;
    if let Some(&b) = flat.first().filter(|b| (0x40..=0x5f).contains(*b)) {
        return Err(Refusal::new(
            "cbor-wrapped",
            format!(
                "the first byte, 0x{b:02x}, is a CBOR bytestring header: the file must hold bare \
                 flat; convert it with `uplc-judge import`"
            ),
        ));
    }
    if flat.len() > costs.max_script_bytes {
        return Err(Refusal::new(
            TOO_LARGE,
            format!(
                "the program is {} bytes of flat; the cap is {} bytes",
                flat.len(),
                costs.max_script_bytes
            ),
        ));
    }
    let bytes = flat.clone();
    // The tree is dropped inside the closure; only the version leaves.
    match guarded(move || decode_and_check(&bytes).map(|p| p.version)) {
        Err(fault) => Err(fault_refusal(&fault)),
        Ok(Err(refusal)) => Err(refusal),
        Ok(Ok(version)) => Ok(Checked {
            script_bytes: flat.len(),
            flat,
            version,
        }),
    }
}

/// A judge failure as a refusal. The panic message is not used: it can quote
/// the submission (it goes to stderr through the panic hook).
fn fault_refusal(fault: &Fault) -> Refusal {
    let (what, phase) = match fault {
        Fault::Spawn(_) => ("the judge could not start its decoding thread", "reading"),
        Fault::Panicked(_) => ("the judge's decoder panicked", "reading"),
        Fault::TooManyCases { .. } => ("the judge was given too many cases", "reading"),
        // Raised while evaluating, never while reading: named for completeness.
        Fault::Guard(_) => ("the judge's guarded twin run failed", "evaluating"),
    };
    Refusal::new(
        JUDGE_FAULT,
        format!("{what} while {phase} this program: a failure of the judge, not of the submission"),
    )
}

/// Re-decodes each program on one guarded (big-stack) thread, runs `f` there, and drops the trees there.
/// `f` gets the programs in the order given. A panic inside `f` is Err(Fault::Panicked(first line, ≤ 200 printable chars)).
///
/// Each program is read again with every check `read_program` makes, so a
/// hand-built `Checked` that does not pass is a `Fault::Panicked`, never an
/// overflow.
pub fn with_programs<R: Send + 'static>(
    cs: &[&Checked],
    f: impl FnOnce(&[Program<DeBruijn>]) -> R + Send + 'static,
) -> Result<R, Fault> {
    let flats: Vec<Vec<u8>> = cs.iter().map(|c| c.flat.clone()).collect();
    guarded(move || {
        let programs: Vec<Program<DeBruijn>> = flats
            .iter()
            .enumerate()
            .map(|(i, flat)| match decode_and_check(flat) {
                Ok(p) => p,
                Err(r) => panic!(
                    "with_programs: Checked program {i} does not pass ({})",
                    r.code
                ),
            })
            .collect();
        f(&programs)
    })
}

/// Everything after the size cap. Runs on the guarded thread.
fn decode_and_check(bytes: &[u8]) -> Result<Program<DeBruijn>, Refusal> {
    wire::check(bytes)?;
    let mut d = Decoder::new(bytes);
    // Not `Program::decode`: it goes through `Term::decode_debug`, whose error
    // quotes every constant read so far, and whose frames are larger.
    let program = decode_program(&mut d).map_err(|e| crate_refusal(&e, d.pos))?;
    d.decode::<Filler>().map_err(|e| crate_refusal(&e, d.pos))?;
    if d.pos != bytes.len() || d.used_bits != 0 {
        let extra = bytes.len().saturating_sub(d.pos);
        return Err(Refusal::new(
            "trailing-bytes",
            format!("{extra} byte(s) follow the end of the program; the node refuses them"),
        ));
    }
    check_program(&program)?;
    Ok(program)
}

fn decode_program(d: &mut Decoder) -> Result<Program<DeBruijn>, FlatError> {
    let version = (d.decode()?, d.decode()?, d.decode()?);
    let term = d.decode::<Term<DeBruijn>>()?;
    Ok(Program { version, term })
}

/// A crate decode error as a fixed classification and a position: the
/// error's own text can quote the submission.
fn crate_refusal(e: &FlatError, pos: usize) -> Refusal {
    let what = match e {
        FlatError::EndOfBuffer | FlatError::NotEnoughBytes(_) | FlatError::NotEnoughBits(_) => {
            "the flat encoding ends early".to_string()
        }
        FlatError::BufferNotByteAligned => {
            "a bytestring does not start on a byte boundary".to_string()
        }
        FlatError::DecodeUtf8(_) => "a string constant is not valid UTF-8".to_string(),
        FlatError::DecodeChar(_) => "a character is not a Unicode scalar value".to_string(),
        FlatError::UnknownTermConstructor(tag, ..) => format!("unknown term tag {tag}"),
        FlatError::IncorrectNumBits | FlatError::Message(_) => {
            "the evaluator's decoder refuses a constant (for example a Value that is not \
             canonical, or Data it cannot read)"
                .to_string()
        }
    };
    Refusal::new("decode", format!("{what} (near byte {pos})"))
}

/// Version 1.0.0 or 1.1.0 ("version"); constr/case in a 1.0.0 program ("constr-case-in-1.0.0"); builtin tag outside 0..=88 ∪ 92..=100 ("builtin");
/// constr with more than MAX_CONSTR_FIELDS fields ("constr-fields"); a constant whose type header exceeds MAX_TYPE_TAGS ("type-header");
/// any integer constant outside [−2^262143, 2^262143 − 1] ("integer-bound"), any bytestring constant over 65,536 bytes ("bytestring-bound"), Data constants included.
///
/// Also a variable not bound by an enclosing lambda ("free-variable"),
/// outside `constr` and `case` as the node's `checkScope` looks. The walk uses
/// an explicit stack, so any depth is safe on any thread.
pub fn check_program(p: &Program<DeBruijn>) -> Result<(), Refusal> {
    let (major, minor, patch) = p.version;
    if p.version != (1, 0, 0) && p.version != (1, 1, 0) {
        return Err(Refusal::new(
            "version",
            format!("program version {major}.{minor}.{patch}: Plutus V3 accepts 1.0.0 and 1.1.0"),
        ));
    }
    let before_constr = p.version == (1, 0, 0);
    let constr_case = |what: &str| {
        Refusal::new(
            "constr-case-in-1.0.0",
            format!("'{what}' needs program version 1.1.0; this program is 1.0.0"),
        )
    };
    // (term, lambdas around it, whether the node's scope check reaches it)
    let mut todo: Vec<(&Term<DeBruijn>, usize, bool)> = vec![(&p.term, 0, true)];
    while let Some((term, depth, scoped)) = todo.pop() {
        match term {
            Term::Var(v) => {
                let i = v.inner();
                if scoped && (i == 0 || i > depth) {
                    return Err(Refusal::new(
                        "free-variable",
                        format!(
                            "variable index {i} under {depth} lambda(s) is free: the node \
                             refuses a script with a free variable"
                        ),
                    ));
                }
            }
            Term::Delay(t) | Term::Force(t) => todo.push((t.as_ref(), depth, scoped)),
            Term::Lambda { body, .. } => todo.push((body.as_ref(), depth + 1, scoped)),
            Term::Apply { function, argument } => {
                todo.push((argument.as_ref(), depth, scoped));
                todo.push((function.as_ref(), depth, scoped));
            }
            Term::Constant(c) => check_constant(c)?,
            Term::Error => {}
            Term::Builtin(f) => {
                let tag = *f as u8;
                if !builtin_allowed(tag) {
                    return Err(builtin_refusal(tag));
                }
            }
            Term::Constr { fields, .. } => {
                if before_constr {
                    return Err(constr_case("constr"));
                }
                if fields.len() > MAX_CONSTR_FIELDS {
                    return Err(Refusal::new(
                        "constr-fields",
                        format!(
                            "a constr has {} fields; the node allows at most {MAX_CONSTR_FIELDS} \
                             from protocol version 11",
                            fields.len()
                        ),
                    ));
                }
                todo.extend(fields.iter().rev().map(|f| (f, depth, false)));
            }
            Term::Case { constr, branches } => {
                if before_constr {
                    return Err(constr_case("case"));
                }
                todo.extend(branches.iter().rev().map(|b| (b, depth, false)));
                todo.push((constr.as_ref(), depth, false));
            }
        }
    }
    Ok(())
}

/// Builtin tags (the node's flat numbering) the judge accepts: every PlutusV3
/// builtin at protocol version 11 except the three array builtins (89–91),
/// which the `uplc` crate cannot run.
pub fn builtin_allowed(tag: u8) -> bool {
    tag <= 88 || (92..=100).contains(&tag)
}

fn builtin_refusal(tag: u8) -> Refusal {
    let why = if (89..=91).contains(&tag) {
        "an array builtin, which the judge's evaluator cannot run"
    } else {
        "no such builtin at protocol version 11"
    };
    Refusal::new("builtin", format!("builtin tag {tag} is refused: {why}"))
}

/// The type-header size and the bounds of one constant, without recursion.
fn check_constant(c: &Constant) -> Result<(), Refusal> {
    if header_tags(c) > MAX_TYPE_TAGS {
        return Err(Refusal::new(
            "type-header",
            format!(
                "a constant's type has more than {MAX_TYPE_TAGS} type tags; the node allows at \
                 most {MAX_TYPE_TAGS} from protocol version 11"
            ),
        ));
    }
    let mut todo = vec![c];
    while let Some(c) = todo.pop() {
        match c {
            Constant::Integer(i) => check_integer(i)?,
            Constant::ByteString(b) => check_bytestring(b.len())?,
            Constant::ProtoList(_, items) => todo.extend(items.iter().map(|x| x.as_ref())),
            Constant::ProtoPair(_, _, a, b) => {
                todo.push(a.as_ref());
                todo.push(b.as_ref());
            }
            Constant::Data(d) => check_data(d)?,
            _ => {}
        }
    }
    Ok(())
}

/// The node's `defaultUniSize` of a constant's type: its number of flat type
/// tags. Stops counting once past `MAX_TYPE_TAGS`.
fn header_tags(c: &Constant) -> usize {
    let (mut n, mut todo): (usize, Vec<&Type>) = match c {
        Constant::ProtoList(t, _) => (2, vec![t]),
        Constant::ProtoPair(a, b, _, _) => (3, vec![a, b]),
        _ => (1, vec![]),
    };
    while let Some(t) = todo.pop() {
        if n > MAX_TYPE_TAGS {
            break;
        }
        match t {
            Type::List(a) => {
                n += 2;
                todo.push(a);
            }
            Type::Pair(a, b) => {
                n += 3;
                todo.push(a);
                todo.push(b);
            }
            _ => n += 1,
        }
    }
    n
}

fn check_integer(i: &num_bigint::BigInt) -> Result<(), Refusal> {
    let magnitude = i.magnitude();
    let bits = magnitude.bits();
    let limit = u64::from(INTEGER_BOUND_BITS);
    let inside = match i.sign() {
        // −2^262143 itself is inside: 262,144 bits, all but the top one zero.
        num_bigint::Sign::Minus => {
            bits <= limit || (bits == limit + 1 && magnitude.trailing_zeros() == Some(limit))
        }
        _ => bits <= limit,
    };
    if inside {
        Ok(())
    } else {
        Err(integer_refusal(bits))
    }
}

fn integer_refusal(bits: u64) -> Refusal {
    Refusal::new(
        "integer-bound",
        format!("an integer of {bits} bits is outside the node's bounds [-2^262143, 2^262143 - 1]"),
    )
}

fn check_bytestring(len: usize) -> Result<(), Refusal> {
    if len > MAX_BYTESTRING {
        return Err(Refusal::new(
            "bytestring-bound",
            format!(
                "a bytestring of {len} bytes is longer than the node's bound of {MAX_BYTESTRING}"
            ),
        ));
    }
    Ok(())
}

/// The same integer and bytestring bounds over a Data value (used on evaluation arguments).
pub fn check_data(d: &PlutusData) -> Result<(), Refusal> {
    let mut todo = vec![d];
    while let Some(d) = todo.pop() {
        match d {
            PlutusData::Constr(c) => todo.extend(c.fields.iter()),
            PlutusData::Map(pairs) => {
                for (k, v) in pairs.iter() {
                    todo.push(k);
                    todo.push(v);
                }
            }
            PlutusData::Array(items) => todo.extend(items.iter()),
            // A CBOR integer: at most 65 bits.
            PlutusData::BigInt(uplc::BigInt::Int(_)) => {}
            // BigUInt n is n and BigNInt n is −1 − n: both inside the bounds
            // exactly when n < 2^262143.
            PlutusData::BigInt(uplc::BigInt::BigUInt(n) | uplc::BigInt::BigNInt(n)) => {
                let bits = big_endian_bits(n);
                if bits > u64::from(INTEGER_BOUND_BITS) {
                    return Err(integer_refusal(bits));
                }
            }
            PlutusData::BoundedBytes(b) => check_bytestring(b.len())?,
        }
    }
    Ok(())
}

/// The bit length of an unsigned big-endian magnitude.
fn big_endian_bits(be: &[u8]) -> u64 {
    match be.iter().position(|&b| b != 0) {
        None => 0,
        Some(i) => (be.len() - i - 1) as u64 * 8 + u64::from(8 - be[i].leading_zeros()),
    }
}

/// Runs `f` on a thread with a 1 GiB stack under catch_unwind. A panic is
/// `Fault::Panicked` (its first line, at most 200 printable characters); a
/// thread that cannot start is `Fault::Spawn`.
pub fn guarded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Fault> {
    let handle = std::thread::Builder::new()
        .name("uplc-guarded".into())
        .stack_size(GUARDED_STACK_BYTES)
        .spawn(move || panic::catch_unwind(AssertUnwindSafe(f)))
        .map_err(|e| Fault::Spawn(printable(&e.to_string())))?;
    match handle.join() {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(payload)) | Err(payload) => {
            let message = panic_message(payload.as_ref());
            Err(Fault::Panicked(printable(
                message.lines().next().unwrap_or(""),
            )))
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic without a message".to_string()
    }
}

/// A second, bounds-checked reading of the flat bytes that applies the
/// node's decoder rules the crate's decoder does not. It follows the same
/// grammar, holds no recursion over terms, and stops at the end of the term:
/// the filler and trailing bytes are left to the main decode.
mod wire {
    use super::{
        builtin_allowed, builtin_refusal, Refusal, MAX_DATA_DEPTH, MAX_TERM_DEPTH, MAX_TYPE_TAGS,
    };

    pub(super) fn check(bytes: &[u8]) -> Result<(), Refusal> {
        let mut r = Reader {
            buf: bytes,
            pos: 0,
            used: 0,
        };
        // The version: three naturals. Each must fit the crate's 64-bit word.
        for _ in 0..3 {
            r.word()?;
        }
        // Each entry carries the nesting depth of the term(s) it reads: the
        // depth the crate's decoder recurses to, and later the drop.
        enum Todo {
            Term(usize),
            /// The rest of a list of terms: a 1 bit then a term, or a 0 bit.
            List(usize),
        }
        let mut todo = vec![Todo::Term(1)];
        while let Some(next) = todo.pop() {
            match next {
                Todo::List(depth) => {
                    if r.bit()? {
                        todo.push(Todo::List(depth));
                        todo.push(Todo::Term(depth));
                    }
                }
                Todo::Term(depth) => {
                    if depth > MAX_TERM_DEPTH {
                        return Err(Refusal::new(
                            "too-deep",
                            format!(
                                "terms are nested more than {MAX_TERM_DEPTH} deep (at byte {}); \
                                 the judge reads no deeper",
                                r.pos
                            ),
                        ));
                    }
                    let inner = depth + 1;
                    match r.bits(4)? {
                        // var: a de Bruijn index
                        0 => {
                            r.word()?;
                        }
                        // delay, lambda (a de Bruijn binder takes no bits), force
                        1 | 2 | 5 => todo.push(Todo::Term(inner)),
                        // apply
                        3 => {
                            todo.push(Todo::Term(inner));
                            todo.push(Todo::Term(inner));
                        }
                        4 => constant(&mut r)?,
                        // error
                        6 => {}
                        7 => {
                            let tag = r.bits(7)?;
                            if !builtin_allowed(tag) {
                                return Err(builtin_refusal(tag));
                            }
                        }
                        // constr: a tag, then its fields
                        8 => {
                            r.word()?;
                            todo.push(Todo::List(inner));
                        }
                        // case: the scrutinee, then its branches
                        9 => {
                            todo.push(Todo::List(inner));
                            todo.push(Todo::Term(inner));
                        }
                        t => return Err(r.malformed(format!("unknown term tag {t}"))),
                    }
                }
            }
        }
        Ok(())
    }

    struct Reader<'a> {
        buf: &'a [u8],
        pos: usize,
        used: u32,
    }

    impl Reader<'_> {
        fn malformed(&self, what: impl AsRef<str>) -> Refusal {
            Refusal::new(
                "decode",
                format!("{} (at byte {})", what.as_ref(), self.pos),
            )
        }

        fn bit(&mut self) -> Result<bool, Refusal> {
            let Some(&byte) = self.buf.get(self.pos) else {
                return Err(self.malformed("the flat encoding ends early"));
            };
            let one = byte & (0x80 >> self.used) != 0;
            self.used += 1;
            if self.used == 8 {
                self.used = 0;
                self.pos += 1;
            }
            Ok(one)
        }

        /// Up to 8 bits, most significant first.
        fn bits(&mut self, n: u32) -> Result<u8, Refusal> {
            let mut v = 0u8;
            for _ in 0..n {
                v = (v << 1) | u8::from(self.bit()?);
            }
            Ok(v)
        }

        /// A natural in 7-bit groups, least significant first. The crate reads
        /// it into a 64-bit word: it silently drops bits past 64, and shifts a
        /// group past bit 63 out of range (a panic in a debug build). So a
        /// value that does not fit 64 bits is refused, and so is any group
        /// after the tenth, even a zero one.
        fn word(&mut self) -> Result<u64, Refusal> {
            let mut value = 0u64;
            let mut shift = 0u32;
            loop {
                if shift >= 64 {
                    return Err(self.malformed(
                        "a number in the flat encoding has more than ten 7-bit groups",
                    ));
                }
                let group = self.bits(8)?;
                let low = u64::from(group & 0x7f);
                if low != 0 {
                    if (low << shift) >> shift != low {
                        return Err(
                            self.malformed("a number in the flat encoding does not fit 64 bits")
                        );
                    }
                    value |= low << shift;
                }
                if group & 0x80 == 0 {
                    return Ok(value);
                }
                shift += 7;
            }
        }

        /// An integer constant: zigzag in 7-bit groups, of any length.
        fn skip_integer(&mut self) -> Result<(), Refusal> {
            while self.bits(8)? & 0x80 != 0 {}
            Ok(())
        }

        /// A filler, then chunks of at most 255 bytes, each after its length,
        /// ending with an empty one.
        fn bytes(&mut self) -> Result<Vec<u8>, Refusal> {
            while !self.bit()? {}
            if self.used != 0 {
                return Err(self.malformed("a bytestring does not start on a byte boundary"));
            }
            let mut out = Vec::new();
            loop {
                let Some(&len) = self.buf.get(self.pos) else {
                    return Err(self.malformed("the flat encoding ends early"));
                };
                self.pos += 1;
                if len == 0 {
                    return Ok(out);
                }
                let end = self.pos + usize::from(len);
                let Some(chunk) = self.buf.get(self.pos..end) else {
                    return Err(self.malformed("the flat encoding ends early"));
                };
                out.extend_from_slice(chunk);
                self.pos = end;
            }
        }
    }

    /// A constant's type, as the crate can read it.
    enum Ty {
        Integer,
        Bytes,
        Text,
        Unit,
        Bool,
        Data,
        Value,
        List(Box<Ty>),
        Pair(Box<Ty>, Box<Ty>),
    }

    fn constant(r: &mut Reader) -> Result<(), Refusal> {
        let mut tags = Vec::new();
        let mut count = 0usize;
        while r.bit()? {
            let t = r.bits(4)?;
            count += 1;
            if count <= MAX_TYPE_TAGS {
                tags.push(t);
            }
        }
        if count > MAX_TYPE_TAGS {
            return Err(Refusal::new(
                "type-header",
                format!(
                    "a constant's type header has {count} tags; the node allows at most \
                     {MAX_TYPE_TAGS} from protocol version 11"
                ),
            ));
        }
        let mut rest = &tags[..];
        let ty = parse_type(&mut rest).map_err(|why| r.malformed(why))?;
        if !rest.is_empty() {
            return Err(Refusal::new(
                "type-header",
                format!(
                    "a constant's type header has {} tag(s) after its type ends; the node \
                     refuses them",
                    rest.len()
                ),
            ));
        }
        value(r, &ty)
    }

    /// At most `MAX_TYPE_TAGS` tags, so the recursion is shallow.
    fn parse_type(tags: &mut &[u8]) -> Result<Ty, String> {
        let Some((&t, rest)) = tags.split_first() else {
            return Err("a constant's type header ends early".into());
        };
        *tags = rest;
        Ok(match t {
            0 => Ty::Integer,
            1 => Ty::Bytes,
            2 => Ty::Text,
            3 => Ty::Unit,
            4 => Ty::Bool,
            8 => Ty::Data,
            13 => Ty::Value,
            7 => match *tags {
                [5, rest @ ..] => {
                    *tags = rest;
                    Ty::List(Box::new(parse_type(tags)?))
                }
                [7, 6, rest @ ..] => {
                    *tags = rest;
                    let a = parse_type(tags)?;
                    let b = parse_type(tags)?;
                    Ty::Pair(Box::new(a), Box::new(b))
                }
                _ => {
                    return Err(
                        "a constant's type applies something other than list or pair".into(),
                    )
                }
            },
            9..=11 => return Err("a BLS12-381 constant cannot be flat-encoded".into()),
            12 => return Err("an array constant: the judge's evaluator cannot read it".into()),
            t => return Err(format!("type tag {t} cannot start a constant's type")),
        })
    }

    /// One value of type `ty`; recursion only as deep as the type.
    fn value(r: &mut Reader, ty: &Ty) -> Result<(), Refusal> {
        match ty {
            Ty::Integer => r.skip_integer(),
            Ty::Bytes | Ty::Text => r.bytes().map(drop),
            Ty::Unit => Ok(()),
            Ty::Bool => r.bit().map(drop),
            Ty::Data => {
                let at = r.pos;
                let cbor = r.bytes()?;
                data_cbor(&cbor).map_err(|e| match e {
                    DataError::TooDeep => Refusal::new(
                        "too-deep",
                        format!(
                            "the Data constant at byte {at} nests more than {MAX_DATA_DEPTH} \
                             arrays, maps or constructors; the judge reads no deeper"
                        ),
                    ),
                    DataError::Malformed(why) => Refusal::new(
                        "decode",
                        format!("the Data constant at byte {at} is refused by the node's decoder: {why}"),
                    ),
                })
            }
            // [(currency, [(token, quantity)])]
            Ty::Value => {
                while r.bit()? {
                    r.bytes()?;
                    while r.bit()? {
                        r.bytes()?;
                        r.skip_integer()?;
                    }
                }
                Ok(())
            }
            Ty::List(t) => {
                while r.bit()? {
                    value(r, t)?;
                }
                Ok(())
            }
            Ty::Pair(a, b) => {
                value(r, a)?;
                value(r, b)
            }
        }
    }

    /// What is still open while reading Data CBOR.
    enum Open {
        /// This many more items.
        Items(u64),
        /// Items until a break.
        Indef,
        /// Key–value pairs until a break; `half` while a key awaits its value.
        IndefMap { half: bool },
        /// The break closing an indefinite tag-102 array.
        Break,
    }

    enum Arg {
        Len(u64),
        Indef,
    }

    struct Cbor<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl Cbor<'_> {
        fn next(&mut self) -> Result<u8, String> {
            let x = *self.b.get(self.i).ok_or("the CBOR ends early")?;
            self.i += 1;
            Ok(x)
        }

        fn peek(&self) -> Result<u8, String> {
            Ok(*self.b.get(self.i).ok_or("the CBOR ends early")?)
        }

        fn head(&mut self) -> Result<(u8, Arg), String> {
            let initial = self.next()?;
            let major = initial >> 5;
            let arg = match initial & 0x1f {
                n @ 0..=23 => Arg::Len(u64::from(n)),
                n @ 24..=27 => {
                    let mut v = 0u64;
                    for _ in 0..(1u32 << (n - 24)) {
                        v = (v << 8) | u64::from(self.next()?);
                    }
                    Arg::Len(v)
                }
                31 if matches!(major, 2 | 4 | 5) => Arg::Indef,
                _ => {
                    return Err(format!(
                        "CBOR byte 0x{initial:02x} does not start Plutus Data"
                    ))
                }
            };
            Ok((major, arg))
        }

        /// A leaf bytestring: definite, or indefinite with definite chunks;
        /// every chunk at most 64 bytes.
        fn bounded_bytes(&mut self, arg: Arg) -> Result<(), String> {
            match arg {
                Arg::Len(n) => self.chunk(n),
                Arg::Indef => loop {
                    if self.peek()? == 0xff {
                        self.i += 1;
                        return Ok(());
                    }
                    match self.head()? {
                        (2, Arg::Len(n)) => self.chunk(n)?,
                        _ => return Err("an indefinite bytestring holds a chunk that is not a definite bytestring".into()),
                    }
                },
            }
        }

        fn chunk(&mut self, n: u64) -> Result<(), String> {
            if n > 64 {
                return Err(format!("a bytestring chunk of {n} bytes; the limit is 64"));
            }
            let end = self.i + n as usize;
            if end > self.b.len() {
                return Err("the CBOR ends early".into());
            }
            self.i = end;
            Ok(())
        }

        /// The fields of a constructor: an array, definite or not.
        fn fields(&mut self, open: &mut Vec<Open>) -> Result<(), String> {
            match self.head()? {
                (4, Arg::Len(n)) => open.push(Open::Items(n)),
                (4, Arg::Indef) => open.push(Open::Indef),
                _ => return Err("a constructor's fields are not an array".into()),
            }
            Ok(())
        }
    }

    enum DataError {
        /// Fixed text and numbers only.
        Malformed(String),
        TooDeep,
    }

    impl From<String> for DataError {
        fn from(why: String) -> Self {
            DataError::Malformed(why)
        }
    }

    /// The node's `decodeData` (PlutusCore/Data.hs): exactly one item is
    /// read; bytes after it are ignored, as `deserialiseOrFail` ignores them.
    /// Also the judge's depth rule: at most `MAX_DATA_DEPTH` open containers
    /// (arrays, maps, constructor fields; the break that closes an indefinite
    /// tag-102 array counts as one too, which errs strict).
    fn data_cbor(b: &[u8]) -> Result<(), DataError> {
        let mut c = Cbor { b, i: 0 };
        let mut open = vec![Open::Items(1)];
        while let Some(top) = open.last_mut() {
            match top {
                Open::Items(0) => {
                    open.pop();
                    continue;
                }
                Open::Items(n) => *n -= 1,
                Open::Indef => {
                    if c.peek()? == 0xff {
                        c.i += 1;
                        open.pop();
                        continue;
                    }
                }
                Open::IndefMap { half } => {
                    if !*half && c.peek()? == 0xff {
                        c.i += 1;
                        open.pop();
                        continue;
                    }
                    *half = !*half;
                }
                Open::Break => {
                    if c.next()? != 0xff {
                        return Err(DataError::Malformed(
                            "a tag-102 constructor holds more than two items".into(),
                        ));
                    }
                    open.pop();
                    continue;
                }
            }
            item(&mut c, &mut open)?;
            if open.len() - 1 > MAX_DATA_DEPTH {
                return Err(DataError::TooDeep);
            }
        }
        Ok(())
    }

    fn item(c: &mut Cbor, open: &mut Vec<Open>) -> Result<(), String> {
        let initial = c.peek()?;
        let (major, arg) = c.head()?;
        match (major, arg) {
            (0 | 1, Arg::Len(_)) => {}
            (2, arg) => c.bounded_bytes(arg)?,
            (4, Arg::Len(n)) => open.push(Open::Items(n)),
            (4, Arg::Indef) => open.push(Open::Indef),
            // n pairs are 2n items; a count that overflows cannot be present.
            (5, Arg::Len(n)) => open.push(Open::Items(
                n.checked_mul(2).ok_or("a map claims too many pairs")?,
            )),
            (5, Arg::Indef) => open.push(Open::IndefMap { half: false }),
            (6, Arg::Len(tag)) => match tag {
                // Bignums: cborg sees an integer only for the one-byte tags 0xc2 and 0xc3.
                2 | 3 if initial == 0xc0 | tag as u8 => match c.head()? {
                    (2, arg) => c.bounded_bytes(arg)?,
                    _ => return Err("a bignum does not hold a bytestring".into()),
                },
                2 | 3 => return Err(format!("bignum tag {tag} is not written in one byte")),
                121..=127 | 1280..=1400 => c.fields(open)?,
                102 => {
                    match c.head()? {
                        (4, Arg::Len(2)) => {}
                        (4, Arg::Indef) => open.push(Open::Break),
                        (4, Arg::Len(n)) => {
                            return Err(format!("a tag-102 constructor holds {n} items, not 2"))
                        }
                        _ => return Err("a tag-102 constructor is not an array".into()),
                    }
                    match c.head()? {
                        (0, Arg::Len(_)) => {}
                        _ => {
                            return Err(
                                "a tag-102 constructor index is not an unsigned integer".into()
                            )
                        }
                    }
                    c.fields(open)?;
                }
                t => return Err(format!("CBOR tag {t} is not a Plutus Data tag")),
            },
            _ => return Err(format!("CBOR major type {major} is not Plutus Data")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::mainnet;
    use crate::data;
    use rand_core::{RngCore, SeedableRng};
    use std::rc::Rc;
    use uplc::ast::{Constant, Term, Type};
    use uplc::builtins::DefaultFunction;

    const BASE: &str = "01010022337006eb4008cdc01bad00148001";

    /// A Value entry: a currency and its (token, quantity) pairs.
    type ValueEntry = (Vec<u8>, Vec<(Vec<u8>, num_bigint::BigInt)>);

    fn read(hex_text: &str) -> Result<Checked, Refusal> {
        read_program(hex_text.as_bytes(), &mainnet().unwrap())
    }

    fn encode(version: (usize, usize, usize), term: Term<DeBruijn>) -> String {
        hex::encode(Program::<DeBruijn> { version, term }.to_flat().unwrap())
    }

    /// `λx. x`: closed, and valid in both versions.
    fn toy_term() -> Term<DeBruijn> {
        Term::Lambda {
            parameter_name: DeBruijn::new(0).into(),
            body: Term::Var(DeBruijn::new(1).into()).into(),
        }
    }

    /// An empty list whose type is `k` nested lists of integer: 2k + 1 type tags.
    fn nested_list_constant(k: usize) -> Term<DeBruijn> {
        let mut t = Type::Integer;
        for _ in 1..k {
            t = Type::List(Rc::new(t));
        }
        Term::Constant(Constant::ProtoList(t, vec![]).into())
    }

    /// Writes flat by hand, for inputs the crate's encoder cannot produce.
    struct Bits {
        out: Vec<u8>,
        n: usize,
    }

    impl Bits {
        fn program(v: (u64, u64, u64)) -> Bits {
            let mut b = Bits { out: vec![], n: 0 };
            b.word(v.0);
            b.word(v.1);
            b.word(v.2);
            b
        }
        fn bit(&mut self, one: bool) {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if one {
                *self.out.last_mut().unwrap() |= 0x80 >> (self.n % 8);
            }
            self.n += 1;
        }
        fn put(&mut self, width: u32, v: u64) {
            for i in (0..width).rev() {
                self.bit((v >> i) & 1 == 1);
            }
        }
        fn word(&mut self, mut v: u64) {
            loop {
                let low = v & 0x7f;
                v >>= 7;
                if v == 0 {
                    self.put(8, low);
                    return;
                }
                self.put(8, low | 0x80);
            }
        }
        fn filler(&mut self) {
            let k = 8 - (self.n % 8);
            self.put(k as u32, 1);
        }
        fn bytes(&mut self, b: &[u8]) {
            self.filler();
            for chunk in b.chunks(255) {
                self.put(8, chunk.len() as u64);
                for &x in chunk {
                    self.put(8, x as u64);
                }
            }
            self.put(8, 0);
        }
        fn tag(&mut self, t: u64) {
            self.put(4, t);
        }
        fn type_tags(&mut self, tags: &[u64]) {
            for &t in tags {
                self.bit(true);
                self.put(4, t);
            }
            self.bit(false);
        }
        fn data_constant(&mut self, cbor: &[u8]) {
            self.tag(4);
            self.type_tags(&[8]);
            self.bytes(cbor);
        }
        /// A big integer: zigzag, then 7-bit groups.
        fn bigint(&mut self, n: &num_bigint::BigInt) {
            let z: num_bigint::BigUint = if n.sign() == num_bigint::Sign::Minus {
                (n.magnitude() << 1u8) - 1u8
            } else {
                n.magnitude() << 1u8
            };
            let mut groups = z.to_radix_le(128);
            if groups.is_empty() {
                groups.push(0);
            }
            let last = groups.len() - 1;
            for (i, g) in groups.into_iter().enumerate() {
                self.put(8, u64::from(g) | if i < last { 0x80 } else { 0 });
            }
        }
        fn value_constant(&mut self, entries: &[ValueEntry]) {
            self.tag(4);
            self.type_tags(&[13]);
            for (currency, tokens) in entries {
                self.bit(true);
                self.bytes(currency);
                for (token, q) in tokens {
                    self.bit(true);
                    self.bytes(token);
                    self.bigint(q);
                }
                self.bit(false);
            }
            self.bit(false);
        }
        fn finish(mut self) -> String {
            self.filler();
            hex::encode(self.out)
        }
    }

    // ---- the brief's tests ----

    #[test]
    fn the_toy_reads_and_round_trips() {
        let c = read_program(BASE.as_bytes(), &mainnet().unwrap()).unwrap();
        assert_eq!((c.script_bytes, c.version), (18, (1, 1, 0)));
        let flat = with_programs(&[&c], |ps| hex::encode(ps[0].to_flat().unwrap())).unwrap();
        assert_eq!(flat, BASE);
    }

    #[test] // Review Focus 2
    fn hex_layout_does_not_matter_but_foreign_bytes_do() {
        let costs = mainnet().unwrap();
        let want = hex::decode(BASE).unwrap();
        for t in [
            BASE.to_uppercase(),
            format!("{BASE}\n"),
            "0101 0022\r\n337006eb\n4008cdc01bad00148001\r\n".to_string(),
            format!(
                "\t{}\n\n",
                BASE.as_bytes()
                    .chunks(8)
                    .map(|c| std::str::from_utf8(c).unwrap())
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        ] {
            assert_eq!(
                read_program(t.as_bytes(), &costs).unwrap().flat,
                want,
                "{t:?}"
            );
        }
        let code = |t: &[u8]| read_program(t, &costs).unwrap_err().code;
        assert_eq!(
            code(&[b"\xef\xbb\xbf".as_slice(), BASE.as_bytes()].concat()),
            "bom"
        );
        assert_eq!(code(format!("{BASE}0").as_bytes()), "hex");
        let e = read_program(format!("0101g{}", &BASE[5..]).as_bytes(), &costs).unwrap_err();
        assert_eq!(e.code, "hex");
        assert!(
            e.detail.contains("offset 4") && e.detail.contains("0x67"),
            "{}",
            e.detail
        );
        assert_eq!(code(b" \r\n"), "empty");
        assert_eq!(
            code(b"5201010022337006eb4008cdc01bad00148001"),
            "cbor-wrapped"
        );
    }

    #[test]
    fn the_size_cap_comes_before_decoding_and_trailing_bytes_are_refused() {
        let costs = mainnet().unwrap();
        let e = read_program("00".repeat(16_385).as_bytes(), &costs).unwrap_err();
        assert_eq!(e.code, "too-large");
        assert!(e.detail.contains("16385") && e.detail.contains("16384"));
        assert_ne!(
            read_program("00".repeat(16_384).as_bytes(), &costs)
                .unwrap_err()
                .code,
            "too-large"
        );
        assert_eq!(
            read_program(format!("{BASE}00").as_bytes(), &costs)
                .unwrap_err()
                .code,
            "trailing-bytes"
        );
    }

    #[test]
    fn versions_and_constr_in_1_0_0() {
        assert!(read(&encode((1, 0, 0), toy_term())).is_ok());
        assert_eq!(
            read(&encode((1, 2, 0), toy_term())).unwrap_err().code,
            "version"
        );
        assert_eq!(
            read(&encode((2, 0, 0), toy_term())).unwrap_err().code,
            "version"
        );
        assert_eq!(
            read(&encode(
                (1, 0, 0),
                Term::Constr {
                    tag: 0,
                    fields: vec![]
                }
            ))
            .unwrap_err()
            .code,
            "constr-case-in-1.0.0"
        );
    }

    #[test]
    fn builtins_outside_the_pv11_allowlist_are_refused() {
        let known: Vec<u8> = (0..=255u8)
            .filter(|t| DefaultFunction::try_from(*t).is_ok())
            .collect();
        // the crate cannot decode 89–91 (arrays) or anything past 100
        assert_eq!(known, (0..=88).chain(92..=100).collect::<Vec<u8>>());
        for t in 0..=255u8 {
            assert_eq!(
                builtin_allowed(t),
                t <= 88 || (92..=100).contains(&t),
                "{t}"
            );
        }
        for t in known {
            let f = DefaultFunction::try_from(t).unwrap();
            assert!(read(&encode((1, 1, 0), Term::Builtin(f))).is_ok(), "{t}");
        }
    }

    #[test]
    fn constr_fields_and_type_headers() {
        let constr = |n| Term::Constr {
            tag: 0,
            fields: vec![Term::Constant(Constant::Unit.into()); n],
        };
        assert!(read(&encode((1, 1, 0), constr(1024))).is_ok());
        assert_eq!(
            read(&encode((1, 1, 0), constr(1025))).unwrap_err().code,
            "constr-fields"
        );
        // k nested lists of integer: 2k + 1 flat type tags. Values as settled in Step 1 (NODE_LIMITS.md).
        assert!(read(&encode((1, 1, 0), nested_list_constant(15))).is_ok());
        assert_eq!(
            read(&encode((1, 1, 0), nested_list_constant(16)))
                .unwrap_err()
                .code,
            "type-header"
        );
    }

    #[test]
    fn argument_bounds() {
        let two = num_bigint::BigInt::from(2u8);
        let max = two.pow(262_143u32) - 1;
        assert!(check_data(&data::int(&max)).is_ok());
        assert_eq!(
            check_data(&data::int(&(&max + 1))).unwrap_err().code,
            "integer-bound"
        );
        assert!(check_data(&data::int(&-(&max + 1u8))).is_ok());
        assert_eq!(
            check_data(&data::int(&(-(&max + 1u8) - 1u8)))
                .unwrap_err()
                .code,
            "integer-bound"
        );
        assert!(check_data(&data::bytes(&vec![0; 65_536])).is_ok());
        assert_eq!(
            check_data(&data::list(vec![data::bytes(&vec![0; 65_537])]))
                .unwrap_err()
                .code,
            "bytestring-bound"
        );
    }

    #[test] // Review Focus 1
    fn no_input_panics_the_reader() {
        let costs = mainnet().unwrap();
        let flat = hex::decode(BASE).unwrap();
        let mut inputs: Vec<Vec<u8>> = (0..flat.len()).map(|n| flat[..n].to_vec()).collect();
        for i in 0..flat.len() * 8 {
            let mut f = flat.clone();
            f[i / 8] ^= 0x80 >> (i % 8);
            inputs.push(f);
        }
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(7);
        for _ in 0..1000 {
            let n = 1 + (rng.next_u32() % 64) as usize;
            let mut b = vec![0u8; n];
            rng.fill_bytes(&mut b);
            inputs.push(b);
        }
        for b in inputs {
            match read_program(hex::encode(&b).as_bytes(), &costs) {
                Ok(_) => {}
                Err(r) => assert!(r.code != "panic" || r.detail.contains("panicked"), "{r:?}"),
            }
        }
    }

    // ---- further pins ----

    #[test]
    fn the_crates_builtin_numbering_is_the_nodes() {
        // Builtins_1.65.hs:2603-2616 (encode) and :2707-2721 (decode).
        assert_eq!(DefaultFunction::AddInteger as u8, 0);
        assert_eq!(DefaultFunction::DropList as u8, 88);
        assert_eq!(DefaultFunction::Bls12_381_G1_MultiScalarMul as u8, 92);
        assert_eq!(DefaultFunction::ScaleValue as u8, 100);
        for t in [89, 90, 91, 101] {
            assert!(DefaultFunction::try_from(t).is_err(), "{t}");
        }
        // Every 7-bit tag in a hand-written program: allowed tags read, the rest are refused
        // as "builtin" (89-91 and 101-127) before the crate's decoder sees them.
        for t in 0..=127u64 {
            let mut b = Bits::program((1, 1, 0));
            b.tag(7);
            b.put(7, t);
            let got = read(&b.finish());
            if t <= 88 || (92..=100).contains(&t) {
                assert!(got.is_ok(), "{t}: {got:?}");
            } else {
                assert_eq!(got.unwrap_err().code, "builtin", "{t}");
            }
        }
    }

    #[test]
    fn a_version_word_that_only_wraps_to_1_is_refused() {
        // 1 + 2·2^63 = 2^64 + 1: the crate's 64-bit word decoder would read 1.
        let mut b = Bits { out: vec![], n: 0 };
        b.put(8, 0x81);
        for _ in 0..8 {
            b.put(8, 0x80);
        }
        b.put(8, 0x02);
        b.word(1);
        b.word(0);
        b.tag(6); // error
        let e = read(&b.finish()).unwrap_err();
        assert_eq!(e.code, "decode", "{e:?}");
    }

    #[test]
    fn leftover_type_tags_are_refused() {
        // [7, 5, 0] is a list of integers; a fourth tag is left over, which the node refuses
        // (Universe/Core.hs:481) but the crate ignores.
        for (tags, ok) in [(&[7u64, 5, 0][..], true), (&[7, 5, 0, 0][..], false)] {
            let mut b = Bits::program((1, 1, 0));
            b.tag(4);
            b.type_tags(tags);
            b.bit(false); // the empty list
            let got = read(&b.finish());
            if ok {
                assert!(got.is_ok(), "{got:?}");
            } else {
                assert_eq!(got.unwrap_err().code, "type-header");
            }
        }
        // A 20,000-tag header is refused without building the type.
        let mut b = Bits::program((1, 1, 0));
        b.tag(4);
        let mut tags = vec![];
        for _ in 0..10_000 {
            tags.extend([7, 5]);
        }
        tags.push(0);
        b.type_tags(&tags);
        b.bit(false);
        let e = read(&b.finish()).unwrap_err();
        assert_eq!(e.code, "type-header");
        assert!(e.detail.contains("20001"), "{}", e.detail);
    }

    fn data_program(cbor: &[u8]) -> Result<Checked, Refusal> {
        let mut b = Bits::program((1, 1, 0));
        b.data_constant(cbor);
        read(&b.finish())
    }

    #[test]
    fn data_constants_are_read_as_the_node_reads_them() {
        let ok = |cbor: &[u8]| assert!(data_program(cbor).is_ok(), "{}", hex::encode(cbor));
        let refused = |cbor: &[u8]| {
            let e = data_program(cbor).unwrap_err();
            assert_eq!(e.code, "decode", "{}: {e:?}", hex::encode(cbor));
        };
        let b64 = [0xab; 64];
        let b65 = [0xab; 65];
        // A leaf bytestring: at most 64 bytes on the wire (Data.hs:261-265) ...
        ok(&[&[0x58, 64][..], &b64].concat());
        refused(&[&[0x58, 65][..], &b65].concat());
        // ... so longer ones are chunked; every chunk ≤ 64.
        ok(&[&[0x5f, 0x58, 64][..], &b64, &[0x41, 0xab, 0xff]].concat());
        refused(&[&[0x5f, 0x58, 65][..], &b65, &[0xff]].concat());
        // Bignums carry bounded bytes too, and only tags 2 and 3 in the initial byte.
        ok(&[0xc2, 0x41, 0x01]);
        ok(&[0xc3, 0x41, 0x01]);
        refused(&[&[0xc2, 0x58, 65][..], &b65].concat());
        refused(&[0xd8, 0x02, 0x41, 0x01]);
        // Constructor tags.
        ok(&[0xd8, 0x79, 0x80]); // 121 []
        ok(&[0xd9, 0x05, 0x00, 0x80]); // 1280 []
        ok(&[0xd9, 0x05, 0x78, 0x80]); // 1400 []
        refused(&[0xd9, 0x05, 0x79, 0x80]); // 1401
        refused(&[0xd8, 0x78, 0x80]); // 120
        ok(&[0xd8, 0x66, 0x82, 0x18, 0x80, 0x80]); // 102 [128, []]
        ok(&[0xd8, 0x66, 0x9f, 0x18, 0x80, 0x80, 0xff]); // 102 [_ 128, []]
        refused(&[0xd8, 0x66, 0x83, 0x18, 0x80, 0x80, 0x00]); // three items
        refused(&[0xd8, 0x66, 0x9f, 0x18, 0x80, 0x80, 0x00, 0xff]); // three items
        refused(&[0xd8, 0x66, 0x82, 0x20, 0x80]); // negative index
                                                  // Maps and lists, definite and indefinite; text and floats are not Data.
        ok(&[0xa1, 0x01, 0x02]);
        ok(&[0xbf, 0x01, 0x02, 0xff]);
        refused(&[0xbf, 0x01, 0xff]);
        ok(&[0x9f, 0x01, 0x02, 0xff]);
        refused(&[0x61, 0x61]);
        refused(&[0xf9, 0x00, 0x00]);
        // Enormous claimed lengths fail on the missing bytes, without allocating.
        refused(&[0x9b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        refused(&[0xbb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        refused(&[0x5b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        refused(&[]);
        // Bytes after the one Data item are ignored by the node's deserialiseOrFail.
        ok(&[0x01, 0x02]);
    }

    #[test]
    fn free_variables_are_refused() {
        let lam = |body: Term<DeBruijn>| Term::Lambda {
            parameter_name: DeBruijn::new(0).into(),
            body: body.into(),
        };
        let var = |i: usize| Term::Var(DeBruijn::new(i).into());
        assert!(read(&encode((1, 1, 0), lam(lam(var(2))))).is_ok());
        // Never evaluated, so the crate would run it; the node's checkScope refuses it.
        let never = lam(Term::Delay(var(2).into()));
        assert_eq!(
            read(&encode((1, 1, 0), never)).unwrap_err().code,
            "free-variable"
        );
        assert_eq!(
            read(&encode((1, 1, 0), lam(var(0)))).unwrap_err().code,
            "free-variable"
        );
        // checkScope does not look inside constr or case (Scope.hs:55).
        let inside = Term::Constr {
            tag: 0,
            fields: vec![var(7)],
        };
        assert!(read(&encode((1, 1, 0), inside)).is_ok());
    }

    #[test]
    fn constants_in_a_program_are_bounded() {
        let p = |c: Constant| Program::<DeBruijn> {
            version: (1, 1, 0),
            term: Term::Constant(c.into()),
        };
        let big = num_bigint::BigInt::from(2u8).pow(262_143u32);
        let code = |c| check_program(&p(c)).unwrap_err().code;
        assert!(check_program(&p(Constant::Integer(&big - 1))).is_ok());
        assert!(check_program(&p(Constant::Integer(-big.clone()))).is_ok());
        assert_eq!(code(Constant::Integer(big.clone())), "integer-bound");
        assert_eq!(code(Constant::Integer(-big.clone() - 1)), "integer-bound");
        assert_eq!(
            code(Constant::ByteString(vec![0; 65_537])),
            "bytestring-bound"
        );
        let list = Constant::ProtoList(
            Type::Integer,
            vec![
                Constant::Integer(1.into()).into(),
                Constant::Integer(big.clone()).into(),
            ],
        );
        assert_eq!(code(list), "integer-bound");
        let data = Constant::Data(data::constr(3, vec![data::int(&big)]));
        assert_eq!(code(data), "integer-bound");
    }

    #[test]
    fn guarded_returns_values_and_panic_messages() {
        assert_eq!(guarded(|| 5), Ok(5));
        let e = guarded(|| -> u8 { panic!("boom {}\nsecond line", 7) }).unwrap_err();
        assert_eq!(e, Fault::Panicked("boom 7".into()));
        let long = guarded(|| -> u8 { panic!("{}", "x".repeat(500)) }).unwrap_err();
        let Fault::Panicked(m) = long else {
            panic!("{long:?}")
        };
        assert_eq!(m.chars().count(), 200);
    }

    #[test]
    fn with_programs_decodes_on_the_guarded_thread_in_order() {
        let fast = "01010022337006eb4008dd680081";
        let a = read(BASE).unwrap();
        let b = read(fast).unwrap();
        let back = with_programs(&[&b, &a], |ps| {
            ps.iter()
                .map(|p| hex::encode(p.to_flat().unwrap()))
                .collect::<Vec<_>>()
        });
        assert_eq!(back, Ok(vec![fast.to_string(), BASE.to_string()]));
        // A panic inside `f` is a fault, first line only.
        let e = with_programs(&[&a], |_| -> u8 { panic!("inside f\nmore") });
        assert_eq!(e, Err(Fault::Panicked("inside f".into())));
        // A hand-built Checked that does not pass is a fault, not an overflow or UB.
        let bad = Checked {
            flat: vec![0x01, 0x01, 0x00, 0xf0],
            script_bytes: 4,
            version: (1, 1, 0),
        };
        assert!(matches!(
            with_programs(&[&bad], |_| ()),
            Err(Fault::Panicked(_))
        ));
        // A deep accepted program can be read, used and dropped anywhere: Checked is bytes.
        let mut deep = Bits::program((1, 1, 0));
        for _ in 0..32_000 {
            deep.tag(1);
        }
        deep.tag(6);
        let c = read(&deep.finish()).unwrap();
        let cloned = c.clone();
        assert_eq!(with_programs(&[&cloned], |ps| ps.len()), Ok(1));
        drop(c);
    }

    #[test]
    fn a_judge_fault_is_not_blamed_on_the_submission_and_quotes_nothing() {
        for f in [
            Fault::Panicked(format!("{MARKER} @someone")),
            Fault::Spawn(MARKER.into()),
            Fault::Guard(MARKER.into()),
        ] {
            let r = fault_refusal(&f);
            let phase = if matches!(f, Fault::Guard(_)) {
                "while evaluating this program"
            } else {
                "while reading this program"
            };
            assert!(r.detail.contains(phase), "{}", r.detail);
            assert_eq!(r.code, "judge-fault");
            assert!(r.detail.contains("not of the submission"), "{}", r.detail);
            assert!(!r.detail.contains(MARKER), "{}", r.detail);
        }
    }

    /// A distinctive ASCII payload a submission might try to get published.
    const MARKER: &str = "QZX-MARKER-@someone-https://x.test/<b>";

    /// Strings, bytestrings, Data and a Value, each carrying `MARKER`.
    fn marked_program() -> Vec<u8> {
        let m = MARKER.as_bytes();
        let mut b = Bits::program((1, 1, 0));
        for _ in 0..4 {
            b.tag(3);
        }
        b.tag(4);
        b.type_tags(&[2]);
        b.bytes(m);
        b.tag(4);
        b.type_tags(&[1]);
        b.bytes(m);
        b.data_constant(&[&[0x58, m.len() as u8][..], m].concat());
        b.value_constant(&[(m[..32].to_vec(), vec![(m[..32].to_vec(), 1i64.into())])]);
        b.tag(4);
        b.type_tags(&[7, 5, 2]);
        b.bit(true);
        b.bytes(m);
        b.bit(false);
        b.filler();
        b.out
    }

    #[test]
    fn refusal_details_are_short_and_printable() {
        let costs = mainnet().unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(11);
        let marked = marked_program();
        assert!(read(&hex::encode(&marked)).is_ok());
        let mut inputs: Vec<Vec<u8>> = vec![
            b"zz".repeat(5000),
            b"\x07\x1b[31m".to_vec(),
            hex::encode([0x01, 0x01, 0x00, 0xf0]).into_bytes(), // unknown term tag
            MARKER.as_bytes().to_vec(),
        ];
        let hexed = |b: &[u8]| hex::encode(b).into_bytes();
        for n in 0..marked.len() {
            inputs.push(hexed(&marked[..n]));
        }
        for i in 0..marked.len() * 8 {
            let mut f = marked.clone();
            f[i / 8] ^= 0x80 >> (i % 8);
            inputs.push(hexed(&f));
        }
        for _ in 0..3000 {
            let mut f = marked.clone();
            for _ in 0..1 + rng.next_u32() % 4 {
                let at = rng.next_u32() as usize % f.len();
                f[at] = rng.next_u32() as u8;
            }
            inputs.push(hexed(&f));
            let n = 3 + (rng.next_u32() % 254) as usize;
            let mut b = vec![0u8; n];
            rng.fill_bytes(&mut b);
            if rng.next_u32() % 2 == 0 {
                b[..3].copy_from_slice(&[1, 1, 0]); // past the version, into the term
            }
            inputs.push(hexed(&b));
        }
        for t in inputs {
            if let Err(r) = read_program(&t, &costs) {
                assert_ne!(r.code, "judge-fault", "{r:?}");
                assert!(r.detail.chars().count() <= 200, "{r:?}");
                assert!(!r.detail.chars().any(char::is_control), "{r:?}");
                for needle in ["QZX", "MARKER", "@someone", "x.test", "<b>"] {
                    assert!(!r.detail.contains(needle), "{r:?}");
                }
            }
        }
    }

    #[test] // Review finding 1
    fn refusal_details_never_quote_the_submission() {
        let m = MARKER.as_bytes();
        let check = |b: Bits, code: &str| {
            let r = read(&b.finish()).unwrap_err();
            assert_eq!(r.code, code, "{r:?}");
            assert!(
                !r.detail.contains("MARKER") && !r.detail.contains("@someone"),
                "{r:?}"
            );
        };
        // [(con string "<marker>") (con string <invalid UTF-8>)]: the wire passes it,
        // the crate refuses the second string.
        let mut b = Bits::program((1, 1, 0));
        b.tag(3);
        b.tag(4);
        b.type_tags(&[2]);
        b.bytes(m);
        b.tag(4);
        b.type_tags(&[2]);
        b.bytes(&[0xff, 0xfe]);
        check(b, "decode");
        // A Data constant with the marker, then a shape only pallas refuses: an
        // indefinite tag-102 array inside a definite one (the node accepts it).
        let mut b = Bits::program((1, 1, 0));
        b.tag(3);
        b.tag(4);
        b.type_tags(&[2]);
        b.bytes(m);
        let cbor = [
            &[0x83, 0x58, m.len() as u8][..],
            m,
            &[0xd8, 0x66, 0x9f, 0x00, 0x80, 0xff, 0x01],
        ]
        .concat();
        b.data_constant(&cbor);
        check(b, "decode");
        // A Value constant with the marker as a token name, then a zero quantity.
        let mut b = Bits::program((1, 1, 0));
        b.value_constant(&[(vec![1], vec![(m[..32].to_vec(), 0i64.into())])]);
        check(b, "decode");
    }

    #[test] // NODE_LIMITS rule: Value.hs:73-95, :123-145, :556-606
    fn value_constants_are_refused_where_the_node_refuses_them() {
        use num_bigint::BigInt;
        let read_value = |entries: &[ValueEntry]| {
            let mut b = Bits::program((1, 1, 0));
            b.value_constant(entries);
            read(&b.finish())
        };
        let big = BigInt::from(2u8).pow(127);
        let k = |n: usize| vec![7u8; n];
        let ok = [
            (k(32), vec![(k(32), &big - 1u8)]),
            (k(33)[..0].to_vec(), vec![(vec![1], -big.clone())]),
        ];
        // Ascending currencies: [] < [7; 32].
        let mut sorted = ok.to_vec();
        sorted.reverse();
        assert!(read_value(&sorted).is_ok());
        assert!(read_value(&[]).is_ok());
        for (why, entries) in [
            (
                "currency over 32 bytes",
                vec![(k(33), vec![(vec![1], BigInt::from(1))])],
            ),
            (
                "token over 32 bytes",
                vec![(vec![1], vec![(k(33), BigInt::from(1))])],
            ),
            (
                "quantity 2^127",
                vec![(vec![1], vec![(vec![1], big.clone())])],
            ),
            (
                "quantity -2^127 - 1",
                vec![(vec![1], vec![(vec![1], -big.clone() - 1u8)])],
            ),
            (
                "zero quantity",
                vec![(vec![1], vec![(vec![1], BigInt::from(0))])],
            ),
            ("empty inner map", vec![(vec![1], vec![])]),
            (
                "currencies not ascending",
                vec![
                    (vec![2], vec![(vec![1], 1.into())]),
                    (vec![1], vec![(vec![1], 1.into())]),
                ],
            ),
            (
                "tokens not ascending",
                vec![(vec![1], vec![(vec![2], 1.into()), (vec![2], 1.into())])],
            ),
        ] {
            let r = read_value(&entries).unwrap_err();
            assert_eq!(r.code, "decode", "{why}: {r:?}");
        }
    }

    #[test] // m1
    fn an_eleventh_group_in_a_natural_is_refused_before_the_crate_sees_it() {
        // 1 with nine zero groups after it: the crate would shift a group by 70 (a debug panic).
        let mut b = Bits { out: vec![], n: 0 };
        b.put(8, 0x81);
        for _ in 0..9 {
            b.put(8, 0x80);
        }
        b.put(8, 0x00);
        b.word(1);
        b.word(0);
        b.tag(6);
        let r = read(&b.finish()).unwrap_err();
        assert_eq!(r.code, "decode", "{r:?}");
        assert!(r.detail.contains("ten"), "{r:?}");
        // Ten groups, the last at bit 63, still read.
        let mut b = Bits { out: vec![], n: 0 };
        b.put(8, 0x81);
        for _ in 0..8 {
            b.put(8, 0x80);
        }
        b.put(8, 0x00);
        b.word(1);
        b.word(0);
        b.tag(6);
        assert!(read(&b.finish()).is_ok());
    }

    /// Nesting tests build, read and drop deep programs: all of it on the big stack.
    fn on_big_stack(f: impl FnOnce() + Send + 'static) {
        guarded(f).unwrap();
    }

    #[test] // Review Focus 1
    fn pathological_nesting_reads_or_is_refused_without_overflow() {
        on_big_stack(|| {
            let cap = mainnet().unwrap().max_script_bytes;
            let fits = |b: &Bits| b.out.len() < cap;
            // Delays: four bits each, as many as the cap allows.
            let mut b = Bits::program((1, 1, 0));
            while b.out.len() < cap - 1 {
                b.tag(1);
            }
            b.tag(6);
            let n_delays = b.n / 4;
            assert!(n_delays > 32_000, "{n_delays}");
            assert!(read(&b.finish()).is_ok());
            // Lambdas around a variable bound by the outermost.
            let mut b = Bits::program((1, 1, 0));
            let mut depth = 0u64;
            while b.out.len() < cap - 8 {
                b.tag(2);
                depth += 1;
            }
            b.tag(0);
            b.word(depth);
            assert!(fits(&b));
            assert!(read(&b.finish()).is_ok());
            // Left- and right-nested applications of `error`.
            for left in [true, false] {
                let mut b = Bits::program((1, 1, 0));
                let mut k = 0;
                while b.out.len() < cap / 2 - 4 {
                    b.tag(3);
                    if !left {
                        b.tag(6);
                    }
                    k += 1;
                }
                b.tag(6);
                if left {
                    for _ in 0..k {
                        b.tag(6);
                    }
                }
                assert!(fits(&b));
                assert!(read(&b.finish()).is_ok(), "left {left}");
            }
            // Case nested in the scrutinee, each with no branches.
            let mut b = Bits::program((1, 1, 0));
            let k = ((cap - 8) * 8 - 32) / 5; // four bits for the tag, one for the empty list
            for _ in 0..k {
                b.tag(9);
            }
            b.tag(6);
            for _ in 0..k {
                b.bit(false);
            }
            assert!(fits(&b));
            assert!(read(&b.finish()).is_ok());
            // Nested constr, each with one field.
            let mut b = Bits::program((1, 1, 0));
            let k = ((cap - 8) * 8 - 32) / 14; // tag, index 0, one field, and the list's end
            for _ in 0..k {
                b.tag(8);
                b.word(0);
                b.bit(true);
            }
            b.tag(6);
            for _ in 0..k {
                b.bit(false);
            }
            assert!(fits(&b));
            assert!(read(&b.finish()).is_ok());
            // Data nested 16,000 lists deep inside one constant.
            let mut cbor = vec![0x81; 16_000];
            cbor.push(0x80);
            let got = data_program(&cbor);
            assert!(got.is_ok(), "{got:?}");
            // A list constant of lists of lists, within the header bound.
            let mut b = Bits::program((1, 1, 0));
            b.tag(4);
            b.type_tags(&[7, 5, 7, 5, 7, 5, 0]);
            for _ in 0..2000 {
                b.bit(true);
                b.bit(true);
                b.bit(true);
                b.put(8, 2); // zigzag 1
                b.bit(false);
                b.bit(false);
            }
            b.bit(false);
            assert!(read(&b.finish()).is_ok());
            // Over the cap: refused before decoding.
            let mut b = Bits::program((1, 1, 0));
            for _ in 0..200_000 {
                b.tag(1);
            }
            b.tag(6);
            assert_eq!(read(&b.finish()).unwrap_err().code, "too-large");
        });
    }

    #[test]
    fn the_depth_limits_are_implied_by_the_cap() {
        let cap = mainnet().unwrap().max_script_bytes;
        // At least four bits per term level, at least one byte per Data level.
        assert!(cap * 8 / 4 <= MAX_TERM_DEPTH);
        assert!(cap <= MAX_DATA_DEPTH);
    }

    fn delays(n: usize) -> Vec<u8> {
        let mut b = Bits::program((1, 1, 0));
        for _ in 0..n {
            b.tag(1);
        }
        b.tag(6);
        b.filler();
        b.out
    }

    fn nested_maps(n: usize) -> Vec<u8> {
        let mut cbor = vec![];
        for _ in 0..n {
            cbor.extend([0xa1, 0x00]);
        }
        cbor.push(0x00);
        cbor
    }

    #[test]
    fn the_wire_refuses_programs_nested_past_the_limits() {
        // Past the cap, so straight into the wire reading (iterative: any thread).
        let code = |b: &[u8]| wire::check(b).map_err(|r| r.code);
        // The top term is depth 1: MAX_TERM_DEPTH - 1 delays around `error` is the limit.
        assert_eq!(code(&delays(MAX_TERM_DEPTH - 1)), Ok(()));
        assert_eq!(code(&delays(MAX_TERM_DEPTH)), Err("too-deep"));
        let data = |n: usize| {
            let mut b = Bits::program((1, 1, 0));
            b.data_constant(&nested_maps(n));
            b.filler();
            b.out
        };
        assert_eq!(code(&data(MAX_DATA_DEPTH)), Ok(()));
        assert_eq!(code(&data(MAX_DATA_DEPTH + 1)), Err("too-deep"));
    }

    #[test]
    fn the_crate_has_stack_to_spare_at_twice_the_limits() {
        // Bypassing the wire reading: decode, evaluate and drop terms nested twice
        // MAX_TERM_DEPTH (delays, and constr, the deepest frames measured), and Data nested
        // twice MAX_DATA_DEPTH (maps, the deepest measured), all on one guarded thread.
        use uplc::ast::NamedDeBruijn;
        use uplc::machine::cost_model::ExBudget;
        let r = guarded(|| {
            let costs = mainnet().unwrap();
            let budget = ExBudget {
                mem: 165_000_000,
                cpu: 100_000_000_000,
            };
            let run = |p: Program<DeBruijn>| {
                Program::<NamedDeBruijn>::from(p).eval_as_with_protocol(
                    &uplc::Language::PlutusV3,
                    11,
                    &costs.plutus_v3,
                    Some(&budget),
                )
            };
            let n = 2 * MAX_TERM_DEPTH;
            let mut constrs = Bits::program((1, 1, 0));
            for _ in 0..n {
                constrs.tag(8);
                constrs.word(0);
                constrs.bit(true);
            }
            constrs.tag(6);
            for _ in 0..n {
                constrs.bit(false);
            }
            constrs.filler();
            for bytes in [delays(n), constrs.out] {
                let mut d = Decoder::new(&bytes);
                let p = decode_program(&mut d).unwrap();
                let again = p.clone();
                drop(run(p));
                drop(again);
            }
            let d = uplc::plutus_data(&nested_maps(2 * MAX_DATA_DEPTH)).unwrap();
            let p = Program::<DeBruijn> {
                version: (1, 1, 0),
                term: Term::Constant(Constant::Data(d).into()),
            };
            drop(run(p));
        });
        assert_eq!(r, Ok(()));
    }
}
