import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

// sha256 of cb-v0.6.3:crates/cb/assets/site/<name>. Deleted at the switch, when assets may change.
const SUMS: Record<string, string> = {
  "aero-wall.svg": "1db7caee2020511e5a99f0e32a14136087605552faea621d1f5da65f74965890",
  "aero.css": "17fc7d76dd9457f3d64a7e9bf0d7bbc0c548e356877d5040826df70cbe5c6497",
  "enhance.js": "780fdbc4b3b7c6dd161bf0f30b89350993e93d24770f422da957831235954f74",
  "instrument-sans.woff2": "f0dfc68b69e870b1401d37873da52a937916ce5a2cfd6ea21dc4ab58e2be993a",
  "lib.js": "f3a32bee5eb1c8711b61ca7632196e1d7d6718a54296494aca39d8dd06fe6c70",
  "research.js": "af8233afe9f506a3a8f48e18f72886b28f97fe1707efb951da091c3cf87b18b1",
  "style.css": "8e3e2740d4c0781399c88d9aa92fa3c75f83726d154e0e936dad3dbd451cab34",
};

test("assets match cb 0.6.3", () => {
  for (const [name, sum] of Object.entries(SUMS)) {
    const got = createHash("sha256").update(readFileSync(new URL(`../assets/${name}`, import.meta.url))).digest("hex");
    assert.equal(got, sum, name);
  }
});
