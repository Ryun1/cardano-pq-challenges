//! A dry run of `differential/run-ci.sh` against FAKE Haskell executables:
//! every branch of its log and exit status (agree, mismatch, rust-stricter,
//! rust-laxer, an evaluator panic, Haskell output it cannot read, a Haskell
//! exit status other than 0 or 1, a timeout, an expectation contradicted or
//! uncheckable, "unknown" never failing). The real Haskell executable is
//! never fetched or run.
//!
//! The judge's `differential` runs only the pinned executable on x86_64
//! Linux, so the script is given a stand-in judge: `import` is the real
//! judge's, and `differential` prints a report that the REAL
//! `differential::run` produced in this test, on the real program, against a
//! fake executable (a `#!/bin/sh` script printing the documented output). The
//! script's own direct runs (version, raw sample, a probe whose executable
//! exited 3) use another fake, accepted through CB_UPLC_RUN_CI_TEST_SHA256.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use uplc_kit::costs::mainnet;
use uplc_kit::differential::{exit_code, pinned, run, Pin};
use uplc_kit::eval::{apply, evaluate_cases};
use uplc_kit::program::{read_program, with_programs, Checked};

const KIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const JUDGE: &str = env!("CARGO_BIN_EXE_uplc-judge");
const BASE: &str = "01010022337006eb4008cdc01bad00148001";
/// The toy wrapper (judge/wrapper/wrapper.flat.hex as shipped), embedded: a
/// maker replaces or deletes judge/wrapper/ (README item 9), and these tests
/// must not read it.
const TOY_WRAPPER: &str = "010100223232325333573466e212000001149858cc010d5d09aab9e37546ae84d5d11aab9e37540026ae84d5d10011aba1357446ae88004d55cf1baa0011";

fn differential_dir() -> PathBuf {
    Path::new(KIT).join("differential")
}

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("uplc-run-ci-dry-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_exec(path: &Path, text: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// The real judge's `import`: textual program to hex.
fn import(uplc: &str, dir: &Path, name: &str) -> Checked {
    let src = dir.join(format!("{name}.uplc"));
    let out = dir.join(format!("{name}.hex"));
    std::fs::write(&src, uplc).unwrap();
    let st = Command::new(JUDGE)
        .args([
            "import",
            src.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(st.status.success(), "{st:?}");
    read_program(&std::fs::read(&out).unwrap(), &mainnet().unwrap()).unwrap()
}

/// A scenario: a divergence probe (or agreement program), what the fake
/// executable does with it, and the expectation listed for it.
struct Probe {
    row: u8,
    label: &'static str,
    program: String,
    /// The fake's body (shell builtins only: it runs with an empty
    /// environment); `{cpu}`/`{mem}` become our evaluator's budget.
    fake: &'static str,
    expect: &'static str,
    timeout: Duration,
}

const SECS: Duration = Duration::from_secs(10);

/// Generates the reports the stand-in judge prints: the real `run` on the
/// real program against that probe's fake executable.
fn generate_reports(probes: &[Probe], work: &Path, reports: &Path) {
    let costs = mainnet().unwrap();
    for p in probes {
        let checked = import(&p.program, work, p.label);
        let ours = evaluate_cases(&checked, None, &[vec![]], &costs, costs.eval_cap()).unwrap();
        let body = p
            .fake
            .replace("{cpu}", &ours[0].used.cpu.to_string())
            .replace("{mem}", &ours[0].used.mem.to_string());
        let exe = work.join(format!("fake-{}", p.label));
        let sha = write_exec(&exe, &format!("#!/bin/sh\n{body}\n"));
        let pin = Pin {
            sha256: sha,
            ..pinned()
        };
        let cases = vec![("probe".to_string(), vec![])];
        let report = run(&checked, None, &cases, &exe, &pin, &costs, p.timeout).unwrap();
        std::fs::write(
            reports.join(format!("{}.json", p.label)),
            report.to_string(),
        )
        .unwrap();
        std::fs::write(
            reports.join(format!("{}.exit", p.label)),
            exit_code(&report).to_string(),
        )
        .unwrap();
    }
}

/// A copy of differential/ holding the given probes and agreement programs,
/// a stand-in judge, and the fake for the script's direct runs. Returns
/// (script, stand-in judge, direct fake, its sha256).
fn layout(d: &Path, probes: &[Probe], agreement: &[Probe]) -> (PathBuf, PathBuf, PathBuf, String) {
    // run-ci.sh needs at least one divergence probe: a scenario without one
    // gets a placeholder, "unknown" (it never changes the exit).
    let placeholder = [probe(
        4,
        "4-placeholder",
        VALUE,
        ok_with("(con integer 7)"),
        "unknown",
    )];
    let probes = if probes.is_empty() {
        &placeholder[..]
    } else {
        probes
    };
    let copy = d.join("differential");
    for sub in ["divergence", "programs", "probes", "sample"] {
        std::fs::create_dir_all(copy.join(sub)).unwrap();
    }
    for f in [
        "run-ci.sh",
        "report.pl",
        "uplc.pin",
        "sample/base-case-a.uplc",
        "sample/base-case-e.uplc",
    ] {
        std::fs::copy(differential_dir().join(f), copy.join(f)).unwrap();
    }
    std::fs::write(
        copy.join("toy-cases.json"),
        r#"{"cases": [{"id": "probe", "args": []}]}"#,
    )
    .unwrap();
    let mut list = String::from("# test expectations\n\n");
    for p in probes {
        std::fs::write(
            copy.join(format!("divergence/{}.uplc", p.label)),
            &p.program,
        )
        .unwrap();
        list.push_str(&format!("{} {} {}\n", p.row, p.label, p.expect));
    }
    std::fs::write(copy.join("divergence-probes.txt"), list).unwrap();

    let work = d.join("work");
    let reports = d.join("reports");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&reports).unwrap();
    generate_reports(probes, &work, &reports);
    generate_reports(agreement, &work, &reports);
    for p in agreement {
        let checked = import(&p.program, &work, p.label);
        std::fs::write(
            copy.join(format!("programs/{}.flat.hex", p.label)),
            hex::encode(&checked.flat),
        )
        .unwrap();
    }

    let judge = d.join("stand-in-judge");
    write_exec(
        &judge,
        &format!(
            "#!/bin/sh\n\
             case \"$1\" in import) exec '{JUDGE}' \"$@\";; esac\n\
             prog=''\n\
             while [ $# -gt 0 ]; do case $1 in --program) prog=$2; shift;; esac; shift; done\n\
             label=$(basename \"$prog\" .hex); label=${{label%.flat}}\n\
             cat '{r}'/\"$label\".json; echo\n\
             exit $(cat '{r}'/\"$label\".exit)\n",
            r = reports.display()
        ),
    );
    // The script's direct runs, dispatched on the file name (builtins only).
    let direct = d.join("direct-uplc");
    let sha = write_exec(
        &direct,
        "#!/bin/sh\n\
         case \"$1\" in --version) echo 'fake uplc 0.0 for run-ci tests'; exit 0;; esac\n\
         case \"$3\" in\n\
         base-case-a.flat) echo '(con integer 5)'; echo 'CPU budget:    548004'; echo 'Memory budget: 2068'; exit 0;;\n\
         base-case-e.flat) echo 'An error has occurred:' >&2; echo 'CPU budget:    20844'; echo 'Memory budget: 132'; exit 1;;\n\
         *exit-3*) echo 'boom from the direct run' >&2; exit 3;;\n\
         esac\n\
         echo \"unexpected direct run: $*\" >&2; exit 9\n",
    );
    (copy.join("run-ci.sh"), judge, direct, sha)
}

struct Ran {
    code: i32,
    log: String,
    summary: Value,
    step_summary: String,
}

/// Runs the script once, told the platform the pinned executable is for
/// (`UPLC_KIT_TEST_PLATFORM`). run-ci.sh reads no platform itself and the
/// stand-in judges ignore it, so one run covers it.
fn run_script(d: &Path, script: &Path, judge: &Path, direct: &Path, sha: &str) -> Ran {
    run_script_on("linux-x86_64", d, script, judge, direct, sha)
}

fn run_script_on(
    platform: &str,
    d: &Path,
    script: &Path,
    judge: &Path,
    direct: &Path,
    sha: &str,
) -> Ran {
    let step = d.join("step-summary.md");
    let _ = std::fs::remove_file(&step);
    let out = Command::new("bash")
        .arg(script)
        .args([direct.to_str().unwrap(), judge.to_str().unwrap()])
        .env("CB_UPLC_RUN_CI_TEST_SHA256", sha)
        .env("GITHUB_STEP_SUMMARY", &step)
        .env("UPLC_KIT_TEST_PLATFORM", platform)
        .output()
        .unwrap();
    let log = String::from_utf8(out.stdout).unwrap();
    // The log always ends with one JSON line; when it does not, the whole
    // log and stderr are the diagnosis.
    let summary: Value = log
        .lines()
        .last()
        .and_then(|l| serde_json::from_str(l).ok())
        .unwrap_or_else(|| {
            panic!(
                "{platform}: the log does not end with a JSON line (exit {:?})\n{log}\n---- stderr ----\n{}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr)
            )
        });
    for line in log.lines() {
        assert!(
            line.len() <= 320 || line.starts_with('{'),
            "long line: {line}"
        );
        assert!(
            line.bytes().all(|b| (0x20..=0x7e).contains(&b)),
            "not printable ASCII: {line:?}"
        );
    }
    Ran {
        code: out.status.code().unwrap(),
        log,
        summary,
        step_summary: std::fs::read_to_string(&step).unwrap_or_default(),
    }
}

/// The line that starts with `prefix`, or a panic showing the log.
fn line<'a>(log: &'a str, prefix: &str) -> &'a str {
    log.lines()
        .find(|l| l.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starting {prefix:?} in:\n{log}"))
}

const VALUE: &str = "(program 1.1.0 (con integer 7))";
const ERROR: &str = "(program 1.1.0 (error))";
const SLICE_2P64: &str = "(program 1.1.0 [[[(builtin sliceByteString) (con integer 18446744073709551616)] (con integer 1)] (con bytestring #0000)])";

fn ok_with(result: &'static str) -> &'static str {
    // Leaked: a scenario table of 'static strs.
    Box::leak(
        format!("echo '{result}'; echo 'CPU budget:    {{cpu}}'; echo 'Memory budget: {{mem}}'")
            .into_boxed_str(),
    )
}
const DROP_2P63: &str = "(program 1.1.0 [(force (builtin nullList)) [[(force (builtin dropList)) (con integer 9223372036854775807)] (con (list integer) [1])]])";
const FAILED_EVALUATED: &str =
    "echo 'An error has occurred:' >&2; echo 'CPU budget:    1'; echo 'Memory budget: 1'; exit 1";

fn probe(
    row: u8,
    label: &'static str,
    program: &str,
    fake: &'static str,
    expect: &'static str,
) -> Probe {
    Probe {
        row,
        label,
        program: program.to_string(),
        fake,
        expect,
        timeout: SECS,
    }
}

#[test]
fn every_branch_of_the_divergence_probes_and_the_log() {
    let _serial = serial();
    let d = Dir::new("branches");
    let mut probes = vec![
        // Both fail: agree, as expected.
        probe(4, "4-both-fail", ERROR, FAILED_EVALUATED, "agree"),
        // Same value, same budget: agree, unknown (a warning).
        probe(
            5,
            "5-same-value",
            VALUE,
            ok_with("(con integer 7)"),
            "unknown",
        ),
        // Ours errors, Haskell returns a value, but agree was expected.
        probe(1, "1-stricter", ERROR, ok_with("(con integer 1)"), "agree"),
        // Ours returns, Haskell fails.
        probe(1, "1-laxer", VALUE, FAILED_EVALUATED, "unknown"),
        // Both return, different values.
        probe(
            2,
            "2-mismatch",
            VALUE,
            ok_with("(con integer 8)"),
            "unknown",
        ),
        // Our evaluator panics (row 3's slice): reported as its outcome.
        probe(
            3,
            "3-panic",
            SLICE_2P64,
            ok_with("(con bytestring #)"),
            "unknown",
        ),
        // Haskell's output cannot be read: not compared, raw shown; an
        // expectation that cannot be checked is exit 2.
        probe(
            6,
            "6-unparsed",
            VALUE,
            "echo 'Result: 7 (format changed)'",
            "agree",
        ),
        // Ours runs out of budget (dropList's literal cost), Haskell succeeds
        // above the cap: the judge's verdict agrees, so does the probe's.
        probe(
            14,
            "14-over-cap",
            DROP_2P63,
            "echo '(con bool True)'; echo 'CPU budget:    9223372036854775807'; echo 'Memory budget: 104'",
            "agree",
        ),
        // Haskell exits 3: infra in the judge; the script runs it directly.
        probe(6, "6-exit-3", VALUE, "echo 'boom' >&2; exit 3", "unknown"),
        // A timeout ends the divergence section.
        Probe {
            timeout: Duration::from_millis(500),
            ..probe(2, "2-hangs", VALUE, "while :; do :; done", "unknown")
        },
        probe(
            2,
            "2-after-timeout",
            VALUE,
            ok_with("(con integer 7)"),
            "agree",
        ),
    ];
    let agreement = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agreement);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    let log = &r.log;

    // 1. The executable, and its version.
    assert!(log.contains(&format!("  sha256: {sha}")), "{log}");
    assert!(log.contains("  --version: exit status 0"), "{log}");
    assert!(
        log.contains("    | fake uplc 0.0 for run-ci tests"),
        "{log}"
    );
    // 2. The raw sample: the command line, exit status and full output.
    assert!(log.contains(&format!(
        "    {} evaluate -i base-case-a.flat --if flat --counting --builtin-semantics-variant E",
        direct.display()
    )));
    assert!(log.contains("    | CPU budget:    548004"), "{log}");
    assert!(log.contains("    | An error has occurred:"), "{log}");
    assert!(log.contains("  exit status: 1\n"), "{log}");

    // 3. One line per probe, in the listed order.
    let order: Vec<&str> = log
        .lines()
        .filter_map(|l| l.strip_prefix("divergence row "))
        .map(|l| l.split(':').next().unwrap())
        .collect();
    let want: Vec<String> = probes
        .iter()
        .map(|p| format!("{} {}", p.row, p.label))
        .collect();
    assert_eq!(order, want);
    let probe_line = |label: &str| line(log, &format!("divergence row {}", label));
    assert!(probe_line("4 4-both-fail").contains(
        "rust error error-term | haskell failed (evaluated: cpu 1, mem 1) | observed agree | expect agree"
    ));
    assert!(probe_line("5 5-same-value").contains("haskell value (con integer 7) (cpu "));
    assert!(probe_line("5 5-same-value").ends_with("| observed agree | expect unknown"));
    assert!(probe_line("1 1-stricter").ends_with("| observed rust-stricter | expect agree"));
    assert!(probe_line("1 1-laxer").contains("rust value int 7 | haskell failed (evaluated"));
    assert!(probe_line("1 1-laxer").ends_with("| observed rust-laxer | expect unknown"));
    let l = probe_line("14 14-over-cap");
    assert!(l.contains("rust error out-of-budget"), "{l}");
    assert!(l.ends_with("| observed agree | expect agree"), "{l}");
    assert!(probe_line("2 2-mismatch")
        .contains("| observed mismatch | expect unknown | results differ"));
    assert!(probe_line("3 3-panic")
        .contains("rust error evaluator-panic | haskell value (con bytestring #)"));
    assert!(probe_line("3 3-panic").contains("| observed rust-stricter |"));
    assert!(probe_line("6 6-unparsed").contains("UNPARSED | observed not-compared | expect agree"));
    assert!(log.contains("    | Result: 7 (format changed)"), "{log}");
    assert!(probe_line("6 6-exit-3")
        .contains("haskell not compared (infra): the Haskell uplc exited with status 3"));
    assert!(log.contains("  exit status: 3\n"), "{log}");
    assert!(log.contains("    | boom from the direct run"), "{log}");
    assert!(probe_line("2 2-hangs").contains("timeout"), "{log}");
    assert!(probe_line("2 2-after-timeout").contains(
        "not run: an earlier divergence probe timed out | observed not-compared | expect agree"
    ));
    // A warning for every unknown but the one observed rust-laxer (an
    // error), an error for every failed expectation.
    let warnings = log.lines().filter(|l| l.starts_with("::warning ")).count();
    assert_eq!(
        warnings,
        probes.iter().filter(|p| p.expect == "unknown").count() - 1
    );
    assert!(
        !log.contains("::warning title=Divergence row 1::1-laxer"),
        "{log}"
    );
    assert!(line(log, "::error title=Divergence row 1::1-stricter")
        .contains("observed rust-stricter, expected agree"));
    // An observed rust-laxer is an ::error:: even when "unknown" (and fails
    // the run): the judge ranks what the node rejects.
    assert!(
        line(log, "::error title=Divergence row 1: rust-laxer::1-laxer").contains("add a guard")
    );
    assert_eq!(
        log.lines()
            .filter(|l| l.starts_with("::error title=Divergence row 1: rust-laxer::"))
            .count(),
        1
    );
    assert!(
        line(log, "::error title=Divergence row 6::6-unparsed").contains("observed not-compared")
    );
    assert!(line(log, "::error title=Divergence row 2::2-after-timeout").contains("not-compared"));
    assert!(!log.contains("::error title=Divergence row 4"), "{log}");
    assert!(r.step_summary.contains("| 1 | 1-laxer | value int 7 | failed (evaluated: cpu 1, mem 1) | rust-laxer | unknown |"), "{}", r.step_summary);

    // 4. Agreement: the report line, then the case line.
    assert!(log.contains("-- programs/agrees.flat.hex\n{"), "{log}");
    assert!(log.contains("\n  case probe: agree\n"), "{log}");

    // The contradiction wins: exit 1.
    assert_eq!(r.code, 1, "{log}");
    assert_eq!(r.summary["exit"], 1);
    assert_eq!(r.summary["ok"], false);
    assert_eq!(
        (&r.summary["runs"], &r.summary["agreed"]),
        (&Value::from(1), &Value::from(1))
    );
    let div = &r.summary["divergence"];
    assert_eq!(div["probes"], 11);
    assert_eq!(div["unknown"], 6);
    assert_eq!(div["as_expected"], 2);
    assert_eq!(div["contradicted"], 1);
    assert_eq!(div["uncheckable"], 2);
    assert_eq!(div["stopped_early"], true);
    assert_eq!(
        div["observed"],
        serde_json::json!({"agree": 3, "rust-stricter": 2, "rust-laxer": 1, "mismatch": 1, "not-compared": 4})
    );

    // Only uncheckable expectations: exit 2. Ours fails and Haskell exits 0
    // with output that cannot be read: not-compared, never rust-stricter.
    probes.retain(|p| p.label == "6-unparsed");
    probes.push(probe(
        1,
        "1-error-unparsed",
        ERROR,
        "echo nothing; exit 0",
        "rust-stricter",
    ));
    let d2 = Dir::new("uncheckable");
    let (script, judge, direct, sha) = layout(&d2.0, &probes, &agreement);
    let r = run_script(&d2.0, &script, &judge, &direct, &sha);
    assert_eq!(
        (r.code, &r.summary["exit"]),
        (2, &Value::from(2)),
        "{}",
        r.log
    );
    let l = line(&r.log, "divergence row 1 1-error-unparsed");
    assert!(l.contains("rust error error-term | haskell "), "{l}");
    assert!(line(&r.log, "divergence row 1 1-error-unparsed")
        .ends_with("| observed not-compared | expect rust-stricter"));
    assert_eq!(r.summary["divergence"]["uncheckable"], 2);
}

#[test]
fn a_judge_that_misbehaves_is_uncheckable_never_a_verdict() {
    let _serial = serial();
    // One probe per way the judge's answer can be unusable, each expected
    // "agree": an import that fails, a differential that prints no JSON, a
    // report without "ours", and report.pl failing on the answer. Each is
    // not-compared (uncheckable, exit 2), and the next probe still runs.
    let d = Dir::new("misbehaves");
    let ok = vec![probe(4, "4-agrees", ERROR, FAILED_EVALUATED, "agree")];
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&d.0, &ok, &agree);
    let copy = script.parent().unwrap();
    let mut list = String::from("4 4-agrees agree\n");
    for (row, label, text) in [
        (1, "1-import-fails", "(program 1.1.0 (con integer"),
        (2, "2-not-json", VALUE),
        (3, "3-no-ours", VALUE),
        (3, "3-null-ours-haskell-failed", VALUE),
        (5, "5-report-fails", VALUE),
    ] {
        std::fs::write(copy.join(format!("divergence/{label}.uplc")), text).unwrap();
        list.push_str(&format!("{row} {label} agree\n"));
    }
    list.push_str("6 6-after agree\n");
    std::fs::write(copy.join("divergence/6-after.uplc"), ERROR).unwrap();
    std::fs::copy(
        d.0.join("reports/4-agrees.json"),
        d.0.join("reports/6-after.json"),
    )
    .unwrap();
    std::fs::write(copy.join("divergence-probes.txt"), list).unwrap();
    // The stand-in judge, with three of the answers wired in by label.
    let reports = d.0.join("reports");
    let no_ours = r#"{"ran":true,"cases":[{"id":"probe","haskell":{"ok":true,"cpu":1,"mem":1,"result":"(con integer 7)","raw":"stdout:\n(con integer 7)"},"agree":true}]}"#;
    std::fs::write(reports.join("3-no-ours.json"), no_ours).unwrap();
    std::fs::write(
        reports.join("2-not-json.json"),
        "segfault at 0x0 (not JSON)",
    )
    .unwrap();
    // "ours": null against a Haskell failure
    let null_ours = r#"{"ran":true,"cases":[{"id":"probe","ours":null,"haskell":{"ok":false,"cpu":1,"mem":1,"raw":"stderr:\nfailed"},"agree":true}]}"#;
    std::fs::write(reports.join("3-null-ours-haskell-failed.json"), null_ours).unwrap();
    std::fs::write(reports.join("5-report-fails.json"), no_ours).unwrap();
    for l in [
        "2-not-json",
        "3-no-ours",
        "3-null-ours-haskell-failed",
        "5-report-fails",
        "6-after",
    ] {
        std::fs::write(reports.join(format!("{l}.exit")), "0").unwrap();
    }
    // report.pl fails for one probe, and only in divergence mode.
    std::fs::rename(copy.join("report.pl"), copy.join("report-real.pl")).unwrap();
    std::fs::write(
        copy.join("report.pl"),
        "use FindBin;\n\
         exit 5 if $ARGV[0] eq 'divergence' && $ARGV[2] eq '5-report-fails';\n\
         exec $^X, \"$FindBin::Bin/report-real.pl\", @ARGV or die;\n",
    )
    .unwrap();
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    let log = &r.log;
    assert!(line(log, "divergence row 4 4-agrees").ends_with("| observed agree | expect agree"));
    let l = line(log, "divergence row 1 1-import-fails");
    assert!(l.contains("observed not-compared | expect agree"), "{l}");
    let l = line(log, "divergence row 2 2-not-json");
    assert!(
        l.contains("the judge printed no JSON report: segfault at 0x0"),
        "{l}"
    );
    assert!(l.contains("observed not-compared"), "{l}");
    let l = line(log, "divergence row 3 3-no-ours");
    assert!(l.contains("rust no result |"), "{l}");
    assert!(l.ends_with("| observed not-compared | expect agree"), "{l}");
    let l = line(log, "divergence row 3 3-null-ours-haskell-failed");
    assert!(l.contains("rust no result | haskell failed"), "{l}");
    assert!(l.ends_with("| observed not-compared | expect agree"), "{l}");
    assert_eq!(
        line(log, "divergence row 5 5-report-fails"),
        "divergence row 5 5-report-fails: report.pl failed on the judge's output"
    );
    assert!(line(log, "divergence row 6 6-after").ends_with("| observed agree | expect agree"));
    assert_eq!((r.code, &r.summary["exit"]), (2, &Value::from(2)), "{log}");
    let div = &r.summary["divergence"];
    assert_eq!(
        (&div["as_expected"], &div["uncheckable"]),
        (&Value::from(2), &Value::from(5))
    );
    assert_eq!(div["observed"]["not-compared"], 5);
}

#[test]
fn unknown_expectations_fail_only_when_observed_laxer_and_disagreements_do() {
    let _serial = serial();
    // Every probe "unknown", whatever it shows but rust-laxer (a warning
    // each); the agreement run agrees: exit 0.
    let mut probes = vec![
        probe(
            4,
            "4-stricter",
            ERROR,
            ok_with("(con integer 1)"),
            "unknown",
        ),
        probe(3, "3-panic", SLICE_2P64, FAILED_EVALUATED, "unknown"),
        probe(6, "6-unparsed", VALUE, "echo nothing", "unknown"),
        probe(
            2,
            "2-mismatch",
            VALUE,
            ok_with("(con integer 8)"),
            "unknown",
        ),
    ];
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let d = Dir::new("unknown");
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agree);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    assert_eq!(
        (r.code, &r.summary["ok"]),
        (0, &Value::Bool(true)),
        "{}",
        r.log
    );
    assert_eq!(r.summary["divergence"]["unknown"], 4);
    assert!(line(&r.log, "divergence row 3 3-panic").contains("rust error evaluator-panic"));
    assert!(line(&r.log, "divergence row 3 3-panic").contains("| observed agree |"));
    for label in ["4-stricter", "2-mismatch", "6-unparsed"] {
        assert!(
            r.log.contains(&format!(
                "::warning title=Divergence row {}::{label}",
                &label[..1]
            )),
            "{}",
            r.log
        );
    }
    assert!(!r.log.contains("::error"), "{}", r.log);

    // The same, plus an "unknown" probe observed rust-laxer: exit 1, an
    // ::error::, no warning for it.
    probes.push(probe(1, "1-laxer", VALUE, FAILED_EVALUATED, "unknown"));
    let d = Dir::new("unknown-laxer");
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agree);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    assert_eq!(
        (r.code, &r.summary["ok"], &r.summary["exit"]),
        (1, &Value::Bool(false), &Value::from(1)),
        "{}",
        r.log
    );
    let div = &r.summary["divergence"];
    assert_eq!(
        (&div["unknown"], &div["contradicted"]),
        (&Value::from(5), &Value::from(0))
    );
    assert_eq!(div["observed"]["rust-laxer"], 1);
    assert!(line(
        &r.log,
        "::error title=Divergence row 1: rust-laxer::1-laxer"
    )
    .contains("expect unknown"));
    assert!(
        !r.log.contains("::warning title=Divergence row 1::1-laxer"),
        "{}",
        r.log
    );
    probes.pop();

    // An agreement run that disagrees: exit 1, the case line and Haskell's output.
    let disagree = vec![probe(1, "differs", VALUE, ok_with("(con integer 8)"), "")];
    let d = Dir::new("disagree");
    let (script, judge, direct, sha) = layout(&d.0, &probes, &disagree);
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    assert_eq!(r.code, 1, "{}", r.log);
    line(&r.log, "  case probe: DISAGREE: results differ");
    assert!(r.log.contains("    | (con integer 8)"), "{}", r.log);
    assert!(line(
        &r.log,
        "::error title=Differential programs/differs.flat.hex::"
    )
    .contains("results differ"));
}

#[test]
fn the_sample_is_base_applied_to_toy_cases_a_and_e() {
    let _serial = serial();
    // sample/*.uplc must be the very programs the judge hands the executable.
    let d = Dir::new("sample");
    let costs = mainnet().unwrap();
    let base = read_program(BASE.as_bytes(), &costs).unwrap();
    for (case, args) in [
        (
            "a",
            vec![
                uplc_kit::data::int(&2.into()),
                uplc_kit::data::int(&3.into()),
            ],
        ),
        (
            "e",
            vec![uplc_kit::data::bytes(&[0]), uplc_kit::data::int(&1.into())],
        ),
    ] {
        let text = std::fs::read_to_string(
            differential_dir().join(format!("sample/base-case-{case}.uplc")),
        )
        .unwrap();
        let sample = import(&text, &d.0, case);
        let applied =
            with_programs(&[&base], move |ps| apply(&ps[0], &args).to_flat().unwrap()).unwrap();
        assert_eq!(sample.flat, applied, "case {case}");
    }
}

#[test]
fn the_divergence_list_matches_the_probe_files_rows_4_and_5_first() {
    let _serial = serial();
    let text = std::fs::read_to_string(differential_dir().join("divergence-probes.txt")).unwrap();
    let rows: Vec<(String, String, String)> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(f.len(), 3, "{l}");
            (f[0].to_string(), f[1].to_string(), f[2].to_string())
        })
        .collect();
    let first: Vec<&str> = rows.iter().take(10).map(|r| r.0.as_str()).collect();
    assert!(first.iter().all(|r| *r == "4" || *r == "5"), "{first:?}");
    let mut files: Vec<String> = std::fs::read_dir(differential_dir().join("divergence"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut listed: Vec<String> = rows.iter().map(|r| format!("{}.uplc", r.1)).collect();
    listed.sort();
    assert_eq!(files, listed);
    for (row, label, expect) in &rows {
        assert!(label.starts_with(&format!("{row}-")), "{label}");
        // rust-laxer is never recorded: it needs a guard.
        assert!(["unknown", "agree", "rust-stricter"].contains(&expect.as_str()));
    }
    // Every row has a probe on each side of its boundary.
    for row in 1..=19 {
        let r = row.to_string();
        assert!(
            rows.iter().any(|x| x.0 == r && !x.1.ends_with("-control")),
            "row {row}"
        );
        assert!(
            rows.iter().any(|x| x.0 == r && x.1.ends_with("-control")),
            "row {row}"
        );
    }
    // And every bound, by name: (bound, the probe just inside, the probe just
    // outside): each bounded numeric argument at the node's
    // bounds, and rows 1-6 at the bounds the sources gave.
    let row_of = |label: &str| {
        rows.iter()
            .find(|r| r.1 == label)
            .unwrap_or_else(|| panic!("no probe {label}"))
            .0
            .clone()
    };
    for (bound, inside, outside) in BOUNDS {
        // Both exist (row 3's lower controls are outside row 7's bound).
        row_of(inside);
        row_of(outside);
        assert_ne!(inside, outside, "{bound}");
    }
    // Every probe is on one side of a named bound.
    for (_, label, _) in &rows {
        assert!(
            BOUNDS.iter().any(|(_, i, o)| i == label || o == label),
            "{label} is in no bound"
        );
    }
}

/// (bound, the probe just inside it, the probe just outside it).
const BOUNDS: &[(&str, &str, &str)] = &[
    (
        "constrData tag >= 0",
        "1-constrdata-tag-0-control",
        "1-constrdata-tag-minus-1",
    ),
    (
        "constrData tag < 2^64",
        "1-constrdata-tag-2p64-minus-1-control",
        "1-constrdata-tag-2p64",
    ),
    (
        "expMod base < 2^8191",
        "2-expmod-base-2p8191-minus-1-control",
        "2-expmod-base-2p8191",
    ),
    (
        "expMod base >= -2^8191",
        "2-expmod-base-minus-2p8191-control",
        "2-expmod-base-minus-2p8191-minus-1",
    ),
    (
        "expMod exponent < 2^8191",
        "2-expmod-exponent-2p8191-minus-1-control",
        "2-expmod-exponent-2p8191",
    ),
    (
        "expMod exponent >= -2^8191",
        "2-expmod-exponent-minus-2p8191-control",
        "2-expmod-exponent-minus-2p8191-minus-1",
    ),
    (
        "slice start < 2^64 (crate)",
        "3-slice-start-2p64-minus-1-control",
        "3-slice-start-2p64",
    ),
    (
        "slice length < 2^64 (crate)",
        "3-slice-length-2p64-minus-1-control",
        "3-slice-length-2p64",
    ),
    (
        "slice start > -2^64 (crate)",
        "3-slice-start-minus-2p64-control",
        "7-slice-start-minus-2p63-minus-1",
    ),
    (
        "slice length > -2^64 (crate)",
        "3-slice-length-minus-2p64-control",
        "7-slice-length-minus-2p63-minus-1",
    ),
    (
        "shift Int max",
        "4-shift-2p63-minus-1-control",
        "4-shift-2p63",
    ),
    (
        "shift Int min",
        "4-shift-minus-2p63-control",
        "4-shift-minus-2p63-minus-1",
    ),
    (
        "rotate Int max",
        "4-rotate-2p63-minus-1-control",
        "4-rotate-2p63",
    ),
    (
        "rotate Int min",
        "4-rotate-minus-2p63-control",
        "4-rotate-minus-2p63-minus-1",
    ),
    (
        "expMod modulus < 2^8191",
        "5-expmod-modulus-2p8191-minus-1-control",
        "5-expmod-modulus-2p8191",
    ),
    (
        "indexByteString < 2^127 (crate)",
        "6-index-2p127-minus-1-control",
        "6-index-2p127",
    ),
    (
        "indexByteString >= -2^127 (crate)",
        "6-index-minus-2p127-control",
        "6-index-minus-2p127-minus-1",
    ),
    (
        "slice start Int max",
        "7-slice-start-2p63-minus-1-control",
        "7-slice-start-2p63",
    ),
    (
        "slice start Int min",
        "7-slice-start-minus-2p63-control",
        "7-slice-start-minus-2p63-minus-1",
    ),
    (
        "slice length Int max",
        "7-slice-length-2p63-minus-1-control",
        "7-slice-length-2p63",
    ),
    (
        "slice length Int min",
        "7-slice-length-minus-2p63-control",
        "7-slice-length-minus-2p63-minus-1",
    ),
    (
        "indexByteString in the bytestring",
        "8-index-0-control",
        "8-index-2p63-minus-1",
    ),
    (
        "indexByteString Int max",
        "8-index-2p63-minus-1",
        "8-index-2p63",
    ),
    (
        "indexByteString Int min",
        "8-index-minus-2p63",
        "8-index-minus-2p63-minus-1",
    ),
    (
        "consByteString Word8 max",
        "9-cons-255-control",
        "9-cons-256",
    ),
    (
        "consByteString Word8 min",
        "9-cons-0-control",
        "9-cons-minus-1",
    ),
    (
        "readBit < 8 * length",
        "10-readbit-7-control",
        "10-readbit-8",
    ),
    ("readBit >= 0", "10-readbit-0-control", "10-readbit-minus-1"),
    (
        "readBit Int max",
        "10-readbit-2p63-minus-1",
        "10-readbit-2p63",
    ),
    (
        "readBit Int min",
        "10-readbit-minus-2p63",
        "10-readbit-minus-2p63-minus-1",
    ),
    (
        "writeBits < 8 * length",
        "11-writebits-7-control",
        "11-writebits-8",
    ),
    (
        "writeBits >= 0",
        "11-writebits-7-control",
        "11-writebits-minus-1",
    ),
    (
        "writeBits past Int max",
        "11-writebits-7-control",
        "11-writebits-2p63",
    ),
    (
        "replicateByte size <= 8192",
        "12-replicate-size-8192-control",
        "12-replicate-size-8193",
    ),
    (
        "replicateByte size >= 0",
        "12-replicate-size-0-control",
        "12-replicate-size-minus-1",
    ),
    (
        "replicateByte size past Int max",
        "12-replicate-size-8192-control",
        "12-replicate-size-2p63",
    ),
    (
        "replicateByte byte Word8 max",
        "12-replicate-byte-255-control",
        "12-replicate-byte-256",
    ),
    (
        "replicateByte byte Word8 min",
        "12-replicate-byte-255-control",
        "12-replicate-byte-minus-1",
    ),
    (
        "integerToByteString size <= 8192",
        "13-i2b-size-8192-control",
        "13-i2b-size-8193",
    ),
    (
        "integerToByteString size >= 0",
        "13-i2b-size-0-control",
        "13-i2b-size-minus-1",
    ),
    (
        "integerToByteString size past Int max",
        "13-i2b-size-8192-control",
        "13-i2b-size-2p63",
    ),
    (
        "dropList count, costed literally, below the cap",
        "14-droplist-1-control",
        "14-droplist-2p63-minus-1",
    ),
    (
        "dropList count past Int max",
        "14-droplist-1-control",
        "14-droplist-2p63",
    ),
    (
        "dropList count past Word64 max",
        "14-droplist-1-control",
        "14-droplist-2p64",
    ),
    (
        "dropList negative count",
        "14-droplist-minus-1-control",
        "14-droplist-minus-2p63-minus-1",
    ),
    (
        "insertCoin amount <= 2^127 - 1 (Quantity)",
        "15-insert-amount-2p127-minus-1-control",
        "15-insert-amount-2p127",
    ),
    (
        "insertCoin amount >= -2^127 (Quantity)",
        "15-insert-amount-minus-2p127-control",
        "15-insert-amount-minus-2p127-minus-1",
    ),
    (
        "insertCoin currency <= 32 bytes (K)",
        "15-insert-currency-32-control",
        "15-insert-currency-33",
    ),
    (
        "insertCoin token <= 32 bytes (K)",
        "15-insert-token-32-control",
        "15-insert-token-33",
    ),
    (
        "insertCoin amount 0 skips the key check",
        "15-insert-zero-amount-key-33-control",
        "15-insert-currency-33",
    ),
    (
        "scaleValue product by -2: -2^127 (2^126 x -2) fits, 2^127 (-2^126 x -2) does not",
        "16-scale-2p126-by-minus-2-control",
        "16-scale-minus-2p126-by-minus-2",
    ),
    (
        "scaleValue product by 2: -2^127 (-2^126 x 2) fits, 2^127 (2^126 x 2) does not",
        "16-scale-minus-2p126-by-2-control",
        "16-scale-2p126-by-2",
    ),
    (
        "scaleValue scalar 2^127 - 1 x 1",
        "16-scale-1-by-2p127-minus-1-control",
        "16-scale-1-by-2p127",
    ),
    (
        "scaleValue scalar -2^127 x 1",
        "16-scale-1-by-minus-2p127-control",
        "16-scale-1-by-minus-2p127-minus-1",
    ),
    (
        "scaleValue scalar 2^127 - 1 on an empty value",
        "16-scale-empty-by-2p127-minus-1-control",
        "16-scale-empty-by-2p127",
    ),
    (
        "scaleValue by 0 is empty",
        "16-scale-5-by-0-control",
        "16-scale-2p126-by-2",
    ),
    (
        "unionValue sum <= 2^127 - 1",
        "17-union-2p127-minus-2-plus-1-control",
        "17-union-2p127-minus-1-plus-1",
    ),
    (
        "unionValue sum >= -2^127",
        "17-union-minus-2p127-plus-1-minus-1-control",
        "17-union-minus-2p127-minus-1",
    ),
    (
        "unionValue sum 0 drops the coin",
        "17-union-1-minus-1-control",
        "17-union-2p127-minus-1-plus-1",
    ),
    (
        "unValueData no zero quantity",
        "18-unvalue-canonical-control",
        "18-unvalue-zero-quantity",
    ),
    (
        "unValueData currencies strictly ascending",
        "18-unvalue-canonical-control",
        "18-unvalue-currencies-descending",
    ),
    (
        "unValueData tokens strictly ascending",
        "18-unvalue-canonical-control",
        "18-unvalue-tokens-descending",
    ),
    (
        "unValueData no duplicate currency",
        "18-unvalue-canonical-control",
        "18-unvalue-duplicate-currency",
    ),
    (
        "unValueData no duplicate token",
        "18-unvalue-canonical-control",
        "18-unvalue-duplicate-token",
    ),
    (
        "unValueData no empty inner map",
        "18-unvalue-empty-control",
        "18-unvalue-empty-inner-map",
    ),
    (
        "unValueData quantity <= 2^127 - 1",
        "18-unvalue-quantity-2p127-minus-1-control",
        "18-unvalue-quantity-2p127",
    ),
    (
        "unValueData quantity >= -2^127",
        "18-unvalue-quantity-minus-2p127-control",
        "18-unvalue-quantity-minus-2p127-minus-1",
    ),
    (
        "unValueData currency <= 32 bytes",
        "18-unvalue-currency-32-control",
        "18-unvalue-currency-33",
    ),
    (
        "unValueData token <= 32 bytes",
        "18-unvalue-token-32-control",
        "18-unvalue-token-33",
    ),
    (
        "lookupCoin does not check key length (currency)",
        "19-lookup-currency-32-control",
        "19-lookup-currency-33",
    ),
    (
        "lookupCoin does not check key length (token)",
        "19-lookup-currency-32-control",
        "19-lookup-token-33",
    ),
];

#[test]
fn a_broken_expectations_file_is_exit_2_before_anything_runs() {
    let _serial = serial();
    let d = Dir::new("broken");
    let probes = vec![probe(
        4,
        "4-x",
        VALUE,
        ok_with("(con integer 7)"),
        "unknown",
    )];
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&d.0, &probes, &agree);
    let list = script.with_file_name("divergence-probes.txt");
    let extra = script.with_file_name("divergence/4-y.uplc");
    let attempt = |text: &str, with_extra: bool| {
        std::fs::write(&list, text).unwrap();
        if with_extra {
            std::fs::write(&extra, VALUE).unwrap();
        } else {
            let _ = std::fs::remove_file(&extra);
        }
        let out = Command::new("bash")
            .arg(&script)
            .args([direct.to_str().unwrap(), judge.to_str().unwrap()])
            .env("CB_UPLC_RUN_CI_TEST_SHA256", &sha)
            .env_remove("GITHUB_STEP_SUMMARY")
            .output()
            .unwrap();
        let log = String::from_utf8(out.stdout).unwrap();
        assert_eq!(log.lines().count(), 1, "nothing else runs: {log}");
        let v: Value = serde_json::from_str(&log).unwrap();
        (
            out.status.code().unwrap(),
            v["detail"].as_str().unwrap().to_string(),
        )
    };
    for (text, extra, want) in [
        ("4 4-x maybe\n", false, "expects 'maybe'"),
        ("4 4-x\n", false, "expects ''"),
        ("4 4-x unknown extra\n", false, "more than 3 columns"),
        ("20 20-x unknown\n", false, "row 20 is not 1-19"),
        ("0 0-x unknown\n", false, "row 0 is not 1-19"),
        ("# only comments\n\n", false, "lists no probe"),
        ("5 4-x unknown\n", false, "does not start with 5-"),
        ("4 4-x unknown\n4 4-x agree\n", false, "listed twice"),
        (
            "4 4-x unknown\n4 4-z unknown\n",
            false,
            "missing divergence/4-z.uplc",
        ),
        ("4 4-x unknown\n", true, "divergence/4-y.uplc is not listed"),
    ] {
        let (code, detail) = attempt(text, extra);
        assert_eq!(code, 2, "{text:?}: {detail}");
        assert!(detail.contains(want), "{text:?}: {detail}");
    }
    // "rust-laxer" is never an expectation: exit 1, add a guard instead.
    let (code, detail) = attempt("4 4-x rust-laxer\n", false);
    assert_eq!(code, 1, "{detail}");
    assert!(detail.contains("add a guard"), "{detail}");
    // The real pin's sha256 is never accepted as a stand-in's.
    std::fs::write(&list, "4 4-x unknown\n").unwrap();
    let _ = std::fs::remove_file(&extra);
    let out = Command::new("bash")
        .arg(&script)
        .args([direct.to_str().unwrap(), judge.to_str().unwrap()])
        .env("CB_UPLC_RUN_CI_TEST_SHA256", pinned().sha256)
        .env_remove("GITHUB_STEP_SUMMARY")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("may not name the pinned executable"));
}

// ---- the wrapper run ----

#[test]
fn the_wrapper_run_is_the_baseline_inside_the_wrapper_on_wrapper_cases() {
    let _serial = serial();
    use uplc_kit::context::SpendContext;
    let d = Dir::new("wrapper");
    // Laid out as in a challenge: <d>/judge/differential, <d>/judge/wrapper,
    // <d>/baseline, and wrapper-cases beside the judge.
    let judge_dir = d.0.join("judge");
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&judge_dir, &[], &agree);
    let costs = mainnet().unwrap();
    let wrapper_hex = format!("{TOY_WRAPPER}\n").into_bytes();
    std::fs::create_dir_all(judge_dir.join("wrapper")).unwrap();
    std::fs::write(judge_dir.join("wrapper/wrapper.flat.hex"), &wrapper_hex).unwrap();
    std::fs::create_dir_all(d.0.join("baseline")).unwrap();
    std::fs::write(d.0.join("baseline/program.flat.hex"), format!("{BASE}\n")).unwrap();

    // A stand-in wrapper-cases: one context, and only for `--seed 1`.
    let ctx = SpendContext::minimal(
        Some(uplc_kit::data::int(&2.into())),
        uplc_kit::data::int(&3.into()),
    )
    .to_data();
    let cases_json = format!(
        r#"{{"cases": [{{"id": "w0", "args": [{{"cbor": "{}"}}]}}]}}"#,
        uplc_kit::data::to_cbor_hex(&ctx)
    );
    write_exec(
        &judge_dir.join("wrapper-cases"),
        &format!(
            "#!/bin/sh\n[ \"$*\" = '--seed 1' ] || {{ echo '{{\"error\": \"bad args\"}}'; exit 2; }}\n\
             echo '{cases_json}'\n"
        ),
    );
    // The report the stand-in judge prints for the program "program": the
    // real differential on BASE inside the real wrapper, against a fake that
    // agrees.
    let base = read_program(BASE.as_bytes(), &costs).unwrap();
    let w = read_program(&wrapper_hex, &costs).unwrap();
    let ours = evaluate_cases(
        &base,
        Some(&w),
        &[vec![ctx.clone()]],
        &costs,
        costs.eval_cap(),
    )
    .unwrap();
    let work = judge_dir.join("work");
    let fake = work.join("fake-wrapped");
    let fake_sha = write_exec(
        &fake,
        &format!(
            "#!/bin/sh\necho '(con unit ())'; echo 'CPU budget:    {}'; echo 'Memory budget: {}'\n",
            ours[0].used.cpu, ours[0].used.mem
        ),
    );
    let pin = Pin {
        sha256: fake_sha,
        ..pinned()
    };
    let report = run(
        &base,
        Some(&w),
        &[("w0".to_string(), vec![ctx])],
        &fake,
        &pin,
        &costs,
        SECS,
    )
    .unwrap();
    let reports = judge_dir.join("reports");
    std::fs::write(reports.join("program.json"), report.to_string()).unwrap();
    std::fs::write(reports.join("program.exit"), exit_code(&report).to_string()).unwrap();
    // A judge that logs its arguments, then is the stand-in.
    let logged = judge_dir.join("logging-judge");
    let args_log = d.0.join("judge-args.log");
    write_exec(
        &logged,
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            args_log.display(),
            judge.display()
        ),
    );

    let r = run_script(&d.0, &script, &logged, &direct, &sha);
    assert_eq!(r.code, 0, "{}", r.log);
    assert!(
        r.log.contains(
            "-- wrapper: baseline/program.flat.hex in wrapper/wrapper.flat.hex on wrapper-cases --seed 1\n{"
        ),
        "{}",
        r.log
    );
    line(&r.log, "  case w0: agree");
    assert_eq!(
        (&r.summary["runs"], &r.summary["agreed"]),
        (&Value::from(2), &Value::from(2))
    );
    let calls = std::fs::read_to_string(&args_log).unwrap();
    let call = calls
        .lines()
        .find(|l| l.contains("--wrapper"))
        .unwrap_or_else(|| panic!("{calls}"));
    let wc = judge_dir.join("differential/../wrapper/wrapper.flat.hex");
    let program = judge_dir.join("differential/../../baseline/program.flat.hex");
    assert!(call.starts_with("differential --raw --program "), "{call}");
    assert!(
        call.contains(&format!("--program {}", program.display())),
        "{call}"
    );
    assert!(
        call.contains(&format!("--wrapper {}", wc.display())),
        "{call}"
    );
    assert!(call.contains("/wc.json --uplc "), "{call}");

    // Without judge/wrapper/: skipped, not a failure; the rest is unchanged.
    std::fs::remove_dir_all(judge_dir.join("wrapper")).unwrap();
    let r = run_script(&d.0, &script, &logged, &direct, &sha);
    assert_eq!(r.code, 0, "{}", r.log);
    line(
        &r.log,
        "-- wrapper: not run: no judge/wrapper/wrapper.flat.hex",
    );
    assert_eq!(r.summary["runs"], 1);
    // wrapper-cases failing: infra, exit 2.
    std::fs::create_dir_all(judge_dir.join("wrapper")).unwrap();
    std::fs::write(judge_dir.join("wrapper/wrapper.flat.hex"), &wrapper_hex).unwrap();
    write_exec(
        &judge_dir.join("wrapper-cases"),
        "#!/bin/sh\necho '{\"error\": \"usage\"}'; exit 2\n",
    );
    let r = run_script(&d.0, &script, &logged, &direct, &sha);
    assert_eq!(r.code, 2, "{}", r.log);
    line(&r.log, "-- wrapper: wrapper-cases failed");
}

// ---- the single exit point ----
// (found by CI run 2 of PR #125 of Ryun1/auto-research-challenge-builder)

#[test]
fn a_run_that_stops_anywhere_still_ends_with_one_json_line() {
    let _serial = serial();
    // report.pl failing in the agreement section stops the script under
    // set -e, inside a function: the EXIT trap prints the summary line.
    let d = Dir::new("stops");
    let agree = vec![probe(1, "agrees", VALUE, ok_with("(con integer 7)"), "")];
    let (script, judge, direct, sha) = layout(&d.0, &[], &agree);
    let report = script.parent().unwrap().join("report.pl");
    let text = std::fs::read_to_string(&report).unwrap();
    let broken = text.replacen(
        "use strict;",
        "use strict;\nexit 7 if ($ARGV[0] // '') eq 'agreement';",
        1,
    );
    assert_ne!(text, broken);
    std::fs::write(&report, broken).unwrap();
    let r = run_script(&d.0, &script, &judge, &direct, &sha);
    assert_eq!(r.code, 2, "{}", r.log);
    let detail = r.summary["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("run-ci.sh stopped before its summary (status 7 at line "),
        "{detail}"
    );
    assert_eq!(r.summary["ok"], false);
    assert_eq!(r.summary["exit"], 2);
    // The agreement run's report was printed before it stopped.
    assert!(
        r.log.contains("-- programs/agrees.flat.hex\n{"),
        "{}",
        r.log
    );
}

/// Every test in this binary holds this lock for its whole run. On Linux,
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
