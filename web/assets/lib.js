// Pure functions the page scripts share: no DOM, no requests, no storage. Loaded on every
// page before enhance.js as the frozen global CB; under Node (the tests in test/lib.test.js)
// it is the module's export. Every input may come from a pull request or the address bar:
// nothing here throws, and nothing returns a value it has not checked.
(function () {
  "use strict";
  var SLUG = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/;
  // site.toml's repo rule: owner/name, neither "." nor "..".
  var REPO = /^[A-Za-z0-9-]{1,39}\/(?!\.\.?$)[A-Za-z0-9._-]{1,100}$/;

  function decode(s) {
    try { return decodeURIComponent(s); } catch (e) { return null; }
  }
  function pad(n) { return (n < 10 ? "0" : "") + n; }

  // "just now", "<n> min ago", "<n> h ago", "<n> days ago", else the UTC date; "" when
  // either time is not a time. A time in the future (past clock skew) reads as its date.
  function relTime(iso, nowMs) {
    if (typeof iso !== "string" || !/^\d{4}-\d\d-\d\dT/.test(iso)) return "";
    var t = Date.parse(iso);
    if (!isFinite(t) || typeof nowMs !== "number" || !isFinite(nowMs)) return "";
    var s = (nowMs - t) / 1000;
    if (s < 90 && s > -90) return "just now";
    var min = Math.round(s / 60), hours = Math.round(s / 3600), days = Math.round(s / 86400);
    if (s > 0 && s < 90 * 60) return min + " min ago";
    if (s > 0 && s < 36 * 3600) return hours + " h ago";
    if (s > 0 && s < 45 * 86400) return days + " days ago";
    var d = new Date(t);
    return d.getUTCFullYear() + "-" + pad(d.getUTCMonth() + 1) + "-" + pad(d.getUTCDate());
  }

  // The old single-page hub linked "index.html#<slug>": that slug's page, if it is listed.
  function legacyTarget(hash, slugs) {
    if (typeof hash !== "string" || hash.charAt(0) !== "#" || !Array.isArray(slugs)) return null;
    var s = decode(hash.slice(1));
    return s !== null && SLUG.test(s) && slugs.indexOf(s) >= 0 ? s + "/index.html" : null;
  }

  // https://github.com/ and a plain path, else null.
  function safeGithubUrl(u) {
    return typeof u === "string" && /^https:\/\/github\.com\/[A-Za-z0-9._~\/-]*$/.test(u) ? u : null;
  }

  // Pull request `n`'s page in `repo` (the page's checked "owner/name"): state.json carries
  // only the number, never a URL, so nothing there names the repository.
  function prUrl(n, repo) {
    if (typeof n !== "number" || typeof repo !== "string" || !REPO.test(repo)) return null;
    var head = "https://github.com/" + repo + "/pull/";
    return /^[1-9][0-9]{0,9}$/.test(String(n)) ? head + n : null;
  }

  // The open pull requests state.json lists as touching challenge `slug`.
  function prsFor(state, slug) {
    if (!state || typeof state !== "object" || !Array.isArray(state.pulls)) return [];
    return state.pulls.filter(function (p) {
      return !!p && typeof p === "object" && Array.isArray(p.challenges) && p.challenges.indexOf(slug) >= 0;
    });
  }

  // A hub window's whole class after `action` (min, max, close, restore, unmax): "win",
  // "win min" (minimised or closed) or "win max". A class it does not know reads as "win";
  // an action it does not know leaves the class as it was.
  function winNext(cls, action) {
    var c = cls === "win min" || cls === "win max" ? cls : "win";
    if (action === "min" || action === "close") return "win min";
    if (action === "max" && c !== "win max") return "win max";
    if (action === "max") return "win";
    if (action === "restore" || (action === "unmax" && c === "win max")) return "win";
    return c;
  }

  // A drag offset: v whole, in [lo, hi] widened to take in 0 (home), 0 for a non-number.
  function winClamp(v, lo, hi) { return Math.round(Math.max(Math.min(lo, 0), Math.min(v, Math.max(hi, 0)))) || 0; }

  var CB = Object.freeze({
    relTime: relTime,
    legacyTarget: legacyTarget,
    safeGithubUrl: safeGithubUrl,
    prUrl: prUrl,
    prsFor: prsFor,
    winNext: winNext,
    winClamp: winClamp
  });
  if (typeof module === "object" && module && module.exports) module.exports = CB;
  else window.CB = CB;
})();
