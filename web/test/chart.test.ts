// Port of cb 0.6.3 pages/chart.rs `mod tests`.
// Skipped: the first half of `a_claimed_value_is_never_drawn_as_measured` (it reads the Rust
// fixture site's aiken-lms page via `layout::fixture_site`); its second half (a chart with only
// decisions on main has no claim note) is ported as `no claim note without claims`.
// (`json!(f64::NAN)` is `null` in serde_json, so the NaN baseline case uses null.)
import { test } from "node:test";
import assert from "node:assert/strict";
import { CLAIM_NOTE, recordChart, Scale, summary, takeClamped, TimeScale } from "../src/chart.ts";
import type { ChartSize } from "../src/chart.ts";
import { droppedAttrs, htmlStr } from "../src/html.ts";
import type { Json } from "../src/json.ts";

const AT = "2026-12-05T00:00:00Z";
type O = { [k: string]: Json };

const att = (at: string, stage: string, status: string, value: Json, id: string): O => ({
  at, stage, status, value, by: "u", submission: id, commit: "",
});
const baseEntry = (v: Json): O => att("2026-12-01T00:00:00Z", "baseline", "baseline", v, "");

function ch(direction: string, base: Json, toBeat: Json, attempts: O[]): O {
  return {
    state: "open", direction, metric: "m", min_improvement_bips: 100, submission_mode: "patch",
    baseline: { value: base, at: "2026-12-01T00:00:00Z" }, to_beat: toBeat, record: null,
    attempts: [...attempts].reverse(), // the JSON lists them newest first
  };
}

/** Every value of `name="…"` in `svg`. */
function attr(svg: string, name: string): string[] {
  const pat = ` ${name}="`;
  const out: string[] = [];
  let i = svg.indexOf(pat);
  while (i >= 0) {
    const rest = svg.slice(i + pat.length);
    out.push(rest.slice(0, rest.indexOf('"')));
    i = svg.indexOf(pat, i + 1);
  }
  return out;
}

/** Every number in a coordinate attribute, and the viewBox's size. */
function coords(svg: string): [number[], number[], [number, number]] {
  const vb = attr(svg, "viewBox")[0]!.split(" ").map(Number);
  const xs: number[] = [];
  const ys: number[] = [];
  for (const n of ["x", "x1", "x2", "cx"]) xs.push(...attr(svg, n).map(Number));
  for (const n of ["y", "y1", "y2", "cy"]) ys.push(...attr(svg, n).map(Number));
  for (const d of attr(svg, "d")) {
    let cmd = "M";
    let wantX = true;
    for (const tok of d.split(" ").filter((t) => t !== "Z")) {
      const alpha = /^[A-Za-z]/.test(tok);
      const [c, rest] = alpha ? [tok[0]!, tok.slice(1)] : [cmd, tok];
      if (c !== cmd) {
        wantX = c !== "V";
        cmd = c;
      }
      const v = Number(rest);
      assert.ok(rest !== "" && Number.isFinite(v), `path token ${tok} in ${d}`);
      if (c === "H") xs.push(v);
      else if (c === "V") ys.push(v);
      else {
        (wantX ? xs : ys).push(v);
        wantX = !wantX;
      }
    }
  }
  return [xs, ys, [vb[2]!, vb[3]!]];
}

/** Both sizes: no NaN/inf/undefined, every coordinate inside the viewBox, no attribute dropped. */
function check(c: Json): string[] {
  const out: string[] = [];
  droppedAttrs();
  takeClamped();
  for (const r of [recordChart(c, AT, "wide"), recordChart(c, AT, "narrow")]) {
    assert.ok(r !== null, "a chart");
    const svg = htmlStr(r);
    for (const bad of ["NaN", "nan", "inf", "undefined", "null"]) assert.ok(!svg.includes(bad), `${bad} in ${svg}`);
    const [xs, ys, [w, h]] = coords(svg);
    assert.ok(xs.length > 0 && ys.length > 0);
    for (const v of xs) assert.ok(v >= 0 && v <= w, `x ${v} outside 0..${w}: ${svg}`);
    for (const v of ys) assert.ok(v >= 0 && v <= h, `y ${v} outside 0..${h}: ${svg}`);
    out.push(svg);
  }
  assert.equal(droppedAttrs(), 0);
  // The scales alone keep every coordinate inside: the clamp never had to act.
  assert.equal(takeClamped(), 0, "a coordinate was clamped");
  return out;
}

const count = (s: string, pat: string): number => s.split(pat).length - 1;
const sum = (c: Json): string => summary(c)!;

test("chart has no style attribute and a role=img label", () => {
  const c = ch("maximise", 1.0, 2.02, [
    baseEntry(1.0),
    att("2026-12-02T12:00:00Z", "promotion", "promoted", 1.5, "a"),
    att("2026-12-03T12:00:00Z", "promotion", "promoted", 2.0, "b"),
  ]);
  for (const w of check(c)) {
    assert.ok(!w.includes("style="), w);
    for (const a of [' fill="', ' stroke="', ' stroke-width="', ' stroke-dasharray="', ' stroke-opacity="', ' font-size="']) {
      assert.ok(!w.includes(a), `${a} in ${w}`);
    }
    assert.ok(w.startsWith('<svg class="chart '), w);
    assert.ok(w.includes(' role="img" aria-label="Baseline 1.0000'), w);
    assert.equal(count(w, 'class="area"'), 1, w);
    assert.equal(count(w, 'class="rec-line"'), 1, w);
    assert.equal(count(w, 'class="pt pt-rec"'), 2, w);
    assert.equal(count(w, 'class="bar-line"'), 1, w);
    assert.ok(!w.includes("₳"), `no cost, no ada axis: ${w}`);
  }
  c["cost"] = { unit: "lovelace", per: "check", was: 643118.0, now: 321559.0 };
  for (const w of check(c)) {
    let ada = w.slice(w.indexOf('<g class="axis-ada"'));
    assert.ok(w.includes('<g class="axis-ada"'), "an ada axis");
    ada = ada.slice(0, ada.indexOf("</g>"));
    // 1× is the baseline's cost, 2× half of it.
    assert.ok(ada.includes(">0.643 ₳<") && ada.includes(">0.322 ₳<"), ada);
    assert.ok(ada.includes('text-anchor="start"'), ada);
  }
  // Not lovelace: no ada axis.
  (c["cost"] as O)["unit"] = "cycles";
  assert.ok(!check(c)[0]!.includes("₳"));
});

test("no baseline, no chart", () => {
  const c = ch("maximise", null, null, []);
  assert.equal(recordChart(c, AT, "wide"), null);
  assert.equal(summary(c), null);
  assert.equal(recordChart(ch("maximise", null, 1.0, []), AT, "wide"), null);
});

test("comparable targets are drawn as lines", () => {
  const c = ch("maximise", 1.0, 1.025, [baseEntry(1.0)]);
  c["targets"] = [
    { label: "Fits one transaction", comparable: "comparable", value: 4.49 },
    { label: "Builtin", comparable: "different", value: 3.0 },
    { label: "Far", comparable: "comparable", value: 86.9 },
  ];
  const s = check(c);
  assert.equal(count(s[0]!, 'class="goal-line"'), 1, s[0]);
  assert.ok(s[0]!.includes(">Fits one transaction 4.4900<"), s[0]);
  assert.ok(!s[0]!.includes("Builtin") && !s[0]!.includes("Far"), s[0]);
  assert.ok(s[1]!.includes(">4.4900<") && !s[1]!.includes(">Fits one"), s[1]);
  assert.ok(sum(c).includes("; Fits one transaction: 4.4900"));
});

test("only a baseline", () => {
  const c = ch("maximise", 1.0, 1.01, [baseEntry(1.0)]);
  const s = check(c);
  assert.equal(count(s[0]!, 'class="pt pt-base"'), 1);
  assert.equal(count(s[0]!, "pt-rec"), 0);
  assert.ok(s[0]!.includes("Baseline 1"), s[0]);
  // no baseline entry and no times at all: still a flat line
  const e = ch("maximise", 1.0, null, []);
  (e["baseline"] as O)["at"] = "not a time";
  check(e);
});

test("records, steps, tries and failures", () => {
  const c = ch("maximise", 1.0, 1.2625, [
    baseEntry(1.0),
    att("2026-12-01T10:00:00Z", "pr", "rejected", null, "bad"),
    att("2026-12-02T10:00:00Z", "pr", "valid_claim_better", 1.2, "a"),
    att("2026-12-02T12:00:00Z", "promotion", "promoted", 1.25, "a"),
    att("2026-12-03T10:00:00Z", "pr", "valid_not_promoted", 1.1, "b"),
    att("2026-12-03T11:00:00Z", "promotion", "valid_not_promoted", 1.11, "b"),
    att("2026-12-04T10:00:00Z", "pr", "valid_claim_better", 1.3, "e"),
    att("2026-12-04T11:00:00Z", "promotion", "rejected", null, "e"),
    att("2026-12-04T12:00:00Z", "pr", "infra_failed", 9.0, "i"),
  ]);
  const w = check(c)[0]!;
  assert.equal(count(w, "pt pt-rec"), 1, w);
  assert.equal(count(w, "pt pt-try"), 2, w); // b once (its newest), e; a became the record
  assert.ok(w.includes("Valid, not a record: 1.1100, b, 2026-12-03 11:00 UTC"), w);
  // e's only value is its PR claim: the dot says so, and so does the chart's own text.
  assert.ok(w.includes("Rejected on main: 1.3000 (claim, not measured on main), e, 2026-12-04 10:00 UTC"), w);
  assert.ok(!w.includes("Rejected on main: 1.3000,"), w);
  // Its own mark: only e's dot is dashed (b's valid_not_promoted was measured on main).
  assert.equal(count(w, "pt-claim"), 1, w);
  assert.ok(w.includes('class="pt pt-try pt-claim"'), w);
  assert.ok(w.includes(CLAIM_NOTE), w);
  assert.ok(sum(c).includes(CLAIM_NOTE));
  assert.ok(w.includes("Failed checks, bad, 2026-12-01 10:00 UTC"), w);
  assert.ok(w.includes("failed checks") && w.includes("bar ≥ 1.2625"));
  assert.ok(w.includes('role="img"') && w.includes('aria-label="Baseline 1.0000'));
  assert.ok(!w.includes("9.0000"), "infra failures are not drawn");
  // the step: one H…V pair per record, then a run to the end
  const d = w.slice(w.indexOf('class="rec-line" d="') + 21);
  assert.equal(count(d.slice(0, d.indexOf('"')), "V"), 1);
});

test("no claim note without claims", () => {
  // Only decisions on main: no claim note.
  const c = ch("maximise", 1.0, 1.2, [
    baseEntry(1.0),
    att("2026-12-02T12:00:00Z", "promotion", "promoted", 1.25, "a"),
    att("2026-12-03T11:00:00Z", "promotion", "valid_not_promoted", 1.1, "b"),
  ]);
  assert.ok(!sum(c).includes("claim"));
  for (const w of check(c)) assert.ok(!w.includes("pt-claim") && !w.includes("dashed"), w);
  assert.equal(droppedAttrs(), 0);
});

test("in place draws only decisions on main", () => {
  const commit = (n: number): string => `${n.toString(16)}${"a".repeat(39)}`;
  const row = (at: string, stage: string, status: string, v: Json, n: number): O => ({
    at, stage, status, value: v, by: "u", commit: commit(n),
  });
  const c = ch("maximise", 1.0, 1.3, [
    row("2026-12-01T00:00:00Z", "baseline", "baseline", 1.0, 1),
    row("2026-12-02T00:00:00Z", "pr", "valid_claim_better", 1.21, 2),
    row("2026-12-02T01:00:00Z", "promotion", "promoted", 1.2, 3),
    row("2026-12-03T00:00:00Z", "pr", "valid_not_promoted", 1.1, 4),
    row("2026-12-03T01:00:00Z", "pr", "rejected", null, 5),
    row("2026-12-04T00:00:00Z", "promotion", "rejected", null, 6),
    // merged, scored, not a record (then reverted): decisions on main, one dot each
    row("2026-12-04T02:00:00Z", "promotion", "valid_not_promoted", 1.15, 7),
    row("2026-12-04T03:00:00Z", "promotion", "valid_not_promoted", 1.15, 8),
    row("2026-12-04T04:00:00Z", "promotion", "infra_failed", 1.5, 9),
  ]);
  c["submission_mode"] = "inplace";
  const decisions = (c["attempts"] as O[]).filter((a) => a["stage"] === "promotion" && a["status"] === "valid_not_promoted").length;
  const w = check(c)[0]!;
  assert.equal(count(w, "pt pt-try"), decisions, w);
  assert.ok(w.includes("Valid, not a record: 1.1500, 7aaaaaa, 2026-12-04 02:00 UTC"));
  assert.ok(w.includes("Valid, not a record: 1.1500, 8aaaaaa,"));
  assert.ok(!w.includes("1.2100") && !w.includes("1.1000") && !w.includes("1.5000"));
  assert.equal(count(w, "pt pt-rec"), 1);
  assert.ok(w.includes("rejected on main") && !w.includes("failed checks"));
  assert.ok(w.includes("Rejected on main, 6aaaaaa, 2026-12-04 00:00 UTC"), w);
  assert.ok(!w.includes("5aaaaaa"), "a failed PR check is not drawn");
  assert.ok(sum(c).endsWith("PR checks are not shown: only decisions on main."));
  // patch mode: a hollow dot only for an id that was never promoted
  const p = ch("maximise", 1.0, 1.3, [
    baseEntry(1.0),
    att("2026-12-02T00:00:00Z", "pr", "valid_claim_better", 1.21, "a"),
    att("2026-12-02T01:00:00Z", "promotion", "promoted", 1.2, "a"),
    att("2026-12-03T00:00:00Z", "pr", "valid_claim_better", 1.25, "b"),
  ]);
  const s = check(p);
  assert.equal(count(s[0]!, "pt pt-try"), 1);
  // A PR-stage value is a claim, and says so.
  assert.ok(s[0]!.includes("Claims a record: 1.2500 (claim, not measured on main), b,") && !s[0]!.includes("1.2100"));
  assert.ok(!sum(p).includes("PR checks"));
  // a claim without a submission id falls back to its commit: drawn once, not dropped
  const orphan = att("2026-12-03T05:00:00Z", "pr", "valid_claim_better", 1.27, "");
  orphan["commit"] = commit(0xc);
  const twice: O = { ...orphan, at: "2026-12-03T04:00:00Z" };
  (p["attempts"] as O[]).unshift(twice);
  (p["attempts"] as O[]).unshift(orphan);
  const s2 = check(p);
  assert.equal(count(s2[0]!, "pt pt-try"), 2, s2[0]);
  assert.ok(s2[0]!.includes("Claims a record: 1.2700 (claim, not measured on main), caaaaaa, 2026-12-03 05:00 UTC"));
});

test("an unknown mode is in place", () => {
  for (const mode of [undefined, "weird", 7]) {
    const c = ch("maximise", 1.0, 1.3, [
      baseEntry(1.0),
      att("2026-12-02T00:00:00Z", "pr", "valid_claim_better", 1.2, "a"),
      att("2026-12-02T01:00:00Z", "pr", "rejected", null, "b"),
    ]);
    if (mode === undefined) delete c["submission_mode"];
    else c["submission_mode"] = mode;
    const s = check(c);
    assert.equal(count(s[0]!, "pt pt-try"), 0);
    assert.ok(!s[0]!.includes("failed checks") && !s[0]!.includes('<g class="fails"'));
    assert.ok(sum(c).endsWith("only decisions on main."));
  }
});

test("faces and labels stay off the edges", () => {
  const c = ch("minimise", 100.0, 9.0, [baseEntry(100.0), att("2026-12-02T00:00:00Z", "promotion", "promoted", 10.0, "a")]);
  for (const svg of check(c)) {
    const h = svg.includes("chart-wide") ? 260 : 240;
    const bottom = h - 62;
    const rest = svg.slice(svg.indexOf('class="av-ring"'));
    assert.ok(svg.includes('class="av-ring"'), "a face");
    const num = (k: string): number => {
      const j = rest.indexOf(k) + k.length;
      return Number(rest.slice(j, j + rest.slice(j).indexOf('"')));
    };
    assert.ok(num('cy="') + num(' r="') <= bottom + 0.5, svg);
  }
  const c2 = ch("maximise", 0.0, 2.0, [baseEntry(0.0), att("2026-12-02T00:00:00Z", "promotion", "promoted", 1.0, "a")]);
  for (const svg of check(c2)) {
    const i = svg.indexOf('"start">Baseline ');
    assert.ok(i >= 0);
    const tag = svg.slice(svg.slice(0, i).lastIndexOf("<text"), i);
    const j = tag.indexOf(' y="') + 4;
    const y = Number(tag.slice(j, j + tag.slice(j).indexOf('"')));
    assert.ok(y >= 13, tag);
  }
});

test("time scale squeezes quiet stretches", () => {
  const H = 3_600;
  // a day of nothing, then four records an hour apart
  const ev = [0, 24 * H, 25 * H, 26 * H, 27 * H];
  const ts = new TimeScale(0, 28 * H, ev);
  const quiet = ts.frac(24 * H) - ts.frac(0);
  const busy = ts.frac(28 * H) - ts.frac(24 * H);
  // linear would give the quiet day 24/28 of the axis
  assert.ok(quiet < 0.5 && busy > 0.4, `${quiet} ${busy}`);
  assert.ok(ts.frac(0) > 0 && Math.abs(ts.frac(28 * H) - 1) < 1e-9);
  let prev = -1;
  for (let t = -H; t < 30 * H; t += 600) {
    const f = ts.frac(t);
    assert.ok(Number.isFinite(f) && f >= 0 && f <= 1 && f >= prev, `${t} ${f}`);
    prev = f;
  }
  // one instant only
  const one = new TimeScale(5, 5 + 86_400, [5, 5]);
  assert.ok(one.frac(5) < one.frac(5 + 86_400));
});

test("better is down when lower is better", () => {
  const c = ch("minimise", 41.0, 39.0, [baseEntry(41.0), att("2026-12-02T00:00:00Z", "promotion", "promoted", 40.0, "a")]);
  const s = check(c);
  const cy = (svg: string, cls: string): number => {
    const rest = svg.slice(svg.indexOf(cls));
    const j = rest.indexOf('cy="') + 4;
    return Number(rest.slice(j, j + rest.slice(j).indexOf('"')));
  };
  assert.ok(cy(s[0]!, "pt pt-rec") > cy(s[0]!, "pt pt-base"), "a lower record sits lower");
});

test("awkward values never break the picture", () => {
  const same = "2026-12-02T00:00:00Z";
  const many: O[] = [att("2026-12-01T00:00:00Z", "baseline", "baseline", 1.0, "")];
  for (let i = 0; i < 30; i++) many.push(att("2026-12-01T00:00:00Z", "pr", "valid_not_promoted", 1.0 + i / 100, `s${i}`));
  many.push(att("2026-12-01T00:00:00Z", "pr", "rejected", null, "x"));
  const cases = [
    // a record equal to the baseline
    ch("maximise", 1.0, 1.01, [baseEntry(1.0), att(same, "promotion", "promoted", 1.0, "a")]),
    // many attempts at the same time, and everything at one instant
    ch("maximise", 1.0, 1.5, many),
    // negative values
    ch("minimise", -5.0, -12.5, [baseEntry(-5.0), att(same, "promotion", "promoted", -12.0, "a")]),
    // huge and tiny ranges
    ch("maximise", 1.0, 1e300, [baseEntry(1.0), att(same, "promotion", "promoted", 9e299, "a")]),
    ch("maximise", -1.7e308, 1.7e308, [baseEntry(-1.7e308), att(same, "promotion", "promoted", 1.6e308, "a")]),
    ch("minimise", 1e-9, 9e-10, [baseEntry(1e-9), att(same, "promotion", "promoted", 9.5e-10, "a")]),
    ch("maximise", 1e-310, 2e-310, [baseEntry(1e-310)]),
    ch("maximise", 0.0, 0.0, [baseEntry(0.0)]),
    // null, strings and a non-finite to_beat
    ch("maximise", 1.0, "NaN", [
      baseEntry(1.0),
      att(same, "promotion", "promoted", null, "a"),
      att(same, "pr", "valid_claim_better", "Infinity", "b"),
      att("garbage", "promotion", "promoted", 2.0, "c"),
    ]),
  ];
  for (const c of cases) check(c);
  // a closed challenge draws no bar
  const c = { ...cases[0]!, state: "closed" };
  const s = check(c);
  assert.ok(!s[0]!.includes("bar ") && !s[1]!.includes("bar "));
  // and its time axis ends at its last point, not at generated_at
  assert.ok(s[0]!.includes(">12-02<") && !s[0]!.includes(">12-05<"), s[0]);
});

test("date labels keep clear of the end label", () => {
  for (const size of ["wide", "narrow"] as ChartSize[]) {
    for (const [start, endDay] of [["2026-11-12T00:00:00Z", 5], ["2025-12-20T00:00:00Z", 9]] as const) {
      for (let hour = 0; hour < 24; hour++) {
        const c = ch("maximise", 1.0, 1.2, []);
        (c["baseline"] as O)["at"] = start;
        c["attempts"] = [att(start, "baseline", "baseline", 1.0, "")];
        const at = `2026-12-${String(endDay).padStart(2, "0")}T${String(hour).padStart(2, "0")}:00:00Z`;
        const svg = htmlStr(recordChart(c, at, size)!);
        let g = svg.slice(svg.indexOf('<g class="axis"'));
        g = g.slice(0, g.indexOf("</g>"));
        const xs = (anchor: string): number[] =>
          g.split("<text ").filter((t) => t.includes(`text-anchor="${anchor}"`)).map((t) => {
            const v = t.slice(t.indexOf('x="') + 3);
            return Number(v.slice(0, v.indexOf('"')));
          });
        const endX = Math.max(...xs("end"));
        const room = start.startsWith("2025") ? 120 : 64;
        for (const x of xs("middle")) assert.ok(endX - x >= room - 0.11, `${at}: ${x} vs ${endX}: ${g}`);
      }
    }
  }
});

test("ticks follow the 1-2-5 rule", () => {
  let s = Scale.new([1.0, 1.3418, 1.3553], 0.18, 0.22);
  assert.ok([0.1, 0.2, 0.05].some((k) => Math.abs(s.step - k) < 1e-12), JSON.stringify(s));
  assert.ok(s.lo <= 1.0 && s.hi >= 1.3553);
  assert.equal(s.label(1.1), "1.1");
  s = Scale.new([5.0], 0.18, 0.22);
  assert.ok(s.lo < 5.0 && s.hi > 5.0 && s.ok());
});

test("hostile ids stay in titles", () => {
  const c = ch("maximise", 1.0, 2.0, [
    baseEntry(1.0),
    att("2026-12-02T00:00:00Z", "pr", "valid_claim_better", 1.5, '"><script>alert(1)</script>'),
  ]);
  const s = check(c);
  assert.ok(!s[0]!.includes("<script") && s[0]!.includes("&lt;script&gt;"));
});
