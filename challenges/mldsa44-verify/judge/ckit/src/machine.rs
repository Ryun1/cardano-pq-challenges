//! The machine-code check: every instruction the tree's objects can execute
//! must be on the architecture's allowlist.
//!
//! The source policy cannot see what a `.S` file assembles to (and intrinsics
//! headers are allowed in the architecture directories), so each unit's
//! object is disassembled (`objdump -d -z`, every executable section, zero
//! runs included) and each instruction checked:
//!
//! - **x86_64** ([`x86_allowed`]): general-purpose integer instructions
//!   (no system, I/O, flags-register or atomic forms), SSE to SSE4.2, AVX,
//!   AVX2, POPCNT, BMI1, BMI2, ADX, LZCNT and MOVBE, `ud2`, `nop` and the
//!   padding forms compilers emit (`xchg ax,ax`, `data16`, `cs nop`). Refused by
//!   name ([`x86_refused`]): system calls and software interrupts, `cpuid`,
//!   `xgetbv`, timer, counter and random-number reads, privileged and
//!   segment-base instructions, `pushf`/`popf`. Refused by operand or
//!   encoding: anything EVEX-encoded (AVX-512: `zmm`, mask registers `k0-k7`,
//!   `xmm16-31`/`ymm16-31`, `{...}` decorations, a 0x62 opcode byte), MMX
//!   (`mm0-7`) and x87 (`st`), MPX and AMX registers, `fs:`/`gs:` (thread
//!   pointer) and the `lock` prefix. x87 and MMX are refused because nothing
//!   in a verify needs them and the vector rules are written for SSE and
//!   AVX registers. A direct branch must land on an instruction boundary of
//!   the linear disassembly, so bytes hidden inside another instruction
//!   cannot be jumped to.
//! - **aarch64** ([`a64_allowed`]): base A64 integer, load/store and branch
//!   instructions, scalar floating point and ARMv8.0 AdvSIMD. Refused by name
//!   ([`a64_refused`]): `svc`/`hvc`/`smc`, `mrs`/`msr` (no timer, counter or
//!   ID register reads), system, cache and TLB instructions, debug traps,
//!   barriers and wait hints, exclusive, acquire/release and LSE atomic
//!   accesses, the SHA3 (`eor3`, `rax1`, `xar`, `bcax`), SHA512, SHA1/SHA256,
//!   AES, SM3/SM4, CRC32, dot-product and RDM extensions (none is ARMv8.0
//!   AdvSIMD; Valgrind 3.22 cannot run the SHA3 ones), pointer
//!   authentication and BTI. SVE and SME are refused by their registers
//!   (`z0-31`, `p0-15`, `za`); data words in a code section (`.word`) are
//!   refused like undecodable bytes.
//!
//! `(bad)`, `.inst` and other undecodable bytes in an executable section are
//! refused. A message names the instruction, the unit, the symbol and the
//! offset.
//!
//! **Twice.** Each unit's object is checked ([`check_disassembly`]: good
//! messages), and then the tree's code as it is in every linked runner
//! ([`check_linked`]), because an object's bytes are not final: a relocation
//! (an ordinary one, or one a `.reloc` directive put anywhere) is resolved
//! only by the link, and a direct branch to another section or symbol shows
//! in the object as a placeholder. In the linked code every executable byte
//! of the tree is decoded in one linear sweep, every direct branch must land
//! on an instruction boundary of that sweep or on an allowed function the
//! judge links (a PLT entry or a defined symbol of
//! [`crate::toolchain::may_call`]), and the bytes are searched at every
//! offset for Valgrind's client-request preamble ([`VALGRIND_PREAMBLES`]),
//! which no compiler emits and which would let the tree talk to memcheck or
//! Callgrind.
//!
//! **What stays unenforceable statically.** The check is a linear sweep: an
//! indirect jump or call (`jmp reg`, `br xN`, a `ret` to an address the code
//! pushed) to a computed address inside another instruction's bytes is not
//! seen, and on x86_64 any byte pair (`0f 05` is `syscall`) can hide inside a
//! longer instruction. A general every-offset scan for short opcodes would
//! refuse honest code at random, so it is not done. That rule is review's
//! (RULES.md); the runner's sandbox bounds what such code could do at run
//! time.

use std::collections::BTreeSet;
use std::sync::OnceLock;

/// The x86_64 condition-code suffixes objdump prints (`j`, `set`, `cmov`).
const X86_CC: [&str; 30] = [
    "o", "no", "b", "nb", "c", "nc", "ae", "nae", "e", "z", "ne", "nz", "be", "nbe", "a", "na",
    "s", "ns", "p", "np", "pe", "po", "l", "nl", "ge", "nge", "le", "nle", "g", "ng",
];

/// General-purpose x86_64 instructions (no system, I/O, flags-register or
/// atomic forms; `j<cc>`, `set<cc>` and `cmov<cc>` are added for every
/// condition).
const X86_GP: &[&str] = &[
    "mov", "movabs", "movsx", "movsxd", "movzx", "lea", "push", "pop", "xchg", "add", "adc", "sub",
    "sbb", "and", "or", "xor", "not", "neg", "inc", "dec", "cmp", "test", "mul", "imul", "div",
    "idiv", "shl", "sal", "shr", "sar", "rol", "ror", "rcl", "rcr", "shld", "shrd", "bt", "bts",
    "btr", "btc", "bsf", "bsr", "bswap", "cbw", "cwde", "cdqe", "cwd", "cdq", "cqo", "call", "jmp",
    "ret", "leave", "jrcxz", "jecxz", "nop", "endbr64", "ud2", "clc", "stc", "cmc", "cld", "lahf",
    "sahf", "movs", "movsb", "movsw", "movsd", "movsq", "stos", "stosb", "stosw", "stosd", "stosq",
    "lods", "lodsb", "lodsw", "lodsd", "lodsq", "scas", "scasb", "scasw", "scasd", "scasq", "cmps",
    "cmpsb", "cmpsw", "cmpsd", "cmpsq",
];

/// SSE to SSE4.2 vector and scalar mnemonics; each is allowed as written
/// and, with a `v` prefix, as its AVX/AVX2 (VEX) form.
const X86_SSE: &[&str] = &[
    // SSE
    "addps",
    "addss",
    "andnps",
    "andps",
    "cmpps",
    "cmpss",
    "comiss",
    "cvtsi2ss",
    "cvtsi2ssl",
    "cvtsi2ssq",
    "cvtss2si",
    "cvttss2si",
    "divps",
    "divss",
    "maxps",
    "maxss",
    "minps",
    "minss",
    "movaps",
    "movhlps",
    "movhps",
    "movlhps",
    "movlps",
    "movmskps",
    "movntps",
    "movss",
    "movups",
    "mulps",
    "mulss",
    "orps",
    "rcpps",
    "rcpss",
    "rsqrtps",
    "rsqrtss",
    "shufps",
    "sqrtps",
    "sqrtss",
    "subps",
    "subss",
    "ucomiss",
    "unpckhps",
    "unpcklps",
    "xorps",
    // SSE2 floating point
    "addpd",
    "addsd",
    "andnpd",
    "andpd",
    "cmppd",
    "cmpsd",
    "comisd",
    "cvtdq2pd",
    "cvtdq2ps",
    "cvtpd2dq",
    "cvtpd2ps",
    "cvtps2dq",
    "cvtps2pd",
    "cvtsd2si",
    "cvtsd2ss",
    "cvtsi2sd",
    "cvtsi2sdl",
    "cvtsi2sdq",
    "cvtss2sd",
    "cvttpd2dq",
    "cvttps2dq",
    "cvttsd2si",
    "divpd",
    "divsd",
    "maxpd",
    "maxsd",
    "minpd",
    "minsd",
    "movapd",
    "movhpd",
    "movlpd",
    "movmskpd",
    "movntpd",
    "movsd",
    "movupd",
    "mulpd",
    "mulsd",
    "orpd",
    "shufpd",
    "sqrtpd",
    "sqrtsd",
    "subpd",
    "subsd",
    "ucomisd",
    "unpckhpd",
    "unpcklpd",
    "xorpd",
    // SSE2 integer
    "movd",
    "movq",
    "movdqa",
    "movdqu",
    "movntdq",
    "maskmovdqu",
    "packssdw",
    "packsswb",
    "packuswb",
    "paddb",
    "paddw",
    "paddd",
    "paddq",
    "paddsb",
    "paddsw",
    "paddusb",
    "paddusw",
    "pand",
    "pandn",
    "pavgb",
    "pavgw",
    "pcmpeqb",
    "pcmpeqw",
    "pcmpeqd",
    "pcmpgtb",
    "pcmpgtw",
    "pcmpgtd",
    "pextrw",
    "pinsrw",
    "pmaddwd",
    "pmaxsw",
    "pmaxub",
    "pminsw",
    "pminub",
    "pmovmskb",
    "pmulhuw",
    "pmulhw",
    "pmullw",
    "pmuludq",
    "por",
    "psadbw",
    "pshufd",
    "pshufhw",
    "pshuflw",
    "pslld",
    "pslldq",
    "psllq",
    "psllw",
    "psrad",
    "psraw",
    "psrld",
    "psrldq",
    "psrlq",
    "psrlw",
    "psubb",
    "psubw",
    "psubd",
    "psubq",
    "psubsb",
    "psubsw",
    "psubusb",
    "psubusw",
    "punpckhbw",
    "punpckhwd",
    "punpckhdq",
    "punpckhqdq",
    "punpcklbw",
    "punpcklwd",
    "punpckldq",
    "punpcklqdq",
    "pxor",
    // SSE3
    "addsubpd",
    "addsubps",
    "haddpd",
    "haddps",
    "hsubpd",
    "hsubps",
    "lddqu",
    "movddup",
    "movshdup",
    "movsldup",
    // SSSE3
    "pabsb",
    "pabsw",
    "pabsd",
    "palignr",
    "phaddw",
    "phaddd",
    "phaddsw",
    "phsubw",
    "phsubd",
    "phsubsw",
    "pmaddubsw",
    "pmulhrsw",
    "pshufb",
    "psignb",
    "psignw",
    "psignd",
    // SSE4.1
    "blendpd",
    "blendps",
    "blendvpd",
    "blendvps",
    "dppd",
    "dpps",
    "extractps",
    "insertps",
    "movntdqa",
    "mpsadbw",
    "packusdw",
    "pblendvb",
    "pblendw",
    "pcmpeqq",
    "pextrb",
    "pextrd",
    "pextrq",
    "phminposuw",
    "pinsrb",
    "pinsrd",
    "pinsrq",
    "pmaxsb",
    "pmaxsd",
    "pmaxud",
    "pmaxuw",
    "pminsb",
    "pminsd",
    "pminud",
    "pminuw",
    "pmovsxbw",
    "pmovsxbd",
    "pmovsxbq",
    "pmovsxwd",
    "pmovsxwq",
    "pmovsxdq",
    "pmovzxbw",
    "pmovzxbd",
    "pmovzxbq",
    "pmovzxwd",
    "pmovzxwq",
    "pmovzxdq",
    "pmuldq",
    "pmulld",
    "ptest",
    "roundpd",
    "roundps",
    "roundsd",
    "roundss",
    // SSE4.2
    "pcmpgtq",
    "pcmpestri",
    "pcmpestrm",
    "pcmpistri",
    "pcmpistrm",
];

/// SSE-era instructions with no VEX form, allowed as written.
const X86_SSE_ONLY: &[&str] = &[
    "crc32",
    "movnti",
    "lfence",
    "mfence",
    "sfence",
    "prefetcht0",
    "prefetcht1",
    "prefetcht2",
    "prefetchnta",
];

/// AVX and AVX2 instructions that are not a `v` form of an SSE one.
const X86_AVX: &[&str] = &[
    // AVX
    "vbroadcastss",
    "vbroadcastsd",
    "vbroadcastf128",
    "vextractf128",
    "vinsertf128",
    "vmaskmovps",
    "vmaskmovpd",
    "vpermilps",
    "vpermilpd",
    "vperm2f128",
    "vtestps",
    "vtestpd",
    "vzeroall",
    "vzeroupper",
    // AVX2
    "vpbroadcastb",
    "vpbroadcastw",
    "vpbroadcastd",
    "vpbroadcastq",
    "vbroadcasti128",
    "vextracti128",
    "vinserti128",
    "vperm2i128",
    "vpermd",
    "vpermq",
    "vpermps",
    "vpermpd",
    "vpblendd",
    "vpmaskmovd",
    "vpmaskmovq",
    "vpsllvd",
    "vpsllvq",
    "vpsrlvd",
    "vpsrlvq",
    "vpsravd",
    "vgatherdps",
    "vgatherdpd",
    "vgatherqps",
    "vgatherqpd",
    "vpgatherdd",
    "vpgatherdq",
    "vpgatherqd",
    "vpgatherqq",
];

/// POPCNT, LZCNT, MOVBE, BMI1, BMI2 and ADX.
const X86_BITS: &[&str] = &[
    "popcnt", "lzcnt", "movbe", "andn", "bextr", "blsi", "blsmsk", "blsr", "tzcnt", "bzhi", "mulx",
    "pdep", "pext", "rorx", "sarx", "shlx", "shrx", "adcx", "adox",
];

/// The comparison predicates objdump spells into `cmp*` (SSE: the first 8)
/// and `vcmp*` (AVX: all 32) mnemonics.
const CMP_PREDICATES: [&str; 32] = [
    "eq", "lt", "le", "unord", "neq", "nlt", "nle", "ord", "eq_uq", "nge", "ngt", "false",
    "neq_oq", "ge", "gt", "true", "eq_os", "lt_oq", "le_oq", "unord_s", "neq_us", "nlt_uq",
    "nle_uq", "ord_s", "eq_us", "nge_uq", "ngt_uq", "false_os", "neq_os", "ge_oq", "gt_oq",
    "true_us",
];

/// Instruction prefixes objdump prints as their own word before the
/// mnemonic, and allowed: repeats, operand and address size, the
/// segment overrides that change nothing in 64-bit mode, REX.
const X86_PREFIXES: &[&str] = &[
    "rep", "repe", "repz", "repne", "repnz", "data16", "data32", "addr32", "cs", "ds", "es", "ss",
    "{vex}", "{vex3}",
];

/// The x86_64 allowlist (module documentation).
pub fn x86_allowed() -> &'static BTreeSet<String> {
    static SET: OnceLock<BTreeSet<String>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut s: BTreeSet<String> = BTreeSet::new();
        s.extend(X86_GP.iter().map(|m| m.to_string()));
        for cc in X86_CC {
            s.extend([format!("j{cc}"), format!("set{cc}"), format!("cmov{cc}")]);
        }
        for m in X86_SSE {
            s.insert(m.to_string());
            s.insert(format!("v{m}"));
        }
        for (k, p) in CMP_PREDICATES.iter().enumerate() {
            for t in ["ps", "ss", "pd", "sd"] {
                if k < 8 {
                    s.insert(format!("cmp{p}{t}"));
                }
                s.insert(format!("vcmp{p}{t}"));
            }
        }
        s.extend(X86_SSE_ONLY.iter().map(|m| m.to_string()));
        s.extend(X86_AVX.iter().map(|m| m.to_string()));
        s.extend(X86_BITS.iter().map(|m| m.to_string()));
        s
    })
}

/// x86_64 instructions refused by name, with the reason.
pub fn x86_refused(m: &str) -> Option<&'static str> {
    Some(match m {
        "syscall" | "sysenter" | "sysexit" | "sysret" | "sysretq" => "a system call",
        "int" | "int1" | "int3" | "into" | "icebp" | "iret" | "iretd" | "iretq" => {
            "a software interrupt"
        }
        "cpuid" => "CPU identification (the driver checks the ISA; the tree never detects it)",
        "rdtsc" | "rdtscp" | "rdpmc" | "rdpid" => "a timer or counter read",
        "rdrand" | "rdseed" => "a random number",
        "xgetbv" | "xsetbv" | "xsave" | "xsave64" | "xsaveopt" | "xsavec" | "xsaves" | "xrstor"
        | "xrstor64" | "xrstors" | "fxsave" | "fxsave64" | "fxrstor" | "fxrstor64" | "ldmxcsr"
        | "stmxcsr" | "vldmxcsr" | "vstmxcsr" => "an extended-state or control-register access",
        "rdfsbase" | "rdgsbase" | "wrfsbase" | "wrgsbase" | "swapgs" => {
            "a segment-base (thread pointer) access"
        }
        "pushf" | "pushfq" | "popf" | "popfq" => "a flags-register push or pop",
        "hlt" | "in" | "out" | "ins" | "insb" | "insw" | "insd" | "outs" | "outsb" | "outsw"
        | "outsd" | "cli" | "sti" | "rdmsr" | "wrmsr" | "invlpg" | "invd" | "wbinvd" | "lgdt"
        | "lidt" | "lldt" | "ltr" | "sgdt" | "sidt" | "sldt" | "str" | "smsw" | "lmsw" | "clts"
        | "monitor" | "mwait" | "umonitor" | "umwait" | "tpause" | "clflush" | "clflushopt"
        | "clwb" | "enclu" | "encls" | "vmcall" | "vmfunc" | "syscallq" => {
            "a privileged or system instruction"
        }
        "lock" => "the lock prefix (no atomics: verify shares no memory)",
        "emms" | "femms" => "MMX",
        _ if m.starts_with("xbegin") || m.starts_with("xend") || m.starts_with("xabort") => {
            "transactional memory"
        }
        _ => return None,
    })
}

/// Base A64 integer, load/store and branch instructions (`b.<cond>` added
/// for every condition), as objdump prints them (preferred aliases).
const A64_BASE: &[&str] = &[
    "adc", "adcs", "add", "adds", "adr", "adrp", "and", "ands", "asr", "asrv", "b", "bl", "blr",
    "br", "ret", "bfc", "bfi", "bfm", "bfxil", "bic", "bics", "cbnz", "cbz", "ccmn", "ccmp",
    "cinc", "cinv", "cls", "clz", "cmn", "cmp", "cneg", "csel", "cset", "csetm", "csinc", "csinv",
    "csneg", "eon", "eor", "extr", "ldnp", "ldp", "ldpsw", "ldr", "ldrb", "ldrh", "ldrsb", "ldrsh",
    "ldrsw", "ldur", "ldurb", "ldurh", "ldursb", "ldursh", "ldursw", "lsl", "lslv", "lsr", "lsrv",
    "madd", "mneg", "mov", "movk", "movn", "movz", "msub", "mul", "mvn", "neg", "negs", "ngc",
    "ngcs", "nop", "orn", "orr", "prfm", "prfum", "rbit", "rev", "rev16", "rev32", "rev64", "ror",
    "rorv", "sbc", "sbcs", "sbfiz", "sbfm", "sbfx", "sdiv", "smaddl", "smnegl", "smsubl", "smulh",
    "smull", "stnp", "stp", "str", "strb", "strh", "stur", "sturb", "sturh", "sub", "subs", "sxtb",
    "sxth", "sxtw", "tbnz", "tbz", "tst", "ubfiz", "ubfm", "ubfx", "udiv", "umaddl", "umnegl",
    "umsubl", "umulh", "umull", "uxtb", "uxth", "udf",
];

/// Scalar floating point and ARMv8.0 AdvSIMD.
const A64_SIMD: &[&str] = &[
    // floating point
    "fabd",
    "fabs",
    "facge",
    "facgt",
    "fadd",
    "faddp",
    "fccmp",
    "fccmpe",
    "fcmeq",
    "fcmge",
    "fcmgt",
    "fcmle",
    "fcmlt",
    "fcmp",
    "fcmpe",
    "fcsel",
    "fcvt",
    "fcvtas",
    "fcvtau",
    "fcvtl",
    "fcvtl2",
    "fcvtms",
    "fcvtmu",
    "fcvtn",
    "fcvtn2",
    "fcvtns",
    "fcvtnu",
    "fcvtps",
    "fcvtpu",
    "fcvtxn",
    "fcvtxn2",
    "fcvtzs",
    "fcvtzu",
    "fdiv",
    "fmadd",
    "fmax",
    "fmaxnm",
    "fmaxnmp",
    "fmaxnmv",
    "fmaxp",
    "fmaxv",
    "fmin",
    "fminnm",
    "fminnmp",
    "fminnmv",
    "fminp",
    "fminv",
    "fmla",
    "fmls",
    "fmov",
    "fmsub",
    "fmul",
    "fmulx",
    "fneg",
    "fnmadd",
    "fnmsub",
    "fnmul",
    "frecpe",
    "frecps",
    "frecpx",
    "frinta",
    "frinti",
    "frintm",
    "frintn",
    "frintp",
    "frintx",
    "frintz",
    "frsqrte",
    "frsqrts",
    "fsqrt",
    "fsub",
    "scvtf",
    "ucvtf",
    // integer AdvSIMD
    "abs",
    "add",
    "addhn",
    "addhn2",
    "addp",
    "addv",
    "and",
    "bic",
    "bif",
    "bit",
    "bsl",
    "cls",
    "clz",
    "cmeq",
    "cmge",
    "cmgt",
    "cmhi",
    "cmhs",
    "cmle",
    "cmlt",
    "cmtst",
    "cnt",
    "dup",
    "eor",
    "ext",
    "ins",
    "ld1",
    "ld1r",
    "ld2",
    "ld2r",
    "ld3",
    "ld3r",
    "ld4",
    "ld4r",
    "mla",
    "mls",
    "mov",
    "movi",
    "mul",
    "mvn",
    "mvni",
    "neg",
    "not",
    "orn",
    "orr",
    "pmul",
    "pmull",
    "pmull2",
    "raddhn",
    "raddhn2",
    "rbit",
    "rev16",
    "rev32",
    "rev64",
    "rshrn",
    "rshrn2",
    "rsubhn",
    "rsubhn2",
    "saba",
    "sabal",
    "sabal2",
    "sabd",
    "sabdl",
    "sabdl2",
    "sadalp",
    "saddl",
    "saddl2",
    "saddlp",
    "saddlv",
    "saddw",
    "saddw2",
    "shadd",
    "shl",
    "shll",
    "shll2",
    "shrn",
    "shrn2",
    "shsub",
    "sli",
    "smax",
    "smaxp",
    "smaxv",
    "smin",
    "sminp",
    "sminv",
    "smlal",
    "smlal2",
    "smlsl",
    "smlsl2",
    "smov",
    "smull",
    "smull2",
    "sqabs",
    "sqadd",
    "sqdmlal",
    "sqdmlal2",
    "sqdmlsl",
    "sqdmlsl2",
    "sqdmulh",
    "sqdmull",
    "sqdmull2",
    "sqneg",
    "sqrdmulh",
    "sqrshl",
    "sqrshrn",
    "sqrshrn2",
    "sqrshrun",
    "sqrshrun2",
    "sqshl",
    "sqshlu",
    "sqshrn",
    "sqshrn2",
    "sqshrun",
    "sqshrun2",
    "sqsub",
    "sqxtn",
    "sqxtn2",
    "sqxtun",
    "sqxtun2",
    "srhadd",
    "sri",
    "srshl",
    "srshr",
    "srsra",
    "sshl",
    "sshll",
    "sshll2",
    "sshr",
    "ssra",
    "ssubl",
    "ssubl2",
    "ssubw",
    "ssubw2",
    "st1",
    "st2",
    "st3",
    "st4",
    "sub",
    "subhn",
    "subhn2",
    "suqadd",
    "sxtl",
    "sxtl2",
    "tbl",
    "tbx",
    "trn1",
    "trn2",
    "uaba",
    "uabal",
    "uabal2",
    "uabd",
    "uabdl",
    "uabdl2",
    "uadalp",
    "uaddl",
    "uaddl2",
    "uaddlp",
    "uaddlv",
    "uaddw",
    "uaddw2",
    "uhadd",
    "uhsub",
    "umax",
    "umaxp",
    "umaxv",
    "umin",
    "uminp",
    "uminv",
    "umlal",
    "umlal2",
    "umlsl",
    "umlsl2",
    "umov",
    "umull",
    "umull2",
    "uqadd",
    "uqrshl",
    "uqrshrn",
    "uqrshrn2",
    "uqshl",
    "uqshrn",
    "uqshrn2",
    "uqsub",
    "uqxtn",
    "uqxtn2",
    "urecpe",
    "urhadd",
    "urshl",
    "urshr",
    "ursqrte",
    "ursra",
    "ushl",
    "ushll",
    "ushll2",
    "ushr",
    "usqadd",
    "usra",
    "usubl",
    "usubl2",
    "usubw",
    "usubw2",
    "uxtl",
    "uxtl2",
    "uzp1",
    "uzp2",
    "xtn",
    "xtn2",
    "zip1",
    "zip2",
];

const A64_COND: [&str; 18] = [
    "eq", "ne", "cs", "hs", "cc", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le",
    "al", "nv",
];

/// The aarch64 allowlist (module documentation).
pub fn a64_allowed() -> &'static BTreeSet<String> {
    static SET: OnceLock<BTreeSet<String>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut s: BTreeSet<String> = A64_BASE.iter().map(|m| m.to_string()).collect();
        s.extend(A64_SIMD.iter().map(|m| m.to_string()));
        s.extend(A64_COND.iter().map(|c| format!("b.{c}")));
        s
    })
}

/// aarch64 instructions refused by name, with the reason.
pub fn a64_refused(m: &str) -> Option<&'static str> {
    let any = |l: &[&str]| l.contains(&m);
    Some(match m {
        "svc" | "hvc" | "smc" => "a system, hypervisor or secure-monitor call",
        "mrs" | "msr" => "a system register access (no timer, counter or ID register reads)",
        "sys" | "sysl" | "dc" | "ic" | "at" | "tlbi" | "eret" | "drps" => {
            "a system, cache or TLB instruction"
        }
        "brk" | "hlt" | "dcps1" | "dcps2" | "dcps3" => "a debug trap",
        "isb" | "dsb" | "dmb" | "clrex" | "hint" | "yield" | "wfe" | "wfi" | "sev" | "sevl"
        | "esb" | "csdb" | "sb" | "ssbb" | "pssbb" => "a barrier or wait hint",
        "eor3" | "rax1" | "xar" | "bcax" => {
            "the SHA3 extension (not ARMv8.0 AdvSIMD; Valgrind 3.22 cannot run it)"
        }
        "sha512h" | "sha512h2" | "sha512su0" | "sha512su1" => "the SHA512 extension",
        "sha1c" | "sha1h" | "sha1m" | "sha1p" | "sha1su0" | "sha1su1" | "sha256h" | "sha256h2"
        | "sha256su0" | "sha256su1" | "aese" | "aesd" | "aesmc" | "aesimc" => {
            "the cryptographic extension (not ARMv8.0 AdvSIMD)"
        }
        "sdot" | "udot" | "usdot" | "sudot" | "sqrdmlah" | "sqrdmlsh" => {
            "a post-ARMv8.0 AdvSIMD extension (dot product, RDM)"
        }
        _ if m.starts_with("crc32") => "the CRC32 extension (not ARMv8.0)",
        _ if m.starts_with("sm3") || m.starts_with("sm4") => "the SM3/SM4 extension",
        _ if m.starts_with("pac")
            || m.starts_with("aut")
            || m.starts_with("xpac")
            || any(&[
                "bti", "retaa", "retab", "braa", "brab", "blraa", "blrab", "braaz",
            ]) =>
        {
            "pointer authentication or BTI"
        }
        _ if m.starts_with("ldxr")
            || m.starts_with("ldaxr")
            || m.starts_with("stxr")
            || m.starts_with("stlxr")
            || m.starts_with("ldxp")
            || m.starts_with("ldaxp")
            || m.starts_with("stxp")
            || m.starts_with("stlxp")
            || m.starts_with("ldar")
            || m.starts_with("ldapr")
            || m.starts_with("stlr")
            || m.starts_with("ldlar")
            || m.starts_with("stllr")
            || m.starts_with("cas")
            || m.starts_with("swp")
            || m.starts_with("ldadd")
            || m.starts_with("ldclr")
            || m.starts_with("ldeor")
            || m.starts_with("ldset")
            || m.starts_with("ldsmax")
            || m.starts_with("ldsmin")
            || m.starts_with("ldumax")
            || m.starts_with("ldumin")
            || m.starts_with("stadd")
            || m.starts_with("stclr")
            || m.starts_with("steor")
            || m.starts_with("stset")
            || m.starts_with("stsmax")
            || m.starts_with("stsmin")
            || m.starts_with("stumax")
            || m.starts_with("stumin") =>
        {
            "an exclusive, acquire/release or atomic access (verify shares no memory)"
        }
        _ if m.starts_with("ldtr") || m.starts_with("sttr") => "an unprivileged load or store",
        _ => return None,
    })
}

/// One instruction of `objdump -d` output.
#[derive(Debug, PartialEq)]
pub struct Insn {
    pub section: String,
    pub symbol: String,
    pub sym_addr: u64,
    pub addr: u64,
    pub bytes: Vec<u8>,
    /// Everything after the bytes: prefixes, mnemonic, operands.
    pub text: String,
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    for w in s.split_whitespace() {
        // aarch64 prints one 32-bit word's value (`d65f03c0`, the bytes
        // c0 03 5f d6 in memory: little-endian), x86 single bytes.
        if w.len() % 2 != 0 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        for k in (0..w.len()).step_by(2).rev() {
            v.push(u8::from_str_radix(&w[k..k + 2], 16).ok()?);
        }
    }
    Some(v)
}

/// The instructions of `objdump -d` output (GNU binutils' format: a
/// `Disassembly of section` line per section, `<symbol>:` headers, then
/// `addr:<tab>bytes<tab>instruction`). A line with bytes but no
/// instruction (a long x86 instruction wrapped) adds its bytes to the
/// previous instruction.
pub fn parse_objdump(text: &str) -> Vec<Insn> {
    let mut out: Vec<Insn> = Vec::new();
    let (mut section, mut symbol, mut sym_addr) = (String::new(), String::new(), 0u64);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Disassembly of section ") {
            section = rest.trim_end_matches(':').to_string();
            symbol.clear();
            continue;
        }
        let t = line.trim();
        // `0000000000000000 <name>:`
        if let Some((a, rest)) = t.split_once(' ') {
            if let (Ok(addr), Some(name)) = (
                u64::from_str_radix(a, 16),
                rest.strip_prefix('<').and_then(|r| r.strip_suffix(">:")),
            ) {
                symbol = name.to_string();
                sym_addr = addr;
                continue;
            }
        }
        let Some((a, rest)) = t.split_once(':') else {
            continue;
        };
        let Ok(addr) = u64::from_str_radix(a.trim(), 16) else {
            continue;
        };
        let rest = rest.trim_start_matches([' ', '\t']);
        let (bytes, insn) = match rest.split_once('\t') {
            Some((b, i)) => (b, i.trim()),
            None => (rest, ""),
        };
        let Some(bytes) = hex_bytes(bytes) else {
            continue;
        };
        if insn.is_empty() {
            if let Some(last) = out.last_mut() {
                last.bytes.extend(bytes);
            }
            continue;
        }
        out.push(Insn {
            section: section.clone(),
            symbol: symbol.clone(),
            sym_addr,
            addr,
            bytes,
            text: insn.to_string(),
        });
    }
    out
}

/// Splits an x86 instruction's text into its prefix words, mnemonic and
/// operands (`rep stos QWORD PTR es:[rdi],rax` -> [rep], stos, ...).
fn x86_split(text: &str) -> (Vec<&str>, &str, &str) {
    let mut prefixes = Vec::new();
    let mut rest = text.trim();
    loop {
        let (w, r) = match rest.split_once(char::is_whitespace) {
            Some((w, r)) => (w, r.trim_start()),
            None => (rest, ""),
        };
        let is_prefix = X86_PREFIXES.contains(&w)
            || w == "lock"
            || w == "fs"
            || w == "gs"
            || w == "notrack"
            || w == "bnd"
            || w == "{evex}"
            || w.starts_with("rex");
        if is_prefix && !w.is_empty() {
            prefixes.push(w);
            rest = r;
            if rest.is_empty() {
                return (prefixes, "", "");
            }
        } else {
            let ops = r.split('#').next().unwrap_or("").trim();
            return (prefixes, w, ops);
        }
    }
}

/// Register-name words of an operand string (`ymm0`, `k1`, `st(0)`...),
/// symbol names objdump adds in `<...>` left out.
fn words(ops: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut depth = 0;
    let mut start = None;
    for (k, c) in ops.char_indices() {
        let word = c.is_ascii_alphanumeric() || c == '_';
        if word && depth == 0 {
            start.get_or_insert(k);
            continue;
        }
        if let Some(s) = start.take() {
            v.push(&ops[s..k]);
        }
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ => {}
        }
    }
    if let Some(s) = start {
        v.push(&ops[s..]);
    }
    v
}

fn numbered(w: &str, prefix: &str, range: std::ops::RangeInclusive<u32>) -> bool {
    w.strip_prefix(prefix)
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| range.contains(&n))
}

/// Why an x86_64 instruction is refused, if it is.
pub fn x86_problem(insn: &Insn) -> Option<String> {
    let text = insn.text.as_str();
    if text.contains("(bad)") {
        return Some("undecodable bytes (`(bad)`) in an executable section".into());
    }
    let (prefixes, m, ops) = x86_split(text);
    for p in &prefixes {
        match *p {
            "lock" => return Some(format!("`{text}`: {}", x86_refused("lock").unwrap())),
            "fs" | "gs" => {
                return Some(format!(
                    "`{text}`: an fs/gs segment override (the thread pointer)"
                ))
            }
            // gcc's -fcf-protection (Ubuntu's default) marks a switch's
            // jump-table jump `notrack jmp reg`: an ignored prefix (0x3e) on
            // an indirect jump or call, nothing else.
            "notrack" if prefixes.len() == 1 && matches!(m, "jmp" | "call") => {}
            "notrack" | "bnd" => return Some(format!("`{text}`: a CET/MPX prefix")),
            "{evex}" => return Some(format!("`{text}`: EVEX encoding (AVX-512)")),
            _ => {}
        }
    }
    if m.is_empty() {
        return None; // a prefix on its own line: the next line is checked
    }
    if m.starts_with('.') {
        return Some(format!(
            "`{text}`: data or undecodable bytes in an executable section"
        ));
    }
    if let Some(why) = x86_refused(m) {
        return Some(format!("`{m}`: {why}"));
    }
    // EVEX: a 0x62 opcode byte after the legacy and REX prefixes.
    let first = insn.bytes.iter().find(|&&b| {
        !matches!(
            b,
            0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0x66 | 0x67 | 0xf0 | 0xf2 | 0xf3 | 0x40
                ..=0x4f
        )
    });
    if first == Some(&0x62) {
        return Some(format!("`{text}`: EVEX encoding (AVX-512)"));
    }
    if ops.contains('{') {
        return Some(format!(
            "`{text}`: an operand decoration ({{k}}, {{z}}, {{1toN}}, rounding): AVX-512"
        ));
    }
    if ops.contains("fs:") || ops.contains("gs:") {
        return Some(format!(
            "`{text}`: an fs/gs segment override (the thread pointer)"
        ));
    }
    for w in words(ops) {
        if w.starts_with("zmm") {
            return Some(format!("`{text}`: a zmm register (AVX-512)"));
        }
        if numbered(w, "k", 0..=7) {
            return Some(format!("`{text}`: a mask register (AVX-512)"));
        }
        if numbered(w, "xmm", 16..=31) || numbered(w, "ymm", 16..=31) {
            return Some(format!(
                "`{text}`: a register only EVEX can encode (AVX-512)"
            ));
        }
        if numbered(w, "mm", 0..=7) {
            return Some(format!("`{text}`: an MMX register"));
        }
        if w == "st" {
            return Some(format!("`{text}`: an x87 register"));
        }
        if numbered(w, "bnd", 0..=3) || numbered(w, "tmm", 0..=7) {
            return Some(format!("`{text}`: an MPX or AMX register"));
        }
    }
    if !x86_allowed().contains(m) {
        return Some(format!(
            "`{m}` is not on the x86_64 allowlist (general purpose, SSE to SSE4.2, AVX, AVX2, \
             POPCNT, BMI1, BMI2, ADX, LZCNT, MOVBE)"
        ));
    }
    None
}

/// Why an aarch64 instruction is refused, if it is.
pub fn a64_problem(insn: &Insn) -> Option<String> {
    let text = insn.text.as_str();
    if text.contains("(bad)") || text.contains("undefined") || text.starts_with(".inst") {
        return Some(format!(
            "`{text}`: undecodable bytes in an executable section"
        ));
    }
    let (m, ops) = match text.split_once(char::is_whitespace) {
        Some((m, o)) => (m, o.trim()),
        None => (text, ""),
    };
    if m.starts_with('.') {
        return Some(format!("`{text}`: data in an executable section"));
    }
    if let Some(why) = a64_refused(m) {
        return Some(format!("`{m}`: {why}"));
    }
    let ops = ops
        .split("//")
        .next()
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("");
    for w in words(ops) {
        if numbered(w, "z", 0..=31) || numbered(w, "p", 0..=15) || w == "za" {
            return Some(format!("`{text}`: an SVE or SME register"));
        }
    }
    if (m == "pmull" || m == "pmull2") && ops.contains(".1q") {
        return Some(format!(
            "`{text}`: the 64-bit polynomial multiply (cryptographic extension)"
        ));
    }
    if !a64_allowed().contains(m) {
        return Some(format!(
            "`{m}` is not on the aarch64 allowlist (base A64, floating point and ARMv8.0 AdvSIMD)"
        ));
    }
    None
}

/// The x86_64 direct-branch targets that are not instruction boundaries of
/// the linear disassembly (bytes inside another instruction).
fn x86_bad_targets(insns: &[Insn]) -> Vec<String> {
    let starts: BTreeSet<(&str, u64)> =
        insns.iter().map(|i| (i.section.as_str(), i.addr)).collect();
    let mut out = Vec::new();
    for i in insns {
        let (_, m, ops) = x86_split(&i.text);
        if !(m.starts_with('j') || m == "call" || m.starts_with("loop")) {
            continue;
        }
        let Some(first) = ops.split_whitespace().next() else {
            continue;
        };
        let Ok(target) = u64::from_str_radix(first, 16) else {
            continue; // indirect (a register or memory operand)
        };
        if !starts.contains(&(i.section.as_str(), target)) {
            out.push(format!(
                "{} at {}+0x{:x}: `{}` jumps to 0x{target:x}, inside another instruction",
                i.section,
                i.symbol,
                i.addr - i.sym_addr,
                i.text
            ));
        }
    }
    out
}

/// The target address of a direct branch or call (`jmp`, `j<cc>`, `call`,
/// `loop*`, `jrcxz` on x86_64; `b`, `bl`, `b.<cond>`, `cbz`, `cbnz`, `tbz`,
/// `tbnz` on aarch64), as objdump prints it; None for any other instruction
/// and for an indirect one (a register or memory operand).
pub fn branch_target(arch: &str, insn: &Insn) -> Option<u64> {
    let target = match arch {
        "x86_64" => {
            let (_, m, ops) = x86_split(&insn.text);
            let direct = m.starts_with('j') || m == "call" || m.starts_with("loop");
            if !direct {
                return None;
            }
            ops.split_whitespace().next()?
        }
        _ => {
            let (m, ops) = insn.text.split_once(char::is_whitespace)?;
            let branch =
                matches!(m, "b" | "bl" | "cbz" | "cbnz" | "tbz" | "tbnz") || m.starts_with("b.");
            if !branch {
                return None;
            }
            // `tbz w0, #3, 40 <f+0x40>  // ...`: the last operand.
            let ops = ops.split("//").next()?.split('<').next()?;
            ops.rsplit(',').next()?.split_whitespace().next()?
        }
    };
    u64::from_str_radix(target, 16).ok()
}

/// Valgrind's client-request preamble (`valgrind.h` 3.22,
/// `__SPECIAL_INSTRUCTION_PREAMBLE`; memcheck's, Callgrind's and every other
/// tool's requests are this sequence followed by a marker instruction):
/// x86_64 `rol rdi,3; rol rdi,13; rol rdi,61; rol rdi,51`, aarch64
/// `ror x12,x12,#3; #13; #51; #61`.
pub const VALGRIND_PREAMBLES: [(&str, [u8; 16]); 2] = [
    (
        "x86_64",
        [
            0x48, 0xc1, 0xc7, 0x03, 0x48, 0xc1, 0xc7, 0x0d, 0x48, 0xc1, 0xc7, 0x3d, 0x48, 0xc1,
            0xc7, 0x33,
        ],
    ),
    (
        "aarch64",
        [
            0x8c, 0x0d, 0xcc, 0x93, 0x8c, 0x35, 0xcc, 0x93, 0x8c, 0xcd, 0xcc, 0x93, 0x8c, 0xf5,
            0xcc, 0x93,
        ],
    ),
];

/// The offsets in `bytes` (code of architecture `arch`) at which Valgrind's
/// client-request preamble starts, searched at every offset.
pub fn valgrind_preambles(arch: &str, bytes: &[u8]) -> Vec<usize> {
    let Some((_, p)) = VALGRIND_PREAMBLES.iter().find(|(a, _)| *a == arch) else {
        return Vec::new();
    };
    bytes
        .windows(p.len())
        .enumerate()
        .filter(|(_, w)| w == p)
        .map(|(k, _)| k)
        .collect()
}

/// The check of the tree's code as linked into a runner: `text` is the
/// disassembly (`objdump -d -z` with [`objdump_args`], `--start-address` and
/// `--stop-address`) of the half-open range `begin..end` that holds every
/// executable byte of the tree; `external(target)` names an allowed function
/// outside the tree at that address (a PLT entry or a judge-linked symbol of
/// an allowed name), if there is one. Refuses: a range the disassembly does
/// not cover exactly, every instruction [`check_disassembly`] refuses, a
/// direct branch to an address that is neither an instruction boundary of
/// the range nor an allowed function, and Valgrind's client-request preamble
/// at any offset.
pub fn check_linked(
    arch: &str,
    text: &str,
    begin: u64,
    end: u64,
    external: &dyn Fn(u64) -> Option<String>,
) -> Vec<String> {
    let insns: Vec<Insn> = parse_objdump(text)
        .into_iter()
        .filter(|i| i.addr >= begin && i.addr < end)
        .collect();
    let mut out = Vec::new();
    let at = |i: &Insn| {
        format!(
            "{}+0x{:x} (0x{:x})",
            if i.symbol.is_empty() { "?" } else { &i.symbol },
            i.addr - i.sym_addr,
            i.addr
        )
    };
    // Every byte, once, in order.
    let mut next = begin;
    let mut bytes = Vec::new();
    for i in &insns {
        if i.addr != next {
            out.push(format!(
                "the disassembly of the tree's linked code skips or repeats bytes at 0x{next:x} \
                 (an instruction at 0x{:x})",
                i.addr
            ));
            return out;
        }
        next += i.bytes.len() as u64;
        bytes.extend_from_slice(&i.bytes);
    }
    if next != end {
        out.push(format!(
            "the disassembly of the tree's linked code ends at 0x{next:x}, not 0x{end:x}"
        ));
        return out;
    }
    let mut seen = BTreeSet::new();
    let starts: BTreeSet<u64> = insns.iter().map(|i| i.addr).collect();
    for i in &insns {
        let p = match arch {
            "x86_64" => x86_problem(i),
            "aarch64" => a64_problem(i),
            _ => Some(format!("no allowlist for architecture {arch}")),
        };
        if let Some(p) = p {
            if seen.insert((i.symbol.clone(), p.clone())) {
                out.push(format!("linked, at {}: {p}", at(i)));
            }
        }
        let Some(t) = branch_target(arch, i) else {
            continue;
        };
        if (begin..end).contains(&t) {
            if !starts.contains(&t) {
                out.push(format!(
                    "linked, at {}: `{}` jumps to 0x{t:x}, inside another instruction",
                    at(i),
                    i.text
                ));
            }
        } else if external(t).is_none() {
            out.push(format!(
                "linked, at {}: `{}` jumps to 0x{t:x}, outside the tree's code and not an \
                 allowed function ({})",
                at(i),
                i.text,
                crate::toolchain::LIBC_ALLOWED.join(", ")
            ));
        }
    }
    for k in valgrind_preambles(arch, &bytes) {
        let a = begin + k as u64;
        let sym = insns
            .iter()
            .rev()
            .find(|i| i.addr <= a)
            .map(|i| format!("{}+0x{:x}", i.symbol, a - i.sym_addr))
            .unwrap_or_default();
        out.push(format!(
            "linked, at {sym} (0x{a:x}): Valgrind's client-request preamble (the tree may not \
             talk to Valgrind)"
        ));
    }
    out
}

/// Checks the disassembly `text` of one object of architecture `arch`
/// (`x86_64` or `aarch64`): problems as `<section> at <symbol>+0x<off>:
/// <why>`, one per distinct reason and symbol.
pub fn check_disassembly(arch: &str, text: &str) -> Vec<String> {
    let insns = parse_objdump(text);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for i in &insns {
        let p = match arch {
            "x86_64" => x86_problem(i),
            "aarch64" => a64_problem(i),
            _ => Some(format!("no allowlist for architecture {arch}")),
        };
        if let Some(p) = p {
            if seen.insert((i.symbol.clone(), p.clone())) {
                out.push(format!(
                    "{} at {}+0x{:x}: {p}",
                    i.section,
                    if i.symbol.is_empty() { "?" } else { &i.symbol },
                    i.addr - i.sym_addr
                ));
            }
        }
    }
    if arch == "x86_64" {
        out.extend(x86_bad_targets(&insns));
    }
    out
}

/// objdump's arguments for `arch`: every executable section, zero runs
/// decoded (`-z`), Intel syntax on x86_64 (no operand-size suffixes), long
/// instructions on one line.
pub fn objdump_args(arch: &str) -> Vec<&'static str> {
    match arch {
        "x86_64" => vec!["-d", "-z", "-M", "intel", "--insn-width=16"],
        _ => vec!["-d", "-z"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real `objdump -d -z -M intel --insn-width=16` output (binutils 2.42),
    /// trimmed: compiler output and the fixture's AVX2 routine, with the
    /// padding forms gcc emits.
    const X86_OK: &str = "
u1.o:     file format elf64-x86-64


Disassembly of section .text:

0000000000000000 <pqv_fx_copy32>:
   0:\tc5 fe 6f 06                                     \tvmovdqu ymm0,YMMWORD PTR [rsi]
   4:\tc5 fe 7f 07                                     \tvmovdqu YMMWORD PTR [rdi],ymm0
   8:\tc5 f8 77                                        \tvzeroupper
   b:\tc3                                              \tret
   c:\t66 90                                           \txchg   ax,ax
   e:\t66 2e 0f 1f 84 00 00 00 00 00                   \tcs nop WORD PTR [rax+rax*1+0x0]
  18:\t66 66 2e 0f 1f 84 00 00 00 00 00                \tdata16 cs nop WORD PTR [rax+rax*1+0x0]
  23:\t0f 1f 00                                        \tnop    DWORD PTR [rax]
  26:\tf3 48 ab                                        \trep stos QWORD PTR es:[rdi],rax
  29:\t74 03                                           \tje     2e <pqv_fx_copy32+0x2e>
  2b:\tf3 0f b8 c7                                     \tpopcnt eax,edi
  2f:\tc4 e2 7d 40 c1                                  \tvpmulld ymm0,ymm0,ymm1
  34:\t0f 47 c1                                        \tcmova  eax,ecx
  37:\tc4 e2 f3 f6 c0                                  \tmulx   rax,rcx,rax
  3c:\t66 48 0f 38 f6 c1                               \tadcx   rax,rcx
  42:\te8 00 00 00 00                                  \tcall   47 <pqv_fx_copy32+0x47>
  47:\tc5 fc c2 c1 01                                  \tvcmpltps ymm0,ymm0,ymm1
  4c:\t3e ff e0                                        \tnotrack jmp rax
";

    fn mk(text: &str) -> String {
        format!(
            "Disassembly of section .text:\n\n0000000000000000 <f>:\n   0:\t{text}\n   9:\tc3 \tret\n"
        )
    }

    #[test]
    fn x86_compiler_output_and_padding_pass() {
        let p = check_disassembly("x86_64", X86_OK);
        // je 2e: 0x2e is inside popcnt (0x2b..0x2f): the one problem.
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("inside another instruction"), "{p:?}");
        let fixed = X86_OK.replace(
            "je     2e <pqv_fx_copy32+0x2e>",
            "je     2f <pqv_fx_copy32+0x2f>",
        );
        assert!(check_disassembly("x86_64", &fixed).is_empty());
    }

    #[test]
    fn x86_refusals_name_the_instruction_and_symbol() {
        for (line, why) in [
            ("0f 05                \tsyscall", "`syscall`: a system call"),
            (
                "0f 31                \trdtsc",
                "`rdtsc`: a timer or counter read",
            ),
            ("0f a2                \tcpuid", "`cpuid`"),
            ("cc                   \tint3", "software interrupt"),
            ("0f 01 d0             \txgetbv", "`xgetbv`"),
            ("48 0f c7 f0          \trdrand rax", "a random number"),
            (
                "62 f1 7c 48 58 c1    \tvaddps zmm0,zmm0,zmm1",
                "EVEX encoding",
            ),
            (
                "62 f1 7d 28 fe c1    \tvpaddd ymm0,ymm0,ymm1",
                "EVEX encoding",
            ),
            (
                "62 f3 75 28 25 c2 96 \tvpternlogd ymm0,ymm1,ymm2,0x96",
                "EVEX encoding",
            ),
            ("c5 f8 92 c8          \tkmovw  k1,eax", "a mask register"),
            ("0f fe c1             \tpaddd  mm0,mm1", "an MMX register"),
            ("d9 c0                \tfld    st(0)", "an x87 register"),
            (
                "64 48 8b 04 25 28 00 00 00 \tmov    rax,QWORD PTR fs:0x28",
                "thread pointer",
            ),
            (
                "f0 48 0f c1 07       \tlock xadd QWORD PTR [rdi],rax",
                "lock prefix",
            ),
            ("ff                   \t(bad)", "undecodable"),
            ("f2 ff e0             \tbnd jmp rax", "CET/MPX prefix"),
            (
                "3e 8b 07             \tnotrack mov eax,DWORD PTR [rdi]",
                "CET/MPX prefix",
            ),
            ("9c                   \tpushf", "flags-register"),
            (
                "c4 e2 75 a8 c2       \tvfmadd213ps ymm0,ymm1,ymm2",
                "`vfmadd213ps` is not on",
            ),
            (
                "66 0f 38 de c1       \taesdec xmm0,xmm1",
                "`aesdec` is not on",
            ),
        ] {
            let p = check_disassembly("x86_64", &mk(line));
            assert_eq!(p.len(), 1, "{line}: {p:?}");
            assert!(p[0].contains(why), "{line}: {p:?}");
            assert!(p[0].starts_with(".text at f+0x0: "), "{line}: {p:?}");
        }
    }

    /// Real `objdump -d -z` output (binutils 2.42, aarch64), trimmed.
    const A64_OK: &str = "
u1.o:     file format elf64-littleaarch64


Disassembly of section .text:

0000000000000000 <pqv_fx_copy32>:
   0:\t4c40a020 \tld1\t{v0.16b, v1.16b}, [x1]
   4:\t4c00a000 \tst1\t{v0.16b, v1.16b}, [x0]
   8:\td65f03c0 \tret
   c:\td503201f \tnop
  10:\t4ea08400 \tadd\tv0.4s, v0.4s, v0.4s
  14:\t6ea1b400 \tsqrdmulh\tv0.4s, v0.4s, v1.4s
  18:\t54000040 \tb.eq\t20 <pqv_fx_copy32+0x20>  // b.none
  1c:\t9b017c00 \tmul\tx0, x0, x1
  20:\t0e205800 \tcnt\tv0.8b, v0.8b
";

    #[test]
    fn a64_compiler_output_passes() {
        assert!(check_disassembly("aarch64", A64_OK).is_empty());
    }

    #[test]
    fn a64_refusals() {
        for (line, why) in [
            ("d4000001 \tsvc\t#0x0", "`svc`"),
            ("d53be040 \tmrs\tx0, cntvct_el0", "system register"),
            ("ce000000 \teor3\tv0.16b, v0.16b, v0.16b, v0.16b", "SHA3"),
            ("ce608c00 \trax1\tv0.2d, v0.2d, v0.2d", "SHA3"),
            ("ce800000 \txar\tv0.2d, v0.2d, v0.2d, #0", "SHA3"),
            ("ce200000 \tbcax\tv0.16b, v0.16b, v0.16b, v0.16b", "SHA3"),
            ("ce608000 \tsha512h\tq0, q0, v0.2d", "SHA512"),
            ("04a00000 \tadd\tz0.s, z0.s, z0.s", "SVE"),
            ("25d8e3e0 \tptrue\tp0.d", "SVE"),
            ("00000000 \t.inst\t0x00000000 ; undefined", "undecodable"),
            (
                "12345678 \t.word\t0x12345678",
                "data in an executable section",
            ),
            ("d4200000 \tbrk\t#0x0", "debug trap"),
            ("c85f7c00 \tldxr\tx0, [x0]", "exclusive"),
            ("9ac04c00 \tcrc32x\tw0, w0, x0", "CRC32"),
            ("0ee0e000 \tpmull\tv0.1q, v0.1d, v0.1d", "polynomial"),
            ("4e9c9400 \tsdot\tv0.4s, v0.16b, v28.16b", "dot product"),
        ] {
            let p = check_disassembly("aarch64", &mk(line));
            assert_eq!(p.len(), 1, "{line}: {p:?}");
            assert!(p[0].contains(why), "{line}: {p:?}");
        }
    }

    #[test]
    fn allowlist_sizes() {
        // Kept here so a change to the lists is a visible change.
        assert!(x86_allowed().len() > 700, "{}", x86_allowed().len());
        assert!(a64_allowed().len() > 300, "{}", a64_allowed().len());
        for m in [
            "vpaddd", "vpmuldq", "vpermq", "pshufb", "vpshufb", "popcnt", "jae", "cmovne",
        ] {
            assert!(x86_allowed().contains(m), "{m}");
        }
        for m in [
            "syscall",
            "rdtsc",
            "cpuid",
            "vpternlogd",
            "emms",
            "fld",
            "kmovw",
        ] {
            assert!(!x86_allowed().contains(m), "{m}");
        }
        for m in ["eor3", "rax1", "svc", "mrs", "ld1w", "ptrue"] {
            assert!(!a64_allowed().contains(m), "{m}");
        }
    }

    #[test]
    fn wrapped_bytes_join_the_instruction() {
        let t = "Disassembly of section .text:\n\n0000000000000000 <f>:\n   0:\t62 f1 7c 48 58 c1 00 \tvaddps zmm0,zmm0,zmm1\n   7:\t00 00\n";
        let i = parse_objdump(t);
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].bytes.len(), 9);
    }

    /// The review's exploit-hidden as linked (x86_64): a jump from another
    /// section into the immediate of a `mov` that holds `rdtsc; ret`.
    const X86_LINKED: &str = "
Disassembly of section .text:

0000000000001200 <pqv_tree_text_begin>:
    1200:\t52                                              \tpush   rdx
    1201:\te8 0b 00 00 00                                  \tcall   1211 <pqv_poc_entry>
    1206:\t5a                                              \tpop    rdx
    1207:\tc3                                              \tret

0000000000001208 <pqv_poc_hidden>:
    1208:\tb8 0f 31 c3 90                                  \tmov    eax,0x90c3310f
    120d:\tc3                                              \tret
    120e:\t66 90                                           \txchg   ax,ax
    1210:\t90                                              \tnop

0000000000001211 <pqv_poc_entry>:
    1211:\te9 f3 ff ff ff                                  \tjmp    1209 <pqv_poc_hidden+0x1>
    1216:\te8 15 fe ff ff                                  \tcall   1030 <memcpy@plt>
    121b:\tc3                                              \tret
";

    fn plt(t: u64) -> Option<String> {
        (t == 0x1030).then(|| "memcpy".to_string())
    }

    #[test]
    fn linked_hidden_jump_is_refused() {
        let p = check_linked("x86_64", X86_LINKED, 0x1200, 0x121c, &plt);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].contains("pqv_poc_entry+0x0") && p[0].contains("inside another instruction"),
            "{p:?}"
        );
        // To the instruction boundary, it passes.
        let ok = X86_LINKED.replace(
            "jmp    1209 <pqv_poc_hidden+0x1>",
            "jmp    1208 <pqv_poc_hidden>",
        );
        assert!(check_linked("x86_64", &ok, 0x1200, 0x121c, &plt).is_empty());
        // A call to anything but an allowed function outside the tree.
        let far = ok.replace("call   1030 <memcpy@plt>", "call   1040 <getpid@plt>");
        let p = check_linked("x86_64", &far, 0x1200, 0x121c, &plt);
        assert!(
            p.len() == 1 && p[0].contains("outside the tree's code"),
            "{p:?}"
        );
        // The range must be covered exactly: a skipped byte, a short end.
        let gap = ok.replace(
            "    1206:\t5a                                              \tpop    rdx\n",
            "",
        );
        assert!(check_linked("x86_64", &gap, 0x1200, 0x121c, &plt)[0].contains("skips"));
        assert!(check_linked("x86_64", &ok, 0x1200, 0x1220, &plt)[0].contains("ends at"));
        // Instructions outside the range are not the tree's.
        assert!(check_linked("x86_64", &ok, 0x1208, 0x1211, &plt).is_empty());
    }

    #[test]
    fn valgrind_preamble_at_any_offset() {
        let p = VALGRIND_PREAMBLES[0].1;
        let mut code = vec![0x90, 0x48, 0xb8];
        code.extend_from_slice(&p);
        assert_eq!(valgrind_preambles("x86_64", &code), vec![3]);
        assert!(valgrind_preambles("aarch64", &code).is_empty());
        // As four `rol rdi` in a linked listing, and split across a movabs.
        let rols = "Disassembly of section .text:\n\n0000000000001000 <f>:\n\
                    \x20   1000:\t48 c1 c7 03 \trol    rdi,0x3\n    1004:\t48 c1 c7 0d \trol    rdi,0xd\n\
                    \x20   1008:\t48 c1 c7 3d \trol    rdi,0x3d\n    100c:\t48 c1 c7 33 \trol    rdi,0x33\n\
                    \x20   1010:\t48 87 db \txchg   rbx,rbx\n";
        let e = check_linked("x86_64", rols, 0x1000, 0x1013, &plt);
        assert!(
            e.len() == 1 && e[0].contains("client-request preamble"),
            "{e:?}"
        );
        let hidden = "Disassembly of section .text:\n\n0000000000001000 <f>:\n\
                      \x20   1000:\t48 b8 48 c1 c7 03 48 c1 c7 0d \tmovabs rax,0xdc7c14803c7c148\n\
                      \x20   100a:\t48 c1 c7 3d \trol    rdi,0x3d\n    100e:\t48 c1 c7 33 \trol    rdi,0x33\n";
        let e = check_linked("x86_64", hidden, 0x1000, 0x1012, &plt);
        assert!(e.len() == 1 && e[0].contains("f+0x2"), "{e:?}");
        // aarch64: ror x12, x12, #3, #13, #51, #61.
        let words = [0x93cc0d8cu32, 0x93cc358c, 0x93cccd8c, 0x93ccf58c];
        let b: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!(b.as_slice(), VALGRIND_PREAMBLES[1].1.as_slice());
        let a64 = "Disassembly of section .text:\n\n0000000000001000 <f>:\n\
                   \x20   1000:\t93cc0d8c \tror\tx12, x12, #3\n    1004:\t93cc358c \tror\tx12, x12, #13\n\
                   \x20   1008:\t93cccd8c \tror\tx12, x12, #51\n    100c:\t93ccf58c \tror\tx12, x12, #61\n";
        let e = check_linked("aarch64", a64, 0x1000, 0x1010, &plt);
        assert!(
            e.len() == 1 && e[0].contains("client-request preamble"),
            "{e:?}"
        );
    }

    #[test]
    fn linked_relocated_word_is_checked() {
        // exploit-reloc: a `nop` in the object, `mrs x0, cntvct_el0` linked.
        let a64 = "Disassembly of section .text:\n\n0000000000400600 <pqv_poc_timer>:\n\
                   \x20 400600:\td53be040 \tmrs\tx0, cntvct_el0\n  400604:\td65f03c0 \tret\n\
                   \x20 400608:\t94000002 \tbl\t400610 <pqv_poc_timer+0x10>\n\
                   \x20 40060c:\t97ffff7d \tbl\t400400 <memcpy@plt>\n\
                   \x20 400610:\t36180040 \ttbz\tw0, #3, 400618 <pqv_poc_timer+0x18>\n\
                   \x20 400614:\t54000000 \tb.eq\t400614 <pqv_poc_timer+0x14>  // b.none\n";
        let ext = |t: u64| (t == 0x400400).then(|| "memcpy".to_string());
        let e = check_linked("aarch64", a64, 0x400600, 0x400618, &ext);
        assert!(e.len() == 2, "{e:?}");
        assert!(e[0].contains("`mrs`"), "{e:?}");
        assert!(
            e[1].contains("tbz") && e[1].contains("outside the tree"),
            "{e:?}"
        );
    }

    #[test]
    fn branch_targets() {
        let i = |t: &str| Insn {
            section: ".text".into(),
            symbol: "f".into(),
            sym_addr: 0,
            addr: 0,
            bytes: vec![],
            text: t.into(),
        };
        for (arch, t, want) in [
            ("x86_64", "jmp    1209 <f+0x1>", Some(0x1209)),
            ("x86_64", "jne    20 <f+0x20>", Some(0x20)),
            ("x86_64", "call   1030 <memcpy@plt>", Some(0x1030)),
            ("x86_64", "notrack jmp rax", None),
            (
                "x86_64",
                "jmp    QWORD PTR [rip+0x2fe2]        # 4018 <x>",
                None,
            ),
            ("x86_64", "call   rax", None),
            ("x86_64", "mov    eax,0x1234", None),
            ("aarch64", "b\t40 <f+0x40>", Some(0x40)),
            ("aarch64", "bl\t0 <memcpy>", Some(0)),
            ("aarch64", "b.ne\t1c <f+0x1c>  // b.any", Some(0x1c)),
            ("aarch64", "cbz\tx0, 30 <f+0x30>", Some(0x30)),
            ("aarch64", "tbnz\tw1, #31, 44 <f+0x44>", Some(0x44)),
            ("aarch64", "br\tx16", None),
            ("aarch64", "blr\tx3", None),
            ("aarch64", "adr\tx0, 40 <f+0x40>", None),
        ] {
            assert_eq!(branch_target(arch, &i(t)), want, "{t}");
        }
    }
}
