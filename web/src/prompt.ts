// The generated agent prompt of a patch-mode challenge, and its "By hand" commands (cb 0.6.3
// pages/prompt.rs). Everything here is maintainer text: nothing a submission wrote.
import type { SiteConfig } from "./config.ts";
import { Repo } from "./html.ts";
import { get, strOf, type Json } from "./json.ts";
import { rustTrim, splitWhitespace } from "./text.ts";

/** Said where a public repository would be named, when `site.toml` says it is private (brief.rs). */
export const PRIVATE_REPO = "The repository is private: entry is by invitation, and invited participants get access to it.";

/** Without a join script, the branch `cb submit` sends from (it refuses `main`). */
export const BRANCH_LINE = "git switch -c yourlogin-short-name";

/** The placeholder `BRANCH_LINE` names. */
export const BRANCH_PLACEHOLDER = "yourlogin-short-name";

/** Who a "where to run" sentence speaks to: the participant on the page, or their agent in the brief. */
export type Audience = "page" | "brief";

type Place = { k: "fork"; repo: string; name: string } | { k: "private" } | { k: "unnamed" };

function place(cfg: SiteConfig): Place {
  if (!cfg.publicRepo) return { k: "private" };
  if (cfg.repo !== null && Repo.parse(cfg.repo) !== null) {
    const i = cfg.repo.indexOf("/");
    return { k: "fork", repo: cfg.repo, name: i < 0 ? cfg.repo : cfg.repo.slice(i + 1) };
  }
  return { k: "unnamed" };
}

/** The prompt's lines before the set-up commands, each ending in a newline. */
function promptPlace(cfg: SiteConfig): string {
  const p = place(cfg);
  switch (p.k) {
    case "fork":
      return `In a new folder, run:\n  gh repo fork ${p.repo} --clone\n  cd ${p.name}\n`;
    case "private":
      return `${PRIVATE_REPO}\nIn your clone of it, run:\n`;
    case "unnamed":
      return "In your clone of the repository, run:\n";
  }
}

/** Without a join script, how to change the branch line's placeholder (code in backticks). */
export function branchNote(cfg: SiteConfig, who: Audience): string | null {
  if (cfg.join !== null) return null;
  return who === "page"
    ? `Change \`${BRANCH_PLACEHOLDER}\` to your GitHub login in lower case, a hyphen and a short name for this attempt (\`alice-unrolled\`, say): \`cb submit\` sends from that branch.`
    : `Change \`${BRANCH_PLACEHOLDER}\` to the participant's GitHub login in lower case, a hyphen and a short name for this attempt: \`cb submit\` sends from that branch.`;
}

/** The sentence above the "By hand" commands (code in backticks). */
export function whereToRun(cfg: SiteConfig, who: Audience): string {
  const n = branchNote(cfg, who);
  let s = n === null ? "" : n + " ";
  const p = place(cfg);
  switch (p.k) {
    case "fork":
      s += `In a clone of your fork (\`gh repo fork ${p.repo} --clone\`, then \`cd ${p.name}\`), run:`;
      break;
    case "private":
      s += `${PRIVATE_REPO} In your clone of it, run:`;
      break;
    case "unnamed":
      s += "In your clone of the repository, run:";
      break;
  }
  return s;
}

/** For another attempt later (code in backticks). */
export function nextAttempt(slug: string): string {
  return `For another attempt later, run \`cb submit ${slug} --id <login>-<new-name> --summary "…"\`: a new id starts a new branch from main, and your edits in \`work/${slug}/\` carry over.`;
}

/** Maintainer text on one line. */
const oneLine = (s: string): string => splitWhitespace(s).join(" ");

/** Whether the new entry flow applies: a patch-mode challenge (never a research one). */
export function isPatch(c: Json): boolean {
  return get(c, "submission_mode") === "patch" && get(c, "type") !== "research";
}

function setupLines(slug: string, cfg: SiteConfig): string[] {
  return cfg.join !== null ? [`${cfg.join} ${slug}`, "source .cb/env"] : [...cfg.setup, `cb work ${slug}`];
}

/** The display title with its first letter lower-cased, unless its first word is a name or an acronym. */
function titlePhrase(c: Json): string {
  let t = "";
  for (const v of [get(c, "display", "title"), get(c, "title"), get(c, "slug")]) {
    const s = oneLine(strOf(v));
    if (s !== "") {
      t = s;
      break;
    }
  }
  t = t.replace(/[.?!]+$/, "");
  const first = t.split(" ")[0] ?? "";
  if ([...first].slice(1).some((ch) => /^\p{Uppercase}$/u.test(ch))) return t;
  const cs = [...t];
  return cs.length === 0 ? "" : cs[0]!.toLowerCase() + cs.slice(1).join("");
}

/** The prompt a participant pastes into their coding agent; null for in-place and research challenges. */
export function generated(c: Json, cfg: SiteConfig): string | null {
  if (!isPatch(c)) return null;
  const custom = get(c, "context", "agent_prompt");
  if (typeof custom === "string" && rustTrim(custom) !== "") {
    return custom;
  }
  const slug = strOf(get(c, "slug"));
  let p = `Join the ${slug} challenge on ${oneLine(cfg.title)}: ${titlePhrase(c)}.\n\n`;
  p += promptPlace(cfg);
  for (const l of setupLines(slug, cfg)) p += `  ${l}\n`;
  p += `\nRead AGENT.md and challenges/${slug}/PROMPT.md; their rules are required.\nJudge every attempt with \`cb score ${slug}\` and tell me the result.\nOpen a pull request (\`cb submit\`) only when I say.`;
  return p;
}

/** The "By hand" commands, one per line; null for in-place and research challenges. */
export function byHand(c: Json, cfg: SiteConfig): string[] | null {
  if (!isPatch(c)) return null;
  const slug = strOf(get(c, "slug"));
  const out = setupLines(slug, cfg);
  if (cfg.join === null) out.splice(out.length - 1, 0, BRANCH_LINE);
  out.push(`cb score ${slug}`, `cb submit ${slug} --summary "what you changed"`);
  return out;
}
