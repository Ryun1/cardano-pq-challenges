# Fix 2 notes: the static checks after review 3

Branch `mldsa44-asm-fix2`. Scope: the build's static checks (`judge/ckit/src/{policy,machine,toolchain,emulate}.rs`,
`judge/harness/src/bin/cbuild.rs`, `preflight/policy/`), and the emulated aarch64 run (item 6: a few lines in
`verify.rs`, `setup.sh`, `challenge.toml`, `build.sh`). Fix 1 owns the run-time half (sandboxed runner,
CPU-time measurement, inputs); nothing here depends on it except the command word `emulate::EMULATED_CHECK`.

STATUS: DRAFT, measurements pending.
