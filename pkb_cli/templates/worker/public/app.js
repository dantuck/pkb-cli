const $ = (id) => document.getElementById(id);
const msg = $("msg"), token = $("token"), todosEl = $("todos"), chipsEl = $("chips"), tagsEl = $("tags");
const stateEl = $("state"), switchEl = $("switch"), countEl = $("count"), dotEl = $("dot"), bannerEl = $("banner");
// [button label, spoken name, what to ask the Worker for]
const SNOOZES = [
  ["1h", "1 hour", () => ({ for: "1h" })],
  ["3h", "3 hours", () => ({ for: "3h" })],
  ["Tomorrow", "tomorrow at 9", () => ({ until: tomorrowMorning() })],
  ["1w", "1 week", () => ({ for: "1w" })],
];

// 9:00 tomorrow in this phone's time zone, in unix seconds
function tomorrowMorning() {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(9, 0, 0, 0);
  return d.getTime() / 1000;
}

// kept on this phone only. The token is a plain string (so it opens straight to the list);
// the last TODO list is JSON, so the app still opens with no signal. Forget clears both.
const store = (key, json = false) => ({
  get() { try { const v = localStorage.getItem(key); return json ? JSON.parse(v) : v || ""; } catch { return json ? null : ""; } },
  set(value) { try { localStorage.setItem(key, json ? JSON.stringify(value) : value); } catch { /* private mode: retype the token, no offline copy */ } },
  clear() { try { localStorage.removeItem(key); } catch { /* nothing stored */ } },
});
const remember = store("kb-token"), cache = store("kb-todos", true), chosenTag = store("kb-tag");
let saved = remember.get();
let todos = [], now = 0, filter = "all", tag = chosenTag.get() || null, subscribed = false, pushOk = true, opened = null;
let offline = false;
const pending = new Map(); // id -> "Closing" / "Snoozed 1h": sent, but kb hasn't applied it yet

// "Chrome on Pixel 8", for `kb remind push devices`; the Worker keeps only this text
function deviceLabel() {
  const ua = navigator.userAgent;
  const browser = /SamsungBrowser/.test(ua) ? "Samsung Internet" : /Edg\//.test(ua) ? "Edge" : /Firefox/.test(ua) ? "Firefox"
    : /Chrome/.test(ua) ? "Chrome" : /Safari/.test(ua) ? "Safari" : "Browser";
  const model = (/Android[^;)]*;\s*([^;)]+)/.exec(ua) || [])[1];
  return model ? `${browser} on ${model.trim()}` : browser;
}

let sayTimer;
function say(text, kind = "") { // kind: "error" | "offline" | "" (a class on #msg)
  clearTimeout(sayTimer);
  msg.textContent = text;
  msg.className = kind;
  if (text && !kind) sayTimer = setTimeout(() => say(""), 5000); // errors and "offline" stay
}
msg.addEventListener("click", () => say(""));

function urlBase64ToUint8Array(b64) {
  const pad = "=".repeat((4 - (b64.length % 4)) % 4);
  const raw = atob((b64 + pad).replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(raw, (c) => c.charCodeAt(0));
}

const noConnection = () => Object.assign(new Error("No connection."), { offline: true });

async function api(method, path, body, withToken = saved) {
  if (!withToken) throw new Error("Enter the phone token first.");
  const res = await fetch(path, {
    method,
    headers: { "content-type": "application/json", authorization: `Bearer ${withToken}` },
    body: body ? JSON.stringify(body) : undefined,
    keepalive: method === "POST", // a Done sent as the app is closed still arrives
  }).catch(() => { throw noConnection(); }); // fetch only rejects when there's no network
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw Object.assign(new Error(res.status === 401 ? "That token isn't right." : err.error || `request failed (${res.status})`), { status: res.status });
  }
  return res.json().catch(() => { throw noConnection(); }); // not our JSON: a Wi-Fi sign-in page, say
}

// ---- bottom sheets: native <dialog>, so focus trapping and Escape come free ----
const shelf = $("shelf"), tagShelf = $("tag-shelf");
for (const [sheet, close] of [[shelf, "close-shelf"], [tagShelf, "close-tags"]]) {
  $(close).addEventListener("click", () => sheet.close());
  sheet.addEventListener("click", (e) => { if (e.target === sheet) sheet.close(); }); // a tap on the backdrop
}
$("open-shelf").addEventListener("click", () => shelf.showModal());

// ---- notifications ----
async function refreshPush() {
  if (!("serviceWorker" in navigator) || !("PushManager" in window)) {
    pushOk = false;
    stateEl.textContent = "This browser can't receive push notifications.";
    switchEl.disabled = true;
    return null;
  }
  const reg = await navigator.serviceWorker.register("/sw.js");
  await navigator.serviceWorker.ready;
  subscribed = !!(await reg.pushManager.getSubscription());
  stateEl.textContent = subscribed ? "On for this device" : "Off";
  switchEl.setAttribute("aria-checked", String(subscribed));
  dotEl.classList.toggle("on", subscribed);
  bannerEl.hidden = subscribed || !pushOk || !saved;
  return reg;
}

async function turnOn() {
  switchEl.disabled = true;
  try {
    const reg = await navigator.serviceWorker.ready; // already registered at startup
    if ((await Notification.requestPermission()) !== "granted") throw new Error("Notification permission was denied.");
    const { publicKey } = await (await fetch("/api/vapid-key")).json();
    const sub = await reg.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(publicKey),
    });
    try {
      await api("POST", "/api/subscribe", { ...sub.toJSON(), label: deviceLabel() });
    } catch (e) {
      await sub.unsubscribe(); // don't keep a subscription the Worker doesn't know about
      throw e;
    }
    say("Notifications on. Run `kb remind test` on your computer to check.");
  } catch (e) {
    say(e.message, "error");
  }
  shelf.close(); // or the message is hidden behind it
  switchEl.disabled = !pushOk;
  await refreshPush();
}

async function turnOff() {
  try {
    const reg = await navigator.serviceWorker.ready;
    const sub = await reg.pushManager.getSubscription();
    if (sub) {
      await api("DELETE", "/api/subscribe", { endpoint: sub.endpoint });
      await sub.unsubscribe();
    }
    say("Notifications off.");
  } catch (e) {
    say(e.message, "error");
  }
  shelf.close();
  await refreshPush();
}

switchEl.addEventListener("click", () => (subscribed ? turnOff() : turnOn()));
$("banner-on").addEventListener("click", turnOn);

// ---- TODO list ----
const GROUPS = [
  ["overdue", "Overdue"], ["today", "Today"], ["tomorrow", "Tomorrow"], ["week", "This week"], ["later", "Later"], ["none", "No date"],
];

function dayStart(secs) {
  const d = new Date(secs * 1000);
  d.setHours(0, 0, 0, 0);
  return d.getTime() / 1000;
}

const daysAway = (t) => Math.round((dayStart(t.due_at) - dayStart(now)) / 86400);

function groupOf(t) {
  if (t.due_at === null) return "none";
  if (t.due_at <= now) return "overdue";
  const days = daysAway(t);
  return days <= 0 ? "today" : days === 1 ? "tomorrow" : days < 7 ? "week" : "later";
}

function dueText(t) {
  if (t.due_at === null) return { text: "no date", overdue: false };
  const secs = t.due_at - now, abs = Math.abs(secs);
  const span = abs < 3600 ? `${Math.max(1, Math.round(abs / 60))}m` : abs < 86400 ? `${Math.round(abs / 3600)}h` : `${Math.round(abs / 86400)}d`;
  if (secs <= 0) return { text: `overdue ${span}`, overdue: true };
  const when = new Date(t.due_at * 1000);
  const time = when.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const day = daysAway(t) >= 2 ? when.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" }) + " " : "";
  return { text: `${day}${time}`, overdue: false };
}

function el(tag, className, text) {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text !== undefined) e.textContent = text; // textContent, never innerHTML: titles are your own text but still untrusted markup
  return e;
}

async function send(t, body, done) {
  try {
    await api("POST", "/api/action", { id: t.id, ...body });
    say(`${done} ${t.id}. Your computer applies it shortly.`);
  } catch (e) {
    pending.delete(t.id);
    say(e.message, "error");
  }
  render();
}

// Done waits a few seconds before it is sent, so a mistaken tap can be taken back. Another
// Done, or leaving the app, sends it at once.
let held = null; // {id, timer, send}
function release() { // hide the Undo bar and hand back what was waiting
  const waiting = held;
  held = null;
  clearTimeout(waiting?.timer);
  $("undo").hidden = true;
  return waiting;
}
const flush = () => release()?.send();
$("undo-now").addEventListener("click", () => {
  const waiting = release();
  if (waiting) pending.delete(waiting.id);
  render();
});

function markDone(t) {
  flush();
  say("");
  pending.set(t.id, "Closing");
  held = { id: t.id, timer: setTimeout(flush, 5000), send: () => send(t, { action: "close" }, "Closing") };
  $("undo-text").textContent = `Done: ${t.title || t.id}`;
  $("undo").hidden = false;
  opened = null;
  render();
}

async function snoozeTodo(t, body, done, actions) {
  actions.querySelectorAll("button").forEach((x) => { x.disabled = true; });
  pending.set(t.id, done);
  opened = null;
  await send(t, body, done);
}

function card(t) {
  const note = pending.get(t.id);
  const c = el("div", `card p${Math.min(t.priority, 4)}${note ? " pending" : ""}${opened === t.id ? " open" : ""}`);
  const head = el("button", "card-head");
  head.type = "button";
  const due = dueText(t);
  const meta = el("span", "meta");
  const status = note || (t.due_at === null ? "" : due.text); // the "No date" heading says the rest
  const details = [`P${t.priority}`, ...(opened === t.id ? [t.id] : []), ...tagsOf(t).map((n) => `#${n}`)].join(" · ");
  if (status) meta.append(el("span", due.overdue ? "overdue" : "", status), " · ");
  meta.append(details);
  head.append(el("span", "title", t.title || t.id), meta);
  head.addEventListener("click", () => {
    opened = opened === t.id ? null : t.id;
    render();
  });
  c.append(head);

  if (!note) {
    const actions = el("div", "actions");
    const act = (parent, label, className, run) => {
      const b = el("button", className, label);
      b.type = "button";
      b.addEventListener("click", run);
      parent.append(b);
      return b;
    };
    act(actions, "Done", "primary", () => markDone(t));
    const snooze = el("div", "snooze");
    snooze.setAttribute("role", "group");
    snooze.setAttribute("aria-label", "Snooze");
    snooze.append(el("span", "snooze-label", "Snooze"));
    for (const [label, name, ask] of SNOOZES) {
      const done = label === "Tomorrow" ? "Snoozed until tomorrow" : `Snoozed ${label}`;
      act(snooze, label, "secondary", () => snoozeTodo(t, { action: "snooze", ...ask() }, done, actions))
        .setAttribute("aria-label", `Snooze ${name}`);
    }
    actions.append(snooze);
    c.append(actions);
  }
  return c;
}

// a list cached before tags has no `labels`
const tagsOf = (t) => t.labels || [];
const tagged = (t) => tag === null || tagsOf(t).includes(tag);

// one tag at a time; the choice is kept for the next visit
function chooseTag(name) {
  tag = name;
  if (name === null) chosenTag.clear(); else chosenTag.set(name);
  tagShelf.close();
  render();
}

function tagCounts() {
  const counts = new Map();
  for (const t of todos) for (const name of tagsOf(t)) counts.set(name, (counts.get(name) || 0) + 1);
  return counts;
}

// the sheet's rows, most used first, built as it opens
function openTags() {
  const counts = tagCounts();
  const row = (name, label, n) => {
    const b = el("button", "tag-row");
    b.type = "button";
    b.setAttribute("aria-pressed", String(tag === name));
    b.append(el("span", "", label), el("span", "tag-count", String(n)));
    b.addEventListener("click", () => chooseTag(name));
    return b;
  };
  const sorted = [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  tagsEl.replaceChildren(row(null, "All tags", todos.length), ...sorted.map(([name, n]) => row(name, name, n)));
  tagShelf.showModal();
}

// in the header: opens the sheet, or with a tag chosen, clears it
const tagButton = $("tag-button");
tagButton.addEventListener("click", () => (tag === null ? openTags() : chooseTag(null)));
function renderTagButton() {
  tagButton.hidden = !todos.some((t) => tagsOf(t).length);
  // the name is cut short before the ✕ is, however long the tag
  tagButton.replaceChildren(...(tag === null ? [el("span", "", "# Tags")] : [el("span", "tag-name", `#${tag}`), el("span", "", "✕")]));
  tagButton.setAttribute("aria-pressed", String(tag !== null));
  tagButton.setAttribute("aria-label", tag === null ? "Filter by tag" : `Stop filtering by ${tag}`);
}

function renderChips() {
  if (tag !== null && !todos.some(tagged)) { tag = null; chosenTag.clear(); } // its last TODO is gone
  const counts = { all: 0 };
  for (const t of todos.filter(tagged)) {
    counts.all++;
    const g = groupOf(t);
    counts[g] = (counts[g] || 0) + 1;
  }
  const scrolled = chipsEl.scrollLeft; // rebuilding must not jump the row back
  chipsEl.replaceChildren();
  // with everything in one group, the date chips would only repeat each other
  if (filter === "all" && Object.keys(counts).length <= 2) return;
  for (const [key, label] of [["all", "All"], ...GROUPS]) {
    if (key !== "all" && key !== filter && !counts[key]) continue;
    const b = el("button", "chip", `${label} ${counts[key] || 0}`);
    b.type = "button";
    b.setAttribute("aria-pressed", String(filter === key));
    b.addEventListener("click", () => { filter = key; render(); });
    chipsEl.append(b);
  }
  chipsEl.scrollLeft = scrolled;
}

function render() {
  const live = todos.filter((t) => !pending.has(t.id));
  countEl.textContent = live.length ? `${live.length} open` : "";
  renderChips();
  renderTagButton();
  if (tag !== null) countEl.textContent = ""; // the tag needs the room, and the headings count
  todosEl.replaceChildren();
  const buckets = new Map(GROUPS.map(([k]) => [k, []]));
  for (const t of todos.filter(tagged)) buckets.get(groupOf(t)).push(t);
  let shown = 0;
  for (const [key, label] of GROUPS) {
    if (filter !== "all" && filter !== key) continue;
    // sent-but-unapplied TODOs sink to the bottom of their group
    const list = buckets.get(key).sort((a, b) => (pending.has(a.id) - pending.has(b.id))
      || (key === "overdue" ? a.priority - b.priority || a.due_at - b.due_at : a.due_at - b.due_at || a.priority - b.priority));
    if (!list.length) continue;
    const title = el("div", `group-title${key === "overdue" ? " overdue" : ""}`);
    title.append(el("span", "", label), el("span", "", String(list.length)));
    todosEl.append(title, ...list.map(card));
    shown += list.length;
  }
  if (!shown) todosEl.append(el("div", "empty", todos.length ? "Nothing in this view." : "All clear. No open TODOs."));
}

function showView() {
  $("setup").hidden = !!saved;
  $("app").hidden = !saved;
  $("reload").hidden = !saved;
  if (!saved) $("tag-button").hidden = true;
}

// the number on the home-screen icon is how many TODOs are overdue (where the browser supports it)
function setBadge() {
  const n = todos.filter((t) => groupOf(t) === "overdue" && !pending.has(t.id)).length;
  if (!navigator.setAppBadge) return; // no Badging API
  (n && !offline ? navigator.setAppBadge(n) : navigator.clearAppBadge()).catch(() => {});
}

let loading = null;
function loadTodos() { // visibilitychange and online can fire together: share one request
  return loading ||= fetchTodos().finally(() => { loading = null; });
}

async function fetchTodos() {
  if (!saved) return;
  try {
    const data = await api("GET", "/api/todos");
    if (!Array.isArray(data.todos)) throw noConnection();
    ({ todos, now } = data);
    if (offline) say(""); // back online: drop the offline notice
    offline = false;
    cache.set({ todos, now });
    const ids = new Set(todos.map((t) => t.id));
    for (const id of pending.keys()) if (!ids.has(id)) pending.delete(id); // kb applied it
  } catch (e) {
    if (e.status === 401) {
      say(e.message, "error");
      remember.clear(); cache.clear(); saved = ""; showView();
      return;
    }
    const last = cache.get();
    if (!e.offline || !last) return say(e.message, "error");
    todos = last.todos;
    now = Math.floor(Date.now() / 1000); // groups follow the clock even though the list is old
    offline = true;
    say(`Offline. Showing the list from ${new Date(last.now * 1000).toLocaleString([], { weekday: "short", hour: "numeric", minute: "2-digit" })}.`, "offline");
  }
  render();
  setBadge();
}

// What the Worker is serving now, to tell whether a deploy has replaced the page since it was
// opened. HEAD goes past the service worker, so this is never answered from its cache.
async function appVersion() {
  try {
    const found = await Promise.all(["/", "/app.js", "/style.css"].map((path) => fetch(path, { method: "HEAD", cache: "no-store" })));
    const tags = found.map((r) => r.ok && r.headers.get("etag"));
    return tags.every(Boolean) ? tags.join() : null; // untagged isn't ours: not a new version
  } catch {
    return null; // offline
  }
}
const openedVersion = appVersion();

// true once a deploy has changed the page; says so in a banner, and leaves the reload to you
async function newVersion() {
  const [before, current] = await Promise.all([openedVersion, appVersion()]);
  const changed = !!(before && current && before !== current);
  if (changed) $("update").hidden = false;
  return changed;
}
$("update-now").addEventListener("click", () => location.reload());
setInterval(() => { if (!document.hidden) newVersion(); }, 3600 * 1000); // for a page left open

const reloadEl = $("reload");
let tickTimer;
reloadEl.addEventListener("click", async () => {
  say("");
  reloadEl.disabled = true;
  clearTimeout(tickTimer);
  reloadEl.classList.remove("done");
  reloadEl.classList.add("busy");
  const turn = new Promise((done) => setTimeout(done, 900)); // long enough to see, however fast the answer
  const [changed] = await Promise.all([newVersion(), loadTodos(), turn]);
  if (changed) return location.reload();
  reloadEl.classList.remove("busy");
  reloadEl.disabled = false;
  if (offline || msg.className === "error") return; // no tick for a list that didn't load
  reloadEl.classList.add("done");
  tickTimer = setTimeout(() => reloadEl.classList.remove("done"), 1000);
});
document.addEventListener("visibilitychange", () => {
  if (document.hidden) return flush();
  loadTodos();
  newVersion();
});

$("connect").addEventListener("click", async () => {
  const value = token.value.trim();
  if (!value) return say("Enter the phone token first.", "error");
  try {
    await api("GET", "/api/todos", undefined, value); // only keep a token the Worker accepts
    remember.set(value);
    saved = value;
    token.value = "";
    say("");
    showView();
    await refreshPush();
    await loadTodos();
  } catch (e) {
    say(e.message, "error");
  }
});

$("forget").addEventListener("click", () => {
  remember.clear();
  cache.clear();
  chosenTag.clear();
  release(); // a Done still waiting is dropped with the token
  tag = null;
  saved = "";
  todos = [];
  now = 0;
  pending.clear();
  shelf.close();
  showView();
  setBadge();
  bannerEl.hidden = true;
  say("Token forgotten on this phone.");
});

showView();
refreshPush().catch((e) => { say("Couldn't start: " + e.message, "error"); });
loadTodos();
window.addEventListener("online", loadTodos);
