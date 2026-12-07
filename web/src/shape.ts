// The guard against silent drift. cb has changed page data in every release without bumping
// `site_schema_version`, and the renderer reads leniently (a missing or retyped key is a
// default, never an error), so a renamed key would quietly drop content. `checkShape` runs in
// the build, before rendering, and lists every place `challenges.json` is not the shape the
// renderer was written against.
//
// `SHAPE` lists every key the `web/src` modules read (see the audit in `shape.test.ts`'s
// header), plus the keys of `board[]` and `patches[]`, which cb writes for the page's data feed
// and no module reads. Types are those cb 0.6.3 writes (pages.rs `challenge`, pages/data.rs
// `display`, `cost`, `budget`, `patches`, `public_runs`, `upcoming`): `null` is allowed only where
// the Rust writes an `Option` or a `Value` that can be null. Unknown keys are allowed.
import type { Json } from "./json.ts";

type Kind = "string" | "number" | "integer" | "boolean" | "array" | "object";

export type Shape = {
  kind: Kind;
  /** `null` is a legal value (cb writes an `Option`). */
  nullable?: true;
  /** The key may be absent (cb writes it only sometimes); when there it must still match. */
  optional?: true;
  /** For an object: its keys. */
  keys?: { [k: string]: Shape };
  /** For an array: each element. */
  items?: Shape;
};

const str: Shape = { kind: "string" };
const num: Shape = { kind: "number" };
const int: Shape = { kind: "integer" };
const bool: Shape = { kind: "boolean" };
const obj = (keys: { [k: string]: Shape }): Shape => ({ kind: "object", keys });
const list = (items: Shape): Shape => ({ kind: "array", items });
const orNull = (s: Shape): Shape => ({ ...s, nullable: true });
const opt = (s: Shape): Shape => ({ ...s, optional: true });

/** The fields cb copies from a results.jsonl entry only when it has them (pages.rs
 * `submission_fields`), on `attempts[]` and `board[]`. */
const submissionFields = {
  submission: opt(str),
  builds_on: opt(str),
  harness: opt(str),
  summary: opt(str),
  pr: opt(int),
};

export const SHAPE: Shape = obj({
  site_schema_version: int,
  generated_at: str,
  upcoming: list(obj({ slug: str, title: str, one_line: str, when: str, link: orNull(str) })),
  challenges: list(
    obj({
      slug: str,
      title: orNull(str),
      summary: orNull(str),
      state: str,
      family: str,
      // Only a research challenge's entry has it; the build refuses those, so it is only ever absent.
      type: opt(str),
      direction: str,
      metric: str,
      min_improvement_bips: int,
      submission_mode: str,
      editable: list(str),
      max_bytes: int,
      // Written in patch mode only, and the build refuses every other mode: so always there.
      max_patch_bytes: int,
      rules_file: bool,
      page: orNull(str),
      agent: orNull(str),
      feed: orNull(str),
      prompt: orNull(str),
      submit_steps: list(str),
      // null before the first baseline.
      baseline: orNull(obj({ value: num, at: str })),
      // null until something is promoted; `submission` only when the holder has a submission id.
      record: orNull(obj({ value: orNull(num), by: str, at: str, status: str, submission: opt(str) })),
      to_beat: orNull(num),
      to_beat_strict: orNull(bool),
      judging: obj({ statistic: str, runner: str, salted_inputs: bool }),
      targets: list(obj({ label: str, comparable: str, value: orNull(num) })),
      // null when there is no context.toml.
      context: orNull(
        obj({
          one_line: str,
          agent_prompt: str,
          judge_note: str,
          cautions: list(str),
          metrics: list(obj({ key: str, label: str })),
          checks: list(obj({ group: str, cases: int, catches: str })),
          scoring: orNull(obj({ formula: str, explain: list(str) })),
        }),
      ),
      // `name` and `title` are always set (they fall back to the slug and title); the rest only when context.toml set them.
      display: obj({
        name: str,
        title: str,
        headline: opt(str),
        params: opt(str),
        plain: opt(list(str)),
        diagram: opt(str),
        diagram_title: opt(str),
        diagram_caption: opt(str),
        rules: opt(list(str)),
        links: opt(list(obj({ label: str, url: str, note: str }))),
      }),
      // null without a [cost] in context.toml; `now` is null when the record's score is not above 0.
      cost: orNull(obj({ unit: str, per: str, was: num, now: orNull(num) })),
      budget: list(obj({ key: str, label: str, limit: orNull(num), started: orNull(num), now: orNull(num) })),
      attempts: list(
        obj({
          at: str,
          stage: str,
          status: str,
          by: str,
          model: str,
          commit: str,
          value: orNull(num),
          diff: orNull(str),
          runs: list(obj({ paired_ratio: orNull(num) })),
          ...submissionFields,
        }),
      ),
      // Not read by any module: the page's own data feed.
      board: list(
        obj({
          rank: int,
          solver: str,
          model: str,
          value: orNull(num),
          delta_pct: orNull(num),
          at: str,
          commit: str,
          ...submissionFields,
        }),
      ),
      // Not read by any module either. Written in patch mode only: always there (see max_patch_bytes).
      patches: list(
        obj({
          id: str,
          by: orNull(str),
          model: orNull(str),
          harness: orNull(str),
          summary: orNull(str),
          builds_on: orNull(str),
          pr: orNull(int),
          landed: bool,
          verdict: str,
          value: orNull(num),
          first_at: orNull(str),
          last_at: orNull(str),
          attempts: list(int),
          diff: orNull(str),
          built_on_by: list(str),
        }),
      ),
    }),
  ),
});

/** The JSON type of `v`, as the problems name it: an integral number is an `integer`. */
export function typeOf(v: unknown): string {
  if (v === null) return "null";
  if (Array.isArray(v)) return "array";
  if (typeof v === "number") return Number.isInteger(v) ? "integer" : "number";
  return typeof v;
}

function accepts(kind: Kind, v: unknown): boolean {
  switch (kind) {
    case "number":
      return typeof v === "number";
    case "integer":
      return typeof v === "number" && Number.isInteger(v);
    case "array":
      return Array.isArray(v);
    case "object":
      return typeof v === "object" && v !== null && !Array.isArray(v);
    default:
      return typeof v === kind;
  }
}

function walk(v: unknown, shape: Shape, path: string, out: string[]): void {
  const expected = shape.kind + (shape.nullable ? "|null" : "");
  if (v === null && shape.nullable) return;
  if (!accepts(shape.kind, v)) {
    out.push(`${path}: expected ${expected}, got ${typeOf(v)}`);
    return;
  }
  if (shape.kind === "array" && shape.items !== undefined) {
    (v as unknown[]).forEach((x, i) => walk(x, shape.items!, `${path}[${i}]`, out));
  } else if (shape.kind === "object" && shape.keys !== undefined) {
    const o = v as { [k: string]: unknown };
    for (const [k, sub] of Object.entries(shape.keys)) {
      const p = path === "" ? k : `${path}.${k}`;
      if (!Object.hasOwn(o, k)) {
        if (!sub.optional) out.push(`${p}: expected ${sub.kind}${sub.nullable ? "|null" : ""}, got missing`);
      } else walk(o[k], sub, p, out);
    }
  }
}

/** Every way `data` is not the shape of `SHAPE`, one line each: `<json path>: expected <type>,
 * got <type|missing>`. Empty when it is that shape. */
export function checkShape(data: Json): string[] {
  const out: string[] = [];
  walk(data, SHAPE, "", out);
  return out.map((l) => (l.startsWith(":") ? `(root)${l}` : l));
}
