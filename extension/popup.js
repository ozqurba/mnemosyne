// The extension's only page. It asks Mnemosyne (through the browser's native messaging, no
// network) for cases and nodes, reads the open tab when you press the button, and sends what
// you tick back to Mnemosyne, where you review it before anything goes on the board.
const api = globalThis.browser ?? globalThis.chrome;
const HOST = "io.github.ozqurba.mnemosyne";
const $ = (id) => document.getElementById(id);
const st = { node: null, near: [], page: null, visits: { todo: [], here: null }, tabUrl: "" };

function ask(msg) {
  return api.runtime.sendNativeMessage(HOST, msg).then((r) => {
    if (!r || r.ok === false) throw new Error(r?.error || "No answer from Mnemosyne");
    return r;
  });
}
function say(text, cls = "") {
  // Next to the button that was pressed: under Send once there are results, else under Read.
  const shown = !$("result").hidden;
  $("msg").textContent = shown ? text : "";
  $("msg0").textContent = shown ? "" : text;
  $("msg").className = $("msg0").className = "small " + cls;
}
const keyOf = (t, v) => `${t}|${v}`;

async function start() {
  try {
    const hi = await ask({ cmd: "hello" });
    $("status").textContent = "v" + hi.version;
  } catch (e) {
    $("nohost").hidden = false;
    $("nohost-why").textContent = String(e.message || e);
    return;
  }
  $("main").hidden = false;
  const saved = await api.storage.local.get(["case", "nodes"]);
  const { cases, current } = await ask({ cmd: "cases" });
  for (const c of cases) $("case").add(new Option(c.title || c.slug, c.slug));
  $("case").value = saved.case && cases.some((c) => c.slug === saved.case) ? saved.case : current || cases[0]?.slug || "";
  if (!cases.length) return say("No cases yet: make one in Mnemosyne.", "err");
  const [tab] = await api.tabs.query({ active: true, currentWindow: true });
  st.tabUrl = tab?.url || "";
  await loadVisits();
  // A page from the visit list comes with its node; otherwise the last node used in this case.
  const last = st.visits.here?.node || (saved.nodes || {})[$("case").value];
  if (last) await choose(last).catch(() => {});
  if (!st.node) $("q").focus();
}

/** The case's visit list: how many pages are left, and whether this page is one. */
async function loadVisits() {
  st.visits = { todo: [], here: null };
  try {
    st.visits = await ask({ cmd: "visits", case: $("case").value, url: st.tabUrl });
  } catch {
    /* an older Mnemosyne without a visit list */
  }
  showVisits();
}
function showVisits(sent = false) {
  const { todo, here } = st.visits;
  const left = todo.filter((v) => v.id !== here?.id || !sent);
  const next = left.find((v) => v.id !== here?.id);
  $("visits").hidden = !todo.length && !here;
  $("next").hidden = !next;
  let text = left.length ? `Visit list: ${left.length} to go` : "Visit list: all done";
  if (here && !sent) text = here.state === "todo" ? `On the visit list${here.reason ? ` (${here.reason})` : ""}. ${left.length - 1} more` : `On the visit list: ${here.state}`;
  $("visits-text").textContent = text;
}
async function openNext() {
  const next = st.visits.todo.find((v) => v.id !== st.visits.here?.id);
  if (next) await api.tabs.create({ url: next.url });
  window.close();
}

async function search() {
  const q = $("q").value.trim();
  $("found").innerHTML = "";
  if (!q) return;
  const { nodes } = await ask({ cmd: "nodes", case: $("case").value, q });
  for (const n of nodes) {
    const li = document.createElement("li");
    li.innerHTML = `<span class="type"></span><span class="v"></span> <span class="muted small"></span>`;
    li.querySelector(".type").textContent = n.type;
    li.querySelector(".v").textContent = n.label || n.value;
    li.querySelector(".muted").textContent = n.links ? `${n.links} link${n.links === 1 ? "" : "s"}` : "";
    li.onclick = () => choose(n.id);
    $("found").append(li);
  }
  if (!nodes.length) $("found").innerHTML = `<li class="muted">Nothing like that in this case.</li>`;
}

async function choose(id) {
  const r = await ask({ cmd: "context", case: $("case").value, id });
  st.node = r.node;
  st.near = r.near;
  $("found").innerHTML = "";
  $("q").value = "";
  $("q").parentElement.hidden = true;
  $("node").hidden = false;
  $("node-type").textContent = r.node.type;
  $("node-value").textContent = r.node.label || r.node.value;
  $("near").textContent = r.near.length
    ? `Linked to ${r.near.length}: ` + r.near.slice(0, 6).map((n) => `${n.label || n.value} (${n.rel})`).join(", ") + (r.near.length > 6 ? "…" : "")
    : "Not linked to anything yet.";
  const saved = await api.storage.local.get("nodes");
  await api.storage.local.set({ nodes: { ...(saved.nodes || {}), [$("case").value]: id } });
  $("result").hidden = true;
  say("");
}

/** What the case already knows about this node: looked for on the page. */
function known() {
  const out = [st.node.value, st.node.label];
  for (const v of Object.values(st.node.attrs || {})) if (typeof v === "string" && v.length < 120) out.push(v);
  for (const n of st.near) {
    out.push(n.value, n.label);
    const m = n.value.match(/^https?:\/\/[^/]+\/@?([^/?#]+)\/?$/);
    if (m) out.push(m[1]);
  }
  return out.filter(Boolean);
}

async function read() {
  say("Reading the page…");
  const [tab] = await api.tabs.query({ active: true, currentWindow: true });
  if (!tab || !/^https?:/.test(tab.url || "")) return say("Open a web page first.", "err");
  let res;
  try {
    [res] = await api.scripting.executeScript({ target: { tabId: tab.id }, func: readPage, args: [known()] });
  } catch (e) {
    return say("This page cannot be read: " + (e.message || e), "err");
  }
  st.page = res.result;
  st.tab = tab;
  const p = st.page;
  $("matches").innerHTML = "";
  for (const m of p.matches.sort((a, b) => b.count - a.count)) {
    const li = document.createElement("li");
    li.innerHTML = `<span class="ok">✓</span> <strong></strong> ×<span></span><div class="where muted"></div>`;
    li.querySelector("strong").textContent = m.value;
    li.querySelector("span:not(.ok)").textContent = m.count;
    li.querySelector(".where").textContent = m.where;
    $("matches").append(li);
  }
  if (!p.matches.length) $("matches").innerHTML = `<li class="muted">Nothing the case knows about this node appears here.</li>`;
  $("items").innerHTML = "";
  const knownSet = new Set(known().map((v) => v.toLowerCase()));
  p.items.sort((a, b) => a.type.localeCompare(b.type));
  p.items.forEach((it, i) => {
    const li = document.createElement("li");
    const isKnown = knownSet.has(it.value.toLowerCase());
    li.innerHTML = `<input type="checkbox" data-i="${i}" ${isKnown ? "" : "checked"} /><div><span class="type"></span><span class="v"></span><span class="muted small"></span><div class="where small"></div></div>`;
    li.querySelector(".type").textContent = it.type;
    li.querySelector(".v").textContent = it.value;
    li.querySelector(".muted").textContent = (it.count > 1 ? ` ×${it.count}` : "") + (isKnown ? " · already known" : "");
    li.querySelector(".where").textContent = it.where;
    $("items").append(li);
  });
  if (!p.items.length) $("items").innerHTML = `<li class="muted">No emails, phones, profiles, wallets or IPs here. The page itself can still be sent.</li>`;
  $("count").textContent = `(${p.items.length})`;
  $("result").hidden = false;
  say("");
}

async function send() {
  const p = st.page;
  const n = st.node;
  const ticked = [...document.querySelectorAll("#items input:checked")].map((c) => p.items[+c.dataset.i]);
  const read_utc = new Date().toISOString().replace(/\.\d+Z$/, "Z");
  const attrs = { title: p.title, read_utc, ...p.meta };
  const nodes = [{ type: "URL", value: p.url, label: (p.title || "").slice(0, 80), attrs }];
  const pageKey = keyOf("URL", p.url);
  const links = [{ from: keyOf(n.type, n.value), to: pageKey, label: "seen on page", datetime_utc: read_utc }];
  for (const it of ticked) {
    nodes.push({ type: it.type, value: it.value, attrs: { ...it.attrs, "seen on": p.url, context: it.where.slice(0, 200) } });
    links.push({ from: pageKey, to: keyOf(it.type, it.value), label: "on page", datetime_utc: read_utc });
  }
  let screenshot = "";
  if ($("shot").checked) {
    try {
      screenshot = await api.tabs.captureVisibleTab(st.tab.windowId, { format: "png" });
    } catch (e) {
      say("No screenshot (" + (e.message || e) + "); sending the rest.", "err");
    }
  }
  $("send").disabled = true;
  try {
    await ask({ cmd: "send", case: $("case").value, node: n.id, page: { url: p.url, title: p.title }, nodes, links, screenshot });
    say(`Sent ${ticked.length} finding${ticked.length === 1 ? "" : "s"} and the page. Review them in Mnemosyne.`, "ok");
    showVisits(true);
  } catch (e) {
    say("Not sent: " + (e.message || e), "err");
  } finally {
    $("send").disabled = false;
  }
}

let timer;
$("q").addEventListener("input", () => {
  clearTimeout(timer);
  timer = setTimeout(() => search().catch((e) => say(e.message, "err")), 200);
});
$("case").addEventListener("change", async () => {
  await api.storage.local.set({ case: $("case").value });
  $("node-clear").click();
  await loadVisits();
});
$("node-clear").addEventListener("click", () => {
  st.node = null;
  $("node").hidden = true;
  $("result").hidden = true;
  $("q").parentElement.hidden = false;
  $("q").focus();
});
$("next").addEventListener("click", () => openNext().catch((e) => say(e.message, "err")));
$("read").addEventListener("click", () => read().catch((e) => say(e.message, "err")));
$("send").addEventListener("click", () => send().catch((e) => say(e.message, "err")));
$("all").addEventListener("click", () => document.querySelectorAll("#items input").forEach((c) => (c.checked = true)));
$("none").addEventListener("click", () => document.querySelectorAll("#items input").forEach((c) => (c.checked = false)));
start().catch((e) => say(e.message, "err"));
