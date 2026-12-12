# Fix 2 notes: the static checks after review 3

Branch `mldsa44-asm-fix2`. Scope: the build's static checks (`judge/ckit/src/{policy,machine,toolchain}.rs`,
`preflight/policy/`) and the emulated aarch64 run (`judge/ckit/src/emulate.rs`, `judge/c/emubox.c`, a few lines
in `verify.rs`, `setup.sh`, `challenge.toml`, `build.sh`). Fix 1 owns the run-time half (sandboxed runner,
CPU-time measurement, inputs). The two touch in two places: the command word `emulate::EMULATED_CHECK`
("check"; the integrator decides whether it becomes fix 1's "check-plain") and `toolchain::tree_code_start`,
which bench's `layout_shifts` should use.

**Status: every check is unit-tested on macOS (cargo test, clippy and fmt are clean). None of the following has
run yet: the Linux pipeline on either host, the review PoCs, the preflight patches, the launcher's allowlist
under strace, and every measurement marked PENDING. Docker Desktop's engine died at 22:35, and this agent was
not allowed to restart it.** So the allowlist in `emubox.c` is what qemu-user is known to need, not what strace
showed.

## What each finding became

| Finding | Built | Test |
|---|---|---|
| M2 linked code | `toolchain::check_runner` runs on every linked runner, the emulated one included. The tree's code is one range, `[pqv_tree_text_begin, pqv_tree_text_end)`: linker-script symbols, exactly one of each, with a size equal to the merged `.text`. That range is disassembled as linked and checked by `machine::check_linked`: the instructions must cover the range with no gaps, each must be on the allowlist, and every direct branch must land on an instruction start inside the range or on an allowed import. An allowed import is a global `T`/`W` symbol the build may call, or a `.plt`/`.plt.sec`/`.iplt` entry for one; a static runner's `*ABS*+0x..@plt` stubs are resolved by address. | `machine::tests::linked_hidden_jump_is_refused`, `linked_relocated_word_is_checked`, `branch_targets`; `toolchain::tests::plt_and_markers`; preflight `hidden-jump`, `reloc` |
| M2 `.reloc` | `.reloc` added to `policy::ASM_REFUSED` ("no explicit relocations") | `policy::tests::reloc_is_refused_in_assembly`; preflight `reloc` |
| M2 Valgrind requests | `machine::valgrind_preambles` checks every byte offset of the linked tree range for the client-request preamble: on x86_64 `rolq $3,$13,$61,$51 %rdi`, on aarch64 `ror x12` by 3, 13, 51 and 61 | `machine::tests::valgrind_preamble_at_any_offset`; preflight `valgrind-request`; review `exploit-cache` |
| M3 sections | `toolchain::section_problems` runs per unit and on the merged object. It refuses: any non-empty writable allocated section (except `.data.rel.ro`, and ASan's own sections in `asan`); W+X; TLS; an executable `.note.GNU-stack`; INIT/FINI/PREINIT_ARRAY by type, or `.init*`/`.fini*`/`.ctors*`/`.dtors*` by name. It also refuses `nm` types `i` (IFUNC) and `u` (unique global). | `toolchain::tests::section_refusals`, `sections_are_read_and_the_baselines_pass`; preflight `awx`, `exec-stack`, `ifunc` |
| M3 segments | Every link gets `LINK_FLAGS` (`-z noexecstack -z separate-code --error-rwx-segments --error-execstack`). `segment_problems` reads `readelf -lW` of every linked runner: no W+E `LOAD`, and a `GNU_STACK` that is present and not E. | `toolchain::tests::segments`, `merge_script_and_link_flags` |
| S3 layout | `MERGE_SCRIPT` (`ld -r -T`) puts all `.text`/`.text.*` into one `.text` between the markers. After the merge the object must have exactly one executable section, named `.text`. Per unit, only `CODE_SECTIONS` (`.text`, `.text.unlikely`, `.text.startup`, `.text.exit`) may be executable, aligned at most `MAX_CODE_ALIGN` = 16. `tree_code_start` (public) and `layout_problem` require the gcc phases' tree starts to differ by exactly 0/16/32/48 mod 64; otherwise the build fails as the judge's failure. | `toolchain::tests::layout_shifts_must_be_the_phases`; preflight `text-hot`, `p2align` |
| S2 cross scans | `cross_check` runs, for each cross triple, the preprocessed policy scan of the portable units and that arch's units. It does this in each view from `cross_views`: plain, and with `-U__clang__` wherever gcc does not build that target here, so gcc-only branches are scanned too. `target_attributes` allows `sysv_abi` only for `*-windows-*`. | `policy::tests::target_attributes_extend_the_list`, `os_conditional_inline_asm_is_seen_by_that_targets_scan`; preflight `os-asm` |
| S1 static | Each cross triple's arch objects are disassembled and allowlisted. `objdump_for(arch)` picks the host objdump for the host arch and `<triple>-objdump` (GNU, from Ubuntu's binutils cross packages) for the other. | PENDING on Linux |
| S1 run | x86_64 judges build `gcc-aarch64` (static, the `gcc` build's flags, aarch64-linux-gnu-gcc-13). Verify runs its native path under `qemu-aarch64-static`, inside `judge/bin/emubox` (below), on the 102 verify cases and every 5th differential case (2,007). Answers only. | `emulate::tests::answers_and_slices`; `harness/tests/emubox.rs`; preflight `aarch64-hidden-syscall`; PENDING on Linux |
| Doc slips | Fixed in `policy.rs`: line 6, and the `.S` `#` claim (a line starting with `#` must be a directive; a `#` mid-line is not checked). Toolchain's module doc rewritten (runners table). | `policy::tests::hash_in_assembly` |

GNU objdump, not llvm-objdump, for the cross objects: `machine.rs` parses GNU's output format, and the allowlist
was written against GNU's mnemonics. llvm-objdump-18 prints different mnemonics and operand forms for the same
bytes. Whether GNU objdump reads the Mach-O and COFF cross objects is PENDING. If it does not, those triples get
only the policy scan, and the ELF triple's disassembly stands for that arch.

## The launcher (judge/c/emubox.c)

Under qemu user mode a guest `svc` becomes a host system call, and the static checks cannot rule out hidden
instructions. So the emulator runs only inside `emubox`, which:

1. sets `PR_SET_NO_NEW_PRIVS`;
2. closes every fd above 2;
3. installs a seccomp filter (architecture checked, x32 refused, default kill-process);
4. execs the emulator with an empty environment, so no `QEMU_*` variables reach it.

The guest is static, so it needs no sysroot. setup.sh builds the launcher, then runs the reference's emulated
runner under it on the verify cases and compares with the host's portable answers. If the filter is too tight
for the host, setup fails as infra; an entrant is never rejected for it. Verdicts:

- the candidate's failure: SIGSYS (the filter killed the emulator), a crash, or a wrong answer;
- infra: a missing launcher or emulator, the launcher's own exit 125, or the runner's exit 70.

Allowed, and why:

- `read`, `pread64`: stdin (the cases), the guest ELF, `/proc/self/*`.
- `write`, `writev`: fd 1 and 2 only (answers, errors).
- `mmap`, `mprotect`, `munmap`, `mremap`, `madvise`, `brk`: the guest address space and the JIT's code buffer.
- `rt_sigaction`, `rt_sigprocmask`, `rt_sigreturn`, `sigaltstack`: qemu's signal emulation.
- `futex`, `set_robust_list`, `set_tid_address`, `rseq`, `membarrier`, `sched_yield`: threads (qemu's RCU
  thread and the runner's check thread).
- `clone`: only with all of `CLONE_VM|CLONE_THREAD|CLONE_SIGHAND` set, that is, a thread. `clone3` returns
  `ENOSYS`, because its flags are in memory where the filter cannot read them; glibc then falls back to `clone`.
- `kill`, `tgkill`: only when the first argument is the launcher's own pid. The pid is baked into the filter,
  and execve keeps it. qemu needs this to re-raise a guest's fatal signal on itself.
- `exit`, `exit_group`; `arch_prctl` (TLS of the static emulator).
- `getpid`, `gettid`, `get[e]uid`, `get[e]gid`, `uname`, `getrandom`, `clock_gettime`, `gettimeofday`,
  `nanosleep`, `clock_nanosleep`, `sysinfo`, `sched_getaffinity`: start-up queries.
- `prlimit64` with no new limit (get only).
- `open`/`openat` with none of `O_WRONLY|O_RDWR|O_CREAT|O_TRUNC|O_APPEND|O_TMPFILE`; `fstat`, `newfstatat`,
  `readlink[at]`, `lseek`, `close`, `getcwd`: reading the guest and `/proc/self`.
- `execve`: the launcher's own exec of the emulator. The filter cannot limit it to that one call, because
  seccomp cannot read the path. A later exec is still contained: it inherits the same filter, nothing writable
  can be created, and `no_new_privs` forbids gaining privilege.

The filter kills everything else, including `fork`, `vfork`, a process-creating `clone`, `kill`/`tgkill` to
another pid, `ptrace`, `socket`/`connect`, `setpriority`, `sched_set*`, `prctl`, `ioctl`, file creation, `unlink`,
`rename`, `chmod` and `mount`. PENDING: strace the honest run, then drop entries qemu does not use and add any
it does. An `ioctl` on stdio, if needed, would be allowed by request number only.

Tests: `harness/tests/emubox.rs` runs `judge/c/emubox_test.c` under the launcher, natively and, when the cross
tools are present, as a static aarch64 guest. `ok` and `thread` must succeed. `fork`, `write` (open for
writing), `socket`, `signal` (to the parent, and to pid 1), `nice` and `ptrace` must die of SIGSYS. Off Linux
x86_64 the test is skipped and says so.

Preflight `policy/aarch64-hidden-syscall.patch`: the aarch64 entry finds a `svc #0` in the static libc linked
after the tree and calls it through `blr` (getppid). No static check sees this; the emulated run must stop it.

No other tree code runs outside fix 1's runner sandbox: cross objects are only scanned and disassembled.

## Measurements

- Before (the judge at this branch's base): arm64 container setup 36.2 s, build 14.6 s / 13.7 s; amd64
  (Rosetta) setup 2 m 39.7 s, build 1 m 15.3 s.
- After: PENDING. Still to measure: build time on both hosts; setup time and disk for `gcc-13-aarch64-linux-gnu
  libc6-dev-arm64-cross qemu-user-static` on x86_64 and for `binutils-x86-64-linux-gnu` on aarch64; and the
  emulated run's time for its 2,109 cases.
- Baseline `.S` alignment is `.balign 4` in both arch dirs; C units are aligned to 16. The cap of 16 changes
  nothing for the baseline or the reference, so no speed-class change is expected. PENDING: confirm that the
  merged layout keeps the per-phase shifts at 0/16/32/48 on both hosts.

## Deviations

- The emulated runner is static (`-static`, libc.a from `libc6-dev-arm64-cross`), per the coordinator. The
  linked check therefore also resolves `.iplt` stubs.
- `EMULATED_CHECK` stays "check". Fix 1's sandboxed check cannot run under the emulator, because its filter
  would apply to qemu itself; here the launcher is the sandbox.
- Not done: bench.rs (fix 1's file) still computes `layout_shifts` from the entry symbol. Switching it to
  `toolchain::tree_code_start` is a one-line change for the integrator.

## What stays unenforceable

- Computed jumps into the middle of an instruction, and code reached through data (for example a jump table
  into hidden bytes). The linear sweep cannot see them. Fix 1's runner sandbox bounds what such code can do
  natively; the launcher bounds it under emulation.
- On an aarch64 judge, `src/x86_64/` is cross-compiled, scanned and disassembled, but never run.
- The Windows cross scan approximates MinGW gcc with clang `-U__clang__`; Darwin likewise.
- The disassembly of the Mach-O and COFF objects depends on GNU objdump reading them (PENDING).

## Doc statements now wrong or missing (not edited)

- RULES.md "Machine code" (~line 200): add that the linked runner's tree range is also checked, including
  branch targets against imports and Valgrind preambles at every offset.
- RULES.md "The objects" (~238–245): add IFUNC/unique symbols, W+X, the exec-stack note, the single merged
  `.text`, the reserved marker names, and the segment checks (`LINK_FLAGS`).
- RULES.md "Assembly (.S)" (~165–180): `.reloc` is refused; the only executable sections allowed are `.text`,
  `.text.unlikely`, `.text.startup` and `.text.exit`; code alignment is at most 16; `-Wa,--noexecstack` is now
  also enforced through readelf.
- RULES.md "Cross-compiles" (~262–275): "the x86_64 judge never runs or disassembles `src/aarch64/`" is wrong.
  It now disassembles it and runs it emulated (answers only). The policy scan now runs per triple and per view
  (`-U__clang__`), and `sysv_abi` is allowed only on Windows.
- RULES.md ~316, "on aarch64 the same is checked by CI's arm job on the baseline": submissions now run emulated.
- RULES.md ~421, "the check reads the code linearly": still true, and now applies to the linked runner too.
- THREAT_MODEL.md "Hostile machine code" and "Hostile code at run time": add the linked check, the section and
  segment checks, and the launcher. "aarch64 is checked on the baseline only" (line 48) is now wrong.
- SAFETY.md ~97 and SCORING.md ~143, "the seven output files": there are eight on x86_64 (`gcc-aarch64`).
  SAFETY.md ~119: add the linked check.
- SUBMITTING.md ~22: list the cross packages and qemu-user-static as x86_64 tools. ~112: aarch64 is also run
  emulated. ~125: add the new refusals.
- SCORING.md ~73: `layout_shifts` should report the tree's code start (`tree_code_start`) once bench uses it.
- README.md: ~112 and ~199 ("seven runners"), ~124–128 (the build steps), ~222 and ~235 ("CI's arm job runs the
  baseline only").
- MAINTAINING.md ~169, "seven outputs".
- judge/ckit/README.md: the rows for `machine` and `toolchain` ("four builds"), a new `emulate` row, and ~78
  ("seven runners").
