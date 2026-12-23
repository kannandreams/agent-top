// agent-top ui: reads the JSON API and draws the page. No dependencies.
// Every label from the store is set with textContent, never as HTML.
"use strict";

const DAY = 86400000;
// Fixed colour slot per harness, so a colour always means the same harness.
// A harness not listed shares the last slot under "other".
const HARNESS_SLOTS = ["claude", "codex", "opencode", "gemini", "kodelet", "otel"];
// open: the session shown in the side panel, as "<harness>/<id>", or null.
// tab: the tab shown; view: the Insights view; by and sort: the Cost view's
// grouping and order.
const TABS = ["overview", "insights", "sessions", "tools"];
const VIEWS = { cost: "Cost", footprint: "Footprint", context: "Context", prompts: "Prompts" };
const VIEW_NOTES = {
  cost: "Tokens and list-price cost, grouped.",
  footprint: "Estimated CO2e, energy and water, with the method behind each figure.",
  context: "How large the agents' context grows, what fills it and what re-reading it costs.",
  prompts: "How many prompts you sent, where and when, and how long they were. Sizes only, never the text.",
};
const state = { range: "30", harness: "", project: "", open: null, tab: "overview", view: "cost", by: "harness", sort: null, share: "model", ctxBy: "model" };

// ---- small helpers -------------------------------------------------------

function el(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k === "class") e.className = v;
    else if (k === "text") e.textContent = v;
    else if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v);
  }
  for (const k of kids) if (k != null) e.append(k);
  return e;
}

function svg(tag, attrs) {
  const e = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
  return e;
}

function slot(h) {
  const i = HARNESS_SLOTS.indexOf(h);
  return i < 0 ? "var(--h6)" : `var(--h${i + 1})`;
}

function harnessLabel(h) {
  return HARNESS_SLOTS.includes(h) ? h : "other";
}

const usd = (v) => {
  const n = Number(v) || 0;
  if (n >= 1000) return "$" + n.toLocaleString("en-US", { maximumFractionDigits: 0 });
  return "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
};
const compact = (v) => {
  const n = Number(v) || 0;
  for (const [d, s] of [[1e9, "B"], [1e6, "M"], [1e3, "K"]]) if (n >= d) return (n / d).toFixed(n / d >= 100 ? 0 : 1) + s;
  return String(Math.round(n));
};
const dur = (ms) => {
  if (ms == null) return "open";
  if (ms < 1000) return ms + " ms";
  const s = ms / 1000;
  if (s < 60) return s.toFixed(s < 10 ? 1 : 0) + " s";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m${String(Math.round(s % 60)).padStart(2, "0")}s`;
  return `${Math.floor(m / 60)}h${String(m % 60).padStart(2, "0")}m`;
};
const when = (ms) => (ms ? new Date(ms).toISOString().replace("T", " ").slice(0, 16) + " UTC" : "-");

async function api(path, params) {
  const q = new URLSearchParams(params || {});
  const r = await fetch(`/api/${path}?${q}`);
  if (!r.ok) throw new Error(`${path}: ${r.status} ${await r.text()}`);
  return r.json();
}

function filterParams() {
  const days = Number(state.range);
  return { since: days ? Date.now() - days * DAY : 0, harness: state.harness, project: state.project };
}

// ---- tooltip -------------------------------------------------------------

const tip = () => document.getElementById("tip");
function showTip(evt, value, rows) {
  const t = tip();
  t.replaceChildren(el("div", { class: "tv", text: value }), ...rows.map(([color, text]) => {
    const lk = el("span", { class: "lk" });
    if (color) lk.style.background = color;
    return el("div", { class: "tr" }, lk, el("span", { text }));
  }));
  t.hidden = false;
  const r = evt.target.getBoundingClientRect();
  const x = evt.clientX ?? r.left + r.width / 2;
  const y = evt.clientY ?? r.top;
  const w = t.offsetWidth, h = t.offsetHeight;
  t.style.left = Math.min(window.innerWidth - w - 8, Math.max(8, x + 12)) + "px";
  t.style.top = Math.max(8, y - h - 12) + "px";
}
const hideTip = () => { tip().hidden = true; };

function hover(node, value, rows) {
  node.setAttribute("tabindex", "0");
  node.addEventListener("pointermove", (e) => showTip(e, value, rows));
  node.addEventListener("pointerleave", hideTip);
  node.addEventListener("focus", (e) => showTip(e, value, rows));
  node.addEventListener("blur", hideTip);
}

// ---- tables --------------------------------------------------------------

// keyOf, when given, names each row in data-key so the open one can be marked.
function table(cols, rows, onRow, keyOf) {
  const head = el("tr", {}, ...cols.map((c) => el("th", { class: c.num ? "num" : "", text: c.label })));
  const body = rows.map((r) => {
    const tr = el("tr", {}, ...cols.map((c) => {
      const v = c.render ? c.render(r) : r[c.key];
      const td = el("td", { class: [c.num ? "num" : "", c.cls || ""].join(" ").trim() });
      if (v instanceof Node) td.append(v); else td.textContent = v == null ? "" : String(v);
      return td;
    }));
    if (onRow) {
      tr.className = "click";
      tr.tabIndex = 0;
      tr.addEventListener("click", () => onRow(r));
      tr.addEventListener("keydown", (e) => { if (e.key === "Enter") onRow(r); });
    }
    if (keyOf) {
      tr.dataset.key = keyOf(r);
      if (tr.dataset.key === state.open) tr.setAttribute("aria-current", "true");
    }
    return tr;
  });
  return el("div", { class: "table-wrap" }, el("table", {}, el("thead", {}, head), el("tbody", {}, ...body)));
}

// ---- tiles ---------------------------------------------------------------

// The meter: the logo's stepped bars as a share of a whole. Lit segments
// step through the logo's three blues from left to right.
function meter(frac, n) {
  const m = el("span", { class: "meter", role: "img", "aria-label": Math.round((frac || 0) * 100) + "%" });
  const lit = Math.round(Math.max(0, Math.min(1, frac || 0)) * n);
  for (let i = 0; i < n; i++) m.append(el("i", { class: i < lit ? "on" + (i < n / 3 ? " lo" : i < (2 * n) / 3 ? " mid" : "") : "" }));
  return m;
}

function pill(h) {
  const i = el("i"); i.style.background = slot(h);
  return el("span", { class: "pill" }, i, h);
}

function tiles(t, comp, byDay) {
  const box = document.getElementById("tiles");
  const hit = t.prompt > 0 ? t.cache_read / t.prompt : null;
  const days = Number(state.range);
  const kpi = (label, value, sub, extra, cls) =>
    el("div", { class: "kpi" + (cls ? " " + cls : "") }, el("div", { class: "label", text: label }),
      el("div", { class: "value", text: value }), sub ? el("div", { class: "sub", text: sub }) : null, extra || null);
  // The hero: total cost, over a bar for each day in the range.
  const perDay = new Map();
  for (const r of byDay || []) perDay.set(r.day, (perDay.get(r.day) || 0) + (r.cost_usd || 0));
  const spark = el("div", { class: "spark", "aria-hidden": "true" });
  let first = null, last = null;
  if (perDay.size) {
    const keys = [...perDay.keys()].sort();
    first = keys[0]; last = keys[keys.length - 1];
    const max = Math.max(...perDay.values(), 0.0001);
    for (let d = Date.parse(first + "T00:00:00Z"); d <= Date.parse(last + "T00:00:00Z"); d += DAY) {
      const day = new Date(d).toISOString().slice(0, 10), v = perDay.get(day) || 0, f = v / max;
      const bar = el("i", { class: v <= 0 ? "zero" : f > 0.66 ? "hi" : f > 0.33 ? "mid" : "" });
      bar.style.height = Math.max(4, f * 100) + "%";
      spark.append(bar);
    }
  }
  const hero = el("div", { class: "kpi hero" }, el("div", { class: "label", text: "Cost" }),
    el("div", { class: "value", text: usd(t.cost_usd) + (t.unpriced_tokens > 0 ? "+" : "") }),
    el("div", { class: "sub", text: days ? `Last ${days} days, ${plural(Number(t.sessions) || 0, "session")}` : `All time, ${plural(Number(t.sessions) || 0, "session")}` }),
    spark, first ? el("div", { class: "spark-axis" }, el("span", { text: first.slice(5) }), el("span", { text: last.slice(5) })) : null);
  box.replaceChildren(...[
    hero,
    kpi("Tokens", compact(t.tokens), `${compact(t.tool_calls)} tool calls in ${compact(t.turns)} turns`),
    kpi("Cache hit", hit == null ? "-" : Math.round(hit * 100) + "%", "of the prompt read from cache", hit == null ? null : meter(hit, 24)),
    comp && comp.compactions > 0 ? kpi("Compactions", Number(comp.compactions).toLocaleString("en-US"), `in ${plural(comp.sessions, "session")}${comp.inferred > 0 ? `, ${comp.inferred} inferred` : ""}`) : kpi("Compactions", "0", "none in this range"),
    t.unpriced_tokens > 0 ? kpi("Unpriced tokens", compact(t.unpriced_tokens), "no price in the table, so not in the cost", null, "warn")
      : kpi("Sessions", Number(t.sessions).toLocaleString("en-US"), `${compact(t.turns)} turns`),
  ]);
}

// ---- cost by day: stacked columns ----------------------------------------

// A tick step of 1, 2 or 5 times a power of ten, so four or five gridlines
// land on round values.
function niceStep(max) {
  const raw = Math.max(max, 0.01) / 4;
  const p = Math.pow(10, Math.floor(Math.log10(raw)));
  for (const m of [1, 2, 5, 10]) if (m * p >= raw) return m * p;
  return 10 * p;
}

function daily(rows) {
  const box = document.getElementById("chart-daily");
  const tableBox = document.getElementById("table-daily");
  const legend = document.getElementById("legend-daily");
  if (!rows.length) {
    box.replaceChildren(el("div", { class: "empty", text: "No sessions in this range." }));
    legend.replaceChildren(); tableBox.replaceChildren();
    return;
  }
  // Every day in the range, so gaps show as gaps.
  const first = Date.parse(rows[0].day + "T00:00:00Z");
  const last = Date.parse(rows[rows.length - 1].day + "T00:00:00Z");
  const days = [];
  for (let d = first; d <= last; d += DAY) days.push(new Date(d).toISOString().slice(0, 10));
  const harnesses = [...new Set(rows.map((r) => harnessLabel(r.harness)))].sort((a, b) => {
    const ia = HARNESS_SLOTS.indexOf(a), ib = HARNESS_SLOTS.indexOf(b);
    return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib);
  });
  const by = new Map();
  for (const r of rows) {
    const k = r.day + "|" + harnessLabel(r.harness);
    const prev = by.get(k) || { cost: 0, sessions: 0 };
    by.set(k, { cost: prev.cost + (r.cost_usd || 0), sessions: prev.sessions + r.sessions });
  }
  const totals = days.map((d) => harnesses.reduce((s, h) => s + ((by.get(d + "|" + h) || {}).cost || 0), 0));
  const stepV = niceStep(Math.max(...totals));
  const ticks = Math.max(1, Math.ceil(Math.max(...totals) / stepV));
  const max = stepV * ticks;

  const W = Math.max(320, box.clientWidth || 800), H = 260, L = 56, R = 8, T = 12, B = 28;
  const band = (W - L - R) / days.length;
  const bw = Math.max(2, Math.min(24, band - 2));
  const y = (v) => T + (H - T - B) * (1 - v / max);
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Cost by day, stacked by harness" });
  const grid = svg("g", { class: "grid" }), axis = svg("g", { class: "axis" });
  for (let i = 0; i <= ticks; i++) {
    const v = stepV * i, yy = y(v);
    if (i > 0) grid.append(svg("line", { x1: L, x2: W - R, y1: yy, y2: yy }));
    const t = svg("text", { x: L - 8, y: yy + 4, "text-anchor": "end" });
    t.textContent = v === 0 ? "$0" : v >= 1 ? "$" + v.toLocaleString("en-US", { maximumFractionDigits: 0 }) : usd(v);
    axis.append(t);
  }
  const step = Math.ceil(days.length / Math.max(1, Math.floor((W - L - R) / 72)));
  days.forEach((d, i) => {
    if (i % step) return;
    const t = svg("text", { x: L + band * i + band / 2, y: H - 8, "text-anchor": "middle" });
    t.textContent = d.slice(5);
    axis.append(t);
  });
  root.append(grid, axis);
  const marks = svg("g", {});
  days.forEach((d, i) => {
    let acc = 0;
    const x = L + band * i + (band - bw) / 2;
    const present = harnesses.filter((h) => (by.get(d + "|" + h) || {}).cost > 0);
    present.forEach((h, j) => {
      const v = by.get(d + "|" + h);
      const y0 = y(acc), y1 = y(acc + v.cost);
      acc += v.cost;
      // 2px surface gap between stacked segments.
      const gap = j > 0 ? 2 : 0;
      const hgt = Math.max(1, y0 - y1 - gap);
      const top = j === present.length - 1;
      const r = top ? Math.min(4, hgt / 2, bw / 2) : 0;
      const yTop = y1, yBot = y1 + hgt;
      const path = svg("path", {
        class: "seg-mark",
        d: `M${x},${yBot} V${yTop + r} Q${x},${yTop} ${x + r},${yTop} H${x + bw - r} Q${x + bw},${yTop} ${x + bw},${yTop + r} V${yBot} Z`,
      });
      path.style.fill = slot(h);
      hover(path, usd(v.cost), [[slot(h), `${h}, ${v.sessions} sessions`], [null, `${d} total ${usd(totals[i])}`]]);
      marks.append(path);
    });
  });
  root.append(marks, svg("line", { class: "base", x1: L, x2: W - R, y1: y(0), y2: y(0) }));
  box.replaceChildren(root);

  legend.replaceChildren(...harnesses.map((h) => {
    const i = el("i"); i.style.background = slot(h);
    return el("span", {}, i, h);
  }));
  const trows = days.filter((d, i) => totals[i] > 0).reverse().map((d) => {
    const r = { day: d, total: usd(totals[days.indexOf(d)]) };
    for (const h of harnesses) r[h] = usd((by.get(d + "|" + h) || {}).cost || 0);
    return r;
  });
  tableBox.replaceChildren(table([{ key: "day", label: "Day" }, ...harnesses.map((h) => ({ key: h, label: h, num: true })), { key: "total", label: "Total", num: true }], trows));
}

// ---- horizontal bars -------------------------------------------------------

function bars(id, rows) {
  const box = document.getElementById(id);
  if (!rows.length) { box.replaceChildren(el("div", { class: "empty", text: "No sessions in this range." })); return; }
  const max = Math.max(...rows.map((r) => r.cost_usd || 0), 0.0001);
  box.replaceChildren(...rows.map((r) => {
    const fill = el("div", { class: "fill" });
    fill.style.width = Math.max(0.5, ((r.cost_usd || 0) / max) * 100) + "%";
    const priced = r.unpriced_tokens > 0 ? "+" : "";
    const row = el("div", { class: "row" }, el("div", { class: "name", text: r.name, title: r.name }),
      el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: usd(r.cost_usd) + priced })));
    hover(row, usd(r.cost_usd) + priced, [[null, r.name], [null, `${compact(r.tokens)} tokens, ${r.sessions} sessions`]]);
    return row;
  }));
}

// ---- tools, mcp, sessions ----------------------------------------------------

function tools(rows) {
  const box = document.getElementById("tools");
  if (!rows.length) { box.replaceChildren(el("div", { class: "empty", text: "No finished tool calls in this range." })); return; }
  const max = Math.max(...rows.map((r) => r.p95_ms || 0), 1);
  const latBar = (v, cls) => {
    const s = el("span", { class: "lat" + (cls ? " " + cls : "") });
    s.style.width = Math.max(2, (v / max) * 120) + "px";
    return el("span", {}, s, dur(v));
  };
  box.replaceChildren(table([
    { key: "name", label: "Tool", cls: "mono trunc" },
    { key: "calls", label: "Calls", num: true, render: (r) => Number(r.calls).toLocaleString("en-US") },
    { key: "errors", label: "Errors", num: true, render: (r) => r.errors ? el("span", { class: "err", text: `${r.errors} (${((r.errors / r.calls) * 100).toFixed(1)}%)` }) : "0" },
    { key: "p50_ms", label: "p50", render: (r) => latBar(r.p50_ms) },
    { key: "p95_ms", label: "p95", render: (r) => latBar(r.p95_ms, "p95") },
    { key: "max_ms", label: "Max", num: true, render: (r) => dur(r.max_ms) },
  ], rows));
}

function mcp(rows) {
  const card = document.getElementById("mcp-card");
  card.hidden = !rows.length;
  if (!rows.length) return;
  document.getElementById("mcp").replaceChildren(table([
    { key: "server", label: "Server", cls: "mono" },
    { key: "sessions", label: "Sessions", num: true },
    { key: "calls", label: "Calls", num: true },
    { key: "errors", label: "Errors", num: true, render: (r) => r.errors ? el("span", { class: "err", text: String(r.errors) }) : "0" },
    { key: "last_call_at", label: "Last call", render: (r) => when(r.last_call_at) },
  ], rows));
}

let sessionRows = [];
function sessions(rows) {
  if (rows) sessionRows = rows;
  const box = document.getElementById("sessions");
  const q = document.getElementById("sessions-filter").value.trim().toLowerCase();
  rows = q ? sessionRows.filter((r) => [r.project, r.model, r.session_id, r.harness].some((v) => v && String(v).toLowerCase().includes(q))) : sessionRows;
  document.getElementById("sessions-count").textContent = q ? `${rows.length} of ${sessionRows.length}` : sessionRows.length >= 200 ? "the 200 most recent" : plural(sessionRows.length, "session");
  if (!rows.length) { box.replaceChildren(el("div", { class: "empty", text: q ? "No session matches the filter." : "No sessions in this range." })); return; }
  box.replaceChildren(table([
    { key: "last_activity", label: "Last activity", render: (r) => when(r.last_activity) },
    // The subagent count marks the sessions with a run graph. It sits in this
    // column, not its own, so it stays in view beside the open side panel.
    { key: "harness", label: "Harness", render: (r) =>
      el("span", {}, pill(r.harness), r.subagents > 0 ? el("span", { class: "badge sub", text: plural(r.subagents, "subagent") }) : "") },
    { key: "project", label: "Project", cls: "mono trunc" },
    { key: "model", label: "Model", cls: "mono trunc" },
    { key: "turns", label: "Turns", num: true },
    { key: "tokens", label: "Tokens", num: true, render: (r) => compact(r.tokens) },
    { key: "cost_usd", label: "Cost", num: true, render: (r) => usd(r.cost_usd) + (r.unpriced_tokens > 0 ? "+" : "") },
    { key: "attribution", label: "Source", render: (r) => el("span", { class: "badge", text: r.attribution }) },
    { key: "open", label: "", num: true, render: () => openHint() },
  ], rows, openSession, sessionKey));
}

function openHint() {
  const s = svg("svg", { viewBox: "0 0 20 20", "aria-hidden": "true" });
  s.append(svg("path", { d: "M8 5l5 5-5 5" }));
  return el("span", { class: "open-hint" }, "Details", s);
}

// ---- session detail: facts and span waterfall --------------------------------

const KIND = { turn: "var(--turn)", inference: "var(--h1)", tool: "var(--h2)" };

const sessionKey = (r) => `${r.harness}/${r.session_id}`;

// Marks the open session's row in the sessions table, or none.
function markOpen(key) {
  state.open = key;
  for (const tr of document.querySelectorAll("#sessions tr[data-key]")) {
    if (tr.dataset.key === key) tr.setAttribute("aria-current", "true"); else tr.removeAttribute("aria-current");
  }
}

function closeSession() {
  document.getElementById("detail").hidden = true;
  document.body.classList.remove("drawer-open");
  markOpen(null);
  history.replaceState(null, "", tabLink(state.tab));
}

// The detail opens in a panel on the right, over the page, so the sessions
// table stays in view and another row can be picked without scrolling back.
async function openSession(r) {
  const link = `#s/${encodeURIComponent(r.harness)}/${encodeURIComponent(r.session_id)}`;
  if (location.hash !== link) history.replaceState(null, "", link);
  const card = document.getElementById("detail");
  const body = document.getElementById("detail-body");
  card.hidden = false;
  document.body.classList.add("drawer-open");
  markOpen(sessionKey(r));
  body.replaceChildren(el("div", { class: "empty", text: "Loading..." }));
  card.scrollTop = 0;
  let d, ctx;
  try {
    [d, ctx] = await Promise.all([
      api("session", { harness: r.harness, id: r.session_id }),
      api("context", { harness: r.harness, id: r.session_id }).catch(() => null),
    ]);
  } catch (e) {
    body.replaceChildren(el("div", { class: "empty", text: String(e.message || e) }));
    return;
  }
  const s = d.session;
  document.getElementById("h-detail").textContent = s.project ? `${s.project} (${s.harness})` : `Session (${s.harness})`;
  const fact = (k, v) => el("div", {}, el("div", { class: "k", text: k }), el("div", { class: "v", text: v == null || v === "" ? "-" : String(v) }));
  const facts = el("div", { class: "facts" },
    fact("session id", s.session_id),
    fact("harness", `${s.harness}${s.harness_version ? " " + s.harness_version : ""}`), fact("project", s.project), fact("model", s.model),
    fact("cost", usd(s.cost_usd) + (s.unpriced_tokens > 0 ? `+ (${compact(s.unpriced_tokens)} unpriced)` : "")),
    fact("tokens", `${compact(s.tokens)} (in ${compact(s.input)}, cache read ${compact(s.cache_read)}, cache write ${compact(s.cache_write_5m + s.cache_write_1h + s.cache_write_unsplit)}, out ${compact(s.output)})`),
    fact("turns / tools", `${s.turns} / ${s.tool_calls}`), fact("started", when(s.started_at)), fact("last activity", when(s.last_activity)),
    fact("source", s.attribution), s.harness_cost_usd != null ? fact("harness's own figure", usd(s.harness_cost_usd)) : null,
    s.parent_session_id ? fact("parent session", s.parent_session_id) : null, fact("cwd", s.cwd));
  const parts = [facts, contextView(ctx, { harness: s.harness, id: s.session_id }), runGraph(d.graph, { harness: s.harness, id: s.session_id }), turnsView(d.spans)];
  if (d.mcp.length) parts.push(el("h2", { text: "MCP servers" }), table([
    { key: "server", label: "Server", cls: "mono" }, { key: "calls", label: "Calls", num: true }, { key: "errors", label: "Errors", num: true },
    { key: "last_call_at", label: "Last call", render: (m) => when(m.last_call_at) }], d.mcp));
  body.replaceChildren(...parts);
}

// ---- session detail: context timeline -------------------------------------------

// The prompt each model response read, with a rule where the harness
// compacted the context. The x axis counts responses, not time: hours of idle
// between two turns would otherwise take the width. The line and the
// compactions are the harness's figures; the split by source is an estimate.
const ORIGIN = { tool: ["var(--h1)", "tool results"], mcp: ["var(--h4)", "MCP results"], other: ["var(--other)", "prompts & replies"] };

// Each agent keeps its own timeline: a subagent starts from an empty
// context, so it is a separate chart, picked from the list above it.
function agentPicker(c, key, wrap) {
  const agents = (c && c.agents) || [];
  if (agents.length < 2) return null;
  const name = (a) => a.agent === "" ? "Main agent"
    : `${a.agent_type || "Subagent"} ${a.agent.length > 9 ? a.agent.slice(0, 8) : a.agent}`;
  const pick = el("select", { "aria-label": "Agent", onchange: async () => {
    pick.disabled = true;
    try { wrap.replaceWith(contextView(await api("context", { ...key, agent: pick.value }), key)); }
    catch (e) { pick.disabled = false; }
  } });
  for (const a of agents) {
    const o = el("option", { value: a.agent, text: `${name(a)} · ${plural(a.points, "response")}${a.compactions ? ", " + plural(a.compactions, "compaction") : ""}` });
    if (a.agent === c.agent) o.selected = true;
    pick.append(o);
  }
  return el("label", { class: "select" }, "Agent", pick);
}

function contextView(c, key) {
  const wrap = el("div", { class: "ctx" });
  const P = c ? c.points : [];
  const picker = agentPicker(c, key, wrap);
  if (P.length < 2) {
    if (picker) wrap.append(el("div", { class: "card-head" }, el("h2", { text: "Context" }), picker));
    // A harness that records only the current size (Kodelet): the reading, no timeline.
    if (!P.length && c && c.now != null) {
      const share = c.window ? ` of a ${c.window.toLocaleString("en-US")}-token window (${Math.round((c.now / c.window) * 100)}%)` : "";
      wrap.append(el("div", { class: "note", text: `Context now: ${c.now.toLocaleString("en-US")} tokens${share}. The harness records only the current size, not one per response, so there is no timeline.` }));
      return wrap;
    }
    wrap.append(el("div", { class: "note", text: P.length
      ? "One model response, so no context timeline."
      : "No context timeline stored for this session. Sessions synced by an older agent-top get one at the next agent-top sync, if the transcript is still on disk." }));
    return wrap;
  }
  const C = c.compactions;
  const N = P.length;
  const [SEQ, AT, PROMPT, TOOL, MCP, OTHER] = [0, 1, 2, 3, 4, 5];
  let split = false, selected = null;

  const head = el("div", { class: "card-head" });
  const seg = el("div", { class: "seg", role: "radiogroup", "aria-label": "Context chart" });
  const modes = [["line", "Prompt size"], ["split", "By source (estimated)"]].map(([m, label]) =>
    el("button", { type: "button", role: "radio", "aria-checked": String(m === "line"), text: label, onclick: () => { split = m === "split"; for (const b of seg.children) b.setAttribute("aria-checked", String(b === modes[split ? 1 : 0])); draw(); } }));
  seg.append(...modes);
  // The window only when the harness wrote it; never looked up by model.
  const WIN = c.window || null;
  const peak = Math.max(...P.map((p) => p[PROMPT]), ...C.map((x) => x.before_tokens), WIN || 0);
  head.append(el("h2", { text: `Context (${plural(N, "response")}, ${plural(C.length, "compaction")})` }), el("div", { class: "ctx-controls" }, picker, seg));
  const chart = el("div", { class: "chart" });
  const legend = el("div", { class: "legend" });
  const side = el("div", { class: "ctx-sources" });
  wrap.append(head, chart, legend);

  const draw = () => {
    const W = Math.max(560, document.getElementById("detail-body").clientWidth || 900), H = 240, L = 52, R = 10, T = 20, B = 26;
    const stepV = niceStep(peak), ticks = Math.max(1, Math.ceil(peak / stepV)), max = stepV * ticks;
    const x = (i) => L + (i / (N - 1)) * (W - L - R), y = (v) => T + (H - T - B) * (1 - v / max);
    const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Prompt tokens per model response, with compactions marked" });
    const grid = svg("g", { class: "grid" }), axis = svg("g", { class: "axis" });
    for (let i = 0; i <= ticks; i++) {
      const v = stepV * i;
      if (i > 0) grid.append(svg("line", { x1: L, x2: W - R, y1: y(v), y2: y(v) }));
      const tx = svg("text", { x: L - 8, y: y(v) + 4, "text-anchor": "end" }); tx.textContent = compact(v); axis.append(tx);
    }
    const xstep = Math.max(1, Math.round(niceStep(N)));
    for (let n = 0; n <= N; n += xstep) {
      const i = Math.max(0, Math.min(N - 1, n - 1));
      const tx = svg("text", { x: x(i), y: H - 8, "text-anchor": n === 0 ? "start" : "middle" }); tx.textContent = String(n === 0 ? 1 : n); axis.append(tx);
    }
    root.append(grid, axis);
    const line = (f) => P.map((p, i) => `${i ? "L" : "M"}${x(i).toFixed(1)},${y(f(p)).toFixed(1)}`).join("");
    const area = (lo, hi) => line(hi) + P.slice().reverse().map((p, j) => `L${x(N - 1 - j).toFixed(1)},${y(lo(p)).toFixed(1)}`).join("") + "Z";
    if (split) {
      const bands = [["other", () => 0, (p) => p[OTHER]], ["mcp", (p) => p[OTHER], (p) => p[OTHER] + p[MCP]], ["tool", (p) => p[OTHER] + p[MCP], (p) => p[OTHER] + p[MCP] + p[TOOL]]];
      for (const [o, lo, hi] of bands) { const a = svg("path", { class: "band", d: area(lo, hi) }); a.style.fill = ORIGIN[o][0]; root.append(a); }
      root.append(svg("path", { class: "ctx-line thin", d: line((p) => p[PROMPT]) }));
    } else {
      root.append(svg("path", { class: "ctx-fill", d: area(() => 0, (p) => p[PROMPT]) }), svg("path", { class: "ctx-line", d: line((p) => p[PROMPT]) }));
    }
    root.append(svg("line", { class: "base", x1: L, x2: W - R, y1: y(0), y2: y(0) }));
    if (WIN) {
      root.append(svg("line", { class: "window", x1: L, x2: W - R, y1: y(WIN), y2: y(WIN) }));
      const wl = svg("text", { class: "window-label", x: W - R - 4, y: y(WIN) - 5, "text-anchor": "end" });
      wl.textContent = `context window ${compact(WIN)}`;
      root.append(wl);
    }

    const cross = svg("line", { class: "cross", y1: T, y2: H - B, visibility: "hidden" });
    const dot = svg("circle", { class: "ctx-dot", r: 3.5, visibility: "hidden" });
    const pane = svg("rect", { x: L, y: T, width: W - L - R, height: H - T - B, fill: "transparent" });
    root.append(pane, cross, dot);
    const since = (i) => { let s = 0; for (const k of C) if (k.seq <= i) s = k.seq; return i - s + 1; };
    pane.addEventListener("pointermove", (e) => {
      const box = root.getBoundingClientRect();
      const i = Math.max(0, Math.min(N - 1, Math.round((((e.clientX - box.left) / box.width) * W - L) / (W - L - R) * (N - 1))));
      const p = P[i];
      cross.setAttribute("x1", x(i)); cross.setAttribute("x2", x(i)); cross.setAttribute("visibility", "visible");
      dot.setAttribute("cx", x(i)); dot.setAttribute("cy", y(p[PROMPT])); dot.setAttribute("visibility", "visible");
      const rows = [[null, `response ${(i + 1).toLocaleString("en-US")}${p[AT] ? ", " + when(p[AT]) : ""}`], [null, `${plural(since(i), "response")} since the last compaction`]];
      if (WIN) rows.push([null, `${Math.round((p[PROMPT] / WIN) * 100)}% of the context window`]);
      if (split) for (const [o, k] of [["tool", TOOL], ["mcp", MCP], ["other", OTHER]]) rows.push([ORIGIN[o][0], `${ORIGIN[o][1]} ${compact(p[k])} (est.)`]);
      showTip(e, `${p[PROMPT].toLocaleString("en-US")} tokens`, rows);
    });
    pane.addEventListener("pointerleave", () => { hideTip(); cross.setAttribute("visibility", "hidden"); dot.setAttribute("visibility", "hidden"); });

    C.forEach((k, n) => {
      const xx = x(Math.max(0, k.seq - 0.5));
      const cls = "rule" + (k.detected_by === "prompt-halved" ? " inferred" : "") + (selected === n ? " on" : "");
      root.append(svg("line", { class: cls, x1: xx, x2: xx, y1: T - 6, y2: H - B }));
      const lab = svg("text", { class: "rule-label" + (selected === n ? " on" : ""), x: xx, y: T - 9, "text-anchor": "middle" }); lab.textContent = "#" + (n + 1); root.append(lab);
      const hit = svg("rect", { class: "rule-hit", x: xx - 7, y: T - 20, width: 14, height: H - B - T + 20, role: "button", "aria-label": `Compaction ${n + 1}` });
      hover(hit, `compaction ${n + 1}`, [[null, when(k.at)], [null, `${compact(k.before_tokens)} before, ${k.after_tokens != null ? compact(k.after_tokens) : "-"} after`], [null, k.detected_by === "prompt-halved" ? "inferred: the prompt halved" : `recorded by the harness (${k.triggered_by})`]]);
      hit.addEventListener("click", () => select(n));
      hit.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); select(n); } });
      root.append(hit);
    });
    chart.replaceChildren(root);

    const key = (color, label, cls) => { const i = el("i", cls ? { class: cls } : {}); if (color) i.style.background = color; return el("span", {}, i, label); };
    legend.replaceChildren(...(split
      ? [key(ORIGIN.tool[0], "tool results"), key(ORIGIN.mcp[0], "MCP results"), key(ORIGIN.other[0], "prompts & replies"), el("span", { class: "note", text: "estimated split; the outline is the exact prompt" })]
      : [key("var(--accent)", "prompt tokens per response"), WIN ? key(null, "context window, as the harness reports it", "k-window") : null, C.some((k) => k.detected_by !== "prompt-halved") ? key(null, "compaction", "k-rule") : null, C.some((k) => k.detected_by === "prompt-halved") ? key(null, "inferred compaction", "k-rule inferred") : null].filter(Boolean)));
  };

  const fill = () => {
    if (selected == null) {
      side.replaceChildren(el("div", { class: "note", text: C.length ? "Select a compaction for what filled the context before it." : "The harness did not compact this agent's context." }));
      return;
    }
    const k = C[selected];
    const list = c.sources.filter((s) => s.seq === k.seq);
    const total = Math.max(1, k.before_tokens);
    side.replaceChildren(
      el("h2", { text: `What filled it before compaction ${selected + 1}` }),
      el("div", { class: "note", text: `${when(k.at)} · ${k.before_tokens.toLocaleString("en-US")} tokens before · estimated` }),
      ...list.map((s) => {
        const fillBar = el("div", { class: "fill" }); fillBar.style.width = Math.min(100, (s.tokens / total) * 100) + "%"; fillBar.style.background = (ORIGIN[s.origin] || ORIGIN.other)[0];
        const name = s.origin === "other" ? "prompts & replies" : s.origin === "mcp" ? "mcp " + s.name : s.name;
        return el("div", { class: "row" }, el("div", { class: "name", text: name, title: name }),
          el("div", { class: "track" }, el("div", { class: "lane" }, fillBar), el("span", { class: "val", text: `${compact(s.tokens)} · ${Math.round((s.tokens / total) * 100)}%` })));
      }));
    side.className = "ctx-sources bars";
  };
  const select = (n) => {
    selected = selected === n ? null : n;
    for (const tr of wrap.querySelectorAll("tbody tr")) tr.toggleAttribute("aria-current", Number(tr.dataset.key) === selected);
    draw(); fill();
  };
  draw();
  if (C.length) {
    let prev = 0;
    const rows = C.map((k, n) => { const r = { ...k, n: n + 1, responses: k.seq - prev }; prev = k.seq; return r; });
    wrap.append(table([
      { key: "n", label: "#", num: true },
      { key: "at", label: "At", render: (r) => when(r.at) },
      { key: "triggered_by", label: "Trigger", render: (r) => el("span", { class: "badge", text: r.detected_by === "prompt-halved" ? "inferred" : r.triggered_by }) },
      { key: "before_tokens", label: "Before", num: true, render: (r) => compact(r.before_tokens) },
      { key: "summary_tokens", label: "Summary", num: true, render: (r) => (r.summary_tokens != null ? compact(r.summary_tokens) : "-") },
      { key: "after_tokens", label: "After", num: true, render: (r) => (r.after_tokens != null ? compact(r.after_tokens) : "-") },
      { key: "responses", label: "Responses", num: true },
    ], rows, (r) => select(r.n - 1), (r) => String(r.n - 1)));
  }
  wrap.append(side, el("div", { class: "note", text: "Before is the harness's own count. Summary is the summary alone; after is the next prompt, which also carries the system prompt and tools the harness sends again." }));
  fill();
  return wrap;
}

// ---- session detail: run graph -------------------------------------------------

// Ids are shown by their first eight characters. Some harnesses start an id
// with its creation time, so siblings share a head; then the tail is shown.
let shortId = (id) => (id.length > 9 ? id.slice(0, 8) : id);
function shortIdsFor(ids) {
  const head = (id) => (id.length > 9 ? id.slice(0, 8) : id);
  const unique = new Set(ids.map(head)).size === new Set(ids).size;
  return unique ? head : (id) => (id.length > 9 ? "…" + id.slice(-8) : id);
}
const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;
// Claude names an MCP tool mcp__<server>__<tool>; the server is all but the last part.
const mcpServer = (name) => {
  if (!name.startsWith("mcp__")) return null;
  const rest = name.slice(5), cut = rest.lastIndexOf("__");
  return cut > 0 ? rest.slice(0, cut) : rest;
};

// The session as a trunk with branches, laid out like a commit graph: the main
// agent's turns run down the first lane, and a subagent forks off at the call
// that spawned it and merges back where it ended. Rows are in time order and
// evenly spaced, since a session can sit idle for days between two turns.
// Drawn only for a session that has subagents; without them it is one line.
function runGraph(g, key) {
  const wrap = el("div", { class: "run" });
  if (!g || !g.agents.length) {
    wrap.append(el("div", { class: "note", text: "No subagents in this session, so it has no run graph." }));
    return wrap;
  }
  const turnNo = new Map(g.turns.map((t, i) => [t.seq, i + 1]));
  shortId = shortIdsFor(g.agents.map((a) => a.agent_id));
  const agents = g.agents.map((a) => {
    const linked = a.spawn_seq != null;
    const fork = linked ? a.spawn_started_at : a.started_at;
    const returned = linked && a.spawn_duration_ms != null;
    // A background run outlives the call that started it, so the branch ends
    // at whichever is later: the call's return or the run's last span.
    const end = Math.max(a.ended_at, returned ? a.spawn_started_at + a.spawn_duration_ms : 0, fork + 1);
    return { ...a, linked, fork, end, open: linked && !returned };
  });

  const events = g.turns.map((t, i) => ({ at: t.started_at, rank: 1, type: "turn", turn: t, n: i + 1 }));
  for (const a of agents) {
    events.push({ at: a.fork, rank: 2, type: "fork", a });
    if (!a.open) events.push({ at: a.end, rank: 0, type: "merge", a });
  }
  events.sort((x, y) => x.at - y.at || x.rank - y.rank);

  // Turns with nothing forking between them fold into one row. The last of a
  // run stays on its own when a fork follows, since that is the turn it left.
  const rows = [];
  for (let i = 0; i < events.length;) {
    if (events[i].type !== "turn") { rows.push(events[i++]); continue; }
    let j = i;
    while (j < events.length && events[j].type === "turn") j++;
    const run = events.slice(i, j), keep = j < events.length && events[j].type === "fork" ? 1 : 0;
    const fold = run.slice(0, run.length - keep);
    if (fold.length > 2) {
      rows.push({
        type: "turns", from: fold[0].n, to: fold[fold.length - 1].n,
        tools: fold.reduce((n, e) => n + e.turn.tools, 0), errors: fold.reduce((n, e) => n + e.turn.errors, 0),
      });
      rows.push(...run.slice(run.length - keep));
    } else rows.push(...run);
    i = j;
  }
  const shown = rows.slice(0, 400);

  // Lanes: the trunk is lane 0; a fork takes the first free lane and gives it
  // back at its merge. A subagent spawned by a subagent forks from that lane.
  const busy = [true], laneOf = new Map();
  shown.forEach((r, i) => {
    if (r.type === "fork") {
      let k = busy.indexOf(false);
      if (k < 0) k = busy.length;
      busy[k] = true;
      r.a.lane = k;
      r.a.parentLane = r.a.spawn_agent != null && laneOf.has(r.a.spawn_agent) ? laneOf.get(r.a.spawn_agent) : 0;
      r.a.row = i;
      laneOf.set(r.a.agent_id, k);
    } else if (r.type === "merge" && r.a.row != null) {
      busy[r.a.lane] = false;
      r.a.endRow = i;
    }
  });

  const ROW = 28, T = 6, X0 = 16, LANE = 20;
  const W = Math.max(560, document.getElementById("detail-body").clientWidth || 900), H = T + shown.length * ROW + 6;
  const lx = (k) => X0 + k * LANE, cy = (i) => T + i * ROW + ROW / 2, textX = lx(busy.length - 1) + 20;
  const root = svg("svg", { width: W, height: H, viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Run graph: the main agent's turns and the subagents that forked from them" });
  const hits = svg("g", {}), lines = svg("g", { class: "lines" }), nodes = svg("g", {}), labels = svg("g", {});
  root.append(hits, lines, nodes, labels);

  const text = (i, parts) => {
    const t = svg("text", { x: textX, y: cy(i) + 4 });
    parts.filter(Boolean).forEach(([cls, str], n) => {
      const span = svg("tspan", Object.assign(cls ? { class: cls } : {}, n ? { dx: 9 } : {}));
      span.textContent = str;
      t.append(span);
    });
    labels.append(t);
  };
  const errs = (n) => (n > 0 ? ["bad", plural(n, "error")] : null);

  lines.append(svg("line", { class: "trunk", x1: lx(0), x2: lx(0), y1: cy(0), y2: cy(shown.length - 1) }));
  const chart = el("div", { class: "waterfall" });
  let selected = null, firstHit = null;
  const pick = async (a, hit) => {
    if (selected) selected.classList.remove("on");
    selected = hit;
    hit.classList.add("on");
    chart.replaceChildren(el("div", { class: "empty", text: "Loading..." }));
    try {
      const spans = await api("spans", { harness: key.harness, id: key.id, agent: a.agent_id });
      chart.replaceChildren(el("h2", { text: `${a.agent_type || "subagent"} ${shortId(a.agent_id)}, ${when(a.started_at)}` }), waterfall(null, spans));
    } catch (e) {
      chart.replaceChildren(el("div", { class: "empty", text: String(e.message || e) }));
    }
  };

  shown.forEach((r, i) => {
    const y = cy(i);
    if (r.type === "turn") {
      nodes.append(svg("circle", { class: "turn", cx: lx(0), cy: y, r: 5 }));
      text(i, [[null, `turn ${r.n}`], ["dim", dur(r.turn.duration_ms)], ["dim", plural(r.turn.tools, "tool call")], errs(r.turn.errors)]);
    } else if (r.type === "turns") {
      nodes.append(svg("rect", { class: "turn", x: lx(0) - 5, y: y - 8, width: 10, height: 16, rx: 5 }));
      text(i, [["dim", `turns ${r.from} to ${r.to}`], ["dim", plural(r.tools, "tool call")], errs(r.errors)]);
    } else if (r.type === "fork") {
      const a = r.a, xp = lx(a.parentLane), xl = lx(a.lane);
      const cls = a.linked ? "branch" : "branch loose";
      lines.append(svg("path", { class: cls, d: `M${xp} ${y - ROW / 2} C${xp} ${y - 2} ${xl} ${y - ROW / 2 + 2} ${xl} ${y}` }));
      lines.append(svg("line", { class: cls, x1: xl, x2: xl, y1: y, y2: a.endRow != null ? cy(a.endRow) - ROW / 2 : H - 2 }));
      nodes.append(svg("circle", { class: a.errors > 0 ? "agent bad" : "agent", cx: xl, cy: y, r: 5.5 }));
      text(i, [
        ["name", a.agent_type || "subagent"], ["id", shortId(a.agent_id)],
        ["dim", a.open ? "has not returned" : dur(a.end - a.fork)], ["dim", plural(a.calls, "tool call")], errs(a.errors),
        a.tokens != null ? ["dim", `${compact(a.tokens)} tokens`] : null,
        a.tokens != null ? ["dim", usd(a.cost_usd) + (a.unpriced_tokens > 0 ? "+" : "")] : null,
      ]);
      const mine = g.tools.filter((t) => t.agent === a.agent_id);
      const servers = new Map();
      for (const t of mine) { const sv = mcpServer(t.name); if (sv) servers.set(sv, (servers.get(sv) || 0) + t.calls); }
      const tipRows = [
        ["var(--accent)", a.linked ? `spawned by ${a.spawn_name}${turnNo.has(a.spawn_turn_seq) ? " in turn " + turnNo.get(a.spawn_turn_seq) : ""}` : "the harness did not record the spawning call"],
        a.model ? [null, a.model] : null,
        mine.length ? [null, mine.filter((t) => !mcpServer(t.name)).slice(0, 5).map((t) => `${t.name} ${t.calls}`).join(", ")] : null,
        servers.size ? [null, "MCP: " + [...servers].map(([n, c]) => `${n} ${c}`).join(", ")] : null,
      ].filter((x) => x && x[1]);
      const hit = svg("rect", { class: "hit", x: 0, y: y - ROW / 2, width: W, height: ROW, rx: 4, role: "button", "aria-label": `Show the spans of ${a.agent_type || "subagent"} ${shortId(a.agent_id)}` });
      hover(hit, `${a.agent_type || "subagent"} ${shortId(a.agent_id)}`, tipRows);
      hit.addEventListener("click", () => pick(a, hit));
      hit.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(a, hit); } });
      hits.append(hit);
      if (!firstHit) firstHit = [a, hit];
    } else if (r.a.row != null) {
      const a = r.a, xp = lx(a.parentLane), xl = lx(a.lane);
      lines.append(svg("path", { class: a.linked ? "branch" : "branch loose", d: `M${xl} ${y - ROW / 2} C${xl} ${y - 2} ${xp} ${y - ROW / 2 + 2} ${xp} ${y}` }));
      nodes.append(svg("circle", { class: a.spawn_error ? "join bad" : "join", cx: xp, cy: y, r: 3 }));
      text(i, [["dim", `${a.agent_type || "subagent"} ${shortId(a.agent_id)} ${a.linked ? "returned" : "ended"}`], a.spawn_error ? ["bad", "with an error"] : null]);
    }
  });

  const loose = agents.filter((a) => !a.linked).length;
  const key2 = (cls, label) => { const i = el("i", { class: cls }); return el("span", {}, i, label); };
  wrap.append(...[
    el("h2", { text: `Run graph (${plural(agents.length, "subagent")})` }),
    el("div", { class: "legend" }, key2("k-turn", "main agent turn"), key2("k-agent", "subagent, from the call that spawned it to its return"),
      loose ? key2("k-loose", "spawning call not recorded") : null),
    rows.length > shown.length ? el("div", { class: "note", text: `showing the first ${shown.length} of ${rows.length} rows` }) : null,
    el("div", { class: "waterfall graph" }, root),
    el("div", { class: "note", text: "Select a subagent for its spans." }),
    chart,
  ].filter(Boolean));
  // Start on the first subagent, so its spans show without a click.
  if (firstHit) pick(...firstHit);
  return wrap;
}

// A session can run for days, so one waterfall over all of it squashes every
// span to a sliver. The session is shown as its turns; a turn's spans get the
// waterfall, on that turn's own time axis.
function turnsView(spans) {
  const wrap = el("div", {});
  if (!spans.length) { wrap.append(el("div", { class: "empty", text: "No spans stored for this session." })); return wrap; }
  const turns = spans.filter((s) => s.kind === "turn");
  const inTurn = new Map(turns.map((t) => [t.seq, []]));
  const loose = [];
  for (const s of spans) {
    if (s.kind === "turn") continue;
    if (s.parent_seq != null && inTurn.has(s.parent_seq)) inTurn.get(s.parent_seq).push(s); else loose.push(s);
  }
  const groups = turns.map((t, i) => ({ label: `turn ${i + 1}`, turn: t, spans: inTurn.get(t.seq) }));
  if (loose.length) groups.push({ label: "outside a turn", turn: null, spans: loose });
  const rows = groups.slice().reverse().slice(0, 100).map((g) => {
    const start = g.turn ? g.turn.started_at : Math.min(...g.spans.map((s) => s.started_at));
    return {
      g, label: g.label, start, dur: g.turn ? g.turn.duration_ms : null,
      tools: g.spans.filter((s) => s.kind === "tool").length,
      inferences: g.spans.filter((s) => s.kind === "inference").length,
      errors: g.spans.filter((s) => s.error).length,
    };
  });
  const chart = el("div", { class: "waterfall" });
  const pick = (r) => chart.replaceChildren(el("h2", { text: `${r.label}, ${when(r.start)}` }), waterfall(r.g.turn, r.g.spans));
  wrap.append(
    el("h2", { text: `Turns (${turns.length})` }),
    table([
      { key: "label", label: "Turn", cls: "mono" },
      { key: "start", label: "Started", render: (r) => when(r.start) },
      { key: "dur", label: "Duration", num: true, render: (r) => (r.g.turn ? dur(r.dur) : "-") },
      { key: "inferences", label: "Inferences", num: true },
      { key: "tools", label: "Tool calls", num: true },
      { key: "errors", label: "Errors", num: true, render: (r) => (r.errors ? el("span", { class: "err", text: String(r.errors) }) : "0") },
    ], rows, pick),
    chart,
  );
  // The newest finished turn; a running one has nothing to draw yet.
  const first = rows.find((r) => r.g.turn && r.g.turn.duration_ms != null && r.g.spans.length) || rows[0];
  if (first) pick(first);
  return wrap;
}

function waterfall(turn, inner) {
  const wrap = el("div", {});
  const spans = (turn ? [turn] : []).concat(inner.slice().sort((a, b) => a.started_at - b.started_at));
  if (!spans.length) { wrap.append(el("div", { class: "empty", text: "No spans in this turn." })); return wrap; }
  const shown = spans.slice(0, 300);
  const t0 = Math.min(...shown.map((s) => s.started_at));
  const t1 = Math.max(...shown.map((s) => s.started_at + (s.duration_ms || 0)));
  const total = Math.max(1, t1 - t0);
  // The card's content width: main, less the card's padding and border.
  const ROW = 18, L = 200, T = 22, W = Math.max(560, document.getElementById("detail-body").clientWidth || 900), H = shown.length * ROW + T + 4;
  // Room on the right for the duration printed after the longest bar.
  const x = (t) => L + ((t - t0) / total) * (W - L - 72);
  const root = svg("svg", { width: W, height: H, viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Span waterfall for one turn" });
  // Time axis: five ticks from the turn's start.
  for (let i = 0; i <= 4; i++) {
    const tt = t0 + (total / 4) * i, xx = x(tt);
    root.append(svg("line", { x1: xx, x2: xx, y1: T - 4, y2: H, stroke: "currentColor", "stroke-opacity": "0.12" }));
    const lab = svg("text", { x: xx, y: 12, "text-anchor": i === 0 ? "start" : i === 4 ? "end" : "middle" });
    lab.textContent = i === 0 ? "0" : total < 4 ? "" : dur(Math.round(tt - t0));
    root.append(lab);
  }
  shown.forEach((s, i) => {
    const yy = T + i * ROW;
    const label = svg("text", { x: L - 10, y: yy + 12, "text-anchor": "end" });
    label.textContent = s.name.length > 28 ? s.name.slice(0, 27) + "…" : s.name;
    const w = Math.max(2, x(s.started_at + (s.duration_ms || 0)) - x(s.started_at));
    const bar = svg("rect", { x: x(s.started_at), y: yy + 3, width: w, height: ROW - 6, rx: 2 });
    bar.style.fill = KIND[s.kind] || "var(--other)";
    if (s.kind === "turn") bar.style.stroke = "var(--axis)";
    hover(bar, dur(s.duration_ms), [[KIND[s.kind], `${s.kind}: ${s.name}`], [null, `starts at +${dur(s.started_at - t0)}`], [null, s.error ? "reported an error" : s.sidechain ? "subagent" : "main agent"]]);
    root.append(label, bar);
    const tail = svg("text", { x: x(s.started_at) + w + 6, y: yy + 12 });
    tail.textContent = (s.error ? "! " : "") + dur(s.duration_ms);
    if (s.error) tail.style.fill = "var(--critical)";
    root.append(tail);
  });
  const legend = el("div", { class: "legend" }, ...["turn", "inference", "tool"].map((k) => { const i = el("i"); i.style.background = KIND[k]; return el("span", {}, i, k); }),
    el("span", { class: "err", text: "! error" }));
  const note = spans.length > shown.length ? el("div", { class: "note", text: `showing the first ${shown.length} of ${spans.length} spans` }) : null;
  wrap.append(legend, note || "", el("div", { class: "waterfall" }, root));
  return wrap;
}

// ---- report: the groups agent-top report prints ---------------------------------

const BY_LABEL = { harness: "Harness", model: "Model", project: "Project", day: "Day" };
const hitRate = (r) => {
  const prompt = (r.input || 0) + (r.cache_write || 0) + (r.cache_read || 0);
  return prompt > 0 ? (r.cache_read || 0) / prompt : null;
};
// What people compare first, then the token breakdown behind it.
const reportCols = () => [
  { key: "name", label: BY_LABEL[state.by], cls: "mono trunc", text: (r) => r.name },
  { key: "sessions", label: "Sessions", num: true },
  { key: "tokens", label: "Tokens", num: true, fmt: compact },
  { key: "cost_usd", label: "Cost", num: true, cls: "cost", fmt: (v, r) => usd(v) + (r.unpriced_tokens > 0 ? "+" : "") },
  { key: "co2e", label: "CO2e (est.)", num: true, cls: "est", value: (r) => fpMid(r, "co2e_g"), fmt: (v) => (v ? one(v, G) : "-"),
    csv: (r) => fpCsv(r, "co2e_g"), csvHead: ["co2e_g_p5", "co2e_g_p50", "co2e_g_p95"] },
  { key: "energy", label: "Energy (est.)", num: true, cls: "est", value: (r) => fpMid(r, "energy_wh"), fmt: (v) => (v ? one(v, WH) : "-"),
    csv: (r) => fpCsv(r, "energy_wh"), csvHead: ["energy_wh_p5", "energy_wh_p50", "energy_wh_p95"] },
  { key: "share", label: "Share of cost", num: true, cls: "share", value: (r) => (reportTotalCost > 0 ? (r.cost_usd || 0) / reportTotalCost : 0), node: (v) => meter(v, 12) },
  { key: "turns", label: "Turns", num: true },
  { key: "tool_calls", label: "Tool calls", num: true },
  { key: "input", label: "Input", num: true, fmt: compact },
  { key: "cache_write", label: "Cache write", num: true, fmt: compact },
  { key: "cache_read", label: "Cache read", num: true, fmt: compact },
  { key: "output", label: "Output", num: true, fmt: compact },
  { key: "hit", label: "Cache hit", num: true, value: hitRate, fmt: (v) => (v == null ? "-" : Math.round(v * 100) + "%") },
  { key: "unpriced_tokens", label: "Unpriced", num: true, fmt: (v) => (v > 0 ? compact(v) : "-") },
];

// ---- footprint (RFC-112): named methods, a median and a 90% interval ------------
//
// Every figure here is an estimate from /api/footprint: a median and the 5th
// and 95th percentiles. The page never shows one without the other or without
// its method.

const DOCS = "https://agenttop.dev/energy/";
const G = ["g", "kg", "t"], WH = ["Wh", "kWh", "MWh"], L = ["L", "m³", "ML"];
// A value or a range in one unit, picked by the larger figure so both ends share it.
function inUnit(lo, hi, units) {
  const [k, u] = hi >= 1e6 ? [1e6, units[2]] : hi >= 1e3 ? [1e3, units[1]] : [1, units[0]];
  const a = lo / k, b = hi / k, d = b >= 100 ? 0 : b >= 10 ? 1 : 2;
  const f = (v) => v.toLocaleString("en-US", { maximumFractionDigits: d, minimumFractionDigits: Math.min(d, 1) });
  return (Math.abs(b - a) < 1e-9 * Math.max(1, b) ? f(a) : `${f(a)}–${f(b)}`) + " " + u;
}
const one = (v, units) => inUnit(v, v, units);
const span = (q, units) => inUnit(q.p5, q.p95, units);
const fpMid = (r, k) => (r.footprint && r.footprint[k] ? r.footprint[k].p50 : null);
const fpCsv = (r, k) => (r.footprint && r.footprint[k] ? [r.footprint[k].p5, r.footprint[k].p50, r.footprint[k].p95] : ["", "", ""]);
function sumFootprints(rows) {
  const z = () => ({ p5: 0, p50: 0, p95: 0 });
  const t = { co2e_g: z(), energy_wh: z() };
  for (const r of rows) for (const k of ["co2e_g", "energy_wh"]) {
    const q = r.footprint && r.footprint[k]; if (!q) continue;
    t[k].p5 += q.p5; t[k].p50 += q.p50; t[k].p95 += q.p95;
  }
  return t;
}
const pct = (n, of) => (of > 0 ? Math.round((n / of) * 100) : 0);
// A share as text: "<1" rather than a 0 that hides a real part.
const pctText = (n, of) => (n > 0 && pct(n, of) === 0 ? "<1" : String(pct(n, of)));
const methodTokens = (f) => { const m = f.tokens_by_method; return m.table + m.time + m.price + m.none; };
const METHOD = { time: "response time", price: "list price", table: "your table", none: "unestimated" };

// The change against the window of the same length before, worded by size:
// a percentage up to 3×, a multiple beyond it.
function change(now, before, days) {
  if (!days) return { text: "Pick 7, 30 or 90 days to compare with the period before.", cls: "" };
  if (!(before > 0)) return { text: `Nothing in the ${days} days before to compare with.`, cls: "" };
  const r = now / before;
  const text = r >= 3 ? `${r.toFixed(r >= 10 ? 0 : 1)}× the ${days} days before`
    : `${r >= 1 ? "+" : "−"}${Math.abs(Math.round((r - 1) * 100))}% on the ${days} days before`;
  return { text, cls: r > 1.005 ? "up" : r < 0.995 ? "down" : "", ratio: r };
}

function footprint(d) {
  state.fp = d;
  const box = document.getElementById("footprint");
  const t = d.total;
  if (!d.sessions) { box.replaceChildren(el("div", { class: "empty", text: "No sessions in this range." })); return; }
  if (!(t.co2e_g.p95 > 0)) {
    box.replaceChildren(el("section", { class: "card" }, el("h2", { text: "Nothing to estimate" }),
      el("p", { class: "foot-note", text: "No session in this range has response timings or priced tokens, and no model is in an energy table." })));
    return;
  }
  box.replaceChildren(...headline(d), intensity(d), methods(d), byDay(d),
    el("div", { class: "grid2" }, byContext(d), el("section", { class: "card", id: "fp-shares" })),
    heaviest(d), truth(d));
  shares(d);
}

function headline(d) {
  const t = d.total, days = Number(state.range);
  const prev = d.previous && d.previous.footprint;
  const c = change(t.co2e_g.p50, prev ? prev.co2e_g.p50 : 0, days);
  const tokens = methodTokens(t);
  const kpi = (label, value, sub, extra, cls) => el("div", { class: "kpi" + (cls ? " " + cls : "") }, el("div", { class: "label", text: label }),
    el("div", { class: "value", text: value }), sub ? el("div", { class: "sub", text: sub }) : null, extra || null);
  const hero = el("div", { class: "kpi hero fp-hero" },
    el("div", { class: "label" }, "CO2e, estimated", el("span", { class: "exp", text: "Experimental" })),
    el("div", { class: "value", text: one(t.co2e_g.p50, G) }),
    el("div", { class: "sub", text: `median; 90% interval ${span(t.co2e_g, G)}` }),
    el("div", { class: "fp-change " + c.cls }, el("span", { class: "arrow", "aria-hidden": "true", text: c.cls === "up" ? "▲" : c.cls === "down" ? "▼" : "" }), c.text),
    prev && days ? el("div", { class: "sub", text: `${compact(t.responses_timed)} timed responses against ${compact(prev.responses_timed)} in the ${days} days before.` }) : null);
  const covered = tokens - t.tokens_by_method.none;
  // The headline and its comparisons first, then the other totals in a row.
  return [el("section", { class: "fp-top", "aria-label": "Footprint" }, hero, comparisons(d)),
    el("section", { class: "kpis fp-tiles", "aria-label": "Footprint totals" },
    kpi("Energy, estimated", one(t.energy_wh.p50, WH), `90%: ${span(t.energy_wh, WH)}`),
    kpi("Water, estimated", one(t.water_l.p50, L), `90%: ${span(t.water_l, L)}, most of it for generating the electricity`),
    kpi("Model time", dur(Math.round(t.inference_hours * 3600000)), `${compact(t.responses_timed)} timed responses, each capped at 10 minutes`),
    kpi("Estimated", pct(covered, tokens) + "%", `of ${compact(tokens)} tokens: ` + ["time", "price", "table"].filter((k) => t.tokens_by_method[k] > 0)
      .map((k) => `${METHOD[k]} ${pctText(t.tokens_by_method[k], tokens)}%`).join(", "), meter(tokens ? covered / tokens : 0, 24), covered < tokens ? "warn" : ""))];
}

// Each method's energy for the period on one logarithmic axis, so where they
// agree, and by how much, is the picture.
function methods(d) {
  const m = d.total.methods, tokens = methodTokens(d.total) || 1;
  const rows = [];
  if (m.time.tokens > 0) rows.push({ name: "Response time", note: `${pct(m.time.tokens, tokens)}% of tokens · the headline`, lo: m.time.energy_wh.p5, mid: m.time.energy_wh.p50, hi: m.time.energy_wh.p95, cls: "main" });
  if (m.price.tokens > 0) rows.push({ name: "List price", note: `${pct(m.price.tokens, tokens)}% of tokens · ${d.assumptions.wh_per_usd} Wh per dollar`, lo: m.price.energy_wh.p50, mid: m.price.energy_wh.p50, hi: m.price.energy_wh.p50 });
  if (m.table.tokens > 0) rows.push({ name: "Your table", note: `${pct(m.table.tokens, tokens)}% of tokens · ${d.table.path || "energy.toml"}`, lo: m.table.energy_wh.p5, mid: m.table.energy_wh.p50, hi: m.table.energy_wh.p95 });
  if (m.per_prompt_wh.high > 0) rows.push({ name: "Per chat prompt", note: "reference only · 0.24–0.34 Wh each", lo: m.per_prompt_wh.low, mid: null, hi: m.per_prompt_wh.high, cls: "ref" });
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "How the methods compare" }), el("span", { class: "note", text: "energy, log scale" })));
  if (!rows.length) return card;
  const vals = rows.flatMap((r) => [r.lo, r.hi]).filter((v) => v > 0);
  const lo = Math.pow(10, Math.floor(Math.log10(Math.min(...vals)))), hi = Math.pow(10, Math.ceil(Math.log10(Math.max(...vals))));
  const W = Math.max(320, document.getElementById("main").clientWidth - 80 || 800), RH = 46, Lp = 200, Rp = 210, T = 8, B = 26;
  const H = T + rows.length * RH + B;
  const x = (v) => Lp + (W - Lp - Rp) * (Math.log10(Math.max(v, lo)) - Math.log10(lo)) / (Math.log10(hi) - Math.log10(lo));
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Energy by method for the period, logarithmic scale" });
  const grid = svg("g", { class: "grid" }), axis = svg("g", { class: "axis" });
  for (let v = lo; v <= hi * 1.0001; v *= 10) {
    grid.append(svg("line", { x1: x(v), x2: x(v), y1: T, y2: H - B }));
    const tx = svg("text", { x: x(v), y: H - 8, "text-anchor": "middle" }); tx.textContent = one(v, WH); axis.append(tx);
  }
  root.append(grid, axis);
  rows.forEach((r, i) => {
    const y = T + i * RH + RH / 2;
    const g = svg("g", { class: "fp-method " + (r.cls || "") });
    const name = svg("text", { x: 0, y: y - 3, class: "fp-mname" }); name.textContent = r.name;
    const note = svg("text", { x: 0, y: y + 13, class: "fp-mnote" }); note.textContent = r.note;
    g.append(name, note);
    if (r.hi > r.lo) g.append(svg("rect", { class: "fp-span", x: x(r.lo), y: y - 6, width: Math.max(2, x(r.hi) - x(r.lo)), height: 12 }));
    if (r.mid != null) g.append(svg("rect", { class: "fp-mid", x: x(r.mid) - 1.5, y: y - 10, width: 3, height: 20 }));
    const val = svg("text", { x: W - Rp + 14, y: y + 4, class: "fp-mval" });
    val.textContent = r.mid != null ? one(r.mid, WH) + (r.hi > r.lo ? ` (${inUnit(r.lo, r.hi, WH)})` : "") : inUnit(r.lo, r.hi, WH);
    g.append(val);
    hover(g, r.mid != null ? one(r.mid, WH) : inUnit(r.lo, r.hi, WH), [[null, r.name], [null, r.note], ...(r.hi > r.lo ? [[null, `90%: ${inUnit(r.lo, r.hi, WH)}`]] : [])]);
    root.append(g);
  });
  const t = d.total.methods.time, p = d.total.methods.price;
  const agree = t.tokens > 0 && p.tokens > 0 && t.tokens === p.tokens && t.energy_wh.p50 > 0 && p.energy_wh.p50 > 0
    ? Math.max(t.energy_wh.p50, p.energy_wh.p50) / Math.min(t.energy_wh.p50, p.energy_wh.p50) : null;
  card.append(el("div", { class: "chart" }, root), el("p", { class: "foot-note" },
    agree ? `Over the same sessions, response time and list price agree within ${agree.toFixed(1)}×. ` : "",
    "The per-prompt figures describe a chat prompt of a few hundred tokens, not an agent response that re-reads its whole context. ",
    el("a", { href: DOCS, target: "_blank", rel: "noopener", text: "How each method works" })));
  return card;
}

// One bar per day at the median, with a whisker from the 5th to the 95th
// percentile. A timed session is spread over the days its responses ran.
function byDay(d) {
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "CO2e by day" }),
    el("div", { class: "legend" }, el("span", {}, el("i", { class: "k-mid" }), "median"), el("span", {}, el("i", { class: "k-whisk" }), "90% interval"))));
  const pts = d.by_day.filter((r) => r.co2e_g.p95 > 0);
  if (!pts.length) { card.append(el("div", { class: "empty", text: "Nothing estimated in this range." })); return card; }
  const days = Number(state.range);
  const first = days ? Date.parse(new Date(Date.now() - (days - 1) * DAY).toISOString().slice(0, 10) + "T00:00:00Z") : Date.parse(pts[0].name + "T00:00:00Z");
  const last = Date.parse(new Date().toISOString().slice(0, 10) + "T00:00:00Z");
  const by = new Map(pts.map((r) => [r.name, r]));
  const all = []; for (let t = first; t <= last; t += DAY) all.push(new Date(t).toISOString().slice(0, 10));
  const maxV = Math.max(...pts.map((r) => r.co2e_g.p95));
  const [k, unit] = maxV >= 1e6 ? [1e6, "t"] : maxV >= 1e3 ? [1e3, "kg"] : [1, "g"];
  const stepV = niceStep(maxV / k), ticks = Math.max(1, Math.ceil(maxV / k / stepV)), max = stepV * ticks;
  const W = Math.max(320, document.getElementById("main").clientWidth - 80 || 800), H = 240, Lp = 56, R = 8, T = 10, B = 28;
  const band = (W - Lp - R) / all.length, bw = Math.max(2, Math.min(18, band - 4));
  const y = (v) => T + (H - T - B) * (1 - v / k / max);
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Estimated CO2e by day, median with a 90% interval" });
  const grid = svg("g", { class: "grid" }), axis = svg("g", { class: "axis" });
  for (let i = 0; i <= ticks; i++) {
    const v = stepV * i * k;
    if (i > 0) grid.append(svg("line", { x1: Lp, x2: W - R, y1: y(v), y2: y(v) }));
    const tx = svg("text", { x: Lp - 8, y: y(v) + 4, "text-anchor": "end" }); tx.textContent = `${+(stepV * i).toFixed(2)} ${unit}`; axis.append(tx);
  }
  const step = Math.ceil(all.length / Math.max(1, Math.floor((W - Lp - R) / 72)));
  all.forEach((dd, i) => { if (i % step) return; const tx = svg("text", { x: Lp + band * i + band / 2, y: H - 8, "text-anchor": "middle" }); tx.textContent = dd.slice(5); axis.append(tx); });
  root.append(grid, axis);
  all.forEach((dd, i) => {
    const r = by.get(dd); if (!r) return;
    const cx = Lp + band * i + band / 2, x0 = cx - bw / 2;
    const g = svg("g", { class: "fp-day" });
    const top = y(r.co2e_g.p50), rad = Math.min(3, bw / 2);
    g.append(svg("path", { class: "fp-bar", d: `M${x0},${y(0)} V${top + rad} Q${x0},${top} ${x0 + rad},${top} H${x0 + bw - rad} Q${x0 + bw},${top} ${x0 + bw},${top + rad} V${y(0)} Z` }));
    const cap = Math.min(5, bw / 2);
    g.append(svg("path", { class: "fp-whisk", d: `M${cx},${y(r.co2e_g.p5)} V${y(r.co2e_g.p95)} M${cx - cap},${y(r.co2e_g.p95)} H${cx + cap} M${cx - cap},${y(r.co2e_g.p5)} H${cx + cap}` }));
    g.append(svg("rect", { x: Lp + band * i, y: T, width: band, height: H - T - B, fill: "transparent" }));
    hover(g, one(r.co2e_g.p50, G), [[null, dd], [null, `90%: ${span(r.co2e_g, G)}`], [null, `${one(r.energy_wh.p50, WH)}, ${dur(Math.round(r.inference_hours * 3600000))} of model time`]]);
    root.append(g);
  });
  root.append(svg("line", { class: "base", x1: Lp, x2: W - R, y1: y(0), y2: y(0) }));
  card.append(el("div", { class: "chart" }, root), el("p", { class: "foot-note", text: "Every day shares the same assumptions, so their intervals rise and fall together: a day twice as high is twice as much work, whatever the true figure." }));
  return card;
}

// Shares of the median by model, project or harness. When one method covers
// every session, the shares hold whatever its coefficient turns out to be.
function shares(d) {
  const card = document.getElementById("fp-shares");
  if (!card) return;
  const list = { model: d.by_model, project: d.by_project, harness: d.by_harness }[state.share] || [];
  const total = d.total.co2e_g.p50 || 1;
  const seg = el("div", { class: "seg", role: "radiogroup", "aria-label": "Share by" }, ...["model", "project", "harness"].map((k) =>
    el("button", { type: "button", role: "radio", "data-share": k, "aria-checked": String(state.share === k), text: k[0].toUpperCase() + k.slice(1) })));
  const rows = list.filter((r) => r.co2e_g.p50 > 0).slice(0, 10).map((r) => {
    const fill = el("div", { class: "fill" }); fill.style.width = Math.max(0.5, (r.co2e_g.p50 / total) * 100) + "%";
    const row = el("div", { class: "row" }, el("div", { class: "name", text: r.name, title: r.name }),
      el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: `${pct(r.co2e_g.p50, total)}%` })));
    hover(row, one(r.co2e_g.p50, G), [[null, r.name], [null, `90%: ${span(r.co2e_g, G)}`], [null, `${r.sessions} sessions, ${usd(r.cost_usd)} at list price`]]);
    return row;
  });
  card.replaceChildren(el("div", { class: "card-head" }, el("h2", { text: "Where it comes from" }), seg),
    rows.length ? el("div", { class: "bars" }, ...rows) : el("div", { class: "empty", text: "Nothing estimated in this range." }),
    el("p", { class: "foot-note", text: "Share of the median CO2e, top 10." }));
}

function heaviest(d) {
  const cols = [
    { key: "project", label: "Project", cls: "mono trunc", render: (r) => r.project || "unknown" },
    { key: "model", label: "Model", cls: "mono trunc", render: (r) => r.model || "-" },
    { key: "co2e", label: "CO2e", num: true, cls: "est", render: (r) => one(r.footprint.co2e_g.p50, G) + (r.method === "time" ? "" : ` (${METHOD[r.method]})`) },
    { key: "time", label: "Model time", num: true, render: (r) => (r.footprint.inference_hours > 0 ? dur(Math.round(r.footprint.inference_hours * 3600000)) : "-") },
    { key: "day", label: "Last active", render: (r) => new Date(r.last_activity).toISOString().slice(5, 10) },
  ];
  const open = (r) => { history.pushState(null, "", `#s/${encodeURIComponent(r.harness)}/${encodeURIComponent(r.session_id)}`); route(false); };
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Heaviest sessions" }), el("span", { class: "note", text: "median CO2e, top 10" })),
    d.top_sessions.length ? table(cols, d.top_sessions, open) : el("div", { class: "empty", text: "No sessions in this range." }),
    el("p", { class: "foot-note", text: "Estimated by response time unless marked. Open a session for its run graph and context timeline." }));
}

// Comparisons at the median, with the interval, drawn only when the interval
// is within 5×: wider than that, any comparison claims more than is known.
// The home page's comparison icons, as [tag, attrs] lists; "soft" is the fill.
const CMP_CAR = [["path", { class: "soft", d: "M6 34h40v6H6z" }], ["path", { d: "M6 34h40v6H6zM12 34l6-10h16l6 10" }],
  ["circle", { class: "hole", cx: 15, cy: 41, r: 4 }], ["circle", { class: "hole", cx: 37, cy: 41, r: 4 }]];
const CMP_TREE = [["path", { d: "M26 46V30" }], ["circle", { class: "soft", cx: 26, cy: 20, r: 12 }], ["circle", { cx: 26, cy: 20, r: 12 }], ["path", { d: "M14 46h24" }]];
const CMP_ICE = [["path", { d: "M2 38c6-3 10 3 16 0s10-3 16 0 10 3 16 0" }], ["path", { class: "soft", d: "M10 32l6-14 10 4 8-8 8 18z" }], ["path", { d: "M10 32l6-14 10 4 8-8 8 18z" }]];
function cmpIcon(parts) {
  const s = svg("svg", { class: "cmp-icon", viewBox: "0 0 52 52", "aria-hidden": "true" });
  for (const [tag, attrs] of parts) s.append(svg(tag, attrs));
  return s;
}

function comparisons(d) {
  const q = d.total.co2e_g;
  const card = el("section", { class: "card fp-equiv" }, el("div", { class: "card-head" }, el("h2", { text: "Put another way" }), el("span", { class: "note", text: "at the median" })));
  if (!(q.p5 > 0) || q.p95 / q.p5 > 5) {
    card.append(el("p", { class: "foot-note", text: "The interval is wider than 5×, so no comparison is drawn." }));
    return card;
  }
  const kg = (v) => v / 1000;
  // Two significant figures below 10, so a small figure never reads as 0.
  const fmt = (v) => (v >= 100 ? Math.round(v).toLocaleString("en-US") : v >= 10 ? v.toFixed(0) : String(Number(v.toPrecision(2))));
  // A seedling takes up 60 kg over 10 years; below one seedling, say how many
  // days of one seedling's growth it takes.
  const seedlings = kg(q.p50) / 60 >= 1;
  const items = [
    { value: (g) => kg(g) / 0.2442, unit: "km", what: "driven in an average petrol car", src: "EPA: 393 g CO2 per mile" },
    seedlings
      ? { value: (g) => kg(g) / 60, unit: "seedlings", what: "of urban trees grown for 10 years to take it back", src: "EPA: 60 kg CO2 per seedling over 10 years" }
      : { value: (g) => kg(g) / (60 / 3652.5), unit: "days", what: "of one urban tree seedling's growth to take it back", src: "EPA: 60 kg CO2 per seedling over 10 years" },
    { value: (g) => (kg(g) / 1000) * 3 / 0.06237, unit: "A4 sheets", what: "of September Arctic sea ice lost", src: "Notz and Stroeve 2016: 3 m² per tonne" },
  ];
  const icons = [CMP_CAR, CMP_TREE, CMP_ICE];
  card.append(el("div", { class: "fp-compare" }, ...items.map((it, i) =>
    el("div", { class: "fp-cmp fp-cmp-icon" }, cmpIcon(icons[i]),
      el("div", {}, el("div", { class: "fp-cmp-v" }, fmt(it.value(q.p50)), el("span", { text: " " + it.unit })),
        el("div", { class: "fp-cmp-w", text: it.what }),
        el("div", { class: "fp-cmp-r", text: `${fmt(it.value(q.p5))}–${fmt(it.value(q.p95))} ${it.unit} · ${it.src}` }))))));
  return card;
}

// What is counted, what is assumed and what is left out, in that order.
function truth(d) {
  const t = d.total, a = d.assumptions, p = a.request_power_kw;
  const col = (title, cls, items) => el("div", { class: "fp-truth-col " + cls }, el("h3", { text: title }), el("ul", {}, ...items.map((i) => el("li", { text: i }))));
  const tokens = methodTokens(t);
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Exact, estimated and left out" })),
    el("div", { class: "fp-truth" },
      col("Counted exactly", "exact", [
        `${compact(t.responses_timed)} timed responses, ${dur(Math.round(t.inference_hours * 3600000))} of model time`,
        `${compact(tokens)} tokens in ${plural(t.sessions, "session")}`,
        "Each response from submission to its last block, capped at 10 minutes",
      ]),
      col("Estimated", "est", [
        `${p.p5.toFixed(2)}–${p.p95.toFixed(2)} kW per request before PUE: ${a.node} (Jegham et al. 2025)`,
        "Host assumed from the model's maker: Claude on AWS, GPT on Azure, DeepSeek on its own; PUE, grid and water from the same paper",
        `${a.wh_per_usd} Wh per list-price dollar for sessions with no timings`,
        ...(d.table.usable ? [`Models in ${d.table.path} use your table instead`] : []),
      ]),
      col("Left out", "out", ["Training the models", "Manufacturing the hardware", "Idle capacity held in reserve", "This machine and the network"])),
    el("p", { class: "foot-note" }, "Every figure is an estimate; the method and its sources are on the ",
      el("a", { href: DOCS, target: "_blank", rel: "noopener", text: "energy page" }), ". ",
      el("code", { text: "agent-top report --energy --json" }), " gives the same numbers."));
}

// ---- insights: context ---------------------------------------------------------

// The Context view (RFC-113): the context timelines of every session in the
// filter, together. Sizes are the harness's own counts; the split into tool,
// MCP and other is the context ledger's estimate.

const TRIGGER = [["auto", "var(--h2)", "automatic"], ["manual", "var(--h3)", "manual"], ["inferred", "var(--h5)", "inferred"], ["other", "var(--other)", "trigger not recorded"]];
const openKey = (r) => { history.pushState(null, "", `#s/${encodeURIComponent(r.harness)}/${encodeURIComponent(r.session_id)}`); route(false); };
const kpiTile = (label, value, sub, extra, cls) => el("div", { class: "kpi" + (cls ? " " + cls : "") }, el("div", { class: "label", text: label }),
  el("div", { class: "value", text: value }), sub ? el("div", { class: "sub", text: sub }) : null, extra || null);
// A legend key in a colour, set through the style object: the page's CSP
// refuses style attributes.
const swatch = (color) => { const i = el("i"); i.style.background = color; return i; };
const tokensText = (n) => (n == null ? "-" : compact(n));
const shareText = (n, of) => `${pctText(n, of)}%`;

function contextInsights(d) {
  state.ctx = d;
  const box = document.getElementById("context");
  if (!d.sessions) { box.replaceChildren(el("div", { class: "empty", text: "No sessions in this range." })); return; }
  if (!d.with_timeline) {
    box.replaceChildren(el("section", { class: "card" }, el("h2", { text: "No context recorded" }),
      el("p", { class: "foot-note", text: "No session in this range has a context timeline. Claude Code, Codex and OpenCode record one; Gemini CLI and Kodelet do not." })));
    return;
  }
  box.replaceChildren(ctxHeadline(d), el("div", { class: "grid2" }, ctxPeaks(d), ctxFill(d)), ctxDays(d),
    el("div", { class: "grid2" }, ctxReread(d), ctxAgents(d)), el("section", { class: "card", id: "ctx-groups" }), ctxHeaviest(d));
  ctxGroups(d);
}

function ctxHeadline(d) {
  const t = d.totals, c = d.compactions, cost = d.reread_cost;
  const missing = d.coverage.filter((h) => h.with_timeline < h.sessions);
  const hero = el("div", { class: "kpi hero" },
    el("div", { class: "label", text: "Context tokens re-read" }),
    el("div", { class: "value", text: compact(t.reread) }),
    el("div", { class: "sub", text: `the whole context, read again at each of ${t.responses.toLocaleString("en-US")} responses` }),
    el("div", { class: "fp-change", text: `${shareText(t.cache_read, t.reread)} of it from the prompt cache` }),
    cost.cache_read_usd > 0 ? el("div", { class: "sub", text: `${usd(cost.cache_read_usd)} in cache reads at list price; ${usd(cost.uncached_usd)} if every one had been read uncached.` }) : null);
  return el("section", { class: "kpis fp-kpis", "aria-label": "Context totals" }, hero,
    kpiTile("Largest context", tokensText(t.peak), `median session peak ${tokensText(t.median_peak)} tokens`),
    kpiTile("Compactions", c.total.toLocaleString("en-US"), c.total ? `in ${plural(c.sessions, "session")}; ` + TRIGGER.filter(([k]) => c[k] > 0).map(([k, , w]) => `${c[k]} ${w}`).join(", ") : "none in this range"),
    kpiTile("Growth per response", tokensText(t.growth != null ? Math.round(t.growth) : null), "tokens added to the context at each response, on average"),
    kpiTile("Recorded", shareText(d.with_timeline, d.sessions), `${d.with_timeline} of ${plural(d.sessions, "session")} have a context timeline` +
      (missing.length ? `; not recorded: ${missing.map((h) => `${h.harness} ${h.sessions - h.with_timeline}`).join(", ")}` : ""),
      meter(d.with_timeline / d.sessions, 24), d.with_timeline < d.sessions ? "warn" : ""));
}

// Sessions by their largest context, with how many of each compacted.
function ctxPeaks(d) {
  const max = Math.max(...d.peaks.map((p) => p.sessions), 1);
  const rows = d.peaks.map((p) => {
    const lane = el("div", { class: "lane split" });
    const done = el("div", { class: "fill" }); done.style.width = (p.compacted / max) * 100 + "%";
    const rest = el("div", { class: "fill light" }); rest.style.width = ((p.sessions - p.compacted) / max) * 100 + "%";
    lane.append(done, rest);
    const row = el("div", { class: "row" }, el("div", { class: "name", text: p.bucket }),
      el("div", { class: "track" }, lane, el("span", { class: "val", text: p.sessions ? `${p.sessions}` : "-" })));
    hover(row, plural(p.sessions, "session"), [[null, `largest context ${p.bucket} tokens`], ["var(--accent)", `${p.compacted} compacted`], ["var(--ramp-3)", `${p.sessions - p.compacted} did not`]]);
    return row;
  });
  const w = d.window;
  return el("section", { class: "card" },
    el("div", { class: "card-head" }, el("h2", { text: "Largest context per session" }),
      el("div", { class: "legend" }, el("span", {}, swatch("var(--accent)"), "compacted"), el("span", {}, swatch("var(--ramp-3)"), "did not"))),
    el("div", { class: "bars" }, ...rows),
    el("p", { class: "foot-note", text: w.sessions
      ? `${w.sessions} sessions report their model's window: their median peak is ${w.median_pct}% of it, and ${w.near_full} came within 10% of it.`
      : "Main agent's context. No harness here reports the model's window, and agent-top does not look it up by model." }));
}

// The ledger's split of every response's context, and the tools and MCP
// servers that held the most of it before compactions.
function ctxFill(d) {
  const t = d.totals, all = t.tool + t.mcp + t.other || 1;
  const stack = el("div", { class: "stack", role: "img", "aria-label": `tool results ${shareText(t.tool, all)}, MCP results ${shareText(t.mcp, all)}, prompts and replies ${shareText(t.other, all)}` });
  for (const k of ["tool", "mcp", "other"]) {
    if (!t[k]) continue;
    const s = el("i"); s.style.width = (t[k] / all) * 100 + "%"; s.style.background = ORIGIN[k][0];
    hover(s, shareText(t[k], all), [[ORIGIN[k][0], ORIGIN[k][1]], [null, `${compact(t[k])} tokens re-read`]]);
    stack.append(s);
  }
  const legend = el("div", { class: "legend" }, ...["tool", "mcp", "other"].map((k) => el("span", {}, swatch(ORIGIN[k][0]), `${ORIGIN[k][1]} ${shareText(t[k], all)}`)));
  const top = d.sources;
  const max = Math.max(...top.map((s) => s.tokens), 1);
  const rows = top.map((s) => {
    const fill = el("div", { class: "fill" }); fill.style.width = Math.max(0.5, (s.tokens / max) * 100) + "%"; fill.style.background = ORIGIN[s.origin][0];
    const name = s.origin === "mcp" ? "mcp " + s.name : s.name;
    const row = el("div", { class: "row" }, el("div", { class: "name", text: name, title: name }),
      el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: compact(s.tokens) })));
    hover(row, compact(s.tokens) + " tokens", [[ORIGIN[s.origin][0], name], [null, `in the context before ${plural(s.compactions, "compaction")}`]]);
    return row;
  });
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "What fills the context" }), el("span", { class: "note", text: "estimated" })),
    stack, legend,
    rows.length ? el("div", { class: "bars ctx-top" }, el("h3", { text: "Tools and MCP servers before compactions" }), ...rows)
      : el("p", { class: "foot-note", text: "No compaction in this range, so no tool is named." }),
    el("p", { class: "foot-note", text: "Share of every response's context, summed. Prompts and replies include the system prompt and the tool definitions the harness sends." }));
}

// Compactions per day, stacked by how they were triggered.
function ctxDays(d) {
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Compactions by day" }),
    el("div", { class: "legend" }, ...TRIGGER.filter(([k]) => d.compactions[k] > 0).map(([, c, w]) => el("span", {}, swatch(c), w)))));
  const pts = d.by_day;
  if (!pts.length) { card.append(el("div", { class: "empty", text: "No compaction in this range." })); return card; }
  const days = Number(state.range);
  const first = days ? Date.parse(new Date(Date.now() - (days - 1) * DAY).toISOString().slice(0, 10) + "T00:00:00Z") : Date.parse(pts[0].day + "T00:00:00Z");
  const last = Date.parse(new Date().toISOString().slice(0, 10) + "T00:00:00Z");
  const by = new Map(pts.map((r) => [r.day, r]));
  const all = []; for (let t = first; t <= last; t += DAY) all.push(new Date(t).toISOString().slice(0, 10));
  const tot = (r) => TRIGGER.reduce((a, [k]) => a + r[k], 0);
  const maxV = Math.max(...pts.map(tot), 1);
  const stepV = Math.max(1, niceStep(maxV)), ticks = Math.max(1, Math.ceil(maxV / stepV)), max = stepV * ticks;
  const W = Math.max(320, document.getElementById("main").clientWidth - 80 || 800), H = 200, Lp = 40, R = 8, T = 10, B = 28;
  const band = (W - Lp - R) / all.length, bw = Math.max(2, Math.min(18, band - 4));
  const y = (v) => T + (H - T - B) * (1 - v / max);
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Compactions by day, by trigger" });
  const grid = svg("g", { class: "grid" }), axis = svg("g", { class: "axis" });
  for (let i = 0; i <= ticks; i++) {
    const v = stepV * i;
    if (i > 0) grid.append(svg("line", { x1: Lp, x2: W - R, y1: y(v), y2: y(v) }));
    const tx = svg("text", { x: Lp - 8, y: y(v) + 4, "text-anchor": "end" }); tx.textContent = String(v); axis.append(tx);
  }
  const step = Math.ceil(all.length / Math.max(1, Math.floor((W - Lp - R) / 72)));
  all.forEach((dd, i) => { if (i % step) return; const tx = svg("text", { x: Lp + band * i + band / 2, y: H - 8, "text-anchor": "middle" }); tx.textContent = dd.slice(5); axis.append(tx); });
  root.append(grid, axis);
  all.forEach((dd, i) => {
    const r = by.get(dd); if (!r) return;
    const x0 = Lp + band * i + (band - bw) / 2;
    const g = svg("g", { class: "fp-day" });
    let acc = 0;
    for (const [k, c] of TRIGGER) {
      if (!r[k]) continue;
      // A 2px gap of the card between stacked segments.
      g.append(svg("rect", { x: x0, y: y(acc + r[k]), width: bw, height: Math.max(1, y(acc) - y(acc + r[k]) - (acc ? 2 : 0)), fill: c }));
      acc += r[k];
    }
    g.append(svg("rect", { x: Lp + band * i, y: T, width: band, height: H - T - B, fill: "transparent" }));
    const drop = r.paired_before > 0 ? `${compact(r.paired_before)} → ${compact(r.after_tokens)} tokens` : `${compact(r.before_tokens)} tokens before`;
    hover(g, plural(tot(r), "compaction"), [[null, dd], ...TRIGGER.filter(([k]) => r[k] > 0).map(([k, c, w]) => [c, `${r[k]} ${w}`]), [null, drop]]);
    root.append(g);
  });
  root.append(svg("line", { class: "base", x1: Lp, x2: W - R, y1: y(0), y2: y(0) }));
  const c = d.compactions;
  card.append(el("div", { class: "chart" }, root), el("p", { class: "foot-note", text: c.with_after
    ? `On average a compaction took the context from ${compact(c.before_tokens / c.with_after)} to ${compact(c.after_tokens / c.with_after)} tokens. Inferred compactions are where the prompt halved and the harness recorded none.`
    : "Inferred compactions are where the prompt halved and the harness recorded none." }));
  return card;
}

// What carrying the context costs: cache reads at list price, against the
// same tokens read uncached.
function ctxReread(d) {
  const c = d.reread_cost;
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Cost of re-reading" }), el("span", { class: "note", text: "list price" })));
  if (!(c.uncached_usd > 0)) { card.append(el("p", { class: "foot-note", text: "No priced cache reads in this range." })); return card; }
  const max = c.uncached_usd;
  const bar = (name, v, light) => {
    const fill = el("div", { class: "fill" + (light ? " light" : "") }); fill.style.width = Math.max(0.5, (v / max) * 100) + "%";
    return el("div", { class: "row" }, el("div", { class: "name", text: name }), el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: usd(v) })));
  };
  card.append(el("div", { class: "bars" }, bar("cache reads", c.cache_read_usd), bar("read uncached", c.uncached_usd, true)),
    el("p", { class: "ctx-big" }, el("strong", { text: usd(c.uncached_usd - c.cache_read_usd) }), ` saved by the prompt cache: reading the same tokens uncached would have cost ${(c.uncached_usd / Math.max(c.cache_read_usd, 1e-9)).toFixed(0)}× as much.`),
    el("p", { class: "foot-note", text: "The sessions' cache-read tokens at their model's cache-read and input prices." +
      (c.unpriced_tokens > 0 ? ` ${compact(c.unpriced_tokens)} cache-read tokens of unpriced models are left out.` : "") }));
  return card;
}

function ctxAgents(d) {
  const m = d.agents.main, s = d.agents.subagents, all = m.reread + s.reread || 1;
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Main agent and subagents" })));
  const row = (name, a, color) => {
    const fill = el("div", { class: "fill" }); fill.style.width = Math.max(0.5, (a.reread / all) * 100) + "%"; fill.style.background = color;
    const r = el("div", { class: "row" }, el("div", { class: "name", text: name }), el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: shareText(a.reread, all) })));
    hover(r, compact(a.reread) + " tokens re-read", [[color, name], [null, `${a.responses.toLocaleString("en-US")} responses`]]);
    return r;
  };
  card.append(el("div", { class: "bars" }, row("main agents", m, "var(--accent)"), row("subagents", s, "var(--h3)")),
    el("p", { class: "foot-note", text: s.agents
      ? `${plural(s.agents, "subagent")} answered ${s.responses.toLocaleString("en-US")} responses, ${shareText(s.responses, m.responses + s.responses)} of all. A subagent starts with an empty context, so its share of tokens re-read is smaller than its share of responses.`
      : "No subagent has a context timeline in this range." }));
  return card;
}

// By model or project: how fast each fills, and how often it compacts.
function ctxGroups(d) {
  const card = document.getElementById("ctx-groups");
  if (!card) return;
  const list = state.ctxBy === "project" ? d.by_project : d.by_model;
  const seg = el("div", { class: "seg", role: "radiogroup", "aria-label": "Group by" }, ...["model", "project"].map((k) =>
    el("button", { type: "button", role: "radio", "data-ctx-by": k, "aria-checked": String(state.ctxBy === k), text: k[0].toUpperCase() + k.slice(1) })));
  const cols = [
    { key: "name", label: state.ctxBy === "project" ? "Project" : "Model", cls: "mono trunc" },
    { key: "sessions", label: "Sessions", num: true },
    { key: "responses", label: "Responses", num: true, render: (r) => r.responses.toLocaleString("en-US") },
    { key: "median_peak", label: "Median peak", num: true, render: (r) => tokensText(r.median_peak) },
    { key: "growth", label: "Added per response", num: true, render: (r) => tokensText(r.growth != null ? Math.round(r.growth) : null) },
    { key: "rpc", label: "Responses per compaction", num: true, render: (r) => (r.responses_per_compaction != null ? Math.round(r.responses_per_compaction).toLocaleString("en-US") : "none") },
    { key: "cache_share", label: "From cache", num: true, render: (r) => (r.cache_share != null ? shareText(r.cache_share, 1) : "-") },
    { key: "reread", label: "Re-read", num: true, render: (r) => compact(r.reread) },
  ];
  card.replaceChildren(el("div", { class: "card-head" }, el("h2", { text: "How fast context fills" }), seg),
    list.length ? table(cols, list) : el("div", { class: "empty", text: "Nothing recorded in this range." }),
    el("p", { class: "foot-note", text: "Added per response is the mean rise from one response to the next; a fall is a compaction and is not counted. Top 12 by tokens re-read." }));
}

function ctxHeaviest(d) {
  const cols = [
    { key: "project", label: "Project", cls: "mono trunc", render: (r) => r.project || "unknown" },
    { key: "model", label: "Model", cls: "mono trunc", render: (r) => r.model || "-" },
    { key: "reread", label: "Re-read", num: true, render: (r) => compact(r.reread) },
    { key: "peak", label: "Largest", num: true, render: (r) => compact(r.peak) + (r.window ? ` (${Math.round((r.peak / r.window) * 100)}%)` : "") },
    { key: "responses", label: "Responses", num: true, render: (r) => r.responses.toLocaleString("en-US") },
    { key: "compactions", label: "Compactions", num: true },
    { key: "tools", label: "Tool results", num: true, render: (r) => shareText(r.tool + r.mcp, r.tool + r.mcp + r.other) },
  ];
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Heaviest sessions" }), el("span", { class: "note", text: "tokens re-read, top 10" })),
    table(cols, d.top_sessions, openKey),
    el("p", { class: "foot-note", text: "Open a session for its context timeline and what filled it before each compaction." }));
}

// ---- insights: footprint additions ---------------------------------------------

// CO2e per unit of work, against the period before. All the figures share one
// set of factors, so a ratio of medians compares fairly.
function intensity(d) {
  const t = d.total, prev = d.previous, days = Number(state.range);
  const tm = t.methods.time;
  const items = [
    { label: "per response", now: tm.tokens > 0 && t.responses_timed ? tm.co2e_g.p50 / t.responses_timed : null,
      before: prev && prev.footprint.methods.time.tokens > 0 && prev.footprint.responses_timed ? prev.footprint.methods.time.co2e_g.p50 / prev.footprint.responses_timed : null, note: "timed responses" },
    { label: "per hour of model time", now: tm.tokens > 0 && t.inference_hours ? tm.co2e_g.p50 / t.inference_hours : null,
      before: prev && prev.footprint.inference_hours ? prev.footprint.methods.time.co2e_g.p50 / prev.footprint.inference_hours : null, note: "response time method" },
    { label: "per session", now: t.co2e_g.p50 / Math.max(1, d.sessions), before: prev && prev.sessions ? prev.footprint.co2e_g.p50 / prev.sessions : null },
    { label: "per list-price dollar", now: d.cost_usd > 0 ? t.co2e_g.p50 / d.cost_usd : null, before: prev && prev.cost_usd > 0 ? prev.footprint.co2e_g.p50 / prev.cost_usd : null },
    { label: "per million tokens", now: d.tokens > 0 ? (t.co2e_g.p50 / d.tokens) * 1e6 : null, before: prev && prev.tokens > 0 ? (prev.footprint.co2e_g.p50 / prev.tokens) * 1e6 : null },
  ].filter((i) => i.now != null && i.now > 0);
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "CO2e per unit of work" }), el("span", { class: "note", text: "median" })));
  card.append(el("div", { class: "fp-compare fp-intensity" }, ...items.map((i) => {
    const c = i.before > 0 && days ? change(i.now, i.before, days) : null;
    return el("div", { class: "fp-cmp" }, el("div", { class: "fp-cmp-v", text: one(i.now, G) }), el("div", { class: "fp-cmp-w", text: i.label }),
      el("div", { class: "fp-cmp-r " + (c ? "fp-delta " + c.cls : ""), text: c ? c.text : i.note || "" }));
  })), el("p", { class: "foot-note", text: "A busier period with the same intensity did the same work per gram. Lower is better." }));
  return card;
}

// The response-time footprint by the context each response carried.
function byContext(d) {
  const b = d.by_context;
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "By context size" }), el("span", { class: "note", text: "median CO2e" })));
  const total = b.buckets.reduce((a, r) => a + r.co2e_g.p50, 0);
  if (!(total > 0)) { card.append(el("p", { class: "foot-note", text: "No timed response in this range could be paired with its context." })); return card; }
  const max = Math.max(...b.buckets.map((r) => r.co2e_g.p50));
  card.append(el("div", { class: "bars" }, ...b.buckets.map((r) => {
    const fill = el("div", { class: "fill" }); fill.style.width = (r.co2e_g.p50 > 0 ? Math.max(0.5, (r.co2e_g.p50 / max) * 100) : 0) + "%";
    const row = el("div", { class: "row" }, el("div", { class: "name", text: r.bucket }),
      el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: r.co2e_g.p50 > 0 ? `${pct(r.co2e_g.p50, total)}%` : "-" })));
    hover(row, one(r.co2e_g.p50, G), [[null, `context ${r.bucket} tokens`], [null, `90%: ${span(r.co2e_g, G)}`], [null, `${r.responses.toLocaleString("en-US")} responses, ${one(r.energy_wh.p50, WH)}`]]);
    return row;
  })));
  const left = [];
  // A remainder under 1% of what is shown is rounding, not a gap.
  if (b.unpaired.co2e_g.p50 > total / 100) left.push(`${one(b.unpaired.co2e_g.p50, G)} of timed responses with no context recorded`);
  if (b.other_methods.co2e_g.p50 > total / 100) left.push(`${one(b.other_methods.co2e_g.p50, G)} estimated by list price or your table`);
  card.append(el("p", { class: "foot-note", text: "Each timed response's share of its session, by the context it carried. A long context makes each response slower, so it weighs more." +
    (left.length ? ` Not shown: ${left.join("; ")}.` : "") }));
  return card;
}

const cellValue = (c, r) => (c.value ? c.value(r) : r[c.key]);

let reportRows = [], reportTotalCost = 0;
function report(rows) {
  reportRows = rows;
  reportTotalCost = rows.reduce((n, r) => n + (r.cost_usd || 0), 0);
  const box = document.getElementById("report");
  if (!rows.length) { box.replaceChildren(el("div", { class: "empty", text: "No sessions in this range." })); return; }
  const cols = reportCols();
  const sort = state.sort;
  const sorted = rows.slice();
  if (sort) {
    const c = cols.find((x) => x.key === sort.key);
    if (c) sorted.sort((a, b) => {
      const va = cellValue(c, a), vb = cellValue(c, b);
      const d = c.num ? (va ?? -1) - (vb ?? -1) : String(va).localeCompare(String(vb));
      return sort.desc ? -d : d;
    });
  }
  const total = { name: "total" };
  for (const c of cols) if (c.num && !c.value) total[c.key] = rows.reduce((n, r) => n + (Number(r[c.key]) || 0), 0);
  total.footprint = sumFootprints(rows);
  const show = (c, r) => {
    const v = cellValue(c, r);
    return c.fmt ? c.fmt(v, r) : c.num ? Number(v || 0).toLocaleString("en-US") : v == null ? "" : String(v);
  };
  const head = el("tr", {}, ...cols.map((c) => {
    const on = sort && sort.key === c.key;
    const b = el("button", { type: "button", class: "sort", text: c.label + (on ? (sort.desc ? " ↓" : " ↑") : ""),
      onclick: () => { state.sort = { key: c.key, desc: on ? !sort.desc : c.num }; report(reportRows); } });
    return el("th", { class: c.num ? "num" : "", "aria-sort": on ? (sort.desc ? "descending" : "ascending") : "none" }, b);
  }));
  const cell = (c, r, total) => {
    const td = el("td", { class: [c.num ? "num" : "", c.cls || ""].join(" ").trim() });
    if (c.node) td.append(c.node(cellValue(c, r)));
    else if (c.key === "name" && state.by === "harness" && !total) td.append(pill(r.name));
    else td.textContent = show(c, r);
    return td;
  };
  const row = (r, cls) => el("tr", cls ? { class: cls } : {}, ...cols.map((c) => cell(c, r, cls === "total")));
  box.replaceChildren(el("div", { class: "table-wrap" }, el("table", { class: "report" },
    el("thead", {}, head), el("tbody", {}, ...sorted.map((r) => row(r))), el("tfoot", {}, row(total, "total")))));
}

// The report as CSV, with raw numbers rather than the rounded ones shown.
function reportCsv() {
  const cols = reportCols();
  const cell = (v) => { const t = v == null ? "" : String(v); return /[",\n]/.test(t) ? '"' + t.replace(/"/g, '""') + '"' : t; };
  const head = cols.flatMap((c) => (c.csvHead ? c.csvHead : [c.key === "name" ? state.by : c.key]));
  const lines = [head.map(cell).join(",")]
    .concat(reportRows.map((r) => cols.flatMap((c) => (c.csv ? c.csv(r) : [cellValue(c, r)])).map(cell).join(",")));
  const url = URL.createObjectURL(new Blob([lines.join("\n") + "\n"], { type: "text/csv" }));
  const a = el("a", { href: url, download: `agent-top-report-${state.by}-${state.range === "0" ? "all" : state.range + "d"}.csv` });
  document.body.append(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function setBy(by) {
  state.by = BY_LABEL[by] ? by : "harness";
  for (const b of document.querySelectorAll("#report-by button")) b.setAttribute("aria-checked", String(b.dataset.by === state.by));
}

// ---- wiring ------------------------------------------------------------------

// Each tab fetches only what it draws, and draws while visible, so charts
// measure their real width.
// ---- insights: prompts ---------------------------------------------------------

// The Prompts view: counts and sizes of the prompts the person sent, from the
// store's prompts table. Text is never stored, so none can be shown. Lengths
// are characters of typed prompts; slash commands and shell lines are counted
// apart. Days and hours are in the time zone the server was asked for.

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const chars = (n) => (n == null ? "-" : compact(n));
const count = (n) => (n ? Number(n).toLocaleString("en-US") : "-");

function promptInsights(d) {
  const box = document.getElementById("prompts");
  const t = d.totals;
  if (!t.prompts && !t.commands && !t.shell) {
    const counted = d.coverage.reduce((a, h) => a + h.sessions, 0);
    box.replaceChildren(el("section", { class: "card" }, el("h2", { text: counted ? "No prompts recorded" : "No sessions in this range" }),
      el("p", { class: "foot-note", text: counted
        ? "No session in this range has prompt sizes in the store. Claude Code, Codex and Gemini CLI record them, and the next agent-top sync stores them; OpenCode and Kodelet do not yet."
        : "Run agent-top sync to fill the store." })));
    return;
  }
  // The server shifts days and hours by the offset it was given; the demo's
  // files were made at UTC.
  const tz = d.tz === -new Date().getTimezoneOffset() ? "your local time" : "UTC";
  box.replaceChildren(promptHeadline(d), el("div", { class: "grid2" }, promptProjects(d), promptLengths(d)), promptDays(d, tz), promptHours(d, tz), promptTable(d));
}

function promptHeadline(d) {
  const t = d.totals;
  const missing = d.coverage.filter((h) => h.with_prompts < h.sessions);
  const covered = d.coverage.reduce((a, h) => a + h.with_prompts, 0), all = d.coverage.reduce((a, h) => a + h.sessions, 0) || 1;
  const hero = el("div", { class: "kpi hero" },
    el("div", { class: "label", text: "Prompts sent" }),
    el("div", { class: "value", text: count(t.prompts) }),
    el("div", { class: "sub", text: `typed, in ${plural(t.sessions, "session")} over ${plural(t.active_days, "day")}; ${compact(t.words)} words` }),
    el("div", { class: "fp-change", text: `${(t.prompts / Math.max(1, t.active_days)).toFixed(1)} a day you prompted, ${(t.prompts / Math.max(1, t.sessions)).toFixed(1)} a session` }));
  return el("section", { class: "kpis fp-kpis", "aria-label": "Prompt totals" }, hero,
    kpiTile("Median length", `${chars(t.median)} chars`, `average ${chars(t.mean)}; 90% are ${chars(t.p90)} or shorter; longest ${chars(t.max)}`),
    kpiTile("Commands and shell", count(t.commands + t.shell), `${count(t.commands)} slash commands, ${count(t.shell)} shell lines, not in the prompt count`),
    kpiTile("Pasted and images", count(t.pasted + t.images), `${plural(t.pasted, "prompt")} with pasted text, ${plural(t.images, "image")} attached`),
    kpiTile("Recorded", shareText(covered, all), `${covered} of ${plural(all, "session")} have prompt sizes` +
      (missing.length ? `; none for ${missing.map((h) => `${h.harness} ${h.sessions - h.with_prompts}`).join(", ")}` : ""),
      meter(covered / all, 24), covered < all ? "warn" : ""));
}

// One horizontal bar per row, a single series, so one colour and no legend.
function promptBars(rows, name, value, tipRows) {
  const max = Math.max(...rows.map(value), 1);
  return el("div", { class: "bars" }, ...rows.map((r) => {
    const fill = el("div", { class: "fill" }); fill.style.width = value(r) ? Math.max(0.5, (value(r) / max) * 100) + "%" : "0";
    if (!value(r)) fill.style.minWidth = "0";
    const row = el("div", { class: "row" }, el("div", { class: "name", text: name(r), title: name(r) }),
      el("div", { class: "track" }, el("div", { class: "lane" }, fill), el("span", { class: "val", text: count(value(r)) })));
    hover(row, ...tipRows(r));
    return row;
  }));
}

function promptProjects(d) {
  const top = d.by_project.slice(0, 10), rest = d.by_project.length - top.length;
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Prompts by project" })),
    promptBars(top, (r) => r.project, (r) => r.prompts, (r) => [plural(r.prompts, "prompt"), [
      [null, r.project], [null, `median ${chars(r.median)} chars, longest ${chars(r.max)}`],
      [null, `${plural(r.sessions, "session")}; ${r.commands} commands, ${r.shell} shell lines`]]]),
    el("p", { class: "foot-note", text: "A project is the last folder of the session's working directory." + (rest > 0 ? ` ${plural(rest, "more project")} in the table below.` : "") }));
}

function promptLengths(d) {
  const all = d.lengths.reduce((a, l) => a + l.prompts, 0) || 1;
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Prompt length" }), el("span", { class: "note", text: "characters" })),
    promptBars(d.lengths, (l) => l.label, (l) => l.prompts, (l) => [plural(l.prompts, "prompt"), [[null, `${l.label} characters`], [null, `${shareText(l.prompts, all)} of typed prompts`]]]),
    el("p", { class: "foot-note", text: "Typed prompts only. Pasted text counts towards the length." }));
}

// Typed prompts per day, one series. Commands and shell lines are in the tooltip.
function promptDays(d, tz) {
  const card = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "Prompts by day" }), el("span", { class: "note", text: tz })));
  const pts = d.by_day;
  const days = Number(state.range);
  const today = Date.parse(new Date(Date.now() + d.tz * 60000).toISOString().slice(0, 10) + "T00:00:00Z");
  const first = days ? today - (days - 1) * DAY : Date.parse(pts[0].day + "T00:00:00Z");
  const by = new Map(pts.map((r) => [r.day, r]));
  const all = []; for (let t = first; t <= today; t += DAY) all.push(new Date(t).toISOString().slice(0, 10));
  const maxV = Math.max(...pts.map((r) => r.prompts), 1);
  const stepV = Math.max(1, niceStep(maxV)), ticks = Math.max(1, Math.ceil(maxV / stepV)), max = stepV * ticks;
  const W = Math.max(320, document.getElementById("main").clientWidth - 80 || 800), H = 200, Lp = 40, R = 8, T = 10, B = 28;
  const band = (W - Lp - R) / all.length, bw = Math.max(2, Math.min(18, band - 4));
  const y = (v) => T + (H - T - B) * (1 - v / max);
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "Typed prompts by day" });
  const grid = svg("g", { class: "grid" }), axis = svg("g", { class: "axis" });
  for (let i = 0; i <= ticks; i++) {
    const v = stepV * i;
    if (i > 0) grid.append(svg("line", { x1: Lp, x2: W - R, y1: y(v), y2: y(v) }));
    const tx = svg("text", { x: Lp - 8, y: y(v) + 4, "text-anchor": "end" }); tx.textContent = String(v); axis.append(tx);
  }
  const step = Math.ceil(all.length / Math.max(1, Math.floor((W - Lp - R) / 72)));
  all.forEach((dd, i) => { if (i % step) return; const tx = svg("text", { x: Lp + band * i + band / 2, y: H - 8, "text-anchor": "middle" }); tx.textContent = dd.slice(5); axis.append(tx); });
  root.append(grid, axis);
  all.forEach((dd, i) => {
    const r = by.get(dd); if (!r) return;
    const g = svg("g", { class: "fp-day" });
    if (r.prompts) g.append(svg("rect", { class: "fp-bar", x: Lp + band * i + (band - bw) / 2, y: y(r.prompts), width: bw, height: Math.max(1, y(0) - y(r.prompts)) }));
    g.append(svg("rect", { x: Lp + band * i, y: T, width: band, height: H - T - B, fill: "transparent" }));
    hover(g, plural(r.prompts, "prompt"), [[null, dd], [null, `${r.commands} slash commands, ${r.shell} shell lines`]]);
    root.append(g);
  });
  root.append(svg("line", { class: "base", x1: Lp, x2: W - R, y1: y(0), y2: y(0) }));
  card.append(el("div", { class: "chart" }, root));
  return card;
}

// Weekday by hour: one hue, light to dark, in five steps of the busiest cell.
function promptHours(d, tz) {
  const max = Math.max(...d.heatmap.flat(), 1);
  const level = (n) => (n ? Math.min(4, Math.ceil((n / max) * 4)) : 0);
  const grid = el("div", { class: "heat", role: "img", "aria-label": `Prompts by weekday and hour, ${tz}` });
  grid.append(el("span"), ...Array.from({ length: 24 }, (_, h) => el("span", { class: "heat-h", text: h % 3 ? "" : String(h).padStart(2, "0") })));
  d.heatmap.forEach((hours, w) => {
    grid.append(el("span", { class: "heat-d", text: WEEKDAYS[w] }));
    hours.forEach((n, h) => {
      const c = el("i", { class: "heat-c l" + level(n) });
      hover(c, plural(n, "prompt"), [[null, `${WEEKDAYS[w]} ${String(h).padStart(2, "0")}:00 to ${String(h + 1).padStart(2, "0")}:00`]]);
      grid.append(c);
    });
  });
  const key = el("div", { class: "legend heat-key" }, el("span", { text: "fewer" }), ...[0, 1, 2, 3, 4].map((l) => el("i", { class: "heat-c l" + l })), el("span", { text: "more" }));
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "When you prompt" }), el("span", { class: "note", text: tz }), key),
    el("div", { class: "heat-wrap" }, grid),
    el("p", { class: "foot-note", text: "Typed prompts, slash commands and shell lines, by the weekday and hour they were sent." }));
}

function promptTable(d) {
  const cols = [
    { key: "project", label: "Project", cls: "mono" },
    { key: "prompts", label: "Prompts", num: true, render: (r) => count(r.prompts) },
    { key: "sessions", label: "Sessions", num: true },
    { key: "mean", label: "Average", num: true, render: (r) => chars(r.mean) },
    { key: "median", label: "Median", num: true, render: (r) => chars(r.median) },
    { key: "p90", label: "P90", num: true, render: (r) => chars(r.p90) },
    { key: "max", label: "Longest", num: true, render: (r) => chars(r.max) },
    { key: "words", label: "Words", num: true, render: (r) => compact(r.words) },
    { key: "commands", label: "Commands", num: true, render: (r) => count(r.commands) },
    { key: "shell", label: "Shell", num: true, render: (r) => count(r.shell) },
    { key: "pasted", label: "Pasted", num: true, render: (r) => count(r.pasted) },
    { key: "images", label: "Images", num: true, render: (r) => count(r.images) },
  ];
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", { text: "By project" }), el("span", { class: "note", text: "lengths in characters" })),
    table(cols, d.by_project),
    el("p", { class: "foot-note", text: "The same figures agent-top prompts prints. Prompts counts typed prompts; commands and shell lines are counted apart." }));
}

const LOADERS = {
  overview: async (p) => {
    const ov = await api("overview", p);
    tiles(ov.totals || {}, ov.compactions, ov.by_day);
    daily(ov.by_day);
    bars("chart-project", ov.by_project);
    bars("chart-model", ov.by_model);
  },
  insights: async (p) => {
    if (state.view === "footprint") footprint(await api("footprint", p));
    else if (state.view === "context") contextInsights(await api("contexts", p));
    else if (state.view === "prompts") promptInsights(await api("prompts", { ...p, tz: -new Date().getTimezoneOffset() }));
    else report(await api("report", { ...p, by: state.by }));
  },
  sessions: async (p) => sessions(await api("sessions", p)),
  tools: async (p) => {
    const [tl, mc] = await Promise.all([api("tools", p), api("mcp", p)]);
    tools(tl);
    mcp(mc);
  },
};

let loading = 0;
async function load() {
  const main = document.getElementById("main");
  const tab = state.tab, n = ++loading;
  main.classList.add("loading");
  const panel = document.getElementById("panel-" + tab);
  panel.querySelector(":scope > .load-error")?.remove();
  try {
    await LOADERS[tab](filterParams());
  } catch (e) {
    if (n === loading) panel.prepend(el("div", { class: "empty load-error", text: String(e.message || e) }));
  } finally {
    if (n === loading) main.classList.remove("loading");
  }
}

// ---- tabs ----------------------------------------------------------------------

const tabLink = (tab) => location.pathname + location.search + (tab === "overview" ? ""
  : "#" + (tab === "insights" ? `insights/${state.view}${state.view === "cost" ? "/" + state.by : ""}` : tab));

function showView(view) {
  state.view = VIEWS[view] ? view : "cost";
  for (const b of document.querySelectorAll("#insights-view button")) b.setAttribute("aria-checked", String(b.dataset.view === state.view));
  for (const v of Object.keys(VIEWS)) document.getElementById("view-" + v).hidden = v !== state.view;
  document.getElementById("view-note").textContent = VIEW_NOTES[state.view];
  remember("agent-top-view", state.view);
}

function showTab(tab) {
  state.tab = TABS.includes(tab) ? tab : "overview";
  for (const b of document.querySelectorAll("#tabs [role=tab]")) {
    const on = b.dataset.tab === state.tab;
    b.setAttribute("aria-selected", String(on));
    b.tabIndex = on ? 0 : -1;
  }
  for (const t of TABS) document.getElementById("panel-" + t).hidden = t !== state.tab;
  document.getElementById("page-title").textContent = document.getElementById("tab-" + state.tab).dataset.title;
  const title = state.tab === "insights" ? `${VIEWS[state.view]} · Insights` : document.getElementById("page-title").textContent;
  document.title = state.tab === "overview" ? "agent-top" : `${title} · agent-top`;
  remember("agent-top-tab", state.tab);
}

// The link names the tab, the Insights view and the Cost view's grouping, or
// an open session: #insights/cost/model, #insights/context, #sessions,
// #s/<harness>/<id>. The links of earlier releases, #report/<by> and
// #footprint, still open their view. No link is the overview, except on
// first load, which reopens the tab last used.
function route(first) {
  const h = location.hash;
  const s = h.match(/^#s\/([^/]+)\/(.+)$/);
  if (s) {
    showTab("sessions");
    load();
    openSession({ harness: decodeURIComponent(s[1]), session_id: decodeURIComponent(s[2]) });
    return;
  }
  let [tab, view, by] = h.slice(1).split("/");
  if (tab === "report") [tab, view, by] = ["insights", "cost", view];
  else if (tab === "footprint") [tab, view] = ["insights", "footprint"];
  if (!h) {
    tab = (first === true && recall("agent-top-tab")) || "overview";
    if (tab === "report" || tab === "footprint") [tab, view] = ["insights", tab === "report" ? "cost" : tab];
  }
  if (tab === "insights") {
    showView(view || recall("agent-top-view") || state.view);
    if (by) setBy(by);
  }
  showTab(tab);
  if (state.tab !== "overview" && location.hash !== new URL(tabLink(state.tab), location.href).hash) history.replaceState(null, "", tabLink(state.tab));
  if (!document.getElementById("detail").hidden) closeSession();
  load();
}

function goTab(tab) {
  if (tab === state.tab) return;
  if (!document.getElementById("detail").hidden) closeSession();
  history.pushState(null, "", tabLink(tab));
  showTab(tab);
  load();
}

async function meta() {
  const m = await api("meta");
  document.getElementById("meta").textContent = m.store;
  state.energy = m.energy || null;
  const lines = [];
  if (m.last_sync && m.last_sync.at) lines.push("Synced " + when(m.last_sync.at));
  if (m.last_received && m.last_received.at) lines.push("Received " + when(m.last_received.at));
  document.getElementById("meta-sync").replaceChildren(...lines.map((t) => el("div", { text: t })));
  const sel = document.getElementById("harness");
  for (const h of m.harnesses) sel.append(el("option", { value: h.harness, text: h.harness }));
  const proj = document.getElementById("project");
  for (const p of m.projects || []) proj.append(el("option", { value: p.project, text: p.project }));
}

function remember(key, value) {
  try { if (value == null) localStorage.removeItem(key); else localStorage.setItem(key, value); } catch (_) { /* storage unavailable */ }
}
function recall(key) {
  try { return localStorage.getItem(key); } catch (_) { return null; }
}

function setRange(v) {
  state.range = v;
  for (const b of document.querySelectorAll("#range button")) b.setAttribute("aria-checked", String(b.dataset.range === v));
  remember("agent-top-range", v);
}

document.addEventListener("DOMContentLoaded", async () => {
  setRange(recall("agent-top-range") || "30");
  const theme = recall("agent-top-theme");
  if (theme) document.documentElement.dataset.theme = theme;
  document.getElementById("range").addEventListener("click", (e) => {
    const b = e.target.closest("button"); if (!b) return;
    setRange(b.dataset.range); load();
  });
  document.getElementById("harness").addEventListener("change", (e) => { state.harness = e.target.value; load(); });
  document.getElementById("project").addEventListener("change", (e) => { state.project = e.target.value; load(); });
  document.getElementById("insights-view").addEventListener("click", (e) => {
    const b = e.target.closest("button"); if (!b || b.dataset.view === state.view) return;
    showView(b.dataset.view);
    showTab("insights");
    history.pushState(null, "", tabLink("insights"));
    load();
  });
  const tabs = [...document.querySelectorAll("#tabs [role=tab]")];
  for (const b of tabs) {
    b.addEventListener("click", () => goTab(b.dataset.tab));
    // Arrow keys move along the tabs, as the ARIA tabs pattern describes.
    b.addEventListener("keydown", (e) => {
      const i = tabs.indexOf(b);
      const j = { ArrowRight: i + 1, ArrowDown: i + 1, ArrowLeft: i - 1, ArrowUp: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
      if (j == null) return;
      e.preventDefault();
      const next = tabs[(j + tabs.length) % tabs.length];
      next.focus();
      goTab(next.dataset.tab);
    });
  }
  document.getElementById("report-by").addEventListener("click", (e) => {
    const b = e.target.closest("button"); if (!b) return;
    setBy(b.dataset.by);
    state.sort = null;
    history.replaceState(null, "", tabLink("insights"));
    load();
  });
  document.getElementById("report-csv").addEventListener("click", reportCsv);
  document.getElementById("footprint").addEventListener("click", (e) => {
    const b = e.target.closest("[data-share]"); if (!b) return;
    state.share = b.dataset.share;
    if (state.fp) shares(state.fp);
  });
  document.getElementById("context").addEventListener("click", (e) => {
    const b = e.target.closest("[data-ctx-by]"); if (!b) return;
    state.ctxBy = b.dataset.ctxBy;
    if (state.ctx) ctxGroups(state.ctx);
  });
  document.getElementById("sessions-filter").addEventListener("input", () => sessions());
  window.addEventListener("popstate", () => route(false));
  document.getElementById("theme").addEventListener("click", () => {
    const dark = getComputedStyle(document.documentElement).colorScheme === "dark";
    const next = dark ? "light" : "dark";
    document.documentElement.dataset.theme = next;
    remember("agent-top-theme", next);
    load();
  });
  for (const b of document.querySelectorAll("[data-table]")) {
    b.setAttribute("aria-pressed", "false");
    b.addEventListener("click", () => {
      const on = b.getAttribute("aria-pressed") !== "true";
      b.setAttribute("aria-pressed", String(on));
      b.textContent = on ? "Show as chart" : "Show as table";
      document.getElementById("table-" + b.dataset.table).hidden = !on;
      document.getElementById("chart-" + b.dataset.table).hidden = on;
    });
  }
  document.getElementById("close-detail").addEventListener("click", closeSession);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !document.getElementById("detail").hidden) closeSession();
  });
  window.addEventListener("resize", () => { clearTimeout(window.__rt); window.__rt = setTimeout(load, 200); });
  setBy("harness");
  try { await meta(); } catch (e) { document.getElementById("meta").textContent = String(e.message || e); }
  route(true);
});
