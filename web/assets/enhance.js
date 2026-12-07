// Enhancements on every page, after lib.js (CB). Each page is complete without this script;
// each feature runs on its own, so one that fails leaves the rest, and its part of the page,
// as the server wrote it. `hidden` controls are shown once they work.
// Logins, statuses, PR titles, the hash and storage are untrusted: the DOM is built through
// el() (TAGS, checked classes), textContent and attr() (ATTRS; hrefs through CB), and a
// hash or stored value is used only if it equals one of the page's own values.
// crates/cb/src/pages/script_check.rs pins these helpers and refuses everything else.
"use strict";
(function () {
  if (typeof CB !== "object" || !CB) return;
  var root = document.body.getAttribute("data-root") || "";
  var ROOT = /^(\.\.\/)*$/.test(root) ? root : "";
  var THEMES = ["system", "light", "dark"];

  // helpers (the same text as research.js's; the scan pins both)
  var ATTRS = Object.freeze({
    "class": 1, href: 1, rel: 1, title: 1, id: 1, "for": 1, value: 1, "aria-label": 1,
    "aria-live": 1, "data-theme": 1
  });
  var TAGS = Object.freeze({
    a: 1, bdi: 1, button: 1, label: 1, li: 1, option: 1, p: 1, select: 1, span: 1, ul: 1
  });
  function has(o, k) { return Object.prototype.hasOwnProperty.call(o, k); }
  // The one way this file sets an attribute: a name from ATTRS, an href through safeUrl.
  function attr(e, key, value) {
    if (!has(ATTRS, key)) throw new Error("attribute not allowed: " + key);
    value = String(value);
    if (key === "href") {
      value = safeUrl(value);
      if (value === null) return e;
    }
    e.setAttribute(key, value);
    return e;
  }
  // This file links only to GitHub.
  function safeUrl(u) { return CB.safeGithubUrl(u); }
  // The only way this file makes an element: a name from TAGS, a class of plain words.
  function el(tag, cls, text) {
    if (!has(TAGS, tag)) throw new Error("element not allowed: " + tag);
    var e = document.createElement(tag);
    if (cls) {
      if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw new Error("class not allowed");
      e.className = cls;
    }
    if (text !== undefined && text !== null) e.textContent = String(text);
    return e;
  }
  function add(into) {
    for (var i = 1; i < arguments.length; i++) {
      var x = arguments[i];
      if (x === null || x === undefined || x === false) continue;
      into.appendChild(typeof x === "string" ? document.createTextNode(x) : x);
    }
    return into;
  }
  function each(list, f) { for (var i = 0; i < list.length; i++) f(list[i], i); }

  // index.html#<slug>, the old single-page hub's links
  // Only on the hub, and only to a slug the hub itself links as "<slug>/index.html" that is
  // not also an id on this page.
  function redirectLegacy() {
    if (ROOT !== "" || !location.hash) return;
    var slugs = [];
    each(document.querySelectorAll("main a[href]"), function (a) {
      var m = /^([a-z0-9-]+)\/index\.html$/.exec(a.getAttribute("href") || "");
      if (m && slugs.indexOf(m[1]) < 0 && !document.getElementById(m[1])) slugs.push(m[1]);
    });
    var legacy = CB.legacyTarget(location.hash, slugs); if (legacy !== null) location.replace(legacy);
  }

  // the theme: system, light, dark
  function storedTheme() {
    var t = null;
    try { t = localStorage.getItem("cb-theme"); } catch (e) { t = null; }
    return THEMES.indexOf(t) >= 0 ? t : "system";
  }
  function applyTheme(t) {
    var html = document.documentElement;
    if (t === "system") html.removeAttribute("data-theme");
    else attr(html, "data-theme", t);
  }
  function theme() {
    var t = storedTheme();
    applyTheme(t);
    var btn = document.querySelector("button.theme");
    if (!btn) return;
    function show() {
      var next = THEMES[(THEMES.indexOf(t) + 1) % THEMES.length];
      attr(btn, "data-theme", t);
      attr(btn, "title", "Theme: " + t);
      attr(btn, "aria-label", "Theme: " + t + ". Switch to " + next);
    }
    btn.addEventListener("click", function () {
      t = THEMES[(THEMES.indexOf(t) + 1) % THEMES.length];
      applyTheme(t);
      try { localStorage.setItem("cb-theme", t); } catch (e) { /* not kept: no storage */ }
      show();
    });
    show();
    btn.hidden = false;
  }

  // copy buttons
  function selectAndCopy(node) {
    try {
      var range = document.createRange();
      range.selectNodeContents(node);
      var sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      return document.execCommand("copy") === true;
    } catch (e) {
      return false;
    }
  }
  function copyText(node, done) {
    var text = node.textContent;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(function () { done(true); }, function () {
        done(selectAndCopy(node));
      });
    } else {
      done(selectAndCopy(node));
    }
  }
  function copyButton(btn) {
    var target = document.getElementById(btn.getAttribute("data-copy") || "");
    if (!target) return;
    var label = btn.textContent, timer = null;
    // The button's new words ("Copied") are read out, then it says what it does again.
    attr(btn, "aria-live", "polite");
    btn.addEventListener("click", function () {
      copyText(target, function (ok) {
        btn.textContent = ok ? "Copied" : "Selected. Copy it with your keyboard.";
        clearTimeout(timer);
        timer = setTimeout(function () { btn.textContent = label; }, 2000);
      });
    });
    btn.hidden = false;
  }
  function copyButtons() {
    each(document.querySelectorAll("button.copy[data-copy]"), function (b) {
      try { copyButton(b); } catch (e) { /* this button stays hidden */ }
    });
  }

  // relative times; the UTC time stays in title and datetime
  function times() {
    var now = Date.now();
    each(document.querySelectorAll("time[datetime]"), function (t) {
      var rel = CB.relTime(t.getAttribute("datetime"), now);
      if (!rel) return;
      if (!t.getAttribute("title")) attr(t, "title", t.textContent);
      t.textContent = rel;
    });
  }

  // open pull requests, from the deploy's state.json on this site
  function openPrs() {
    var box = document.getElementById("open-prs");
    var slug = box ? box.getAttribute("data-slug") || "" : "";
    // Links only into the page's own repository (site.toml), never state.json's.
    var repo = box ? box.getAttribute("data-repo") || "" : "";
    if (!/^[a-z0-9-]+$/.test(slug) || typeof fetch !== "function") return;
    fetch(ROOT + "state.json", { cache: "no-store" }).then(function (r) {
      return r.ok ? r.json() : null;
    }).then(function (s) {
      if (!s || typeof s.generated_at !== "string") return;
      var prs = CB.prsFor(s, slug).slice(0, 50);
      if (!prs.length) return;
      var list = el("ul", "pr-list");
      prs.forEach(function (p) {
        // Title and login in <bdi>; the link is built from the number and data-repo.
        var url = CB.prUrl(p.number, repo);
        var link = add(el(url ? "a" : "span"), typeof p.number === "number" ? "#" + p.number + " " : "",
          el("bdi", null, typeof p.title === "string" ? p.title.slice(0, 200) : ""));
        if (url) attr(attr(link, "href", url), "rel", "noopener noreferrer");
        var item = add(el("li"), link);
        if (typeof p.author === "string" && p.author) add(item, " by ", el("bdi", null, p.author.slice(0, 64)));
        if (p.draft === true) add(item, " (draft)");
        add(list, item);
      });
      // state.json is written at deploy time: say how old the list is
      var asOf = CB.relTime(s.generated_at, Date.now());
      var head = el("p", null, (prs.length === 1 ? "1 open pull request touches" : prs.length + " open pull requests touch")
        + " this challenge" + (asOf ? " (as of " + asOf + ")" : "") + ":");
      box.insertBefore(list, box.firstChild);
      box.insertBefore(head, list);
    }).catch(function () { /* no state: the link to GitHub stays */ });
  }

  // the header's Challenges menu: a click outside it or Escape closes it
  function menus() {
    var list = document.querySelectorAll("details.menu");
    // Closes every open menu that `target` is outside of (any, when `all`); the focus goes
    // back to the summary of a menu that held it.
    function shut(target, all) {
      each(list, function (m) {
        var inside = m.contains(target);
        if (!m.open || (inside && !all)) return;
        m.removeAttribute("open");
        var s = m.querySelector("summary");
        if (inside && s) s.focus();
      });
    }
    if (!list.length) return;
    document.addEventListener("click", function (ev) { shut(ev.target, false); });
    document.addEventListener("keydown", function (ev) { if (ev.key === "Escape") shut(ev.target, true); });
  }

  // the join page: a select of the patch-mode challenges (the cards with a prompt) shows
  // one of their cards at a time; the in-place and research cards always show
  function joinPicker() {
    if (!document.querySelector(".joinlist")) return;
    var cards = [];
    each(document.querySelectorAll("article.joincard"), function (c) {
      var id = c.getAttribute("id") || "";
      if (id.indexOf("join-") === 0 && c.querySelector("pre.code")) cards.push(c);
    });
    if (!cards.length) return;
    var pick = attr(el("select"), "id", "joinpick");
    cards.forEach(function (c) {
      var h = c.querySelector("h2");
      var slug = c.getAttribute("id").slice(5);
      add(pick, attr(el("option", null, h && h.textContent ? h.textContent : slug), "value", slug));
    });
    // join.rs writes each card's class as exactly "joincard" (its test pins it), so the
    // whole class is set here
    function show(slug) {
      cards.forEach(function (c) {
        if (c.getAttribute("id") === "join-" + slug) attr(c, "class", "joincard");
        else attr(c, "class", "joincard hidden");
      });
      pick.value = slug;
    }
    // the slug of the card `ref` ("#join-<slug>") names, or null
    function named(ref) {
      for (var i = 0; i < cards.length; i++) {
        if ("#" + cards[i].getAttribute("id") === ref) return cards[i].getAttribute("id").slice(5);
      }
      return null;
    }
    pick.addEventListener("change", function () { show(pick.value); });
    // back and forward: a hash naming one of these cards shows it again
    window.addEventListener("hashchange", function () {
      var s = named(location.hash);
      if (s !== null) show(s);
    });
    // the list's links to these cards pick the card they name
    each(document.querySelectorAll(".joinlist a"), function (a) {
      a.addEventListener("click", function () {
        var s = named(a.getAttribute("href"));
        if (s !== null) show(s);
      });
    });
    var label = attr(el("label", null, "Show the prompt for "), "for", "joinpick");
    cards[0].parentNode.insertBefore(add(el("p"), label, pick), cards[0]);
    show(named(location.hash) || cards[0].getAttribute("id").slice(5));
  }

  // the hub's windows: minimise or close one to a button on the taskbar that restores it,
  // maximise one (its button, or a double-click on its title bar); Escape restores the size.
  // CB.winNext gives each window's whole class; the server's is exactly "win".
  function windows() {
    var wins = document.querySelectorAll("section.win");
    var bar = document.querySelector(".site-header");
    if (!wins.length || !bar) return;
    var mins = el("span", "mins");
    bar.insertBefore(mins, bar.querySelector(".site-header > .button.small"));
    var gos = [], fits = [], wide = matchMedia("(min-width: 720px)");
    each(wins, function (w) {
      var caps = w.querySelector(".caps"), tb = w.querySelector(".tb"), wt = w.querySelector(".wt");
      if (!caps || !tb || caps.firstChild) return;
      var title = wt && wt.textContent ? wt.textContent : "Window", r = null;
      // Every change of state comes through here, so the taskbar always matches: a minimised
      // or closed window has exactly one button there (which takes the focus when it is made),
      // any other none.
      function go(action) {
        attr(w, "class", CB.winNext(w.getAttribute("class"), action));
        var min = w.getAttribute("class") === "win min";
        if (!min && r) {
          mins.removeChild(r);
          r = null;
        }
        if (min && !r) {
          r = attr(el("button", null, title), "aria-label", title);
          r.addEventListener("click", function () {
            go("restore");
            first.focus();
          });
          add(mins, r);
          r.focus();
        }
        fits.forEach(function (f) { f(); });
      }
      function cap(b, label, action) {
        attr(b, "aria-label", label);
        b.addEventListener("click", function () { go(action); });
        add(caps, b);
        return b;
      }
      var first = cap(el("button", "cap", "–"), "Minimise", "min");
      cap(el("button", "cap", "□"), "Maximise", "max");
      cap(el("button", "cap cap-close", "✕"), "Close", "close");
      // not on the buttons, and not while they are hidden (a phone: the windows stay still)
      tb.addEventListener("dblclick", function (ev) {
        if (caps.offsetWidth && !caps.contains(ev.target)) go("max");
      });
      // dragged by the title bar (wide screens, a plain window, a primary pointer, not the
      // buttons), kept on screen, its title bar below the 52px taskbar (or at home, offset 0);
      // only a dragged window is refit, on a resize or any window's change of state
      var wx = 0, wy = 0, d = null;
      function move(x, y) {
        var b = w.getBoundingClientRect(), h = document.documentElement, lx = wx - b.x, ly = wy - b.y;
        var hx = lx + h.clientWidth - b.width, hy = ly + h.clientHeight - tb.getBoundingClientRect().bottom + b.y;
        ly += 52;
        w.style.setProperty("--wx", (wx = CB.winClamp(x, lx, hx)) + "px"); w.style.setProperty("--wy", (wy = CB.winClamp(y, ly, hy)) + "px");
      }
      function plain() { return wide.matches && w.getAttribute("class") === "win"; }
      function fit() { if (plain() && (wx || wy)) move(wx, wy); }
      window.addEventListener("resize", fit);
      tb.addEventListener("pointerdown", function (ev) {
        if (ev.button || !ev.isPrimary || caps.contains(ev.target) || !plain()) return;
        d = [ev.clientX - wx, ev.clientY - wy];
        tb.setPointerCapture(ev.pointerId);
      });
      tb.addEventListener("pointermove", function (ev) { if (d) move(ev.clientX - d[0], ev.clientY - d[1]); });
      tb.addEventListener("lostpointercapture", function () { d = null; });
      gos.push(go);
      fits.push(fit);
    });
    document.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape") gos.forEach(function (go) { go("unmax"); });
    });
  }

  function guarded(f) {
    try { f(); } catch (e) { /* this feature stays as the server rendered it */ }
  }
  document.addEventListener("DOMContentLoaded", function () {
    guarded(function () { attr(document.documentElement, "class", "js"); });
    guarded(redirectLegacy);
    guarded(theme);
    guarded(copyButtons);
    guarded(times);
    guarded(openPrs);
    guarded(menus);
    guarded(joinPicker);
    guarded(windows);
  });
})();
