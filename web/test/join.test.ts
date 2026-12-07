// Ports of cb 0.6.3 pages/join.rs's tests (on an in-test config; the fixture site is checked
// byte-for-byte by scripts/test/web-parity.sh).
import { test } from "node:test";
import assert from "node:assert/strict";
import { loadSiteConfig } from "../src/config.ts";
import { htmlStr } from "../src/html.ts";
import type { Json } from "../src/json.ts";
import { DESCRIPTION, joinPage, TITLE } from "../src/join.ts";

const base = loadSiteConfig(new URL("../../site.toml", import.meta.url).pathname);
const cfg = {
  ...base,
  join: "scripts/join.sh",
  upcoming: [
    ...base.upcoming,
    { slug: "b-patch", title: "Listed, so not upcoming", oneLine: "", when: "", link: null },
    { slug: "later", title: "A later one", oneLine: "", when: "  ", link: null },
  ],
};
const ch = (slug: string, state: string, mode: string): Json => ({
  slug, state, submission_mode: mode, page: `${slug}/index.html`,
  display: { name: slug.toUpperCase(), title: `Title ${slug}`, headline: `Do ${slug}.` }, context: {},
});
const html = (cs: Json[]): string => htmlStr(joinPage(cs, cfg));

test("titles", () => {
  assert.equal(TITLE, "Bring your agent");
  assert.equal(DESCRIPTION, "Enter a challenge with an AI coding agent: pick a challenge and copy its prompt.");
});

test("lists every open challenge, greys upcoming, prompts only patch mode", () => {
  const research = { ...(ch("r-search", "open", "") as object), type: "research" } as Json;
  const cs = [ch("b-patch", "open", "patch"), ch("a-place", "open", "inplace"), ch("c-closed", "closed", "patch"), ch("d-pend", "pending", "patch"), research];
  const page = html(cs);
  const cards = [...page.matchAll(/<article class="joincard" id="join-([^"]*)"/g)].map((m) => m[1]);
  assert.deepEqual(cards, ["b-patch", "a-place", "d-pend", "r-search"]);
  assert.ok(!page.includes("c-closed"));
  assert.equal(page.split("<article ").length, page.split('<article class="joincard" id="join-').length);
  assert.ok(page.includes('<pre class="code" id="prompt-b-patch" tabindex="0">Join the b-patch challenge on '));
  assert.ok(page.includes("  scripts/join.sh b-patch\n  source .cb/env\n\n"));
  assert.ok(page.includes('<button type="button" class="copy" data-copy="prompt-b-patch" hidden="">Copy prompt</button>'));
  for (const slug of ["a-place", "r-search"]) {
    const from = page.indexOf(`id="join-${slug}"`);
    const card = page.slice(from, page.indexOf("</article>", from));
    assert.ok(!card.includes("<pre"));
    assert.ok(card.includes(`Enter from the challenge page: <a href="../${slug}/index.html">`));
  }
  const from = page.indexOf('<ul class="joinlist">');
  const list = page.slice(from, page.indexOf("</ul>", from));
  assert.ok(list.includes('<li><a href="#join-b-patch"><span class="name">B-PATCH</span><span class="sub">Open now</span></a></li>'));
  assert.ok(list.includes('href="#join-d-pend"') && list.includes("Open, not scored yet"));
  assert.ok(list.includes('<li class="soon"><span class="name">A later one</span><span class="sub">Coming soon</span></li>'));
  assert.ok(!list.includes("Listed, so not upcoming") && !list.includes("c-closed"));
  assert.ok(page.includes('<section id="reads"><h2>What your agent reads</h2><ul class="joinreads">'));
});

test("nothing open, or only in place: no files to read", () => {
  const none = html([]);
  assert.ok(none.includes("No challenge is open right now.") && none.includes('class="soon"'));
  assert.ok(!none.includes("What your agent reads"));
  const inPlace = html([ch("a-place", "open", "inplace")]);
  assert.ok(inPlace.includes('id="join-a-place"') && !inPlace.includes("What your agent reads"));
});
