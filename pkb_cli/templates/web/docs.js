// The Projects view: documentation in folders added with `kb folders`, read in
// place. projectDocs() is merged into the kbApp component (app.js); it holds no
// getters, which spreading would flatten.
//
// A page's address is #/p/<folder>/<path under docs>, plus ?h=<heading> to jump
// to a heading, so Back, bookmarks and plain links all work.

const DOC_PREFIX = "#/p/";
const DOC_TYPE_ORDER = ["tutorial", "how-to", "reference", "explanation"];

function docHash(project, path, heading) {
  const encoded = String(path || "").split("/").map(encodeURIComponent).join("/");
  return DOC_PREFIX + encodeURIComponent(project) + (encoded ? "/" + encoded : "")
    + (heading ? "?h=" + encodeURIComponent(heading) : "");
}

function parseDocHash(hash) {
  if (!String(hash).startsWith(DOC_PREFIX)) return null;
  const [route, query] = hash.slice(DOC_PREFIX.length).split("?h=");
  try {
    const [project, ...parts] = route.split("/").map(decodeURIComponent);
    return { project, path: parts.join("/"), heading: query ? decodeURIComponent(query) : "" };
  } catch { return null; }
}

// `url` as written in the page at `from`, as a path under the docs root. Leading
// ".." parts survive: they point elsewhere in the project, and the server decides.
function resolveDocPath(from, url) {
  const parts = from.split("/").slice(0, -1);
  for (const part of url.split("/")) {
    if (!part || part === ".") continue;
    if (part === ".." && parts.length && parts[parts.length - 1] !== "..") parts.pop();
    else parts.push(part);
  }
  return parts.join("/");
}

// How a page's relative links and images are rendered (see renderMarkdown).
function docRenderOptions(project, from, paths) {
  const split = (url) => {
    const [file, ...rest] = url.split("#");
    let decoded = file;
    try { decoded = decodeURI(file); } catch {}
    return { file: decoded, heading: rest.join("#") };
  };
  const relative = (url) => !/^([a-z][\w+.-]*:|\/)/i.test(url);
  return {
    anchors: true,
    link(url) {
      if (!relative(url)) return null;
      const { file, heading } = split(url);
      if (!file) return docHash(project, from, heading);
      const path = resolveDocPath(from, file);
      // hidden folders are never served, so don't offer them
      if (path.split("/").some((part) => part !== ".." && part.startsWith("."))) return null;
      if (/\.md$/i.test(file)) {
        return paths.has(path) || path.startsWith("../") ? docHash(project, path, heading) : null;
      }
      // a link to a folder opens its README, or its first page
      const dir = path ? path + "/" : "";
      const index = paths.has(dir + "README.md") ? dir + "README.md" : [...paths].find((p) => p.startsWith(dir));
      return index ? docHash(project, index, heading) : null;
    },
    media(url) {
      if (!relative(url)) return null;
      const path = resolveDocPath(from, split(url).file);
      return `/api/folders/${encodeURIComponent(project)}/file?path=${encodeURIComponent(path)}`;
    },
  };
}

// The tree: the root README, then folders (Diataxis ones first), then other root pages.
function docTree(pages) {
  const top = pages.filter((p) => p.path.toLowerCase() === "readme.md");
  const rest = pages.filter((p) => !p.area && !top.includes(p));
  const byDir = new Map();
  for (const page of pages.filter((p) => p.area)) {
    if (!byDir.has(page.area)) byDir.set(page.area, { dir: page.area, type: page.type || "", pages: [] });
    byDir.get(page.area).pages.push(page);
  }
  const rank = (g) => { const i = DOC_TYPE_ORDER.indexOf(g.type); return i < 0 ? DOC_TYPE_ORDER.length : i; };
  const groups = [...byDir.values()].sort((a, b) => rank(a) - rank(b) || a.dir.localeCompare(b.dir));
  return { top, groups, rest };
}

function projectDocs() {
  return {
    docsFolders: [],
    docsIgnored: [],
    docsOpen: false,
    docsProject: "",
    docsTree: { top: [], groups: [], rest: [] },
    docsOpenGroups: {},
    docsPage: null,
    docsHtml: "",
    docsError: "",
    docsMsg: "",
    docsLoading: false,
    _docsSeq: 0,

    docsInit() {
      window.addEventListener("popstate", () => this.showDocRoute());
      // pages change outside kb: look again when the tab comes back
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "visible" && this.docsOpen) this.showDocRoute({ keepScroll: true });
      });
      if (parseDocHash(location.hash)) this.showDocRoute();
    },
    async loadFolders() {
      const { ok, data } = await apiFetch("/api/folders", "GET");
      if (!ok) return;
      this.docsFolders = data.items;
      this.docsIgnored = data.ignored;
    },

    // ---------- managing the list (Manage > Folders, the web form of `kb folders`) ----------
    scanDir: "",
    scanResult: null, // /api/folders/scan's reply; null until a scan
    addPath: "",
    addName: "",
    folderBusy: false,
    folderNote: { at: "", text: "", err: false }, // shown in the card `at` names

    showFolderAdmin() {
      if (this.adminOpen) { this.adminSetTab("folders"); return; }
      this.adminTab = "folders";
      this.adminOpen = true;  // opening loads the tab
    },
    pageCount(n) { return n === 1 ? "1 page" : `${n} pages`; },
    folderSay(at, text, err = false) { this.folderNote = { at, text: dashes(text), err }; },
    folderNoteAt(at) {
      return {
        "x-show": () => this.folderNote.at === at,
        ":class": () => ({ warn: this.folderNote.err }),
        "x-text": () => this.folderNote.text,
      };
    },
    // never throws: an unreachable server reads like any other failure
    async folderCall(url, method, body) {
      try {
        const { ok, data } = await apiFetch(url, method, body);
        return { ok, data, error: data?.error || "that didn't work" };
      } catch { return { ok: false, data: null, error: "couldn't reach kb web" }; }
    },
    // resolves to the reply, or null after saying in card `at` what went wrong
    async folderRequest(at, url, method, body) {
      const { ok, data, error } = await this.folderCall(url, method, body);
      if (ok) return data;
      this.folderSay(at, error, true);
      return null;
    },
    // one change at a time, followed by a fresh list
    async folderTask(fn) {
      if (this.folderBusy) return;
      this.folderBusy = true;
      try { await fn(); await this.loadFolders(); }
      finally { this.folderBusy = false; }
    },
    scanFolders() {
      return this.folderTask(async () => {
        this.scanResult = null;
        this.folderSay("scan", "Scanning…");
        const data = await this.folderRequest("scan", "/api/folders/scan", "POST", { directory: this.scanDir });
        if (!data) return;
        this.scanResult = data;
        const skipped = data.ignored.length ? ` ${data.ignored.length} ignored, skipped.` : "";
        this.folderSay("scan", (data.found.length
          ? `${data.found.length} with documentation under ${data.directory}.`
          : `No docs/ folders with Markdown under ${data.directory}.`) + skipped);
      });
    },
    addedAs(path) { return this.docsFolders.find((f) => f.path === path)?.name || ""; },
    scanNew() { return (this.scanResult?.found || []).filter((found) => !this.addedAs(found.path)); },
    addFound(found) {
      return this.folderTask(async () => {
        const { ok, data, error } = await this.folderCall("/api/folders", "POST", { path: found.path });
        if (ok) { this.folderSay("scan", `Added ${data.name}.`); return; }
        if (!data?.name_taken) { this.folderSay("scan", error, true); return; }
        // two projects with the same directory name: hand it to the form to be named
        this.addPath = found.path;
        this.addName = "";
        this.folderSay("add", `“${data.name_taken}” is taken: give this folder another name.`, true);
        this.$nextTick(() => this.$refs.addName.focus());
      });
    },
    addAllFound() {
      return this.folderTask(async () => {
        const failed = [];
        let added = 0;
        for (const found of this.scanNew()) {
          const { ok, data, error } = await this.folderCall("/api/folders", "POST", { path: found.path });
          if (ok) added++;
          else failed.push(`${found.path} (${data?.name_taken ? "name taken: use Add to name it" : error})`);
        }
        // said beside the button: the top of a long list is out of sight
        this.folderSay("add-all", `Added ${added}.` + (failed.length ? ` Not added: ${failed.join(", ")}` : ""), failed.length > 0);
      });
    },
    addFolderByPath() {
      return this.folderTask(async () => {
        const { ok, data, error } = await this.folderCall("/api/folders", "POST", { path: this.addPath, name: this.addName });
        if (!ok) {
          this.folderSay("add", data?.name_taken ? `“${data.name_taken}” is taken: pick another name.` : error, true);
          return;
        }
        this.addPath = "";
        this.addName = "";
        this.folderSay("add", `Added ${data.name} (${this.pageCount(data.pages)}).`);
      });
    },
    ignorePath(at, path) {
      // ignoring an added folder takes it off the list too, so it asks like Remove does
      if (this.addedAs(path) && this.adminNeedsConfirm(`folder-ignore:${path}`)) return;
      return this.folderTask(async () => {
        const data = await this.folderRequest(at, "/api/folders/ignore", "POST", { path });
        if (!data) return;
        if (this.scanResult) {
          this.scanResult.found = this.scanResult.found.filter(
            (found) => found.path !== data.ignored && !found.path.startsWith(data.ignored + "/"));
        }
        if (data.removed && data.removed === this.docsProject) this.leaveDocs();
        this.folderSay(at, `Ignoring ${data.ignored}.`);
      });
    },
    unignorePath(path) {
      return this.folderTask(async () => {
        const data = await this.folderRequest("ignored", "/api/folders/unignore", "POST", { path });
        if (data) this.folderSay("ignored", `Scans will find ${data.unignored} again.`);
      });
    },
    removeFolder(name) {
      if (this.adminNeedsConfirm(`folder:${name}`)) return;
      return this.folderTask(async () => {
        const data = await this.folderRequest("list", `/api/folders/${encodeURIComponent(name)}`, "DELETE");
        if (!data) return;
        if (name === this.docsProject) this.leaveDocs();
        this.folderSay("list", `Removed ${name}. Its files are untouched.`);
      });
    },

    openProject(name) { this.openDoc(name, ""); },
    async openDoc(project, path) {
      // (only awaits while editing, so a plain open stays synchronous)
      if (this.modalEditing && !(await this.commitEdit())) return;
      if (this.modalOpen) this.closeEntryModal();
      history.pushState(null, "", docHash(project, path));
      this.showDocRoute();
    },
    leaveDocs() {
      if (!this.docsOpen) return;
      this.docsOpen = false;
      this._docsSeq++;
      history.pushState(null, "", location.pathname + location.search);
      window.scrollTo(0, 0);
    },

    // Shows whatever page the address names, or leaves the view if it names none.
    async showDocRoute({ keepScroll = false } = {}) {
      const hash = location.hash;
      const route = parseDocHash(hash);
      const seq = ++this._docsSeq;
      if (!route) { this.docsOpen = false; return; }
      if (this.modalOpen) {
        if (this.modalEditing && !(await this.commitEdit())) return;
        if (seq !== this._docsSeq) return;
        this.closeEntryModal();
        history.replaceState(null, "", hash);  // closing an entry clears the address
      }
      const entering = !this.docsOpen || this.docsProject !== route.project;
      this.docsOpen = true;
      this.docsMsg = "";
      this.docsError = "";
      if (entering) {
        this.docsProject = route.project;
        this.docsTree = docTree([]);
        this.docsOpenGroups = {};
        this.docsPage = null;
        this.docsHtml = "";
        this.docsLoading = true;
      }
      const base = `/api/folders/${encodeURIComponent(route.project)}`;
      const folder = await apiFetch(base, "GET");
      if (seq !== this._docsSeq) return;
      if (!folder.ok) { this.docFailed(folder.data?.error || "couldn't load this project"); return; }
      const pages = folder.data.pages;
      this.docsTree = docTree(pages);
      const path = route.path || (this.docsTree.top[0] || this.docsTree.groups[0]?.pages[0] || this.docsTree.rest[0])?.path;
      if (!path) { this.docFailed("This folder has no Markdown pages."); return; }
      const page = await apiFetch(`${base}/page?path=${encodeURIComponent(path)}`, "GET");
      if (seq !== this._docsSeq) return;
      if (!page.ok) { this.docFailed(page.data?.error || "couldn't load this page"); return; }
      const html = renderMarkdown(page.data.body,
        docRenderOptions(route.project, page.data.path, new Set(pages.map((p) => p.path))));
      const unchanged = html === this.docsHtml;
      this.docsPage = page.data;
      this.docsHtml = html;
      this.docsLoading = false;
      if (page.data.area) this.docsOpenGroups[page.data.area] = true;
      if (keepScroll && unchanged) return;
      this.afterShown(() => {
        const target = route.heading && document.getElementById("doc-" + route.heading.toLowerCase());
        if (target) target.scrollIntoView({ block: "start" });
        else if (!keepScroll) window.scrollTo(0, 0);
        document.querySelector("#docs-tree .active")?.scrollIntoView({ block: "nearest" });
      });
    },
    docFailed(message) {
      this.docsError = message;
      this.docsPage = null;
      this.docsHtml = "";
      this.docsLoading = false;
    },

    docLink(page) { return docHash(this.docsProject, page.path); },
    isDoc(page) { return this.docsPage?.path === page.path; },
    toggleDocGroup(dir) { this.docsOpenGroups[dir] = !this.docsOpenGroups[dir]; },
    docCrumbs() {
      if (!this.docsPage) return this.docsProject;
      return [this.docsProject, this.docsPage.area, this.docsPage.title].filter(Boolean).join(" / ");
    },
    async openDocFile() {
      const page = this.docsPage;
      if (!page) return;
      const { ok, data } = await apiFetch(`/api/folders/${encodeURIComponent(page.project)}/open`, "POST", { path: page.path });
      this.docsMsg = ok ? `Opened with ${data.with}` : data?.error || "couldn't open the file";
    },
    async copyDocPath() {
      if (!this.docsPage) return;
      try { await navigator.clipboard.writeText(this.docsPage.file); this.docsMsg = "Path copied"; }
      catch { this.docsMsg = this.docsPage.file; }
    },
  };
}
