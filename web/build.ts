// The entry the Site workflow runs: `node web/build.ts --data DIR --site-toml PATH --base-url URL`.
// It rewrites the pages it owns in DIR, which `cb feed` just wrote. On failure it prints
// `web: <message>` and exits 1; a failure before rendering writes nothing. A page that left out
// an attribute (its value failed its rule) still builds, with a `web: warning:` line on stderr.
// On success it prints `web: wrote N files to DIR`.
import { parseArgs } from "node:util";
import { loadSiteConfig } from "./src/config.ts";
import { baseUrl } from "./src/config-rules.ts";
import { build } from "./src/site.ts";

try {
  const { values } = parseArgs({
    options: { data: { type: "string" }, "site-toml": { type: "string" }, "base-url": { type: "string" } },
    strict: true,
  });
  for (const k of ["data", "site-toml", "base-url"] as const) {
    if (values[k] === undefined) throw new Error(`missing --${k}`);
  }
  const base = baseUrl(values["base-url"]!);
  if (!base.ok) throw new Error(base.error);
  const n = build(values.data!, loadSiteConfig(values["site-toml"]!), base.value);
  console.log(`web: wrote ${n} files to ${values.data!}`);
} catch (e) {
  console.error(`web: ${(e as Error).message}`);
  process.exit(1);
}
