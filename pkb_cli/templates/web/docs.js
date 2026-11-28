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
    docsOpen: false,
    docsProject: "",
    docsDocsDir: "",
    docsPages: [],
    docsTree: { top: [], groups: [], rest: [] },
    docsOpenGroups: {},
    docsPage: null,
    docsHtml: "",
    docsError: "",
    docsMsg: "",
    docsLoading: false,
    _docsSeq: 0,

    docsInit() {
      // init() runs twice (see bootHashDone), so listen only once
      if (window.__kbDocsListeners) return;
      window.__kbDocsListeners = true;
      window.addEventListener("popstate", () => this.showDocRoute());
      // pages change outside kb: look again when the tab comes back
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "visible" && this.docsOpen) this.showDocRoute({ keepScroll: true });
      });
      this.loadFolders();
      if (parseDocHash(location.hash)) this.showDocRoute();
    },
    async loadFolders() {
      const { ok, data } = await apiFetch("/api/folders", "GET");
      if (ok) this.docsFolders = data.items;
    },

    openProject(name) { this.openDoc(name, ""); },
    openDoc(project, path) {
      if (!this.guardUnsaved()) return;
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
        if (!this.guardUnsaved()) return;
        this.closeEntryModal();
        history.replaceState(null, "", hash);  // closing an entry clears the address
      }
      const entering = !this.docsOpen || this.docsProject !== route.project;
      this.docsOpen = true;
      this.docsMsg = "";
      this.docsError = "";
      if (entering) {
        this.docsProject = route.project;
        this.docsPages = [];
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
      this.docsDocsDir = folder.data.docs;
      this.docsPages = folder.data.pages;
      this.docsTree = docTree(this.docsPages);
      const path = route.path || (this.docsTree.top[0] || this.docsTree.groups[0]?.pages[0] || this.docsTree.rest[0])?.path;
      if (!path) { this.docFailed("This folder has no Markdown pages."); return; }
      const page = await apiFetch(`${base}/page?path=${encodeURIComponent(path)}`, "GET");
      if (seq !== this._docsSeq) return;
      if (!page.ok) { this.docFailed(page.data?.error || "couldn't load this page"); return; }
      const html = renderMarkdown(page.data.body,
        docRenderOptions(route.project, page.data.path, new Set(this.docsPages.map((p) => p.path))));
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
