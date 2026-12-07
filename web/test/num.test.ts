import { test } from "node:test";
import assert from "node:assert/strict";
import {
  barFor, bytesText, challengeBar, changeText, clears, decimals, epoch, gainText, measureHtml, measureText, minStep, minus,
  outcome, ratioNeeded, rustDisplay, rustFixed, stepFrac, targetText, utc, utcIso, valueByBar, valueText, ymd,
  holdsRecord, pairedBarNote, stepPct, recordIsBaseline,
} from "../src/num.ts";
import { rustExp } from "../src/rustfmt.ts";
import type { Json } from "../src/json.ts";

const ulpBelow = (x: number): number => {
  const dv = new DataView(new ArrayBuffer(8));
  dv.setFloat64(0, x);
  dv.setBigUint64(0, dv.getBigUint64(0) - 1n);
  return dv.getFloat64(0);
};
const MAX = Number.MAX_VALUE;

test("rustDisplay: Rust {} on f64", () => {
  assert.equal(rustDisplay(1e21), "1000000000000000000000");
  assert.equal(rustDisplay(1e-7), "0.0000001");
  assert.equal(rustDisplay(0.1 + 0.2), "0.30000000000000004");
  assert.equal(rustDisplay(1), "1");
  assert.equal(rustDisplay(-0), "-0");
  assert.equal(rustDisplay(0), "0");
  assert.equal(rustDisplay(NaN), "NaN");
  assert.equal(rustDisplay(Infinity), "inf");
  assert.equal(rustDisplay(-Infinity), "-inf");
  assert.equal(rustDisplay(-1.5e-10), "-0.00000000015");
  assert.equal(rustDisplay(123456.789), "123456.789");
  assert.equal(rustDisplay(1.2345e25), "12345000000000000000000000");
  assert.equal(rustDisplay(5e-324), "0." + "0".repeat(323) + "5");
});

test("rustFixed: Rust {:.N}, exact value, ties to even", () => {
  assert.equal(rustFixed(0.25, 1), "0.2");
  assert.equal(rustFixed(0.35, 1), "0.3");
  assert.equal(rustFixed(2.5, 0), "2");
  assert.equal(rustFixed(3.5, 0), "4");
  assert.equal(rustFixed(1e21, 2), "1000000000000000000000.00");
  assert.equal(rustFixed(-0, 1), "-0.0");
  assert.equal(rustFixed(-0.04, 1), "-0.0");
  assert.equal(rustFixed(0.125, 2), "0.12");
  assert.equal(rustFixed(0.375, 2), "0.38");
  assert.equal(rustFixed(NaN, 2), "NaN");
  assert.equal(rustFixed(-Infinity, 2), "-inf");
  assert.equal(rustFixed(1.005, 2), "1.00");
  assert.equal(rustFixed(0.00005, 4), "0.0001");
});

test("shortest digits: an exact tie between two shortest candidates picks the upper one, as Rust does", () => {
  // JS picks the even digit; Rust's flt2dec the upper one (checked with rustc 1.96).
  for (const [v, d, e] of [
    [1000000000000000.25, "1000000000000000.3", "1.0000000000000003e15"],
    [1000000000000001.25, "1000000000000001.3", "1.0000000000000013e15"],
    [0.00016260147094726562, "0.00016260147094726563", "1.6260147094726563e-4"],
    [15.363479614257812, "15.363479614257813", "1.5363479614257813e1"],
  ] as const) {
    assert.equal(rustDisplay(v), d);
    assert.equal(rustExp(v), e);
  }
});

test("rustExp: Rust {:e} and {:.Ne}", () => {
  assert.equal(rustExp(1e300, 3), "1.000e300");
  assert.equal(rustExp(-2.5e-12, 3), "-2.500e-12");
  assert.equal(rustExp(0, 3), "0.000e0");
  assert.equal(rustExp(9.9996, 3), "1.000e1");
  assert.equal(rustExp(1e302, 2), "1.00e302");
  assert.equal(rustExp(1234.5, 0), "1e3");
  assert.equal(rustExp(1e-7), "1e-7");
  assert.equal(rustExp(1.5), "1.5e0");
  assert.equal(rustExp(-123456), "-1.23456e5");
  assert.equal(rustExp(0.1 + 0.2), "3.0000000000000004e-1");
});

const j = (x: unknown): Json => x as Json;

test("the bar is the pipeline's rule", () => {
  const pipeline = (maxi: boolean, rec: number, m: number, x: number): boolean =>
    maxi ? x > rec && x >= rec * (1 + m) : x < rec && x <= rec * (1 - m);
  for (const maxi of [true, false]) {
    for (const rec of [-2, -0.5, 0, 1e-12, 0.5, 1, 2, 1234.5]) {
      for (const bips of [0, 1, 100, 2500, 10_000, 10_001, 30_000]) {
        const bar = barFor(maxi, rec, bips)!;
        for (let k = -400; k <= 400; k++) {
          const x = rec + k * 0.01 * Math.max(Math.abs(rec), 0.01);
          assert.equal(clears(maxi, x, bar), pipeline(maxi, rec, bips / 10_000, x), `${maxi} ${rec} ${bips} ${x}`);
        }
      }
    }
  }
  const text = (dir: string, rec: number, bips: number): string | null => {
    const bar = barFor(dir === "maximise", rec, bips)!;
    const c = j({ direction: dir, metric: "m", min_improvement_bips: bips, record: { value: rec }, to_beat: bar[0], to_beat_strict: bar[1], attempts: [{ value: 0.5 }] });
    const t = targetText(c);
    return t === null ? null : minus(t);
  };
  assert.equal(text("maximise", -2, 100), "> −2.0000");
  assert.equal(text("maximise", 0, 100), "> 0.0000");
  assert.equal(text("maximise", 2, 100), "≥ 2.0200");
  assert.equal(text("minimise", 2, 100), "≤ 1.9800");
  assert.equal(text("minimise", -2, 100), "< −2.0000");
  assert.equal(text("minimise", 0, 100), "< 0.0000");
  assert.equal(text("maximise", 2, 0), "> 2.0000");
  assert.equal(text("minimise", 2, 0), "< 2.0000");
  assert.equal(text("maximise", 1, 10_001), "≥ 2.0001");
  assert.equal(text("minimise", 2, 10_001), "≤ −0.0002");
  assert.equal(stepFrac(10_000), 1);
  assert.equal(stepFrac(10_001), 1.0001);
  assert.equal(barFor(true, MAX, 100), null);
  assert.equal(barFor(false, NaN, 100), null);
  assert.equal(ratioNeeded(true, 100), "at least 1.0100×");
  assert.equal(ratioNeeded(false, 100), "at most 0.9900×");
  assert.equal(ratioNeeded(true, 0), "more than 1×");
  assert.equal(ratioNeeded(true, 10_001), "at least 2.0001×");
  assert.equal(ratioNeeded(false, 10_001), "at most −0.0001×");
  const step = (rec: number): string => {
    const bar = barFor(true, rec, 100)!;
    return minStep(j({ direction: "maximise", min_improvement_bips: 100, record: { value: rec, status: "promoted" }, to_beat: bar[0], to_beat_strict: bar[1] }));
  };
  assert.equal(step(2), "1% past the record");
  assert.equal(step(-2), "any improvement");
  assert.equal(step(0), "any improvement");
  assert.equal(stepPct(250), "2.5%");
  assert.equal(stepPct(0), null);
});

test("a bar near the largest float is right or absent", () => {
  for (const t of [MAX, -MAX, MAX / 1.0001, -MAX / 1.0001]) {
    for (const maximise of [true, false]) {
      const c = j({ direction: maximise ? "maximise" : "minimise", metric: "m", to_beat: t, min_improvement_bips: 100 });
      const s = targetText(c);
      if (s !== null) {
        const p = Number(s.replace(/^[≥≤><] /, "").replaceAll(",", ""));
        assert.ok(maximise ? p >= t : p <= t, `${t} ${s}`);
      }
    }
  }
});

test("a value is never printed across the bar", () => {
  let c = j({ direction: "maximise", metric: "m", min_improvement_bips: 100, record: { value: 1 }, to_beat: 1.01, to_beat_strict: false, attempts: [{ value: 1.009996 }] });
  assert.equal(targetText(c), "≥ 1.0100");
  assert.equal(valueText(c, 1.009996), "1.0100");
  assert.equal(valueByBar(c, 1.009996), "1.009996");
  assert.equal(valueByBar(c, 1.01), "1.0100");
  assert.equal(valueByBar(c, 1.2), "1.2000");
  c = j({ direction: "minimise", metric: "m", min_improvement_bips: 0, record: { value: 5 }, to_beat: 5, to_beat_strict: true, attempts: [{ value: 4.99996 }] });
  assert.equal(valueByBar(c, 4.99996), "4.99996");
  assert.equal(valueByBar(c, 5), "5.0000");
  assert.equal(valueByBar(c, null), "–");
  c = j({ direction: "maximise", metric: "m", min_improvement_bips: 0, record: { value: 0.0009 }, to_beat: 0.001, to_beat_strict: false, attempts: [{ value: 0.001 }] });
  const v = ulpBelow(0.001);
  const s = valueByBar(c, v);
  assert.equal(Number(s), v, s);
  assert.equal(s, "9.999999999999998e-4"); // Rust `{:e}` of the float below 0.001
});

const ch = (dir: string, metric: string, t: number): Json =>
  j({ direction: dir, metric, to_beat: t, min_improvement_bips: 100, baseline: { value: 1 } });

test("a bar never rounds toward the record", () => {
  const vals: number[] = [];
  for (const base of [0.001, 1, 999.99995, 1000, 1e6, 1e15, 1e-9, 4950.99, 1234.4]) {
    for (const f of [1 - 1e-7, 1 - 1e-12, 1, 1 + 1e-12, 1 + 1e-7, 1.00005]) vals.push(base * f, -base * f);
  }
  vals.push(0, 1e300, 1e-300, 1.01, 1.3418 * 1.01, 999.99996, 0.00015);
  for (const t of vals) {
    for (const dir of ["maximise", "minimise"]) {
      for (const metric of ["fee_ratio", "speedup"]) {
        const text = targetText(ch(dir, metric, t))!;
        const p = Number(text.replace(/^[≥≤><] /, "").replace(/×$/, "").replaceAll(",", ""));
        assert.ok(dir === "maximise" ? p >= t : p <= t, `${dir} ${metric} ${t}: ${text}`);
        assert.ok([...text].length <= 32, text);
        if (t !== 0) assert.ok(p !== 0, `${dir} ${t}: ${text}`);
      }
    }
  }
});

test("bars above a thousand round away from the record", () => {
  assert.equal(targetText(ch("minimise", "cycles", 4950.99)), "≤ 4950");
  assert.equal(targetText(ch("maximise", "cycles", 1234.4)), "≥ 1235");
  assert.equal(targetText(ch("maximise", "x", 1.3418 * 1.01)), "≥ 1.3553");
  assert.equal(targetText(ch("minimise", "x", 0.12344)), "≤ 0.1234");
  assert.equal(targetText(j({ direction: "minimise", to_beat: 40 })), "< 40");
});

test("values print as the rules say", () => {
  const four = j({ baseline: { value: 1.5 } });
  const whole = j({ baseline: { value: 2 } });
  const speed = j({ direction: "maximise", metric: "speedup" });
  assert.equal(decimals(four), 4);
  assert.equal(decimals(whole), 0);
  assert.equal(decimals(speed), 3);
  const t = (c: Json, v: number): string => valueText(c, v);
  assert.equal(t(four, 1.3418), "1.3418");
  assert.equal(t(speed, 1.6068960924312412), "1.607×");
  assert.equal(t(whole, 41), "41");
  assert.equal(t(four, -0), "0.0000");
  assert.equal(t(whole, -0), "0");
  assert.equal(t(whole, -1234.5), "-1235");
  assert.equal(t(whole, 1234.5), "1235");
  assert.equal(t(whole, 12345.4), "12,345");
  assert.equal(t(four, 0.00005), "0.00005");
  assert.equal(t(four, -1.00005), "-1.0001");
  assert.equal(t(whole, 1.5), "1.5");
  assert.equal(t(whole, 2.36363636), "2.3636");
  assert.equal(t(whole, 1234.56), "1235");
  assert.equal(t(whole, 3_383_000_000), "3,383,000,000");
  assert.equal(t(whole, 1e300), "1.000e300");
  assert.equal(t(whole, 1e-300), "1.000e-300");
  assert.equal(t(four, -2.5e-12), "-2.500e-12");
  assert.equal(t(whole, 1e15), "1.000e15");
  assert.equal(t(whole, 999_999_999_999_999), "999,999,999,999,999");
  for (const v of [NaN, Infinity, -Infinity]) {
    assert.equal(valueText(four, v), "–");
    assert.equal(targetText(ch("maximise", "x", v)), null);
  }
  assert.equal(valueText(four, null), "–");
  assert.equal(targetText(j({ direction: "maximise" })), null);
  assert.equal(targetText(j({ to_beat: "1.5" })), null);
});

test("outcomes read the same everywhere", () => {
  assert.deepEqual(outcome("baseline", "baseline"), ["◆", "Baseline", "base"]);
  assert.deepEqual(outcome("promotion", "promoted"), ["▲", "Record", "good"]);
  assert.deepEqual(outcome("pr", "valid_claim_better"), ["◌", "Claims a record", "wait"]);
  for (const stage of ["pr", "promotion"]) {
    assert.deepEqual(outcome(stage, "valid_not_promoted"), ["●", "Valid, not a record", "plain"]);
    assert.deepEqual(outcome(stage, "infra_failed"), ["!", "Run failed", "warn"]);
  }
  assert.deepEqual(outcome("pr", "rejected"), ["✕", "Failed checks", "bad"]);
  assert.deepEqual(outcome("promotion", "rejected"), ["✕", "Rejected on main", "bad"]);
  assert.deepEqual(outcome("", ""), ["?", "Unrecognised", "plain"]);
  assert.deepEqual(outcome("pr", "<b>x</b>"), ["?", "Unrecognised", "plain"]);
});

test("number formatting matches the old page", () => {
  const speed = j({ direction: "maximise", metric: "speedup", to_beat: 1.6229650533555537, min_improvement_bips: 100, record: { value: 1.6068960924312412 } });
  assert.equal(decimals(speed), 3);
  assert.equal(valueText(speed, 1.6068960924312412), "1.607×");
  assert.equal(targetText(speed), "≥ 1.623×");
  const mini = j({ direction: "minimise", metric: "length", to_beat: 40, min_improvement_bips: 0, baseline: { value: 41 } });
  assert.equal(targetText(mini), "< 40");
  assert.equal(gainText(mini, 40, 41), "+2.44%");
  assert.equal(valueText(mini, null), "–");
});

test("changes and measures print as the rules say", () => {
  const maxi = j({ direction: "maximise" });
  assert.equal(gainText(maxi, 1.3418, 1), "+34.18%");
  assert.equal(gainText(maxi, 0.98, 1), "−2.00%");
  assert.equal(gainText(maxi, 1, 1), "±0.00%");
  assert.equal(gainText(maxi, 1.00001, 1), "±0.00%");
  assert.equal(gainText(maxi, -1, -2), "+50.00%");
  assert.equal(gainText(maxi, 1, 0), "–");
  assert.equal(gainText(maxi, NaN, 1), "–");
  assert.equal(gainText(maxi, MAX, -MAX), "–");
  assert.equal(gainText(maxi, 1e300, 1), "+1.00e302%");
  assert.equal(changeText(1672, 1852, false), "+9.72%");
  assert.equal(changeText(1672, 1852, true), "−9.72%");
  const cases: [number, string][] = [
    [1852, "1852"], [1.3418, "1.3418"], [1.20005, "1.2001"], [0.5, "0.5"], [0.000123456, "0.00012346"],
    [9_999.5, "9999.5"], [12_345.25, "12,345.25"], [999_999, "999,999"], [3_383_000_000, "3,383,000,000"],
    [-2_500_000.4, "\u22122,500,000"], [-12_345.5, "\u221212,345.5"], [-0.25, "\u22120.25"], [0, "0"], [-0, "0"],
    [1e15, "1.000e15"], [1e-12, "1.000e\u221212"], [NaN, "–"], [Infinity, "–"],
  ];
  for (const [v, t] of cases) assert.equal(measureText(v), t, String(v));
  assert.equal(measureHtml(3_383_000_000).__html, "3,383,000,000");
  assert.equal(bytesText(262_144), "262,144 bytes (256 KiB)");
  assert.equal(bytesText(1 << 20), "1,048,576 bytes (1 MiB)");
  assert.equal(bytesText(64), "64 bytes");
  assert.equal(bytesText(1000), "1000 bytes");
  assert.equal(measureHtml(1852).__html, "1852");
  assert.equal(measureHtml(NaN).__html, "–");
});

test("epochs and dates", () => {
  assert.equal(epoch("1970-01-02T00:00:00Z"), 86_400);
  assert.equal(epoch("2026-12-04T14:00:00+01:00"), epoch("2026-12-04T13:00:00Z"));
  assert.equal(epoch("garbage"), null);
  assert.equal(epoch("0000-01-01T00:00:00+01:00"), null);
  assert.deepEqual(ymd(epoch("2026-12-05T00:00:00Z")!), [2026, 12, 5]);
  assert.deepEqual(ymd(-1), [1969, 12, 31]);
});

test("times print in UTC or as given", () => {
  assert.equal(utc("2026-12-04T13:00:00Z"), "2026-12-04 13:00 UTC");
  assert.equal(utcIso("2026-12-04T13:00:00Z"), "2026-12-04T13:00:00Z");
  assert.equal(utc("2026-12-04T13:00:59.999Z"), "2026-12-04 13:00 UTC");
  assert.equal(utc("2026-12-04T13:30:00+02:00"), "2026-12-04 11:30 UTC");
  assert.equal(utc("2026-12-31T23:30:00-01:00"), "2027-01-01 00:30 UTC");
  assert.equal(utc("2024-03-01T00:10:00+00:30"), "2024-02-29 23:40 UTC");
  assert.equal(utc("1970-01-01T00:00:00Z"), "1970-01-01 00:00 UTC");
  assert.equal(utc("2000-02-29T12:00:00Z"), "2000-02-29 12:00 UTC");
  for (const s of [
    "", "t0", "2026-12-04", "2026-12-04 13:00:00Z", "2026-12-04T13:00:00", "2026-12-04T13:00:00z", "2026-12-04T13:00:00ZZ",
    "2026-12-04T13:00:00Z ", "2026-13-04T13:00:00Z", "2026-02-29T13:00:00Z", "1900-02-29T13:00:00Z", "2026-12-00T13:00:00Z",
    "2026-12-04T24:00:00Z", "2026-12-04T13:60:00Z", "2026-12-04T13:00:60Z", "2026-12-04T13:00:00.Z",
    "2026-12-04T13:00:00.1234567890Z", "2026-12-04T13:00:00+2:00", "2026-12-04T13:00:00+24:00", "2026-12-04T13:00:00+02:00Z",
    "+026-12-04T13:00:00Z", "２０２６-12-04T13:00:00Z", "2026-12-04T13:00:00\u202EZ", "2026-12-04T13:00:0é",
    "0000-01-01T00:30:00+01:00", "9999-12-31T23:30:00-01:00", "<script>alert(1)</script>",
  ]) {
    assert.equal(utc(s), s, JSON.stringify(s));
    assert.equal(utcIso(s), null, JSON.stringify(s));
  }
  assert.equal(utc("0000-01-01T00:00:00Z"), "0000-01-01 00:00 UTC");
  assert.equal(utc("9999-12-31T23:59:59Z"), "9999-12-31 23:59 UTC");
  const s = "2026-12-04T13:00:00.5+02:00—é🦀";
  for (let i = 0; i <= s.length; i++) {
    utc(s.slice(0, i));
    utc(s.slice(i));
  }
});

test("records: baseline, holder, paired note, challengeBar", () => {
  assert.equal(recordIsBaseline(j({ record: { status: "baseline" } })), true);
  assert.equal(recordIsBaseline(j({ baseline: { value: 1 } })), true);
  assert.equal(recordIsBaseline(j({ record: { value: 1 }, baseline: { value: 1 } })), false);
  const c = j({ record: { at: "t1", status: "promoted" }, attempts: [
    { stage: "promotion", status: "promoted", at: "t1" }, { stage: "promotion", status: "promoted", at: "t0" } ] });
  assert.equal(holdsRecord(c, 0), true);
  assert.equal(holdsRecord(c, 1), false);
  assert.equal(holdsRecord(c, 2), false);
  const p = j({ direction: "maximise", to_beat: 1.01, to_beat_strict: false, min_improvement_bips: 100,
    attempts: [{ stage: "promotion", status: "promoted", runs: [{ paired_ratio: 1.02 }, { paired_ratio: 1.03 }] }] });
  assert.equal(pairedBarNote(p), "At the pull request a claim must reach this; on main both runs must measure at least 1.0100× the record on the same samples.");
  assert.equal(pairedBarNote(j({ ...(p as object), state: "closed" })), null);
  assert.deepEqual(challengeBar(j({ to_beat: 2, min_improvement_bips: 0 })), [2, true]);
  assert.deepEqual(challengeBar(j({ to_beat: 2, min_improvement_bips: 100 })), [2, false]);
});
