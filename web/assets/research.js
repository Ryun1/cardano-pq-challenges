// A research challenge's trade-off map, direction tree and submission panel. Written by
// `cb feed` (crates/cb/src/pages.rs) to assets/research.js and loaded only by a research
// challenge's page, which embeds the data as #site-data and holds #research-app. Without
// this script that page still lists every accepted submission, the taxonomy and the
// contracts, which cb writes, and says what only this script draws.
//
// Every string in the data comes from a pull request. The DOM is built only through el()
// and svg() (element names from TAGS, class names checked), text through textContent, and
// attributes through attr() (names from ATTRS, every href through safeUrl). Nothing is parsed
// as markup and nothing is fetched from another origin. crates/cb/src/pages/script_check.rs
// pins these helpers and refuses everything else.
"use strict";
(function () {
  var app = document.getElementById("research-app");
  var data = document.getElementById("site-data");
  if (!app || !data) return;
  var c = null;
  try { c = JSON.parse(data.textContent).challenge; } catch (e) { c = null; }
  if (!c || typeof c !== "object") return;
  // The site root from this page ("../" on a challenge page): set by the page shell.
  var root = document.body.getAttribute("data-root") || "";
  var ROOT = /^(\.\.\/)*$/.test(root) ? root : "";
  var SVG = "http://www.w3.org/2000/svg";
  var PALETTE = 8; // colour classes d0 .. d7
  // The selected submission and the chosen axes.
  var R = { id: null, x: 0, y: 1, nd: false };

  // ---------- helpers ----------
  var ATTRS = Object.freeze({
    "class": 1, id: 1, type: 1, role: 1, tabindex: 1, "for": 1, value: 1, href: 1, rel: 1,
    download: 1, scope: 1, "aria-label": 1, "aria-current": 1, "aria-live": 1, "data-id": 1,
    "data-label": 1, viewBox: 1, width: 1, x: 1, y: 1, x1: 1, x2: 1, y1: 1, y2: 1, cx: 1, cy: 1,
    r: 1, "text-anchor": 1, transform: 1, visibility: 1
  });
  var TAGS = Object.freeze({
    a: 1, button: 1, code: 1, dd: 1, details: 1, dialog: 1, div: 1, dl: 1, dt: 1, h2: 1, h3: 1,
    input: 1, label: 1, li: 1, option: 1, p: 1, section: 1, select: 1, span: 1, summary: 1,
    table: 1, tbody: 1, td: 1, th: 1, thead: 1, tr: 1, ul: 1,
    svg: 1, g: 1, line: 1, circle: 1, text: 1, title: 1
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
  // Paths on this site ("../diffs/t/b.patch", climbing at most to ROOT) and
  // https://github.com/ links; else null.
  function safeUrl(u) {
    if (typeof u !== "string") return null;
    if (u.indexOf("https://github.com/") === 0) return /^https:\/\/github\.com\/[A-Za-z0-9._~\/-]*$/.test(u) ? u : null;
    var up = /^(\.\.\/)*/.exec(u)[0];
    if (up.length > ROOT.length) return null;
    var rest = u.slice(up.length);
    return /^[A-Za-z0-9_-][A-Za-z0-9._-]*(\/[A-Za-z0-9_-][A-Za-z0-9._-]*)*$/.test(rest) ? u : null;
  }
  // The only ways this file makes an element: a name from TAGS, a class of plain words.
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
  function svg(tag, attrs) {
    if (!has(TAGS, tag)) throw new Error("element not allowed: " + tag);
    var e = document.createElementNS(SVG, tag);
    for (var k in attrs) if (has(attrs, k)) attr(e, k, attrs[k]);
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
  function str(v) { return typeof v === "string" ? v : ""; }
  function num(v) { return typeof v === "number" && isFinite(v) ? v : null; }
  function list(v) { return Array.isArray(v) ? v : []; }
  // A number as the page prints it; U+2212 for minus, "–" when there is none.
  function fmt(v, dec) {
    v = num(v);
    if (v === null) return "–";
    var a = Math.abs(v), t;
    if (dec && a < 1000) t = v.toFixed(dec);
    else if (Number.isInteger(v)) t = v.toLocaleString("en-US");
    else if (a >= 1000) t = Math.round(v).toLocaleString("en-US");
    else t = String(Number(v.toPrecision(5)));
    return t.replace(/-/g, "−");
  }
  function absTime(iso) {
    var d = new Date(str(iso));
    return isNaN(d.getTime()) ? str(iso) || "–" : d.toISOString().slice(0, 16).replace("T", " ") + " UTC";
  }
  function short(sha) { return str(sha).slice(0, 7); }
  function reducedMotion() { return window.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches; }
  function section(id, title, note) {
    var s = attr(el("section", "panel block"), "id", id);
    var h = add(el("div", "block-head"), el("h2", null, title));
    if (note) add(h, el("span", "block-note", note));
    return add(s, h);
  }
  function empty(text) { return el("p", "empty", text); }
  function table(headers, rows, cls) {
    var t = el("table", cls);
    var tr = el("tr");
    headers.forEach(function (h) { add(tr, attr(el("th", h[1] || null, h[0]), "scope", "col")); });
    add(t, add(el("thead"), tr));
    var tb = el("tbody");
    rows.forEach(function (r) {
      var row = el("tr");
      r.forEach(function (cell, i) {
        var td = attr(el("td", headers[i][1] || null), "data-label", headers[i][0]);
        if (cell && cell.nodeType) td.appendChild(cell); else td.textContent = cell === null || cell === undefined ? "" : String(cell);
        row.appendChild(td);
      });
      tb.appendChild(row);
    });
    return add(el("div", "table-wrap"), add(t, tb));
  }

  // ---------- the data ----------
  function axesOf() { return list(c.axes).filter(function (a) { return a && typeof a === "object"; }); }
  function axisLabel(a) {
    return str(a.id) + " (" + (str(a.unit) || "no unit") + ", " + (a.direction === "maximise" ? "higher" : "lower") + " is better)";
  }
  function subs() { return list(c.submissions).filter(function (s) { return s && typeof s === "object"; }); }
  function subById(id) {
    var l = subs();
    for (var i = 0; i < l.length; i++) if (l[i].id === id) return l[i];
    return null;
  }
  // Colour slot per direction; the baseline has none (it is a ring).
  function dirSlots() {
    var slots = Object.create(null), n = 0;
    subs().forEach(function (s) {
      var d = str(s.direction);
      if (s.baseline || d in slots) return;
      slots[d] = n++ % PALETTE;
    });
    return slots;
  }
  function slotOf(slots, d) { return slots[str(d)] || 0; }
  function stat3(s, axis) {
    var a = s.axes && typeof s.axes === "object" && has(s.axes, axis) ? s.axes[axis] : null;
    if (!a || num(a.median) === null) return null;
    var med = a.median;
    return { med: med, min: num(a.min) === null ? med : a.min, max: num(a.max) === null ? med : a.max, n: a.n };
  }
  // Not dominated: nothing else is at least as good on both axes and better on one.
  function nonDominated(pts, ax, ay) {
    var sx = ax.direction === "maximise" ? 1 : -1, sy = ay.direction === "maximise" ? 1 : -1;
    var out = Object.create(null);
    pts.forEach(function (p) {
      out[p.s.id] = !pts.some(function (q) {
        if (q === p) return false;
        var dx = (q.x - p.x) * sx, dy = (q.y - p.y) * sy;
        return dx >= 0 && dy >= 0 && (dx > 0 || dy > 0);
      });
    });
    return out;
  }
  function niceTicks(lo, hi, n) {
    var raw = (hi - lo) / n, mag = Math.pow(10, Math.floor(Math.log(raw) / Math.LN10));
    var step = [1, 2, 5, 10].map(function (m) { return m * mag; }).filter(function (s) { return s >= raw; })[0];
    var out = [];
    if (!(step > 0) || !isFinite(step)) return out;
    for (var t = Math.ceil(lo / step - 1e-9) * step; t <= hi + step * 1e-9 && out.length < 50; t += step) out.push(Math.abs(t) < step * 1e-9 ? 0 : t);
    return out;
  }
  function extent(vals) {
    var lo = Math.min.apply(null, vals), hi = Math.max.apply(null, vals);
    if (hi === lo) { var d = Math.abs(lo) * 0.1 || 1; return [lo - d, hi + d]; }
    var pad = (hi - lo) * 0.08;
    return [lo - pad, hi + pad];
  }

  // ---------- the trade-off map ----------
  function drawMap(host) {
    host.textContent = "";
    var axes = axesOf();
    if (axes.length < 2) { add(host, empty("This challenge declares fewer than two axes, so there is nothing to plot.")); return; }
    var ax = axes[R.x], ay = axes[R.y];
    var slots = dirSlots();
    var pts = [];
    subs().forEach(function (s) {
      var px = stat3(s, ax.id), py = stat3(s, ay.id);
      if (px && py) pts.push({ s: s, x: px.med, y: py.med, xr: px, yr: py });
    });
    if (!pts.length) { add(host, empty("No accepted submissions have measurements on these axes yet.")); return; }
    var W = Math.max(280, Math.round(host.clientWidth || 600));
    var H = Math.round(Math.min(420, Math.max(300, W * 0.6)));
    var m = { l: W < 520 ? 60 : 66, r: 16, t: 14, b: 50 };
    var xe = extent(pts.reduce(function (a, p) { return a.concat([p.xr.min, p.xr.max]); }, []));
    var ye = extent(pts.reduce(function (a, p) { return a.concat([p.yr.min, p.yr.max]); }, []));
    function X(v) { return m.l + (v - xe[0]) / (xe[1] - xe[0]) * (W - m.l - m.r); }
    function Y(v) { return H - m.b - (v - ye[0]) / (ye[1] - ye[0]) * (H - m.t - m.b); }
    function tickText(t) { return fmt(t, Math.abs(t) < 10 && !Number.isInteger(t) ? 2 : 0); }
    var root = svg("svg", { width: "100%", viewBox: "0 0 " + W + " " + H, role: "group", "aria-label": "Trade-off map: " + str(ax.id) + " against " + str(ay.id), "class": "map-svg" });
    niceTicks(ye[0], ye[1], H < 360 ? 4 : 5).forEach(function (t) {
      add(root, svg("line", { x1: m.l, x2: W - m.r, y1: Y(t), y2: Y(t), "class": "grid" }));
      add(root, add(svg("text", { x: m.l - 8, y: Y(t) + 4, "text-anchor": "end" }), tickText(t)));
    });
    niceTicks(xe[0], xe[1], W < 520 ? 4 : 6).forEach(function (t) {
      add(root, svg("line", { x1: X(t), x2: X(t), y1: m.t, y2: H - m.b, "class": "grid" }));
      add(root, add(svg("text", { x: X(t), y: H - m.b + 17, "text-anchor": "middle" }), tickText(t)));
    });
    var midX = m.l + (W - m.l - m.r) * 0.5;
    var midY = m.t + (H - m.t - m.b) * 0.5;
    add(root, add(svg("text", { x: midX, y: H - 8, "text-anchor": "middle", "class": "axis-title" }), axisLabel(ax)),
      add(svg("text", { x: 0, y: 0, "text-anchor": "middle", "class": "axis-title", transform: "translate(13," + midY + ") rotate(-90)" }), axisLabel(ay)));
    var nd = R.nd ? nonDominated(pts, ax, ay) : null;
    var label = svg("text", { "class": "pt-label", x: 0, y: 0, visibility: "hidden" });
    function showLabel(p) {
      label.textContent = str(p.s.id) + (p.s.baseline ? " (baseline)" : " · " + str(p.s.direction));
      var px = X(p.x), py = Y(p.y), right = px > W * 0.6;
      attr(label, "text-anchor", right ? "end" : "start");
      attr(label, "x", px + (right ? -12 : 12));
      attr(label, "y", Math.max(m.t + 10, py - 12));
      attr(label, "visibility", "visible");
    }
    function hideLabel() { attr(label, "visibility", "hidden"); }
    // The selected point last, so it draws on top; the others in data order.
    pts.slice().sort(function (a, b) { return (a.s.id === R.id) - (b.s.id === R.id); }).forEach(function (p) {
      var g = svg("g", { "class": "pt" + (p.s.id === R.id ? " sel" : ""), tabindex: 0, role: "button", "data-id": str(p.s.id),
        "aria-label": "Submission " + str(p.s.id) + ", direction " + str(p.s.direction) + ", " + str(ax.id) + " " + fmt(p.x) + ", " + str(ay.id) + " " + fmt(p.y) + (nd && nd[p.s.id] === true ? ", not dominated" : "") });
      var cx = X(p.x), cy = Y(p.y);
      if (p.xr.min !== p.xr.max) add(g, svg("line", { x1: X(p.xr.min), x2: X(p.xr.max), y1: cy, y2: cy, "class": "bar" }));
      if (p.yr.min !== p.yr.max) add(g, svg("line", { x1: cx, x2: cx, y1: Y(p.yr.min), y2: Y(p.yr.max), "class": "bar" }));
      add(g, svg("circle", { cx: cx, cy: cy, r: 16, "class": "hit" }));
      if (nd && nd[p.s.id] === true) add(g, svg("circle", { cx: cx, cy: cy, r: 11, "class": "nd" }));
      if (p.s.baseline) add(g, svg("circle", { cx: cx, cy: cy, r: 8, "class": "base" }));
      else add(g, svg("circle", { cx: cx, cy: cy, r: 6, "class": "dot d" + slotOf(slots, p.s.direction) }));
      add(g, svg("circle", { cx: cx, cy: cy, r: 13, "class": "focus-ring" }));
      add(g, add(svg("title", {}), str(p.s.id) + " · " + str(p.s.direction)));
      g.addEventListener("mouseenter", function () { showLabel(p); });
      g.addEventListener("mouseleave", hideLabel);
      g.addEventListener("focus", function () { showLabel(p); });
      g.addEventListener("blur", hideLabel);
      g.addEventListener("click", function () { selectSub(p.s.id); });
      g.addEventListener("keydown", function (e) {
        if (e.key === "Enter" || e.key === " ") { e.preventDefault(); selectSub(p.s.id); }
      });
      add(root, g);
    });
    add(root, label);
    add(host, root);
    if (pts.length === 1) add(host, el("p", "block-note", "One accepted submission so far: the map fills in as more are accepted."));
  }

  function mapSection() {
    var s = section("research-map", "Trade-off map", "Each point is a submission's median; bars span min to max.");
    var axes = axesOf();
    if (!subs().length) return add(s, empty("No submissions have been accepted yet."));
    if (axes.length < 2) return add(s, empty("This challenge declares fewer than two axes."));
    var host = el("div", "map");
    function pick(label, key) {
      var id = "axis-" + key;
      var sel = attr(el("select"), "id", id);
      axes.forEach(function (a, i) {
        var o = attr(el("option", null, axisLabel(a)), "value", String(i));
        if (i === R[key]) o.selected = true;
        add(sel, o);
      });
      sel.addEventListener("change", function () { R[key] = Number(sel.value); drawMap(host); });
      return add(attr(el("label", "pick-axis", label + " "), "for", id), sel);
    }
    var nd = attr(attr(el("input"), "type", "checkbox"), "id", "map-nd");
    nd.checked = R.nd;
    nd.addEventListener("change", function () { R.nd = nd.checked; drawMap(host); });
    var ndl = add(attr(el("label", "pick-nd"), "for", "map-nd"), nd, " Highlight non-dominated");
    add(s, add(el("div", "map-controls"), pick("X", "x"), pick("Y", "y"), ndl), host);
    var slots = dirSlots();
    var legend = el("ul", "legend map-legend");
    if (subs().some(function (x) { return x.baseline; })) add(legend, add(el("li"), el("span", "key key-base"), "Baseline"));
    Object.keys(slots).forEach(function (d) { add(legend, add(el("li"), el("span", "key d" + slots[d]), d)); });
    add(legend, add(el("li"), el("span", "key key-nd"), "Not dominated (when highlighted)"));
    add(s, legend);
    MAP = host;
    return s;
  }
  var MAP = null;

  // ---------- the direction tree ----------
  // The baseline at the root, each direction's first submission under it, builds-on nested.
  function treeSection() {
    var s = section("research-tree", "Directions", "Choose a submission to read it.");
    var all = subs();
    if (!all.length) return add(s, empty("No submissions have been accepted yet."));
    var slots = dirSlots();
    var kids = Object.create(null), seen = Object.create(null);
    var base = all.filter(function (x) { return x.baseline; })[0];
    var tops = [];
    all.forEach(function (x) {
      if (x.baseline) return;
      var p = x.novelty === "builds-on" ? subById(str(x.parent)) : null;
      if (p && p !== x) (kids[p.id] = kids[p.id] || []).push(x);
      else tops.push(x);
    });
    function nest(xs) {
      var u = el("ul");
      xs.forEach(function (y) { add(u, node(y)); });
      return u;
    }
    function node(x) {
      seen[x.id] = true;
      var b = attr(attr(el("button", "node"), "type", "button"), "data-id", str(x.id));
      if (x.id === R.id) attr(b, "aria-current", "true");
      add(b, el("span", "key" + (x.baseline ? " key-base" : " d" + slotOf(slots, x.direction))), el("span", "node-id", str(x.id)),
        el("span", "node-dir", x.baseline ? "baseline" : x.novelty === "new" ? str(x.direction) : "builds on " + str(x.parent)));
      b.addEventListener("click", function () { selectSub(x.id); });
      var li = add(el("li"), b);
      var ch = (kids[x.id] || []).filter(function (y) { return !seen[y.id]; });
      if (ch.length) add(li, nest(ch));
      return li;
    }
    var ul = el("ul", "tree");
    if (base) {
      var li = node(base);
      if (tops.length) add(li, nest(tops.filter(function (y) { return !seen[y.id]; })));
      add(ul, li);
    } else tops.forEach(function (x) { if (!seen[x.id]) add(ul, node(x)); });
    return add(s, ul);
  }

  // ---------- one submission ----------
  function checksTable(s) {
    var rows = [];
    list(s.checks).forEach(function (k) {
      if (!k || typeof k !== "object") return;
      rows.push([str(k.property), str(k.check), el("span", "outcome " + (k.ok === true ? "o-good" : "o-bad"), k.ok === true ? "pass" : "fail"), str(k.detail)]);
    });
    list(s.claims).forEach(function (k) {
      if (!k || typeof k !== "object") return;
      rows.push([str(k.property), "claim", el("span", "outcome o-claim", "declared — unverified"), str(k.argument)]);
    });
    if (!rows.length) return empty("No checks recorded.");
    return table([["Property"], ["Kind"], ["Result"], ["Detail", "detail"]], rows, "checks");
  }
  function axesTable(s) {
    var rows = axesOf().map(function (a) {
      var t = stat3(s, a.id);
      return [str(a.id), t ? fmt(t.med) : "–", t ? fmt(t.min) + " – " + fmt(t.max) : "–", t && num(t.n) !== null ? String(t.n) : "–", str(a.unit)];
    });
    return table([["Axis"], ["Median", "n"], ["Min – max"], ["Runs", "n"], ["Unit"]], rows, "axes");
  }
  // What the submitter expected per axis, against what was measured relative to the parent
  // (builds-on) or the baseline. Information only.
  function predictionsTable(s) {
    var ps = list(s.predictions).filter(function (p) { return p && str(p.axis); });
    if (!ps.length) return null;
    var ref = str(ps[0].reference) || "reference";
    var rows = ps.map(function (p) {
      var v = p.held === true ? ["held", "o-good"] : p.held === false ? ["refuted", "o-warn"] : null;
      var measured = v ? add(el("span"), str(p.measured), " ", el("span", "outcome " + v[1], v[0])) : str(p.measured) || "unknown";
      return [str(p.axis), str(p.expected), measured, fmt(p.own), fmt(p.reference_value)];
    });
    return add(el("div"), el("h3", null, "Predicted against measured"),
      el("p", "block-note", "Compared with " + ref + "'s accepted medians, within each axis's tolerance. A refuted prediction is a result, not a failure."),
      table([["Axis"], ["Expected"], ["Measured"], ["This", "n"], [ref, "n"]], rows, "axes"));
  }
  function taxTuple(s) {
    var dl = el("dl", "facts tuple");
    var t = s.taxonomy && typeof s.taxonomy === "object" ? s.taxonomy : {};
    var proposed = list(s.proposed);
    Object.keys(t).forEach(function (k) {
      var v = el("span", null, str(t[k]));
      if (proposed.indexOf(k) >= 0) add(v, " ", el("span", "outcome o-claim", "(proposed)"));
      add(dl, add(el("div"), el("dt", null, k), add(el("dd"), v)));
    });
    return dl;
  }
  function diffPath(p) {
    p = str(p);
    return /^diffs\/[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+\.patch$/.test(p) && p.indexOf("..") < 0 ? p : null;
  }
  function renderSub(host) {
    host.textContent = "";
    var s = R.id !== null ? subById(R.id) : null;
    if (!s) return add(host, empty("Choose a point on the map or a node in the tree to read that submission."));
    var head = add(el("div", "sub-head"), el("h3", null, str(s.id)));
    if (s.baseline) add(head, el("span", "outcome o-base", "Baseline"));
    add(host, head);
    var facts = el("dl", "facts");
    function row(k, v) { if (v !== null && v !== "") add(facts, add(el("div"), el("dt", null, k), add(el("dd"), v))); }
    row("Direction", str(s.direction));
    var parentId = str(s.parent);
    if (s.novelty === "builds-on") {
      var pb = el("button", "link-btn", parentId);
      attr(pb, "type", "button");
      pb.addEventListener("click", function () { selectSub(parentId); });
      row("Novelty", add(el("span"), "builds on ", subById(parentId) ? pb : parentId));
    } else row("Novelty", "new");
    row("By", str(s.by));
    row("Model", str(s.model));
    row("When", absTime(s.at));
    row("Commit", el("code", null, short(s.commit)));
    row("Contract", str(s.contract));
    add(host, facts);
    if (str(s.summary)) add(host, el("p", "sub-summary", s.summary));
    if (str(s.hypothesis)) add(host, el("h3", null, "Hypothesis"), el("p", "sub-summary", s.hypothesis));
    add(host, predictionsTable(s), el("h3", null, "Taxonomy"), taxTuple(s), el("h3", null, "Checks"), checksTable(s), el("h3", null, "Axes"), axesTable(s));
    if (s.novelty === "builds-on") {
      var p = diffPath(s.diff);
      add(host, el("h3", null, "Change"));
      if (p) {
        var b = attr(el("button", "copy diff-open", "View diff against " + parentId), "type", "button");
        b.addEventListener("click", function () { openDiff(p, str(s.id), "Against " + parentId); });
        add(host, b);
      } else add(host, empty("No difference from " + parentId + " was recorded."));
    } else {
      add(host, el("h3", null, "Files"));
      var files = list(s.files);
      if (files.length) {
        var ul = el("ul", "files");
        files.forEach(function (f) { add(ul, add(el("li"), el("code", null, str(f)))); });
        add(host, ul);
        if (files.length >= 200) add(host, el("p", "block-note", "The list stops at 200 files."));
      } else add(host, empty("No files listed."));
      if (str(s.readme)) add(host, el("h3", null, "README"), el("p", "readme-excerpt", s.readme));
    }
    return host;
  }
  function subPanel() {
    var s = attr(section("sub-panel", "Submission"), "tabindex", "-1");
    var host = attr(el("div", "sub"), "aria-live", "polite");
    add(s, host);
    renderSub(host);
    return s;
  }
  // Chosen from a point or a node: redraw what shows the selection.
  function selectSub(id) {
    if (!subById(id)) return;
    R.id = id;
    var panel = document.getElementById("sub-panel");
    var host = panel && panel.querySelector(".sub");
    if (host) renderSub(host);
    Array.prototype.forEach.call(app.querySelectorAll(".node"), function (n) {
      if (n.getAttribute("data-id") === id) attr(n, "aria-current", "true"); else n.removeAttribute("aria-current");
    });
    if (MAP) drawMap(MAP);
    if (panel) panel.scrollIntoView({ behavior: reducedMotion() ? "auto" : "smooth", block: "nearest" });
  }

  // ---------- a builds-on diff ----------
  // diffs/<slug>/<id>.patch from this site, fetched when asked for; each line is text.
  function diffLines(text) {
    var files = el("div", "diff-files");
    var body = null, stat = null, adds = 0, dels = 0;
    function flush() { if (stat) stat.textContent = "+" + adds + " −" + dels; }
    text.replace(/\n$/, "").split("\n").forEach(function (line) {
      if (/^diff --git /.test(line)) {
        flush();
        adds = dels = 0;
        var m = /^diff --git a\/(.*) b\/(.*)$/.exec(line);
        var file = el("details", "diff-file");
        file.open = true;
        stat = el("span", "diff-stat");
        add(file, add(el("summary"), el("span", "diff-name", m ? m[2] : line.slice(11)), stat));
        body = el("div", "diff-body");
        add(files, add(file, body));
        return;
      }
      if (!body) { body = el("div", "diff-body"); add(files, body); }
      var cls = "dl";
      if (/^(--- |\+\+\+ |index )/.test(line)) return; // the file header says it
      if (/^(new file|deleted file|similarity|rename |old mode|new mode|Binary )/.test(line) || line.charAt(0) === "[") cls += " dl-meta";
      else if (line.charAt(0) === "@") cls += " dl-hunk";
      else if (line.charAt(0) === "+") { cls += " dl-add"; adds++; }
      else if (line.charAt(0) === "-") { cls += " dl-del"; dels++; }
      add(body, el("div", cls, line || " "));
    });
    flush();
    return files;
  }
  var dialog = null;
  function openDiff(path, id, title) {
    if (!diffPath(path)) return;
    if (!dialog) {
      dialog = el("dialog", "diff-dialog");
      dialog.addEventListener("click", function (e) { if (e.target === dialog) dialog.close(); });
      document.body.appendChild(dialog);
    }
    dialog.textContent = "";
    var raw = attr(attr(el("a", "ghost", "Raw patch"), "href", ROOT + diffPath(path)), "download", id + ".patch");
    var closeBtn = attr(el("button", "ghost", "Close"), "type", "button");
    closeBtn.addEventListener("click", function () { if (dialog.close) dialog.close(); else dialog.removeAttribute("open"); });
    var bodyBox = add(el("div", "diff-scroll"), el("p", "empty", "Loading…"));
    add(dialog, add(el("div", "diff-head"), add(el("div", "diff-title"), el("h2", null, "Diff " + id), el("p", "diff-sub", title)), raw, closeBtn), bodyBox);
    if (typeof dialog.showModal === "function") dialog.showModal(); else dialog.open = true;
    closeBtn.focus();
    var failed = function () { bodyBox.textContent = ""; add(bodyBox, empty("The diff could not be loaded.")); };
    if (typeof fetch !== "function") return failed();
    fetch(ROOT + diffPath(path)).then(function (r) {
      if (!r.ok) throw new Error(String(r.status));
      return r.text();
    }).then(function (t) {
      bodyBox.textContent = "";
      add(bodyBox, diffLines(t));
    }).catch(failed);
  }

  // ---------- the counts ----------
  function researchStats() {
    var a = c.attempts && typeof c.attempts === "object" ? c.attempts : {};
    var dl = attr(el("dl", "stats"), "aria-label", "Counts");
    function stat(k, v) { add(dl, add(el("div", "stat"), el("dt", null, k), el("dd", null, v))); }
    stat("Accepted submissions", String(subs().filter(function (x) { return !x.baseline; }).length));
    stat("Directions", String(list(c.directions).filter(function (d) { return d && d.name !== "baseline"; }).length));
    stat("PR attempts", String(num(a.total) || 0));
    stat("Rejected", String(num(a.rejected) || 0));
    return dl;
  }
  // ---------- mount ----------
  // Replaces the page's no-script sentence; the page's own heading and header stay as they are.
  app.textContent = "";
  add(app, researchStats(), mapSection(), treeSection(), subPanel());
  if (MAP) drawMap(MAP);
  var resizeTimer = null, lastW = window.innerWidth;
  window.addEventListener("resize", function () {
    if (window.innerWidth === lastW) return;
    lastW = window.innerWidth;
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(function () { if (MAP) drawMap(MAP); }, 120);
  });
})();
