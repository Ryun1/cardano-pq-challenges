import { test } from "node:test";
import assert from "node:assert/strict";
import { parseSiteToml, type SiteConfig } from "../src/config.ts";
import { BRANCH_LINE, PRIVATE_REPO, branchNote, byHand, generated, nextAttempt, whereToRun } from "../src/prompt.ts";
import type { Json } from "../src/json.ts";

const SITE = `[site]
title = "Cardano post-quantum challenges"
intro = "Make post-quantum signature checks cheap enough to use on Cardano mainnet today. Anyone can enter from a fork; every attempt is scored in public."
repo = "Ryun1/cardano-pq-challenges"
accent = "#5b3fd1"
accent_dark = "#b4a6ff"
setup = ["scripts/get-cb.sh", "export PATH=\\"$PWD/bin:$PATH\\""]
`;
const cfg = (): SiteConfig => parseSiteToml(SITE);
const lms = (): Json => ({
  slug: "aiken-lms", submission_mode: "patch", state: "open",
  display: { title: "LMS signatures in Plutus V3" }, context: { agent_prompt: "" },
});

test("the generated prompt matches the template", () => {
  const c = cfg();
  c.join = "scripts/join.sh";
  assert.equal(
    generated(lms(), c),
    `Join the aiken-lms challenge on Cardano post-quantum challenges: LMS signatures in Plutus V3.

In a new folder, run:
  gh repo fork Ryun1/cardano-pq-challenges --clone
  cd cardano-pq-challenges
  scripts/join.sh aiken-lms
  source .cb/env

Read AGENT.md and challenges/aiken-lms/PROMPT.md; their rules are required.
Judge every attempt with \`cb score aiken-lms\` and tell me the result.
Open a pull request (\`cb submit\`) only when I say.`,
  );
  assert.deepEqual(byHand(lms(), c), ["scripts/join.sh aiken-lms", "source .cb/env", "cb score aiken-lms", 'cb submit aiken-lms --summary "what you changed"']);
  for (const [t, want] of [
    ["Sorting networks for 8 inputs.", "sorting networks for 8 inputs"],
    ["OpenVM guest cycles", "OpenVM guest cycles"],
    ["A", "a"],
    ["Can you beat it?!", "can you beat it"],
  ] as const) {
    const p = generated({ slug: "s", submission_mode: "patch", display: { title: t } }, c)!;
    assert.ok(p.startsWith(`Join the s challenge on Cardano post-quantum challenges: ${want}.\n`), p);
  }
});

test("without a join script: setup and cb work", () => {
  const c = cfg();
  const p = generated(lms(), c)!;
  assert.ok(p.includes('  cd cardano-pq-challenges\n  scripts/get-cb.sh\n  export PATH="$PWD/bin:$PATH"\n  cb work aiken-lms\n\nRead AGENT.md'), p);
  assert.ok(!p.includes("join.sh") && !p.includes(".cb/env"));
  assert.deepEqual(byHand(lms(), c), [
    "scripts/get-cb.sh", 'export PATH="$PWD/bin:$PATH"', BRANCH_LINE, "cb work aiken-lms", "cb score aiken-lms",
    'cb submit aiken-lms --summary "what you changed"',
  ]);
});

test("a private repository is never named", () => {
  for (const join of [null, "scripts/join.sh"]) {
    const c = cfg();
    c.publicRepo = false;
    c.join = join;
    const p = generated(lms(), c)!;
    assert.ok(p.includes(`\n\n${PRIVATE_REPO}\nIn your clone of it, run:\n  `), p);
    assert.ok(!p.includes("Ryun1") && !p.includes("gh repo fork") && !p.includes("cd "));
    assert.ok(!byHand(lms(), c)!.some((l) => l.includes("Ryun1")));
  }
});

test("where to run names the repository only when public and valid", () => {
  const c = cfg();
  for (const who of ["page", "brief"] as const) {
    const w = whereToRun(c, who);
    assert.ok(w.endsWith("In a clone of your fork (`gh repo fork Ryun1/cardano-pq-challenges --clone`, then `cd cardano-pq-challenges`), run:"), w);
    assert.ok(w.startsWith("Change `yourlogin-short-name` to "), w);
  }
  assert.ok(whereToRun(c, "page").includes("your GitHub login"));
  assert.ok(whereToRun(c, "brief").includes("the participant's GitHub login"));
  c.join = "scripts/join.sh";
  assert.equal(branchNote(c, "page"), null);
  assert.ok(whereToRun(c, "page").startsWith("In a clone of your fork"));
  c.repo = "not a repo/x y";
  for (const t of [whereToRun(c, "page"), whereToRun(c, "brief"), generated(lms(), c)!]) {
    assert.ok(!t.includes("not a repo") && !t.includes("gh repo fork"), t);
    assert.ok(t.includes("In your clone of the repository, run:"), t);
  }
  c.repo = "Ryun1/cardano-pq-challenges";
  c.publicRepo = false;
  assert.equal(whereToRun(c, "page"), `${PRIVATE_REPO} In your clone of it, run:`);
  assert.ok(nextAttempt("s").includes('`cb submit s --id <login>-<new-name> --summary "…"`'));
});

test("the agent_prompt override wins", () => {
  const c = lms() as { context: { agent_prompt: string } };
  c.context.agent_prompt = "Join the challenge.\nRead PROMPT.md.";
  assert.equal(generated(c as unknown as Json, cfg()), "Join the challenge.\nRead PROMPT.md.");
  assert.equal(byHand(c as unknown as Json, cfg())!.length, 6);
});

test("in place and research have no generated prompt", () => {
  for (const patch of [{ submission_mode: "inplace" }, { type: "research", submission_mode: null }, { type: "research" }]) {
    const c = { ...(lms() as object), context: { agent_prompt: "Go." }, ...patch } as Json;
    assert.equal(generated(c, cfg()), null);
    assert.equal(byHand(c, cfg()), null);
  }
});

// Not ported: by_hand_commands_are_true_of_this_cb (parses each `cb` line against the real clap
// CLI, via shell_words) and by_hand_parses_in_bash_and_zsh (`bash -n`/`zsh -n`). Only the
// `#`/`<`/`>` check survives here.
test("by-hand lines are safe to paste into bash and zsh", () => {
  for (const join of [null, "scripts/join.sh"]) {
    const c = cfg();
    c.join = join;
    for (const l of byHand(lms(), c)!) assert.ok(!/[#<>]/.test(l), l);
  }
});
