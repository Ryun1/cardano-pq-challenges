// Each module loads first in a fresh process: an import cycle that needs a particular load order fails here.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync } from "node:fs";

const src = new URL("../src/", import.meta.url);
for (const f of readdirSync(src).filter((n) => n.endsWith(".ts"))) {
  test(`${f} loads on its own`, () => {
    const r = spawnSync(process.execPath, ["--input-type=module", "-e", `await import(${JSON.stringify(new URL(f, src).href)})`], { encoding: "utf8" });
    assert.equal(r.status, 0, r.stderr);
  });
}
