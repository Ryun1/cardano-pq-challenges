// cb 0.6.3 pages/brief.rs: the agent briefs, `agent.md` (the site) and `<slug>/agent.md` (one
// challenge), plain Markdown a participant's coding agent reads and acts on. What may appear in one is
// narrow: maintainer files, and from results only numbers, a login that passes `login` and an id that
// passes `submissionId`; anything else is `(see the page)`.
import type { SiteConfig } from "./config.ts";
import { submissionId } from "./data.ts";
import { arr, asF64, asU64, get, strOf, type Json } from "./json.ts";
import { bytesText, minus, pairedBarNote, targetText, valueText } from "./num.ts";
import * as prompt from "./prompt.ts";
import { pageSlugs } from "./slugs.ts";
import type { Page } from "./site.ts";
import { splitWhitespace } from "./text.ts";

/** pages.rs `MAX_PROMPT`: the prompt in the data is cut at this many characters. */
export const MAX_PROMPT = 8000;
/** What a brief says in place of a login or id it will not print. */
const SEE_PAGE = "(see the page)";

/** A GitHub login: `^[A-Za-z0-9-]{1,39}$`. Returns it, or null for anything else. */
export function login(v: Json): string | null {
  if (typeof v !== "string") return null;
  return /^[A-Za-z0-9-]{1,39}$/.test(v) ? v : null;
}

/** Maintainer text on one line: runs of whitespace (newlines included) become one space. */
export function oneLine(s: string): string {
  return splitWhitespace(s).join(" ");
}

const BUILDS_ON = "`baseline` or a landed submission's id; attribution only";

/** The limits a submission must stay within, as `[term, value]`; code is in backticks. The agent
 * brief prints them as list items, the page as a `<dl>`. */
export function limitRows(c: Json): [string, string][] {
  const out: [string, string][] = [];
  const editable = arr(get(c, "editable"))
    .filter((e): e is string => typeof e === "string")
    .map((p) => `\`${oneLine(p)}\``);
  if (editable.length > 0) out.push(["Editable", editable.join(", ")]);
  const patch = get(c, "submission_mode") === "patch";
  const maxPatch = asU64(get(c, "max_patch_bytes"));
  if (maxPatch !== null && patch) {
    out.push(["Patch file", `one file, \`challenges/${strOf(get(c, "slug"))}/submissions/<id>.patch\`, at most ${bytesText(maxPatch)}`]);
  }
  const maxBytes = asU64(get(c, "max_bytes"));
  if (maxBytes !== null) out.push([patch ? "Patched tree" : "Tree", `at most ${bytesText(maxBytes)}`]);
  if (patch) {
    out.push(
      ["Ids", "your GitHub login, a hyphen and a short name (`alice-unrolled`): lower-case letters, digits and hyphens, 3 to 63 characters"],
      ["Applies to", "the frozen baseline, never to another submission"],
      ["Builds-on", BUILDS_ON],
    );
  }
  return out;
}

/** The challenge's title, or its slug. */
function title(c: Json): string {
  const t = oneLine(strOf(get(c, "title")));
  return t === "" ? oneLine(strOf(get(c, "slug"))) : t;
}

/** `context.toml`'s one line, else the README summary. */
function lead(c: Json): string {
  const l = oneLine(strOf(get(c, "context", "one_line")));
  return l === "" ? oneLine(strOf(get(c, "summary"))) : l;
}

/** Patch mode: how to build on a landed submission, said under the commands. */
export function buildsOnNote(slug: string): string {
  return `To build on a landed submission, run \`cb work ${slug} --from <id> --force\` after setting up, where \`<id>\` names a patch landed in \`challenges/${slug}/submissions/\`. It replaces \`work/${slug}/\` with that submission's files (edits there are lost), and \`cb submit\` then declares it.`;
}

/** `Record: <value> by <login> (patch id `<id>`)`, with `(see the page)` for a login or id that does
 * not pass its check. */
function recordLine(c: Json): string | null {
  const v = asF64(get(c, "record", "value"));
  if (v === null) return null;
  const by = login(get(c, "record", "by")) ?? SEE_PAGE;
  const sid = submissionId(get(c, "record", "submission"));
  const id = sid !== null ? ` (patch id \`${sid}\`)` : get(c, "submission_mode") === "patch" ? ` ${SEE_PAGE}` : "";
  return `Record: ${minus(valueText(c, v))} by ${by}${id}`;
}

/** The lines that say where the challenge stands: record, bar, or why there is none. */
function standingLines(c: Json): string[] {
  if (get(c, "type") === "research") return ["A research challenge: submissions are judged on several axes. The page shows them."];
  const out: string[] = [];
  const closed = get(c, "state") === "closed";
  const r = recordLine(c);
  if (r !== null) {
    out.push(closed ? `Final ${r.replace("Record", "record")}` : r);
  } else {
    const base = asF64(get(c, "baseline", "value"));
    out.push(base !== null ? `Record: none yet (baseline ${minus(valueText(c, base))})` : "Record: none yet. The bar is set by the first run on main.");
  }
  if (closed) {
    out.push("This challenge is closed to new submissions.");
  } else {
    const t = targetText(c);
    if (t !== null) {
      const better = get(c, "direction") === "maximise" ? "higher" : "lower";
      out.push(`To set a record: ${oneLine(strOf(get(c, "metric")))} ${minus(t)} (${better} is better)`);
      const note = pairedBarNote(c);
      if (note !== null) out.push(note);
    }
  }
  return out;
}

/** `<slug>/agent.md`: the brief for one challenge. */
export function challengeBrief(c: Json, cfg: SiteConfig, baseUrl: string): string {
  const base = baseUrl.replace(/\/+$/, "");
  const slug = strOf(get(c, "slug"));
  const closed = get(c, "state") === "closed";
  let b = `# ${title(c)}\n\n`;
  const l = lead(c);
  if (l !== "") b += `${l}\n\n`;
  for (const s of standingLines(c)) b += `${s}\n`;
  b += "\n## Enter\n\n";
  const commands = prompt.byHand(c, cfg);
  if (!closed && !cfg.publicRepo && commands === null) b += `${prompt.PRIVATE_REPO}\n\n`;
  const steps = arr(get(c, "submit_steps"))
    .filter((s): s is string => typeof s === "string")
    .map(oneLine);
  if (closed) {
    b += "This challenge is closed to new submissions.\n";
  } else if (commands !== null) {
    b += `${prompt.whereToRun(cfg, "brief")}\n\n\`\`\`sh\n`;
    for (const x of commands) b += `${x}\n`;
    b += "```\n\n";
    b += `Read \`AGENT.md\` at the root of the repository and \`challenges/${slug}/PROMPT.md\` (under Prompt below); their rules are required. Edit only in \`work/${slug}/\`. Judge every attempt with \`cb score ${slug}\` and tell the participant the result; it writes \`score.json\`. Run \`cb submit ${slug} --summary "what you changed"\` only when the participant says so: it scores the work again, commits the patch and opens the pull request. Give it \`--model "…"\` and \`--harness "…"\` only with true values (the model you are and the tool you run in): they are published as written, so use the names their makers use in public, with the version for a model (\`--model "Claude Opus 5.5"\`, \`--harness "Claude Code"\`), not API ids such as \`claude-opus-5-5\`. ${prompt.nextAttempt(slug)}\n\n${buildsOnNote(slug)}\n`;
  } else if (steps.length > 0) {
    steps.forEach((s, i) => {
      b += `${i + 1}. ${s}\n`;
    });
  } else {
    b += "See the challenge page.\n";
  }
  const lim = limitRows(c).map(([t, v]) => `${t}: ${v}`);
  if (lim.length > 0) {
    b += "\n## Limits\n\n";
    for (const x of lim) b += `- ${x}\n`;
  }
  b += `\n## Links\n\n- Page: ${base}/${slug}/index.html\n`;
  if (typeof get(c, "feed") === "string") b += `- Feed: ${base}/feeds/${slug}.json\n`;
  b += `- Every challenge: ${base}/agent.md\n`;
  b += "\n## Prompt\n\n";
  const p = get(c, "prompt");
  if (closed) {
    b += "None: this challenge is closed to new submissions.\n";
  } else if (typeof p === "string") {
    b += p;
    b += "\n";
    if ([...p].length > MAX_PROMPT) {
      b += `\n(PROMPT.md is cut here at ${MAX_PROMPT} characters; the whole file is in the repository.)\n`;
    }
  } else {
    b += "This challenge has no prompt: follow Enter above and the challenge page.\n";
  }
  return b;
}

/** `agent.md`: the site, and a line per challenge with a brief. */
export function siteBrief(data: Json, cfg: SiteConfig, baseUrl: string): string {
  const base = baseUrl.replace(/\/+$/, "");
  let b = `# ${oneLine(cfg.title)}\n\n`;
  const intro = oneLine(cfg.intro);
  if (intro !== "") b += `${intro}\n\n`;
  b += "This file is for coding agents. Pick a challenge, then read its brief and follow it.\n";
  const withBrief = arr(get(data, "challenges")).filter((c) => typeof get(c, "agent") === "string");
  const section = (heading: string, open: boolean, none: string): void => {
    b += `\n## ${heading}\n\n`;
    let any = false;
    for (const c of withBrief.filter((c) => (get(c, "state") !== "closed") === open)) {
      const slug = strOf(get(c, "slug"));
      b += `- ${title(c)} (\`${slug}\`)`;
      const l = lead(c);
      if (l !== "") b += `: ${l}`;
      b += `\n  Brief: ${base}/${slug}/agent.md\n  Page: ${base}/${slug}/index.html\n`;
      if (open && prompt.isPatch(c)) {
        b += `  Loop: \`cb score ${slug}\` judges an attempt; \`cb submit ${slug} --summary "what you changed"\` sends it, only when the participant says.\n`;
      }
      any = true;
    }
    if (!any) b += `${none}\n`;
  };
  section("Open challenges", true, "None open right now.");
  section("Closed challenges", false, "None closed yet.");
  b += `\n## Links\n\n- Site: ${base}/index.html\n- Data: ${base}/challenges.json\n`;
  return b;
}

/** `agent.md`, and `<slug>/agent.md` for each listed challenge with a page and a brief. */
export function briefPages(data: Json, cfg: SiteConfig, base: string): Page[] {
  const out: Page[] = [];
  const slugs = pageSlugs(data);
  for (const c of arr(get(data, "challenges"))) {
    const slug = strOf(get(c, "slug"));
    if (!slugs.includes(slug) || get(c, "agent") !== `${slug}/agent.md`) continue;
    out.push({ path: `${slug}/agent.md`, body: challengeBrief(c, cfg, base) });
  }
  out.push({ path: "agent.md", body: siteBrief(data, cfg, base) });
  return out;
}
