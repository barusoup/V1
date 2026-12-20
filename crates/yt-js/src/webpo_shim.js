// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

// The browser surface BotGuard's VM touches while it loads and snapshots.
//
// The VM is a fingerprinting and attestation program: it reads canvas, navigator, screen and
// storage surfaces, and may schedule timers and animation frames while it works. These stubs
// answer with inert values (as JSDOM, which the reference implementations run it under, does
// for anything unimplemented). Timers are a small queue the Rust pump drains: QuickJS has no
// event loop of its own, so `__webpo_run_timers` is called from Rust between job pumps.
//
// Some stubs are deliberately faithful rather than inert: `atob`/`btoa` throw on invalid input
// like the real ones, an aborted AbortSignal fires its listeners, and canvas has no context.
// The VM checks these behaviours when deciding whether the WebPO minter may register at all,
// and a stub that merely returns something plausible is treated as a fake environment.

var __noop = function () {};
var __inert = function () { return __inert; };
__inert.toString = function () { return ""; };
__inert.valueOf = function () { return 0; };

var window = globalThis;
var self = globalThis;
// BotGuard's shared codebase reaches the global object through the bare `global`
// alias in places: with `global` undefined those engines never register (verified:
// deleting it in a working JSDOM run kills the minter signal, restoring it in
globalThis.global = globalThis;
// BotGuard's shared codebase also reaches for Node's `process` on its Node path
// (bgutil-pot runs it in Node with JSDOM; with neither `global` nor `process`
// present, as in a bare QuickJS context, its WebPO engine never registers).
// A shape-faithful stub is enough: the VM reads versions/platform and schedules
// nextTick work, it does not shell out. The app is Windows-only, hence win32/x64.
if (typeof globalThis.process === "undefined") {
  globalThis.process = {
    versions: { node: "22.11.0", v8: "12.4.756.22", uv: "1.51.0", zlib: "1.3.1", brotli: "1.1.0", ares: "1.34.0", modules: "127", nghttp2: "1.64.0", napi: "9", openssl: "3.0.15" },
    platform: "win32",
    arch: "x64",
    env: {},
    argv: [],
    pid: 4242,
    ppid: 0,
    title: "node",
    nextTick: function (cb) {
      var args = Array.prototype.slice.call(arguments, 1);
      queueMicrotask(function () { cb.apply(null, args); });
    },
    cwd: function () { return "C:\\"; },
    exit: __noop,
    kill: __noop,
    hrtime: { bigint: function () { return BigInt(Date.now()) * 1000000n; } },
    memoryUsage: function () { return { rss: 0, heapTotal: 0, heapUsed: 0, external: 0, arrayBuffers: 0 }; },
    uptime: function () { return 0; },
    stdout: { write: __noop },
    stderr: { write: __noop },
    stdin: {},
  };
}

// --- Timers (drained by the Rust pump) ---
var __timers = [];
var __nextTimerId = 1;
globalThis.setTimeout = function (fn, ms) {
  var id = __nextTimerId++;
  __timers.push({ id: id, at: Date.now() + Math.max(0, ms | 0), fn: fn, interval: 0 });
  return id;
};
globalThis.setInterval = function (fn, ms) {
  var id = __nextTimerId++;
  var every = Math.max(1, ms | 0);
  __timers.push({ id: id, at: Date.now() + every, fn: fn, interval: every });
  return id;
};
globalThis.clearTimeout = function (id) {
  __timers = __timers.filter(function (t) { return t.id !== id; });
};
globalThis.clearInterval = globalThis.clearTimeout;
globalThis.__webpo_run_timers = function () {
  var now = Date.now();
  var due = [];
  var keep = [];
  for (var i = 0; i < __timers.length; i++) {
    if (__timers[i].at <= now) due.push(__timers[i]); else keep.push(__timers[i]);
  }
  __timers = keep;
  for (var j = 0; j < due.length; j++) {
    try { due[j].fn(); } catch (err) { var __te = (globalThis.__timerErrors = globalThis.__timerErrors || []); if (__te.length < 20) __te.push(String((err && err.stack) || err)); }
    if (due[j].interval > 0) { due[j].at = now + due[j].interval; __timers.push(due[j]); }
  }
  return due.length;
};
globalThis.requestAnimationFrame = function (cb) {
  return globalThis.setTimeout(function () { cb(Date.now()); }, 16);
};
globalThis.cancelAnimationFrame = globalThis.clearTimeout;
globalThis.queueMicrotask = globalThis.queueMicrotask || function (cb) { Promise.resolve().then(cb); };

// Window-surface classes. BotGuard checks the window/document realm it is in
// (constructors present, instances of them, toStringTags) before it will register
// its WebPO minter, so the shim carries a believable set, as JSDOM's window does.
function __windowClass(parent, name) {
  function C() {}
  if (name) Object.defineProperty(C, "name", { value: name, configurable: true });
  C.prototype = Object.create(parent ? parent.prototype : Object.prototype);
  C.prototype.constructor = C;
  return C;
}
var EventTarget = __windowClass(null, "EventTarget");
EventTarget.prototype.addEventListener = __noop;
EventTarget.prototype.removeEventListener = __noop;
EventTarget.prototype.dispatchEvent = function () { return true; };
var Window = __windowClass(EventTarget, "Window");
var Document = __windowClass(EventTarget, "Document");
var HTMLDocument = __windowClass(Document, "HTMLDocument");
var Navigator = __windowClass(null, "Navigator");
var Location = __windowClass(null, "Location");
var Screen = __windowClass(null, "Screen");
var History = __windowClass(null, "History");
var Storage = __windowClass(null, "Storage");
var Performance = __windowClass(EventTarget, "Performance");
var DOMImplementation = __windowClass(null, "DOMImplementation");
var CSSStyleDeclaration = __windowClass(null, "CSSStyleDeclaration");
HTMLDocument.prototype[Symbol.toStringTag] = "HTMLDocument";
Window.prototype[Symbol.toStringTag] = "Window";
Navigator.prototype[Symbol.toStringTag] = "Navigator";
Location.prototype[Symbol.toStringTag] = "Location";
Screen.prototype[Symbol.toStringTag] = "Screen";
History.prototype[Symbol.toStringTag] = "History";
Storage.prototype[Symbol.toStringTag] = "Storage";
Performance.prototype[Symbol.toStringTag] = "Performance";
CSSStyleDeclaration.prototype[Symbol.toStringTag] = "CSSStyleDeclaration";
Document.prototype[Symbol.toStringTag] = "Document";
globalThis.EventTarget = EventTarget;
globalThis.Window = Window;
globalThis.Document = Document;
globalThis.HTMLDocument = HTMLDocument;
globalThis.Navigator = Navigator;
globalThis.Location = Location;
globalThis.Screen = Screen;
globalThis.History = History;
globalThis.Storage = Storage;
globalThis.Performance = Performance;
globalThis.DOMImplementation = DOMImplementation;
globalThis.CSSStyleDeclaration = CSSStyleDeclaration;

var navigator = {
  userAgent:
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36(KHTML, like Gecko)",
  appName: "Netscape",
  appVersion: "5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36(KHTML, like Gecko)",
  platform: "MacIntel",
  language: "en-US",
  languages: ["en-US", "en"],
  cookieEnabled: true,
  onLine: true,
  javaEnabled: function () { return false; },
  webdriver: false,
  vendor: "Google Inc.",
  hardwareConcurrency: 8,
  deviceMemory: 8,
  maxTouchPoints: 0,
  plugins: [],
  mimeTypes: [],
  connection: { effectiveType: "4g", downlink: 10, rtt: 50, saveData: false },
  mediaDevices: {
    enumerateDevices: function () { return Promise.resolve([]); },
    getUserMedia: function () { return Promise.reject(new Error("not allowed")); },
  },
  permissions: { query: function () { return Promise.resolve({ state: "prompt" }); } },
  storage: {
    estimate: function () { return Promise.resolve({ usage: 0, quota: 1073741824 }); },
    persisted: function () { return Promise.resolve(false); },
    persist: function () { return Promise.resolve(false); },
  },
  userAgentData: {
    brands: [
      { brand: "Chromium", version: "126" },
      { brand: "Google Chrome", version: "126" },
      { brand: "Not-A.Brand", version: "99" },
    ],
    mobile: false, platform: "macOS",
    getHighEntropyValues: function (hints) {
      var full = {
        architecture: "arm", bitness: "64", model: "", platform: "macOS",
        platformVersion: "14.5.0", uaFullVersion: "126.0.6478.127",
        fullVersionList: [
          { brand: "Chromium", version: "126.0.6478.127" },
          { brand: "Google Chrome", version: "126.0.6478.127" },
          { brand: "Not-A.Brand", version: "99.0.0.0" },
        ],
      };
      var out = {}; var list = hints || [];
      for (var i = 0; i < list.length; i++) { if (list[i] in full) out[list[i]] = full[list[i]]; }
      return Promise.resolve(out);
    },
    toJSON: function () { return { brands: this.brands, mobile: this.mobile, platform: this.platform }; },
  },
};

var location = {
  href: "https://www.youtube.com/",
  origin: "https://www.youtube.com",
  hostname: "www.youtube.com",
  host: "www.youtube.com",
  protocol: "https:",
  pathname: "/",
  search: "",
  hash: "",
};

var screen = {
  width: 1512, height: 982, availWidth: 1512, availHeight: 949,
  colorDepth: 24, pixelDepth: 24,
  orientation: { angle: 0, type: "landscape-primary" },
};

function __storage() {
  var map = new Map();
  var storage = {
    getItem: function (k) { var v = map.get(String(k)); return v === undefined ? null : v; },
    setItem: function (k, v) { map.set(String(k), String(v)); },
    removeItem: function (k) { map.delete(String(k)); },
    clear: function () { map.clear(); },
    key: function (i) { var keys = Array.from(map.keys()); return i >= 0 && i < keys.length ? keys[i] : null; },
  };
  Object.defineProperty(storage, "length", {
    get: function () { return map.size; },
    enumerable: true, configurable: true,
  });
  return storage;
}
var localStorage = __storage();
var sessionStorage = __storage();

function __makeStyle() {
  var style = { cssText: "" };
  Object.setPrototypeOf(style, CSSStyleDeclaration.prototype);
  return style;
}
// Element classes with a working prototype chain: BotGuard checks `instanceof` on the
// elements it creates (notably IMG and IFRAME) before it will register its WebPO minter.
function __elementClass(parent, name) {
  function C() {}
  if (name) Object.defineProperty(C, "name", { value: name, configurable: true });
  C.prototype = Object.create(parent ? parent.prototype : Object.prototype);
  C.prototype.constructor = C;
  return C;
}
var Node = __elementClass(EventTarget, "Node");
// Node type constants (WebIDL exposes them on both the constructor and the prototype;
// BotGuard's element probe reads them off created elements).
var __nodeConstants = { ELEMENT_NODE: 1, ATTRIBUTE_NODE: 2, TEXT_NODE: 3, CDATA_SECTION_NODE: 4, ENTITY_REFERENCE_NODE: 5, ENTITY_NODE: 6, PROCESSING_INSTRUCTION_NODE: 7, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_TYPE_NODE: 10, DOCUMENT_FRAGMENT_NODE: 11, NOTATION_NODE: 12 };
for (var __nc in __nodeConstants) { Node[__nc] = __nodeConstants[__nc]; Node.prototype[__nc] = __nodeConstants[__nc]; }
var Element = __elementClass(Node, "Element");
var HTMLElement = __elementClass(Element, "HTMLElement");
var HTMLIFrameElement = __elementClass(HTMLElement, "HTMLIFrameElement");
var HTMLImageElement = __elementClass(HTMLElement, "HTMLImageElement");
var HTMLCanvasElement = __elementClass(HTMLElement, "HTMLCanvasElement");
var HTMLMediaElement = __elementClass(HTMLElement, "HTMLMediaElement");
var HTMLAudioElement = __elementClass(HTMLMediaElement, "HTMLAudioElement");
var HTMLVideoElement = __elementClass(HTMLMediaElement, "HTMLVideoElement");
var HTMLDivElement = __elementClass(HTMLElement, "HTMLDivElement");
var HTMLSpanElement = __elementClass(HTMLElement, "HTMLSpanElement");
var HTMLInputElement = __elementClass(HTMLElement, "HTMLInputElement");
var HTMLScriptElement = __elementClass(HTMLElement, "HTMLScriptElement");
var HTMLAnchorElement = __elementClass(HTMLElement, "HTMLAnchorElement");
var HTMLButtonElement = __elementClass(HTMLElement, "HTMLButtonElement");
var HTMLSelectElement = __elementClass(HTMLElement, "HTMLSelectElement");
var HTMLTextAreaElement = __elementClass(HTMLElement, "HTMLTextAreaElement");
var HTMLObjectElement = __elementClass(HTMLElement, "HTMLObjectElement");
var HTMLEmbedElement = __elementClass(HTMLElement, "HTMLEmbedElement");
var SVGSVGElement = __elementClass(Element, "SVGSVGElement");
var HTMLBodyElement = __elementClass(HTMLElement, "HTMLBodyElement");
var HTMLHtmlElement = __elementClass(HTMLElement, "HTMLHtmlElement");
var HTMLHeadElement = __elementClass(HTMLElement, "HTMLHeadElement");
var HTMLTitleElement = __elementClass(HTMLElement, "HTMLTitleElement");
var Text = __elementClass(Node, "Text");
var Comment = __elementClass(Node, "Comment");
var DocumentFragment = __elementClass(Node, "DocumentFragment");
var DOMTokenList = __elementClass(null, "DOMTokenList");
var DOMStringMap = __elementClass(null, "DOMStringMap");
var HTMLCollection = __elementClass(null, "HTMLCollection");
var NodeList = __elementClass(null, "NodeList");
var PluginArray = __elementClass(null, "PluginArray");
var MimeTypeArray = __elementClass(null, "MimeTypeArray");
globalThis.Node = Node;
globalThis.Element = Element;
globalThis.HTMLElement = HTMLElement;
globalThis.HTMLIFrameElement = HTMLIFrameElement;
globalThis.HTMLImageElement = HTMLImageElement;
globalThis.HTMLCanvasElement = HTMLCanvasElement;
globalThis.HTMLMediaElement = HTMLMediaElement;
globalThis.HTMLAudioElement = HTMLAudioElement;
globalThis.HTMLVideoElement = HTMLVideoElement;
globalThis.SVGSVGElement = SVGSVGElement;
globalThis.Text = Text;
globalThis.Comment = Comment;
globalThis.DocumentFragment = DocumentFragment;
globalThis.DOMTokenList = DOMTokenList;
globalThis.DOMStringMap = DOMStringMap;
globalThis.HTMLCollection = HTMLCollection;
globalThis.NodeList = NodeList;
globalThis.PluginArray = PluginArray;
globalThis.MimeTypeArray = MimeTypeArray;
Node.prototype[Symbol.toStringTag] = "Node";
Element.prototype[Symbol.toStringTag] = "Element";
HTMLElement.prototype[Symbol.toStringTag] = "HTMLElement";
HTMLIFrameElement.prototype[Symbol.toStringTag] = "HTMLIFrameElement";
HTMLImageElement.prototype[Symbol.toStringTag] = "HTMLImageElement";
HTMLCanvasElement.prototype[Symbol.toStringTag] = "HTMLCanvasElement";
Object.defineProperty(HTMLCanvasElement.prototype, "width", {
  get: function () { var s = __elData.get(this); return s && s.canvasWidth !== undefined ? s.canvasWidth : 300; },
  set: function (v) { __elState(this).canvasWidth = v >>> 0; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLCanvasElement.prototype, "height", {
  get: function () { var s = __elData.get(this); return s && s.canvasHeight !== undefined ? s.canvasHeight : 150; },
  set: function (v) { __elState(this).canvasHeight = v >>> 0; },
  enumerable: true, configurable: true,
});
HTMLMediaElement.prototype[Symbol.toStringTag] = "HTMLMediaElement";
HTMLAudioElement.prototype[Symbol.toStringTag] = "HTMLAudioElement";
HTMLVideoElement.prototype[Symbol.toStringTag] = "HTMLVideoElement";
HTMLDivElement.prototype[Symbol.toStringTag] = "HTMLDivElement";
HTMLSpanElement.prototype[Symbol.toStringTag] = "HTMLSpanElement";
HTMLInputElement.prototype[Symbol.toStringTag] = "HTMLInputElement";
HTMLScriptElement.prototype[Symbol.toStringTag] = "HTMLScriptElement";
HTMLAnchorElement.prototype[Symbol.toStringTag] = "HTMLAnchorElement";
HTMLButtonElement.prototype[Symbol.toStringTag] = "HTMLButtonElement";
HTMLSelectElement.prototype[Symbol.toStringTag] = "HTMLSelectElement";
HTMLTextAreaElement.prototype[Symbol.toStringTag] = "HTMLTextAreaElement";
HTMLObjectElement.prototype[Symbol.toStringTag] = "HTMLObjectElement";
HTMLEmbedElement.prototype[Symbol.toStringTag] = "HTMLEmbedElement";
SVGSVGElement.prototype[Symbol.toStringTag] = "SVGSVGElement";
HTMLBodyElement.prototype[Symbol.toStringTag] = "HTMLBodyElement";
HTMLHtmlElement.prototype[Symbol.toStringTag] = "HTMLHtmlElement";
HTMLHeadElement.prototype[Symbol.toStringTag] = "HTMLHeadElement";
HTMLTitleElement.prototype[Symbol.toStringTag] = "HTMLTitleElement";
Text.prototype[Symbol.toStringTag] = "Text";
Comment.prototype[Symbol.toStringTag] = "Comment";
DocumentFragment.prototype[Symbol.toStringTag] = "DocumentFragment";
DOMTokenList.prototype[Symbol.toStringTag] = "DOMTokenList";
DOMStringMap.prototype[Symbol.toStringTag] = "DOMStringMap";
HTMLCollection.prototype[Symbol.toStringTag] = "HTMLCollection";
NodeList.prototype[Symbol.toStringTag] = "NodeList";
PluginArray.prototype[Symbol.toStringTag] = "PluginArray";
MimeTypeArray.prototype[Symbol.toStringTag] = "MimeTypeArray";
Object.defineProperty(Node.prototype, "nodeType", {
  get: function () { var s = __elData.get(this); return s && s.nodeType !== undefined ? s.nodeType : 1; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Element.prototype, "localName", {
  get: function () { var s = __elData.get(this); return s && s.tagName ? s.tagName.toLowerCase() : undefined; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Element.prototype, "prefix", {
  get: function () { return null; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Node.prototype, "ownerDocument", {
  get: function () { var s = __elData.get(this); return s ? s.ownerDocument : null; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Node.prototype, "isConnected", {
  get: function () { var s = __elData.get(this); return s ? s.isConnected : false; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Element.prototype, "tagName", {
  get: function () { var s = __elData.get(this); return s && s.tagName !== undefined ? s.tagName : undefined; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Element.prototype, "nodeName", {
  get: function () { var s = __elData.get(this); return s && s.nodeName !== undefined ? s.nodeName : undefined; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLElement.prototype, "style", {
  get: function () { var s = __elState(this); if (!s.style) s.style = __makeStyle(); return s.style; },
  set: function (v) { __elState(this).style = v; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLImageElement.prototype, "complete", {
  get: function () { var s = __elData.get(this); return s && s.complete !== undefined ? s.complete : true; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLImageElement.prototype, "src", {
  get: function () { var s = __elData.get(this); return s && s.srcValue !== undefined ? s.srcValue : ""; },
  set: function (v) {
    var s = __elState(this);
    s.srcValue = String(v);
    s.currentSrc = s.srcValue;
    if (s.srcValue === "") {
      s.complete = true;
    } else {
      s.complete = false;
      var el = this;
      setTimeout(function () { __elState(el).complete = true; __fireEvent(el, "load"); }, 0);
    }
  },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLImageElement.prototype, "decode", {
  value: function () { return Promise.resolve(undefined); },
  writable: true, enumerable: false, configurable: true,
});
Object.defineProperty(HTMLImageElement.prototype, "naturalWidth", {
  get: function () { var s = __elData.get(this); return s && s.naturalWidth !== undefined ? s.naturalWidth : 0; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLImageElement.prototype, "naturalHeight", {
  get: function () { var s = __elData.get(this); return s && s.naturalHeight !== undefined ? s.naturalHeight : 0; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLImageElement.prototype, "currentSrc", {
  get: function () { var s = __elData.get(this); return s && s.currentSrc !== undefined ? s.currentSrc : ""; },
  enumerable: true, configurable: true,
});
Object.defineProperty(HTMLAnchorElement.prototype, "href", {
  get: function () { var s = __elData.get(this); return s && s.anchorHref !== undefined ? s.anchorHref : ""; },
  set: function (v) {
    var s = __elState(this);
    var raw = String(v);
    if (raw === "") {
      s.anchorHref = "";
      s.protocol = ":"; s.host = ""; s.hostname = ""; s.port = "";
      s.pathname = ""; s.search = ""; s.hash = ""; s.origin = "";
      return;
    }
    var resolved = raw;
    if (raw.charAt(0) === "/") resolved = "https://www.youtube.com" + raw;
    else if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(raw)) resolved = "https://www.youtube.com/" + raw;
    s.anchorHref = resolved;
    try {
      var u = new URL(resolved);
      s.protocol = u.protocol; s.host = u.host; s.hostname = u.hostname;
      s.port = u.port; s.pathname = u.pathname; s.search = u.search;
      s.hash = u.hash; s.origin = u.origin;
    } catch (e) {
      s.protocol = ":"; s.host = ""; s.hostname = ""; s.port = "";
      s.pathname = ""; s.search = ""; s.hash = ""; s.origin = "";
    }
  },
  enumerable: true, configurable: true,
});
["protocol", "host", "hostname", "port", "pathname", "search", "hash", "origin"].forEach(function (prop) {
  Object.defineProperty(HTMLAnchorElement.prototype, prop, {
    get: function () { var s = __elData.get(this); var v = s && s[prop]; return v !== undefined ? v : (prop === "protocol" ? ":" : ""); },
    enumerable: true, configurable: true,
  });
});
function __protoMethod(proto, name, fn) {
  Object.defineProperty(proto, name, { value: fn, writable: true, enumerable: false, configurable: true });
}
function __protoAccessor(proto, name, get, set) {
  var d = { get: get, enumerable: true, configurable: true };
  if (set) d.set = set;
  Object.defineProperty(proto, name, d);
}
// Node/Element/HTMLElement surface on the prototypes, as in a real DOM: instances carry
// no own enumerable properties (backing state lives in __elData).
__protoAccessor(Node.prototype, "parentNode", function () { var s = __elData.get(this); return s && s.parentNode ? s.parentNode : null; }, function (v) { __elState(this).parentNode = v; });
__protoAccessor(Node.prototype, "parentElement", function () { var s = __elData.get(this); return s && s.parentElement ? s.parentElement : null; }, function (v) { __elState(this).parentElement = v; });
__protoAccessor(Node.prototype, "firstChild", function () { var s = __elData.get(this); return s && s.childNodes[0] ? s.childNodes[0] : null; });
__protoAccessor(Node.prototype, "lastChild", function () { var s = __elData.get(this); return s && s.childNodes.length ? s.childNodes[s.childNodes.length - 1] : null; });
__protoAccessor(Node.prototype, "nextSibling", function () { var s = __elData.get(this); if (!s || !s.parentNode) return null; var ps = __elData.get(s.parentNode); if (!ps) return null; var i = ps.childNodes.indexOf(this); return i >= 0 && ps.childNodes[i + 1] ? ps.childNodes[i + 1] : null; });
__protoAccessor(Node.prototype, "previousSibling", function () { var s = __elData.get(this); if (!s || !s.parentNode) return null; var ps = __elData.get(s.parentNode); if (!ps) return null; var i = ps.childNodes.indexOf(this); return i > 0 ? ps.childNodes[i - 1] : null; });
__protoAccessor(Node.prototype, "childNodes", function () { var s = __elState(this); if (!s.nodeColl) s.nodeColl = __makeCollection(s.childNodes, NodeList.prototype, "NodeList"); return s.nodeColl; });
__protoAccessor(Node.prototype, "textContent", function () { var s = __elData.get(this); return s && s.textContent !== undefined ? s.textContent : ""; }, function (v) { var s = __elState(this); s.textContent = v == null ? "" : String(v); s.childNodes.length = 0; s.children.length = 0; });
__protoAccessor(Node.prototype, "namespaceURI", function () { return "http://www.w3.org/1999/xhtml"; });
__protoAccessor(Element.prototype, "children", function () { var s = __elState(this); if (!s.childColl) s.childColl = __makeCollection(s.children, HTMLCollection.prototype, "HTMLCollection"); return s.childColl; });
__protoAccessor(Element.prototype, "className", function () { var s = __elData.get(this); return s && s.className !== undefined ? s.className : ""; }, function (v) { var s = __elState(this); s.className = String(v); if (s.classes) s.classes = String(v).split(/\s+/).filter(Boolean); });
__protoAccessor(Element.prototype, "id", function () { var s = __elData.get(this); return s && s.id !== undefined ? s.id : ""; }, function (v) { __elState(this).id = String(v); });
__protoAccessor(Element.prototype, "innerHTML", function () { var s = __elData.get(this); return s && s.innerHTML !== undefined ? s.innerHTML : ""; }, function (v) { __elState(this).innerHTML = String(v); });
__protoAccessor(Element.prototype, "dataset", function () { var s = __elState(this); if (!s.datasetObj) { s.datasetObj = {}; Object.setPrototypeOf(s.datasetObj, DOMStringMap.prototype); } return s.datasetObj; });
__protoAccessor(Element.prototype, "classList", function () { var s = __elState(this); if (!s.classListObj) s.classListObj = __makeTokenList(this); return s.classListObj; });
__protoAccessor(Element.prototype, "attributes", function () { var s = __elState(this); if (!s.attrsColl) s.attrsColl = __makeCollection([], NodeList.prototype, "NamedNodeMap"); return s.attrsColl; });
__protoAccessor(HTMLElement.prototype, "offsetWidth", function () { return 0; });
__protoAccessor(HTMLElement.prototype, "offsetHeight", function () { return 0; });
__protoAccessor(HTMLElement.prototype, "clientWidth", function () { return 0; });
__protoAccessor(HTMLElement.prototype, "clientHeight", function () { return 0; });
__protoAccessor(HTMLElement.prototype, "scrollWidth", function () { return 0; });
__protoAccessor(HTMLElement.prototype, "scrollHeight", function () { return 0; });
__protoAccessor(HTMLElement.prototype, "scrollTop", function () { var s = __elData.get(this); return s && s.scrollTop !== undefined ? s.scrollTop : 0; }, function (v) { __elState(this).scrollTop = Number(v) || 0; });
__protoAccessor(HTMLElement.prototype, "scrollLeft", function () { var s = __elData.get(this); return s && s.scrollLeft !== undefined ? s.scrollLeft : 0; }, function (v) { __elState(this).scrollLeft = Number(v) || 0; });
__protoAccessor(HTMLElement.prototype, "tabIndex", function () { var s = __elData.get(this); if (s && s.tabIndex !== undefined) return s.tabIndex; var t = s && s.tagName; return t === "A" || t === "IFRAME" || t === "INPUT" || t === "BUTTON" || t === "SELECT" || t === "TEXTAREA" ? 0 : -1; }, function (v) { __elState(this).tabIndex = Number(v) || 0; });
__protoAccessor(HTMLMediaElement.prototype, "currentTime", function () { var s = __elData.get(this); return s && s.currentTime !== undefined ? s.currentTime : 0; }, function (v) { __elState(this).currentTime = Number(v) || 0; });
__protoAccessor(HTMLMediaElement.prototype, "duration", function () { var s = __elData.get(this); return s && s.duration !== undefined ? s.duration : NaN; });
__protoAccessor(HTMLMediaElement.prototype, "paused", function () { var s = __elData.get(this); return s && s.paused !== undefined ? s.paused : true; });
__protoAccessor(HTMLMediaElement.prototype, "readyState", function () { return 0; });
__protoAccessor(HTMLMediaElement.prototype, "networkState", function () { return 0; });
__protoAccessor(HTMLInputElement.prototype, "value", function () { var s = __elData.get(this); return s && s.value !== undefined ? s.value : ""; }, function (v) { __elState(this).value = String(v); });
__protoAccessor(HTMLTextAreaElement.prototype, "value", function () { var s = __elData.get(this); return s && s.value !== undefined ? s.value : ""; }, function (v) { __elState(this).value = String(v); });
__protoAccessor(HTMLIFrameElement.prototype, "contentWindow", function () { var s = __elData.get(this); return s && s.contentWindow ? s.contentWindow : null; }, function (v) { __elState(this).contentWindow = v; });
__protoAccessor(HTMLIFrameElement.prototype, "contentDocument", function () { var s = __elData.get(this); return s && s.contentDocument ? s.contentDocument : null; }, function (v) { __elState(this).contentDocument = v; });
__protoAccessor(HTMLIFrameElement.prototype, "src", function () { var s = __elData.get(this); return s && s.iframeSrc !== undefined ? s.iframeSrc : ""; }, function (v) { __elState(this).iframeSrc = String(v); });
var __tokenListData = new WeakMap();
function __makeTokenList(el) {
  var obj = {};
  Object.setPrototypeOf(obj, DOMTokenList.prototype);
  var s = __elState(el);
  if (!s.classes) s.classes = String(s.className || "").split(/\s+/).filter(Boolean);
  __tokenListData.set(obj, { el: el, classes: s.classes });
  return obj;
}
function __syncTokenList(d) { __elState(d.el).className = d.classes.join(" "); }
__protoMethod(DOMTokenList.prototype, "add", function () { var d = __tokenListData.get(this); if (!d) return; for (var i = 0; i < arguments.length; i++) { var c = String(arguments[i]); if (c && d.classes.indexOf(c) < 0) d.classes.push(c); } __syncTokenList(d); });
__protoMethod(DOMTokenList.prototype, "remove", function () { var d = __tokenListData.get(this); if (!d) return; for (var i = 0; i < arguments.length; i++) { var j = d.classes.indexOf(String(arguments[i])); if (j >= 0) d.classes.splice(j, 1); } __syncTokenList(d); });
__protoMethod(DOMTokenList.prototype, "contains", function (c) { var d = __tokenListData.get(this); return !!d && d.classes.indexOf(String(c)) >= 0; });
__protoMethod(DOMTokenList.prototype, "toggle", function (c, force) { var d = __tokenListData.get(this); if (!d) return false; var has = d.classes.indexOf(String(c)) >= 0; var want = force === undefined ? !has : !!force; if (want && !has) d.classes.push(String(c)); if (!want && has) d.classes.splice(d.classes.indexOf(String(c)), 1); __syncTokenList(d); return want; });
__protoMethod(DOMTokenList.prototype, "item", function (i) { var d = __tokenListData.get(this); return d && d.classes[i] !== undefined ? d.classes[i] : null; });
__protoMethod(DOMTokenList.prototype, "replace", function (oldC, newC) { var d = __tokenListData.get(this); if (!d) return false; var i = d.classes.indexOf(String(oldC)); if (i < 0) return false; d.classes[i] = String(newC); __syncTokenList(d); return true; });
__protoMethod(DOMTokenList.prototype, "supports", function () { return false; });
__protoMethod(DOMTokenList.prototype, "toString", function () { var d = __tokenListData.get(this); return d ? d.classes.join(" ") : ""; });
Object.defineProperty(DOMTokenList.prototype, "length", { get: function () { var d = __tokenListData.get(this); return d ? d.classes.length : 0; }, enumerable: true, configurable: true });
Object.defineProperty(DOMTokenList.prototype, "value", { get: function () { var d = __tokenListData.get(this); return d ? d.classes.join(" ") : ""; }, set: function (v) { var d = __tokenListData.get(this); if (d) { d.classes = String(v).split(/\s+/).filter(Boolean); __syncTokenList(d); } }, enumerable: true, configurable: true });
DOMTokenList.prototype[Symbol.iterator] = function () { var d = __tokenListData.get(this); return (d ? d.classes : [])[Symbol.iterator](); };
__protoMethod(CSSStyleDeclaration.prototype, "setProperty", function (name, value) { this[name] = value; });
__protoMethod(CSSStyleDeclaration.prototype, "getPropertyValue", function (name) { return this[name] != null ? String(this[name]) : ""; });
__protoMethod(CSSStyleDeclaration.prototype, "removeProperty", function (name) { var old = this.getPropertyValue(name); delete this[name]; return old; });
__protoMethod(CSSStyleDeclaration.prototype, "getPropertyPriority", function () { return ""; });
__protoMethod(Node.prototype, "appendChild", function (c) {
  if (c && c.parentNode) c.parentNode.removeChild(c);
  var ps = __elState(this);
  ps.childNodes.push(c);
  if (c && c.nodeType === 1) ps.children.push(c);
  if (c) {
    c.parentNode = this;
    c.parentElement = this.nodeType === 1 ? this : null;
    __setConnected(c, true);
    if (c.tagName === "IFRAME" && !c.contentWindow) {
      c.contentWindow = __makeWindowStub();
      c.contentDocument = c.contentWindow.document;
      c.contentWindow.frameElement = c;
      var cwForLoad = c.contentWindow;
      var frameForLoad = c;
      setTimeout(function () { __fireEvent(frameForLoad, "load"); __fireEvent(cwForLoad, "load"); }, 0);
    }
  }
  return c;
});
__protoMethod(Node.prototype, "removeChild", function (c) {
  var ps = __elState(this);
  var i = ps.childNodes.indexOf(c);
  if (i >= 0) ps.childNodes.splice(i, 1);
  var j = ps.children.indexOf(c);
  if (j >= 0) ps.children.splice(j, 1);
  if (c) { c.parentNode = null; c.parentElement = null; __setConnected(c, false); }
  return c;
});
__protoMethod(Node.prototype, "insertBefore", function (c, ref) {
  if (!ref) return this.appendChild(c);
  if (c && c.parentNode) c.parentNode.removeChild(c);
  var ps = __elState(this);
  var i = ps.childNodes.indexOf(ref);
  if (i < 0) return this.appendChild(c);
  ps.childNodes.splice(i, 0, c);
  if (c && c.nodeType === 1) { var ci = ps.children.indexOf(ref); if (ci >= 0) ps.children.splice(ci, 0, c); else ps.children.push(c); }
  if (c) { c.parentNode = this; c.parentElement = this.nodeType === 1 ? this : null; __setConnected(c, true); }
  return c;
});
__protoMethod(Node.prototype, "replaceChild", function (newC, oldC) {
  var ps = __elState(this);
  var i = ps.childNodes.indexOf(oldC);
  if (i < 0) return oldC;
  this.removeChild(oldC);
  if (newC && newC.parentNode) newC.parentNode.removeChild(newC);
  ps.childNodes.splice(Math.min(i, ps.childNodes.length), 0, newC);
  if (newC && newC.nodeType === 1) { var ci = ps.children.indexOf(oldC); if (ci >= 0) ps.children.splice(ci, 1, newC); else ps.children.push(newC); }
  if (newC) { newC.parentNode = this; newC.parentElement = this.nodeType === 1 ? this : null; __setConnected(newC, true); }
  return oldC;
});
__protoMethod(Node.prototype, "contains", function (other) {
  var queue = __elState(this).childNodes.slice();
  while (queue.length) {
    var cur = queue.shift();
    if (cur === other) return true;
    if (cur) { var cs = __elData.get(cur); if (cs) queue.push.apply(queue, cs.childNodes); }
  }
  return other === this;
});
__protoMethod(Node.prototype, "cloneNode", function (deep) {
  var copy = __makeElement(__elData.get(this).tagName || "div");
  copy.className = this.className || "";
  copy.id = this.id || "";
  if (deep) {
    var kids = __elState(this).childNodes.slice();
    for (var i = 0; i < kids.length; i++) {
      var k = kids[i];
      if (k && k.nodeType === 1) copy.appendChild(k.cloneNode(true));
      else if (k && k.nodeType === 3 && this.ownerDocument) copy.appendChild(this.ownerDocument.createTextNode(k.data || ""));
    }
  }
  return copy;
});
__protoMethod(Node.prototype, "getRootNode", function () { var n = this; while (n && n.parentNode) n = n.parentNode; return n; });
__protoMethod(Node.prototype, "hasChildNodes", function () { return __elState(this).childNodes.length > 0; });
__protoMethod(Node.prototype, "normalize", function () {});
__protoMethod(Node.prototype, "isSameNode", function (other) { return this === other; });
__protoMethod(Node.prototype, "isEqualNode", function (other) { return this === other; });
__protoMethod(Node.prototype, "addEventListener", function (type, cb) { __addListener(this, type, cb); });
__protoMethod(Node.prototype, "removeEventListener", function (type, cb) { __removeListener(this, type, cb); });
__protoMethod(Node.prototype, "dispatchEvent", function (ev) { return __fireEvent(this, ev && ev.type); });
__protoMethod(Element.prototype, "setAttribute", function (name, value) { var s = __elState(this); s.attrs = s.attrs || {}; s.attrs[String(name)] = String(value); if (String(name) === "id") this.id = String(value); else if (String(name) === "class") this.className = String(value); });
__protoMethod(Element.prototype, "getAttribute", function (name) { var s = __elData.get(this); if (s && s.attrs && String(name) in s.attrs) return s.attrs[String(name)]; if (String(name) === "id") return this.id || null; if (String(name) === "class") return this.className || null; var v = this[name]; return v != null ? String(v) : null; });
__protoMethod(Element.prototype, "removeAttribute", function (name) { var s = __elData.get(this); if (s && s.attrs) delete s.attrs[String(name)]; if (String(name) === "id") this.id = ""; else if (String(name) === "class") this.className = ""; });
__protoMethod(Element.prototype, "hasAttribute", function (name) { return this.getAttribute(name) !== null; });
__protoMethod(Element.prototype, "getAttributeNames", function () { var s = __elData.get(this); return s && s.attrs ? Object.keys(s.attrs) : []; });
__protoMethod(Element.prototype, "toggleAttribute", function (name, force) { var has = this.hasAttribute(name); var want = force === undefined ? !has : !!force; if (want) this.setAttribute(name, ""); else this.removeAttribute(name); return want; });
__protoMethod(Element.prototype, "getBoundingClientRect", function () { return { x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0 }; });
__protoMethod(Element.prototype, "getClientRects", function () { return __makeCollection([], NodeList.prototype, "DOMRectList"); });
__protoMethod(Element.prototype, "querySelector", function () { return null; });
__protoMethod(Element.prototype, "querySelectorAll", function () { return __makeCollection([], NodeList.prototype, "NodeList"); });
__protoMethod(Element.prototype, "getElementsByTagName", function (t) { return __makeCollection(__collectByTag(this, t), HTMLCollection.prototype, "HTMLCollection"); });
__protoMethod(Element.prototype, "getElementsByClassName", function (cls) { var want = String(cls).split(/\s+/).filter(Boolean); var matched = __collectByTag(this, "*").filter(function (el) { var have = String(el.className || "").split(/\s+/); return want.every(function (w) { return have.indexOf(w) >= 0; }); }); return __makeCollection(matched, HTMLCollection.prototype, "HTMLCollection"); });
__protoMethod(Element.prototype, "matches", function (sel) { var s = String(sel || "").trim(); if (!s || s === "*") return true; if (s.charAt(0) === ".") return this.classList ? this.classList.contains(s.slice(1)) : false; if (s.charAt(0) === "#") return this.id === s.slice(1); return this.tagName === s.toUpperCase(); });
__protoMethod(Element.prototype, "closest", function (sel) { var n = this; while (n) { if (n.nodeType === 1 && n.matches && n.matches(sel)) return n; n = n.parentElement || n.parentNode; } return null; });
__protoMethod(Element.prototype, "insertAdjacentHTML", function () {});
__protoMethod(Element.prototype, "insertAdjacentText", function () {});
__protoMethod(Element.prototype, "insertAdjacentElement", function () { return null; });
__protoMethod(Element.prototype, "scrollIntoView", function () {});
__protoMethod(Element.prototype, "getAnimations", function () { return []; });
__protoMethod(Element.prototype, "setPointerCapture", function () {});
__protoMethod(Element.prototype, "releasePointerCapture", function () {});
__protoMethod(Element.prototype, "hasPointerCapture", function () { return false; });
__protoMethod(Element.prototype, "getAttributeNS", function () { return null; });
__protoMethod(Element.prototype, "setAttributeNS", function () {});
__protoMethod(Element.prototype, "removeAttributeNS", function () {});
__protoMethod(Element.prototype, "hasAttributeNS", function () { return false; });
__protoMethod(HTMLElement.prototype, "focus", function () {});
__protoMethod(HTMLElement.prototype, "blur", function () {});
__protoMethod(HTMLElement.prototype, "click", function () {});
__protoMethod(HTMLCanvasElement.prototype, "getContext", function () { return null; });
__protoMethod(HTMLCanvasElement.prototype, "toDataURL", function () { return undefined; });
__protoMethod(HTMLCanvasElement.prototype, "toBlob", function (cb) { if (cb) cb(null); });
__protoMethod(HTMLMediaElement.prototype, "canPlayType", function () { return ""; });
__protoMethod(HTMLMediaElement.prototype, "play", function () { return Promise.resolve(); });
__protoMethod(HTMLMediaElement.prototype, "pause", function () {});
__protoMethod(HTMLMediaElement.prototype, "load", function () {});
// Generated from a JSDOM descriptor dump: element surface BotGuard probes read
// (ARIA, content attributes, mixin methods, constants) with JSDOM-matching defaults.
__protoMethod(Element.prototype, "after", function () {});
__protoMethod(Element.prototype, "append", function () {});
__protoAccessor(Element.prototype, "ariaAtomic", function () { var s = __elData.get(this); return s && "__prop_ariaAtomic" in s ? s["__prop_ariaAtomic"] : null; }, function (v) { __elState(this)["__prop_ariaAtomic"] = v; });
__protoAccessor(Element.prototype, "ariaAutoComplete", function () { var s = __elData.get(this); return s && "__prop_ariaAutoComplete" in s ? s["__prop_ariaAutoComplete"] : null; }, function (v) { __elState(this)["__prop_ariaAutoComplete"] = v; });
__protoAccessor(Element.prototype, "ariaBrailleLabel", function () { var s = __elData.get(this); return s && "__prop_ariaBrailleLabel" in s ? s["__prop_ariaBrailleLabel"] : null; }, function (v) { __elState(this)["__prop_ariaBrailleLabel"] = v; });
__protoAccessor(Element.prototype, "ariaBrailleRoleDescription", function () { var s = __elData.get(this); return s && "__prop_ariaBrailleRoleDescription" in s ? s["__prop_ariaBrailleRoleDescription"] : null; }, function (v) { __elState(this)["__prop_ariaBrailleRoleDescription"] = v; });
__protoAccessor(Element.prototype, "ariaBusy", function () { var s = __elData.get(this); return s && "__prop_ariaBusy" in s ? s["__prop_ariaBusy"] : null; }, function (v) { __elState(this)["__prop_ariaBusy"] = v; });
__protoAccessor(Element.prototype, "ariaChecked", function () { var s = __elData.get(this); return s && "__prop_ariaChecked" in s ? s["__prop_ariaChecked"] : null; }, function (v) { __elState(this)["__prop_ariaChecked"] = v; });
__protoAccessor(Element.prototype, "ariaColCount", function () { var s = __elData.get(this); return s && "__prop_ariaColCount" in s ? s["__prop_ariaColCount"] : null; }, function (v) { __elState(this)["__prop_ariaColCount"] = v; });
__protoAccessor(Element.prototype, "ariaColIndex", function () { var s = __elData.get(this); return s && "__prop_ariaColIndex" in s ? s["__prop_ariaColIndex"] : null; }, function (v) { __elState(this)["__prop_ariaColIndex"] = v; });
__protoAccessor(Element.prototype, "ariaColIndexText", function () { var s = __elData.get(this); return s && "__prop_ariaColIndexText" in s ? s["__prop_ariaColIndexText"] : null; }, function (v) { __elState(this)["__prop_ariaColIndexText"] = v; });
__protoAccessor(Element.prototype, "ariaColSpan", function () { var s = __elData.get(this); return s && "__prop_ariaColSpan" in s ? s["__prop_ariaColSpan"] : null; }, function (v) { __elState(this)["__prop_ariaColSpan"] = v; });
__protoAccessor(Element.prototype, "ariaCurrent", function () { var s = __elData.get(this); return s && "__prop_ariaCurrent" in s ? s["__prop_ariaCurrent"] : null; }, function (v) { __elState(this)["__prop_ariaCurrent"] = v; });
__protoAccessor(Element.prototype, "ariaDescription", function () { var s = __elData.get(this); return s && "__prop_ariaDescription" in s ? s["__prop_ariaDescription"] : null; }, function (v) { __elState(this)["__prop_ariaDescription"] = v; });
__protoAccessor(Element.prototype, "ariaDisabled", function () { var s = __elData.get(this); return s && "__prop_ariaDisabled" in s ? s["__prop_ariaDisabled"] : null; }, function (v) { __elState(this)["__prop_ariaDisabled"] = v; });
__protoAccessor(Element.prototype, "ariaExpanded", function () { var s = __elData.get(this); return s && "__prop_ariaExpanded" in s ? s["__prop_ariaExpanded"] : null; }, function (v) { __elState(this)["__prop_ariaExpanded"] = v; });
__protoAccessor(Element.prototype, "ariaHasPopup", function () { var s = __elData.get(this); return s && "__prop_ariaHasPopup" in s ? s["__prop_ariaHasPopup"] : null; }, function (v) { __elState(this)["__prop_ariaHasPopup"] = v; });
__protoAccessor(Element.prototype, "ariaHidden", function () { var s = __elData.get(this); return s && "__prop_ariaHidden" in s ? s["__prop_ariaHidden"] : null; }, function (v) { __elState(this)["__prop_ariaHidden"] = v; });
__protoAccessor(Element.prototype, "ariaInvalid", function () { var s = __elData.get(this); return s && "__prop_ariaInvalid" in s ? s["__prop_ariaInvalid"] : null; }, function (v) { __elState(this)["__prop_ariaInvalid"] = v; });
__protoAccessor(Element.prototype, "ariaKeyShortcuts", function () { var s = __elData.get(this); return s && "__prop_ariaKeyShortcuts" in s ? s["__prop_ariaKeyShortcuts"] : null; }, function (v) { __elState(this)["__prop_ariaKeyShortcuts"] = v; });
__protoAccessor(Element.prototype, "ariaLabel", function () { var s = __elData.get(this); return s && "__prop_ariaLabel" in s ? s["__prop_ariaLabel"] : null; }, function (v) { __elState(this)["__prop_ariaLabel"] = v; });
__protoAccessor(Element.prototype, "ariaLevel", function () { var s = __elData.get(this); return s && "__prop_ariaLevel" in s ? s["__prop_ariaLevel"] : null; }, function (v) { __elState(this)["__prop_ariaLevel"] = v; });
__protoAccessor(Element.prototype, "ariaLive", function () { var s = __elData.get(this); return s && "__prop_ariaLive" in s ? s["__prop_ariaLive"] : null; }, function (v) { __elState(this)["__prop_ariaLive"] = v; });
__protoAccessor(Element.prototype, "ariaModal", function () { var s = __elData.get(this); return s && "__prop_ariaModal" in s ? s["__prop_ariaModal"] : null; }, function (v) { __elState(this)["__prop_ariaModal"] = v; });
__protoAccessor(Element.prototype, "ariaMultiLine", function () { var s = __elData.get(this); return s && "__prop_ariaMultiLine" in s ? s["__prop_ariaMultiLine"] : null; }, function (v) { __elState(this)["__prop_ariaMultiLine"] = v; });
__protoAccessor(Element.prototype, "ariaMultiSelectable", function () { var s = __elData.get(this); return s && "__prop_ariaMultiSelectable" in s ? s["__prop_ariaMultiSelectable"] : null; }, function (v) { __elState(this)["__prop_ariaMultiSelectable"] = v; });
__protoAccessor(Element.prototype, "ariaOrientation", function () { var s = __elData.get(this); return s && "__prop_ariaOrientation" in s ? s["__prop_ariaOrientation"] : null; }, function (v) { __elState(this)["__prop_ariaOrientation"] = v; });
__protoAccessor(Element.prototype, "ariaPlaceholder", function () { var s = __elData.get(this); return s && "__prop_ariaPlaceholder" in s ? s["__prop_ariaPlaceholder"] : null; }, function (v) { __elState(this)["__prop_ariaPlaceholder"] = v; });
__protoAccessor(Element.prototype, "ariaPosInSet", function () { var s = __elData.get(this); return s && "__prop_ariaPosInSet" in s ? s["__prop_ariaPosInSet"] : null; }, function (v) { __elState(this)["__prop_ariaPosInSet"] = v; });
__protoAccessor(Element.prototype, "ariaPressed", function () { var s = __elData.get(this); return s && "__prop_ariaPressed" in s ? s["__prop_ariaPressed"] : null; }, function (v) { __elState(this)["__prop_ariaPressed"] = v; });
__protoAccessor(Element.prototype, "ariaReadOnly", function () { var s = __elData.get(this); return s && "__prop_ariaReadOnly" in s ? s["__prop_ariaReadOnly"] : null; }, function (v) { __elState(this)["__prop_ariaReadOnly"] = v; });
__protoAccessor(Element.prototype, "ariaRelevant", function () { var s = __elData.get(this); return s && "__prop_ariaRelevant" in s ? s["__prop_ariaRelevant"] : null; }, function (v) { __elState(this)["__prop_ariaRelevant"] = v; });
__protoAccessor(Element.prototype, "ariaRequired", function () { var s = __elData.get(this); return s && "__prop_ariaRequired" in s ? s["__prop_ariaRequired"] : null; }, function (v) { __elState(this)["__prop_ariaRequired"] = v; });
__protoAccessor(Element.prototype, "ariaRoleDescription", function () { var s = __elData.get(this); return s && "__prop_ariaRoleDescription" in s ? s["__prop_ariaRoleDescription"] : null; }, function (v) { __elState(this)["__prop_ariaRoleDescription"] = v; });
__protoAccessor(Element.prototype, "ariaRowCount", function () { var s = __elData.get(this); return s && "__prop_ariaRowCount" in s ? s["__prop_ariaRowCount"] : null; }, function (v) { __elState(this)["__prop_ariaRowCount"] = v; });
__protoAccessor(Element.prototype, "ariaRowIndex", function () { var s = __elData.get(this); return s && "__prop_ariaRowIndex" in s ? s["__prop_ariaRowIndex"] : null; }, function (v) { __elState(this)["__prop_ariaRowIndex"] = v; });
__protoAccessor(Element.prototype, "ariaRowIndexText", function () { var s = __elData.get(this); return s && "__prop_ariaRowIndexText" in s ? s["__prop_ariaRowIndexText"] : null; }, function (v) { __elState(this)["__prop_ariaRowIndexText"] = v; });
__protoAccessor(Element.prototype, "ariaRowSpan", function () { var s = __elData.get(this); return s && "__prop_ariaRowSpan" in s ? s["__prop_ariaRowSpan"] : null; }, function (v) { __elState(this)["__prop_ariaRowSpan"] = v; });
__protoAccessor(Element.prototype, "ariaSelected", function () { var s = __elData.get(this); return s && "__prop_ariaSelected" in s ? s["__prop_ariaSelected"] : null; }, function (v) { __elState(this)["__prop_ariaSelected"] = v; });
__protoAccessor(Element.prototype, "ariaSetSize", function () { var s = __elData.get(this); return s && "__prop_ariaSetSize" in s ? s["__prop_ariaSetSize"] : null; }, function (v) { __elState(this)["__prop_ariaSetSize"] = v; });
__protoAccessor(Element.prototype, "ariaSort", function () { var s = __elData.get(this); return s && "__prop_ariaSort" in s ? s["__prop_ariaSort"] : null; }, function (v) { __elState(this)["__prop_ariaSort"] = v; });
__protoAccessor(Element.prototype, "ariaValueMax", function () { var s = __elData.get(this); return s && "__prop_ariaValueMax" in s ? s["__prop_ariaValueMax"] : null; }, function (v) { __elState(this)["__prop_ariaValueMax"] = v; });
__protoAccessor(Element.prototype, "ariaValueMin", function () { var s = __elData.get(this); return s && "__prop_ariaValueMin" in s ? s["__prop_ariaValueMin"] : null; }, function (v) { __elState(this)["__prop_ariaValueMin"] = v; });
__protoAccessor(Element.prototype, "ariaValueNow", function () { var s = __elData.get(this); return s && "__prop_ariaValueNow" in s ? s["__prop_ariaValueNow"] : null; }, function (v) { __elState(this)["__prop_ariaValueNow"] = v; });
__protoAccessor(Element.prototype, "ariaValueText", function () { var s = __elData.get(this); return s && "__prop_ariaValueText" in s ? s["__prop_ariaValueText"] : null; }, function (v) { __elState(this)["__prop_ariaValueText"] = v; });
__protoAccessor(Element.prototype, "assignedSlot", function () { var s = __elData.get(this); return s && "__prop_assignedSlot" in s ? s["__prop_assignedSlot"] : null; }, function (v) { __elState(this)["__prop_assignedSlot"] = v; });
__protoMethod(Element.prototype, "attachShadow", function () {});
__protoMethod(Element.prototype, "before", function () {});
__protoAccessor(Element.prototype, "childElementCount", function () { var s = __elData.get(this); return s && "__prop_childElementCount" in s ? s["__prop_childElementCount"] : 0; }, function (v) { __elState(this)["__prop_childElementCount"] = Number(v); });
__protoAccessor(Element.prototype, "clientLeft", function () { var s = __elData.get(this); return s && "__prop_clientLeft" in s ? s["__prop_clientLeft"] : 0; }, function (v) { __elState(this)["__prop_clientLeft"] = Number(v); });
__protoAccessor(Element.prototype, "clientTop", function () { var s = __elData.get(this); return s && "__prop_clientTop" in s ? s["__prop_clientTop"] : 0; }, function (v) { __elState(this)["__prop_clientTop"] = Number(v); });
__protoAccessor(Element.prototype, "firstElementChild", function () { var s = __elData.get(this); return s && "__prop_firstElementChild" in s ? s["__prop_firstElementChild"] : null; }, function (v) { __elState(this)["__prop_firstElementChild"] = v; });
__protoMethod(Element.prototype, "getAttributeNode", function () {});
__protoMethod(Element.prototype, "getAttributeNodeNS", function () {});
__protoMethod(Element.prototype, "getElementsByTagNameNS", function () {});
__protoMethod(Element.prototype, "hasAttributes", function () {});
__protoAccessor(Element.prototype, "lastElementChild", function () { var s = __elData.get(this); return s && "__prop_lastElementChild" in s ? s["__prop_lastElementChild"] : null; }, function (v) { __elState(this)["__prop_lastElementChild"] = v; });
__protoAccessor(Element.prototype, "nextElementSibling", function () { var s = __elData.get(this); return s && "__prop_nextElementSibling" in s ? s["__prop_nextElementSibling"] : null; }, function (v) { __elState(this)["__prop_nextElementSibling"] = v; });
__protoAccessor(Element.prototype, "outerHTML", function () { var s = __elData.get(this); return s && "__prop_outerHTML" in s ? s["__prop_outerHTML"] : "<img>"; }, function (v) { __elState(this)["__prop_outerHTML"] = String(v); });
__protoMethod(Element.prototype, "prepend", function () {});
__protoAccessor(Element.prototype, "previousElementSibling", function () { var s = __elData.get(this); return s && "__prop_previousElementSibling" in s ? s["__prop_previousElementSibling"] : null; }, function (v) { __elState(this)["__prop_previousElementSibling"] = v; });
__protoMethod(Element.prototype, "remove", function () {});
__protoMethod(Element.prototype, "removeAttributeNode", function () {});
__protoMethod(Element.prototype, "replaceChildren", function () {});
__protoMethod(Element.prototype, "replaceWith", function () {});
__protoAccessor(Element.prototype, "role", function () { var s = __elData.get(this); return s && "__prop_role" in s ? s["__prop_role"] : null; }, function (v) { __elState(this)["__prop_role"] = v; });
__protoMethod(Element.prototype, "setAttributeNode", function () {});
__protoMethod(Element.prototype, "setAttributeNodeNS", function () {});
__protoAccessor(Element.prototype, "shadowRoot", function () { var s = __elData.get(this); return s && "__prop_shadowRoot" in s ? s["__prop_shadowRoot"] : null; }, function (v) { __elState(this)["__prop_shadowRoot"] = v; });
__protoAccessor(Element.prototype, "slot", function () { var s = __elData.get(this); return s && "__prop_slot" in s ? s["__prop_slot"] : ""; }, function (v) { __elState(this)["__prop_slot"] = String(v); });
__protoMethod(Element.prototype, "webkitMatchesSelector", function () {});
__protoAccessor(HTMLAnchorElement.prototype, "charset", function () { var s = __elData.get(this); return s && "__prop_charset" in s ? s["__prop_charset"] : ""; }, function (v) { __elState(this)["__prop_charset"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "coords", function () { var s = __elData.get(this); return s && "__prop_coords" in s ? s["__prop_coords"] : ""; }, function (v) { __elState(this)["__prop_coords"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "download", function () { var s = __elData.get(this); return s && "__prop_download" in s ? s["__prop_download"] : ""; }, function (v) { __elState(this)["__prop_download"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "hreflang", function () { var s = __elData.get(this); return s && "__prop_hreflang" in s ? s["__prop_hreflang"] : ""; }, function (v) { __elState(this)["__prop_hreflang"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "password", function () { var s = __elData.get(this); return s && "__prop_password" in s ? s["__prop_password"] : ""; }, function (v) { __elState(this)["__prop_password"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "rel", function () { var s = __elData.get(this); return s && "__prop_rel" in s ? s["__prop_rel"] : ""; }, function (v) { __elState(this)["__prop_rel"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "rev", function () { var s = __elData.get(this); return s && "__prop_rev" in s ? s["__prop_rev"] : ""; }, function (v) { __elState(this)["__prop_rev"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "shape", function () { var s = __elData.get(this); return s && "__prop_shape" in s ? s["__prop_shape"] : ""; }, function (v) { __elState(this)["__prop_shape"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "target", function () { var s = __elData.get(this); return s && "__prop_target" in s ? s["__prop_target"] : ""; }, function (v) { __elState(this)["__prop_target"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "text", function () { var s = __elData.get(this); return s && "__prop_text" in s ? s["__prop_text"] : ""; }, function (v) { __elState(this)["__prop_text"] = String(v); });
__protoMethod(HTMLAnchorElement.prototype, "toString", function () {});
__protoAccessor(HTMLAnchorElement.prototype, "type", function () { var s = __elData.get(this); return s && "__prop_type" in s ? s["__prop_type"] : ""; }, function (v) { __elState(this)["__prop_type"] = String(v); });
__protoAccessor(HTMLAnchorElement.prototype, "username", function () { var s = __elData.get(this); return s && "__prop_username" in s ? s["__prop_username"] : ""; }, function (v) { __elState(this)["__prop_username"] = String(v); });
__protoAccessor(HTMLElement.prototype, "accessKey", function () { var s = __elData.get(this); return s && "__prop_accessKey" in s ? s["__prop_accessKey"] : ""; }, function (v) { __elState(this)["__prop_accessKey"] = String(v); });
__protoMethod(HTMLElement.prototype, "attachInternals", function () {});
__protoAccessor(HTMLElement.prototype, "dir", function () { var s = __elData.get(this); return s && "__prop_dir" in s ? s["__prop_dir"] : ""; }, function (v) { __elState(this)["__prop_dir"] = String(v); });
__protoAccessor(HTMLElement.prototype, "draggable", function () { var s = __elData.get(this); return s && "__prop_draggable" in s ? s["__prop_draggable"] : true; }, function (v) { __elState(this)["__prop_draggable"] = Boolean(v); });
__protoAccessor(HTMLElement.prototype, "headingOffset", function () { var s = __elData.get(this); return s && "__prop_headingOffset" in s ? s["__prop_headingOffset"] : 0; }, function (v) { __elState(this)["__prop_headingOffset"] = Number(v); });
__protoAccessor(HTMLElement.prototype, "headingReset", function () { var s = __elData.get(this); return s && "__prop_headingReset" in s ? s["__prop_headingReset"] : false; }, function (v) { __elState(this)["__prop_headingReset"] = Boolean(v); });
__protoAccessor(HTMLElement.prototype, "hidden", function () { var s = __elData.get(this); return s && "__prop_hidden" in s ? s["__prop_hidden"] : false; }, function (v) { __elState(this)["__prop_hidden"] = Boolean(v); });
__protoAccessor(HTMLElement.prototype, "lang", function () { var s = __elData.get(this); return s && "__prop_lang" in s ? s["__prop_lang"] : ""; }, function (v) { __elState(this)["__prop_lang"] = String(v); });
__protoAccessor(HTMLElement.prototype, "nonce", function () { var s = __elData.get(this); return s && "__prop_nonce" in s ? s["__prop_nonce"] : ""; }, function (v) { __elState(this)["__prop_nonce"] = String(v); });
__protoAccessor(HTMLElement.prototype, "offsetLeft", function () { var s = __elData.get(this); return s && "__prop_offsetLeft" in s ? s["__prop_offsetLeft"] : 0; }, function (v) { __elState(this)["__prop_offsetLeft"] = Number(v); });
__protoAccessor(HTMLElement.prototype, "offsetParent", function () { var s = __elData.get(this); return s && "__prop_offsetParent" in s ? s["__prop_offsetParent"] : null; }, function (v) { __elState(this)["__prop_offsetParent"] = v; });
__protoAccessor(HTMLElement.prototype, "offsetTop", function () { var s = __elData.get(this); return s && "__prop_offsetTop" in s ? s["__prop_offsetTop"] : 0; }, function (v) { __elState(this)["__prop_offsetTop"] = Number(v); });
__protoAccessor(HTMLElement.prototype, "onabort", function () { var s = __elData.get(this); return s && "__prop_onabort" in s ? s["__prop_onabort"] : null; }, function (v) { __elState(this)["__prop_onabort"] = v; });
__protoAccessor(HTMLElement.prototype, "onauxclick", function () { var s = __elData.get(this); return s && "__prop_onauxclick" in s ? s["__prop_onauxclick"] : null; }, function (v) { __elState(this)["__prop_onauxclick"] = v; });
__protoAccessor(HTMLElement.prototype, "onbeforeinput", function () { var s = __elData.get(this); return s && "__prop_onbeforeinput" in s ? s["__prop_onbeforeinput"] : null; }, function (v) { __elState(this)["__prop_onbeforeinput"] = v; });
__protoAccessor(HTMLElement.prototype, "onbeforematch", function () { var s = __elData.get(this); return s && "__prop_onbeforematch" in s ? s["__prop_onbeforematch"] : null; }, function (v) { __elState(this)["__prop_onbeforematch"] = v; });
__protoAccessor(HTMLElement.prototype, "onbeforetoggle", function () { var s = __elData.get(this); return s && "__prop_onbeforetoggle" in s ? s["__prop_onbeforetoggle"] : null; }, function (v) { __elState(this)["__prop_onbeforetoggle"] = v; });
__protoAccessor(HTMLElement.prototype, "onblur", function () { var s = __elData.get(this); return s && "__prop_onblur" in s ? s["__prop_onblur"] : null; }, function (v) { __elState(this)["__prop_onblur"] = v; });
__protoAccessor(HTMLElement.prototype, "oncancel", function () { var s = __elData.get(this); return s && "__prop_oncancel" in s ? s["__prop_oncancel"] : null; }, function (v) { __elState(this)["__prop_oncancel"] = v; });
__protoAccessor(HTMLElement.prototype, "oncanplay", function () { var s = __elData.get(this); return s && "__prop_oncanplay" in s ? s["__prop_oncanplay"] : null; }, function (v) { __elState(this)["__prop_oncanplay"] = v; });
__protoAccessor(HTMLElement.prototype, "oncanplaythrough", function () { var s = __elData.get(this); return s && "__prop_oncanplaythrough" in s ? s["__prop_oncanplaythrough"] : null; }, function (v) { __elState(this)["__prop_oncanplaythrough"] = v; });
__protoAccessor(HTMLElement.prototype, "onchange", function () { var s = __elData.get(this); return s && "__prop_onchange" in s ? s["__prop_onchange"] : null; }, function (v) { __elState(this)["__prop_onchange"] = v; });
__protoAccessor(HTMLElement.prototype, "onclick", function () { var s = __elData.get(this); return s && "__prop_onclick" in s ? s["__prop_onclick"] : null; }, function (v) { __elState(this)["__prop_onclick"] = v; });
__protoAccessor(HTMLElement.prototype, "onclose", function () { var s = __elData.get(this); return s && "__prop_onclose" in s ? s["__prop_onclose"] : null; }, function (v) { __elState(this)["__prop_onclose"] = v; });
__protoAccessor(HTMLElement.prototype, "oncontextlost", function () { var s = __elData.get(this); return s && "__prop_oncontextlost" in s ? s["__prop_oncontextlost"] : null; }, function (v) { __elState(this)["__prop_oncontextlost"] = v; });
__protoAccessor(HTMLElement.prototype, "oncontextmenu", function () { var s = __elData.get(this); return s && "__prop_oncontextmenu" in s ? s["__prop_oncontextmenu"] : null; }, function (v) { __elState(this)["__prop_oncontextmenu"] = v; });
__protoAccessor(HTMLElement.prototype, "oncontextrestored", function () { var s = __elData.get(this); return s && "__prop_oncontextrestored" in s ? s["__prop_oncontextrestored"] : null; }, function (v) { __elState(this)["__prop_oncontextrestored"] = v; });
__protoAccessor(HTMLElement.prototype, "oncopy", function () { var s = __elData.get(this); return s && "__prop_oncopy" in s ? s["__prop_oncopy"] : null; }, function (v) { __elState(this)["__prop_oncopy"] = v; });
__protoAccessor(HTMLElement.prototype, "oncuechange", function () { var s = __elData.get(this); return s && "__prop_oncuechange" in s ? s["__prop_oncuechange"] : null; }, function (v) { __elState(this)["__prop_oncuechange"] = v; });
__protoAccessor(HTMLElement.prototype, "oncut", function () { var s = __elData.get(this); return s && "__prop_oncut" in s ? s["__prop_oncut"] : null; }, function (v) { __elState(this)["__prop_oncut"] = v; });
__protoAccessor(HTMLElement.prototype, "ondblclick", function () { var s = __elData.get(this); return s && "__prop_ondblclick" in s ? s["__prop_ondblclick"] : null; }, function (v) { __elState(this)["__prop_ondblclick"] = v; });
__protoAccessor(HTMLElement.prototype, "ondrag", function () { var s = __elData.get(this); return s && "__prop_ondrag" in s ? s["__prop_ondrag"] : null; }, function (v) { __elState(this)["__prop_ondrag"] = v; });
__protoAccessor(HTMLElement.prototype, "ondragend", function () { var s = __elData.get(this); return s && "__prop_ondragend" in s ? s["__prop_ondragend"] : null; }, function (v) { __elState(this)["__prop_ondragend"] = v; });
__protoAccessor(HTMLElement.prototype, "ondragenter", function () { var s = __elData.get(this); return s && "__prop_ondragenter" in s ? s["__prop_ondragenter"] : null; }, function (v) { __elState(this)["__prop_ondragenter"] = v; });
__protoAccessor(HTMLElement.prototype, "ondragleave", function () { var s = __elData.get(this); return s && "__prop_ondragleave" in s ? s["__prop_ondragleave"] : null; }, function (v) { __elState(this)["__prop_ondragleave"] = v; });
__protoAccessor(HTMLElement.prototype, "ondragover", function () { var s = __elData.get(this); return s && "__prop_ondragover" in s ? s["__prop_ondragover"] : null; }, function (v) { __elState(this)["__prop_ondragover"] = v; });
__protoAccessor(HTMLElement.prototype, "ondragstart", function () { var s = __elData.get(this); return s && "__prop_ondragstart" in s ? s["__prop_ondragstart"] : null; }, function (v) { __elState(this)["__prop_ondragstart"] = v; });
__protoAccessor(HTMLElement.prototype, "ondrop", function () { var s = __elData.get(this); return s && "__prop_ondrop" in s ? s["__prop_ondrop"] : null; }, function (v) { __elState(this)["__prop_ondrop"] = v; });
__protoAccessor(HTMLElement.prototype, "ondurationchange", function () { var s = __elData.get(this); return s && "__prop_ondurationchange" in s ? s["__prop_ondurationchange"] : null; }, function (v) { __elState(this)["__prop_ondurationchange"] = v; });
__protoAccessor(HTMLElement.prototype, "onemptied", function () { var s = __elData.get(this); return s && "__prop_onemptied" in s ? s["__prop_onemptied"] : null; }, function (v) { __elState(this)["__prop_onemptied"] = v; });
__protoAccessor(HTMLElement.prototype, "onended", function () { var s = __elData.get(this); return s && "__prop_onended" in s ? s["__prop_onended"] : null; }, function (v) { __elState(this)["__prop_onended"] = v; });
__protoAccessor(HTMLElement.prototype, "onerror", function () { var s = __elData.get(this); return s && "__prop_onerror" in s ? s["__prop_onerror"] : null; }, function (v) { __elState(this)["__prop_onerror"] = v; });
__protoAccessor(HTMLElement.prototype, "onfocus", function () { var s = __elData.get(this); return s && "__prop_onfocus" in s ? s["__prop_onfocus"] : null; }, function (v) { __elState(this)["__prop_onfocus"] = v; });
__protoAccessor(HTMLElement.prototype, "onformdata", function () { var s = __elData.get(this); return s && "__prop_onformdata" in s ? s["__prop_onformdata"] : null; }, function (v) { __elState(this)["__prop_onformdata"] = v; });
__protoAccessor(HTMLElement.prototype, "ongotpointercapture", function () { var s = __elData.get(this); return s && "__prop_ongotpointercapture" in s ? s["__prop_ongotpointercapture"] : null; }, function (v) { __elState(this)["__prop_ongotpointercapture"] = v; });
__protoAccessor(HTMLElement.prototype, "oninput", function () { var s = __elData.get(this); return s && "__prop_oninput" in s ? s["__prop_oninput"] : null; }, function (v) { __elState(this)["__prop_oninput"] = v; });
__protoAccessor(HTMLElement.prototype, "oninvalid", function () { var s = __elData.get(this); return s && "__prop_oninvalid" in s ? s["__prop_oninvalid"] : null; }, function (v) { __elState(this)["__prop_oninvalid"] = v; });
__protoAccessor(HTMLElement.prototype, "onkeydown", function () { var s = __elData.get(this); return s && "__prop_onkeydown" in s ? s["__prop_onkeydown"] : null; }, function (v) { __elState(this)["__prop_onkeydown"] = v; });
__protoAccessor(HTMLElement.prototype, "onkeypress", function () { var s = __elData.get(this); return s && "__prop_onkeypress" in s ? s["__prop_onkeypress"] : null; }, function (v) { __elState(this)["__prop_onkeypress"] = v; });
__protoAccessor(HTMLElement.prototype, "onkeyup", function () { var s = __elData.get(this); return s && "__prop_onkeyup" in s ? s["__prop_onkeyup"] : null; }, function (v) { __elState(this)["__prop_onkeyup"] = v; });
__protoAccessor(HTMLElement.prototype, "onload", function () { var s = __elData.get(this); return s && "__prop_onload" in s ? s["__prop_onload"] : null; }, function (v) { __elState(this)["__prop_onload"] = v; });
__protoAccessor(HTMLElement.prototype, "onloadeddata", function () { var s = __elData.get(this); return s && "__prop_onloadeddata" in s ? s["__prop_onloadeddata"] : null; }, function (v) { __elState(this)["__prop_onloadeddata"] = v; });
__protoAccessor(HTMLElement.prototype, "onloadedmetadata", function () { var s = __elData.get(this); return s && "__prop_onloadedmetadata" in s ? s["__prop_onloadedmetadata"] : null; }, function (v) { __elState(this)["__prop_onloadedmetadata"] = v; });
__protoAccessor(HTMLElement.prototype, "onloadstart", function () { var s = __elData.get(this); return s && "__prop_onloadstart" in s ? s["__prop_onloadstart"] : null; }, function (v) { __elState(this)["__prop_onloadstart"] = v; });
__protoAccessor(HTMLElement.prototype, "onlostpointercapture", function () { var s = __elData.get(this); return s && "__prop_onlostpointercapture" in s ? s["__prop_onlostpointercapture"] : null; }, function (v) { __elState(this)["__prop_onlostpointercapture"] = v; });
__protoAccessor(HTMLElement.prototype, "onmousedown", function () { var s = __elData.get(this); return s && "__prop_onmousedown" in s ? s["__prop_onmousedown"] : null; }, function (v) { __elState(this)["__prop_onmousedown"] = v; });
__protoAccessor(HTMLElement.prototype, "onmouseenter", function () { var s = __elData.get(this); return s && "__prop_onmouseenter" in s ? s["__prop_onmouseenter"] : null; }, function (v) { __elState(this)["__prop_onmouseenter"] = v; });
__protoAccessor(HTMLElement.prototype, "onmouseleave", function () { var s = __elData.get(this); return s && "__prop_onmouseleave" in s ? s["__prop_onmouseleave"] : null; }, function (v) { __elState(this)["__prop_onmouseleave"] = v; });
__protoAccessor(HTMLElement.prototype, "onmousemove", function () { var s = __elData.get(this); return s && "__prop_onmousemove" in s ? s["__prop_onmousemove"] : null; }, function (v) { __elState(this)["__prop_onmousemove"] = v; });
__protoAccessor(HTMLElement.prototype, "onmouseout", function () { var s = __elData.get(this); return s && "__prop_onmouseout" in s ? s["__prop_onmouseout"] : null; }, function (v) { __elState(this)["__prop_onmouseout"] = v; });
__protoAccessor(HTMLElement.prototype, "onmouseover", function () { var s = __elData.get(this); return s && "__prop_onmouseover" in s ? s["__prop_onmouseover"] : null; }, function (v) { __elState(this)["__prop_onmouseover"] = v; });
__protoAccessor(HTMLElement.prototype, "onmouseup", function () { var s = __elData.get(this); return s && "__prop_onmouseup" in s ? s["__prop_onmouseup"] : null; }, function (v) { __elState(this)["__prop_onmouseup"] = v; });
__protoAccessor(HTMLElement.prototype, "onpaste", function () { var s = __elData.get(this); return s && "__prop_onpaste" in s ? s["__prop_onpaste"] : null; }, function (v) { __elState(this)["__prop_onpaste"] = v; });
__protoAccessor(HTMLElement.prototype, "onpause", function () { var s = __elData.get(this); return s && "__prop_onpause" in s ? s["__prop_onpause"] : null; }, function (v) { __elState(this)["__prop_onpause"] = v; });
__protoAccessor(HTMLElement.prototype, "onplay", function () { var s = __elData.get(this); return s && "__prop_onplay" in s ? s["__prop_onplay"] : null; }, function (v) { __elState(this)["__prop_onplay"] = v; });
__protoAccessor(HTMLElement.prototype, "onplaying", function () { var s = __elData.get(this); return s && "__prop_onplaying" in s ? s["__prop_onplaying"] : null; }, function (v) { __elState(this)["__prop_onplaying"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointercancel", function () { var s = __elData.get(this); return s && "__prop_onpointercancel" in s ? s["__prop_onpointercancel"] : null; }, function (v) { __elState(this)["__prop_onpointercancel"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerdown", function () { var s = __elData.get(this); return s && "__prop_onpointerdown" in s ? s["__prop_onpointerdown"] : null; }, function (v) { __elState(this)["__prop_onpointerdown"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerenter", function () { var s = __elData.get(this); return s && "__prop_onpointerenter" in s ? s["__prop_onpointerenter"] : null; }, function (v) { __elState(this)["__prop_onpointerenter"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerleave", function () { var s = __elData.get(this); return s && "__prop_onpointerleave" in s ? s["__prop_onpointerleave"] : null; }, function (v) { __elState(this)["__prop_onpointerleave"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointermove", function () { var s = __elData.get(this); return s && "__prop_onpointermove" in s ? s["__prop_onpointermove"] : null; }, function (v) { __elState(this)["__prop_onpointermove"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerout", function () { var s = __elData.get(this); return s && "__prop_onpointerout" in s ? s["__prop_onpointerout"] : null; }, function (v) { __elState(this)["__prop_onpointerout"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerover", function () { var s = __elData.get(this); return s && "__prop_onpointerover" in s ? s["__prop_onpointerover"] : null; }, function (v) { __elState(this)["__prop_onpointerover"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerrawupdate", function () { var s = __elData.get(this); return s && "__prop_onpointerrawupdate" in s ? s["__prop_onpointerrawupdate"] : null; }, function (v) { __elState(this)["__prop_onpointerrawupdate"] = v; });
__protoAccessor(HTMLElement.prototype, "onpointerup", function () { var s = __elData.get(this); return s && "__prop_onpointerup" in s ? s["__prop_onpointerup"] : null; }, function (v) { __elState(this)["__prop_onpointerup"] = v; });
__protoAccessor(HTMLElement.prototype, "onprogress", function () { var s = __elData.get(this); return s && "__prop_onprogress" in s ? s["__prop_onprogress"] : null; }, function (v) { __elState(this)["__prop_onprogress"] = v; });
__protoAccessor(HTMLElement.prototype, "onratechange", function () { var s = __elData.get(this); return s && "__prop_onratechange" in s ? s["__prop_onratechange"] : null; }, function (v) { __elState(this)["__prop_onratechange"] = v; });
__protoAccessor(HTMLElement.prototype, "onreset", function () { var s = __elData.get(this); return s && "__prop_onreset" in s ? s["__prop_onreset"] : null; }, function (v) { __elState(this)["__prop_onreset"] = v; });
__protoAccessor(HTMLElement.prototype, "onresize", function () { var s = __elData.get(this); return s && "__prop_onresize" in s ? s["__prop_onresize"] : null; }, function (v) { __elState(this)["__prop_onresize"] = v; });
__protoAccessor(HTMLElement.prototype, "onscroll", function () { var s = __elData.get(this); return s && "__prop_onscroll" in s ? s["__prop_onscroll"] : null; }, function (v) { __elState(this)["__prop_onscroll"] = v; });
__protoAccessor(HTMLElement.prototype, "onscrollend", function () { var s = __elData.get(this); return s && "__prop_onscrollend" in s ? s["__prop_onscrollend"] : null; }, function (v) { __elState(this)["__prop_onscrollend"] = v; });
__protoAccessor(HTMLElement.prototype, "onsecuritypolicyviolation", function () { var s = __elData.get(this); return s && "__prop_onsecuritypolicyviolation" in s ? s["__prop_onsecuritypolicyviolation"] : null; }, function (v) { __elState(this)["__prop_onsecuritypolicyviolation"] = v; });
__protoAccessor(HTMLElement.prototype, "onseeked", function () { var s = __elData.get(this); return s && "__prop_onseeked" in s ? s["__prop_onseeked"] : null; }, function (v) { __elState(this)["__prop_onseeked"] = v; });
__protoAccessor(HTMLElement.prototype, "onseeking", function () { var s = __elData.get(this); return s && "__prop_onseeking" in s ? s["__prop_onseeking"] : null; }, function (v) { __elState(this)["__prop_onseeking"] = v; });
__protoAccessor(HTMLElement.prototype, "onselect", function () { var s = __elData.get(this); return s && "__prop_onselect" in s ? s["__prop_onselect"] : null; }, function (v) { __elState(this)["__prop_onselect"] = v; });
__protoAccessor(HTMLElement.prototype, "onslotchange", function () { var s = __elData.get(this); return s && "__prop_onslotchange" in s ? s["__prop_onslotchange"] : null; }, function (v) { __elState(this)["__prop_onslotchange"] = v; });
__protoAccessor(HTMLElement.prototype, "onstalled", function () { var s = __elData.get(this); return s && "__prop_onstalled" in s ? s["__prop_onstalled"] : null; }, function (v) { __elState(this)["__prop_onstalled"] = v; });
__protoAccessor(HTMLElement.prototype, "onsubmit", function () { var s = __elData.get(this); return s && "__prop_onsubmit" in s ? s["__prop_onsubmit"] : null; }, function (v) { __elState(this)["__prop_onsubmit"] = v; });
__protoAccessor(HTMLElement.prototype, "onsuspend", function () { var s = __elData.get(this); return s && "__prop_onsuspend" in s ? s["__prop_onsuspend"] : null; }, function (v) { __elState(this)["__prop_onsuspend"] = v; });
__protoAccessor(HTMLElement.prototype, "ontimeupdate", function () { var s = __elData.get(this); return s && "__prop_ontimeupdate" in s ? s["__prop_ontimeupdate"] : null; }, function (v) { __elState(this)["__prop_ontimeupdate"] = v; });
__protoAccessor(HTMLElement.prototype, "ontoggle", function () { var s = __elData.get(this); return s && "__prop_ontoggle" in s ? s["__prop_ontoggle"] : null; }, function (v) { __elState(this)["__prop_ontoggle"] = v; });
__protoAccessor(HTMLElement.prototype, "ontouchcancel", function () { var s = __elData.get(this); return s && "__prop_ontouchcancel" in s ? s["__prop_ontouchcancel"] : null; }, function (v) { __elState(this)["__prop_ontouchcancel"] = v; });
__protoAccessor(HTMLElement.prototype, "ontouchend", function () { var s = __elData.get(this); return s && "__prop_ontouchend" in s ? s["__prop_ontouchend"] : null; }, function (v) { __elState(this)["__prop_ontouchend"] = v; });
__protoAccessor(HTMLElement.prototype, "ontouchmove", function () { var s = __elData.get(this); return s && "__prop_ontouchmove" in s ? s["__prop_ontouchmove"] : null; }, function (v) { __elState(this)["__prop_ontouchmove"] = v; });
__protoAccessor(HTMLElement.prototype, "ontouchstart", function () { var s = __elData.get(this); return s && "__prop_ontouchstart" in s ? s["__prop_ontouchstart"] : null; }, function (v) { __elState(this)["__prop_ontouchstart"] = v; });
__protoAccessor(HTMLElement.prototype, "onvolumechange", function () { var s = __elData.get(this); return s && "__prop_onvolumechange" in s ? s["__prop_onvolumechange"] : null; }, function (v) { __elState(this)["__prop_onvolumechange"] = v; });
__protoAccessor(HTMLElement.prototype, "onwaiting", function () { var s = __elData.get(this); return s && "__prop_onwaiting" in s ? s["__prop_onwaiting"] : null; }, function (v) { __elState(this)["__prop_onwaiting"] = v; });
__protoAccessor(HTMLElement.prototype, "onwebkitanimationend", function () { var s = __elData.get(this); return s && "__prop_onwebkitanimationend" in s ? s["__prop_onwebkitanimationend"] : null; }, function (v) { __elState(this)["__prop_onwebkitanimationend"] = v; });
__protoAccessor(HTMLElement.prototype, "onwebkitanimationiteration", function () { var s = __elData.get(this); return s && "__prop_onwebkitanimationiteration" in s ? s["__prop_onwebkitanimationiteration"] : null; }, function (v) { __elState(this)["__prop_onwebkitanimationiteration"] = v; });
__protoAccessor(HTMLElement.prototype, "onwebkitanimationstart", function () { var s = __elData.get(this); return s && "__prop_onwebkitanimationstart" in s ? s["__prop_onwebkitanimationstart"] : null; }, function (v) { __elState(this)["__prop_onwebkitanimationstart"] = v; });
__protoAccessor(HTMLElement.prototype, "onwebkittransitionend", function () { var s = __elData.get(this); return s && "__prop_onwebkittransitionend" in s ? s["__prop_onwebkittransitionend"] : null; }, function (v) { __elState(this)["__prop_onwebkittransitionend"] = v; });
__protoAccessor(HTMLElement.prototype, "onwheel", function () { var s = __elData.get(this); return s && "__prop_onwheel" in s ? s["__prop_onwheel"] : null; }, function (v) { __elState(this)["__prop_onwheel"] = v; });
__protoAccessor(HTMLElement.prototype, "title", function () { var s = __elData.get(this); return s && "__prop_title" in s ? s["__prop_title"] : ""; }, function (v) { __elState(this)["__prop_title"] = String(v); });
__protoAccessor(HTMLElement.prototype, "translate", function () { var s = __elData.get(this); return s && "__prop_translate" in s ? s["__prop_translate"] : true; }, function (v) { __elState(this)["__prop_translate"] = Boolean(v); });
__protoAccessor(HTMLIFrameElement.prototype, "allowFullscreen", function () { var s = __elData.get(this); return s && "__prop_allowFullscreen" in s ? s["__prop_allowFullscreen"] : false; }, function (v) { __elState(this)["__prop_allowFullscreen"] = Boolean(v); });
__protoAccessor(HTMLIFrameElement.prototype, "frameBorder", function () { var s = __elData.get(this); return s && "__prop_frameBorder" in s ? s["__prop_frameBorder"] : ""; }, function (v) { __elState(this)["__prop_frameBorder"] = String(v); });
__protoMethod(HTMLIFrameElement.prototype, "getSVGDocument", function () {});
__protoAccessor(HTMLIFrameElement.prototype, "marginHeight", function () { var s = __elData.get(this); return s && "__prop_marginHeight" in s ? s["__prop_marginHeight"] : ""; }, function (v) { __elState(this)["__prop_marginHeight"] = String(v); });
__protoAccessor(HTMLIFrameElement.prototype, "marginWidth", function () { var s = __elData.get(this); return s && "__prop_marginWidth" in s ? s["__prop_marginWidth"] : ""; }, function (v) { __elState(this)["__prop_marginWidth"] = String(v); });
__protoAccessor(HTMLIFrameElement.prototype, "scrolling", function () { var s = __elData.get(this); return s && "__prop_scrolling" in s ? s["__prop_scrolling"] : ""; }, function (v) { __elState(this)["__prop_scrolling"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "align", function () { var s = __elData.get(this); return s && "__prop_align" in s ? s["__prop_align"] : ""; }, function (v) { __elState(this)["__prop_align"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "border", function () { var s = __elData.get(this); return s && "__prop_border" in s ? s["__prop_border"] : ""; }, function (v) { __elState(this)["__prop_border"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "crossOrigin", function () { var s = __elData.get(this); return s && "__prop_crossOrigin" in s ? s["__prop_crossOrigin"] : null; }, function (v) { __elState(this)["__prop_crossOrigin"] = v; });
__protoAccessor(HTMLImageElement.prototype, "height", function () { var s = __elData.get(this); return s && "__prop_height" in s ? s["__prop_height"] : 0; }, function (v) { __elState(this)["__prop_height"] = Number(v); });
__protoAccessor(HTMLImageElement.prototype, "hspace", function () { var s = __elData.get(this); return s && "__prop_hspace" in s ? s["__prop_hspace"] : 0; }, function (v) { __elState(this)["__prop_hspace"] = Number(v); });
__protoAccessor(HTMLImageElement.prototype, "isMap", function () { var s = __elData.get(this); return s && "__prop_isMap" in s ? s["__prop_isMap"] : false; }, function (v) { __elState(this)["__prop_isMap"] = Boolean(v); });
__protoAccessor(HTMLImageElement.prototype, "longDesc", function () { var s = __elData.get(this); return s && "__prop_longDesc" in s ? s["__prop_longDesc"] : ""; }, function (v) { __elState(this)["__prop_longDesc"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "lowsrc", function () { var s = __elData.get(this); return s && "__prop_lowsrc" in s ? s["__prop_lowsrc"] : ""; }, function (v) { __elState(this)["__prop_lowsrc"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "name", function () { var s = __elData.get(this); return s && "__prop_name" in s ? s["__prop_name"] : ""; }, function (v) { __elState(this)["__prop_name"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "useMap", function () { var s = __elData.get(this); return s && "__prop_useMap" in s ? s["__prop_useMap"] : ""; }, function (v) { __elState(this)["__prop_useMap"] = String(v); });
__protoAccessor(HTMLImageElement.prototype, "vspace", function () { var s = __elData.get(this); return s && "__prop_vspace" in s ? s["__prop_vspace"] : 0; }, function (v) { __elState(this)["__prop_vspace"] = Number(v); });
__protoAccessor(HTMLImageElement.prototype, "width", function () { var s = __elData.get(this); return s && "__prop_width" in s ? s["__prop_width"] : 0; }, function (v) { __elState(this)["__prop_width"] = Number(v); });
__protoAccessor(HTMLInputElement.prototype, "accept", function () { var s = __elData.get(this); return s && "__prop_accept" in s ? s["__prop_accept"] : ""; }, function (v) { __elState(this)["__prop_accept"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "alt", function () { var s = __elData.get(this); return s && "__prop_alt" in s ? s["__prop_alt"] : ""; }, function (v) { __elState(this)["__prop_alt"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "autocomplete", function () { var s = __elData.get(this); return s && "__prop_autocomplete" in s ? s["__prop_autocomplete"] : ""; }, function (v) { __elState(this)["__prop_autocomplete"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "autofocus", function () { var s = __elData.get(this); return s && "__prop_autofocus" in s ? s["__prop_autofocus"] : false; }, function (v) { __elState(this)["__prop_autofocus"] = Boolean(v); });
__protoMethod(HTMLInputElement.prototype, "checkValidity", function () {});
__protoAccessor(HTMLInputElement.prototype, "checked", function () { var s = __elData.get(this); return s && "__prop_checked" in s ? s["__prop_checked"] : false; }, function (v) { __elState(this)["__prop_checked"] = Boolean(v); });
__protoAccessor(HTMLInputElement.prototype, "defaultChecked", function () { var s = __elData.get(this); return s && "__prop_defaultChecked" in s ? s["__prop_defaultChecked"] : false; }, function (v) { __elState(this)["__prop_defaultChecked"] = Boolean(v); });
__protoAccessor(HTMLInputElement.prototype, "defaultValue", function () { var s = __elData.get(this); return s && "__prop_defaultValue" in s ? s["__prop_defaultValue"] : ""; }, function (v) { __elState(this)["__prop_defaultValue"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "dirName", function () { var s = __elData.get(this); return s && "__prop_dirName" in s ? s["__prop_dirName"] : ""; }, function (v) { __elState(this)["__prop_dirName"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "disabled", function () { var s = __elData.get(this); return s && "__prop_disabled" in s ? s["__prop_disabled"] : false; }, function (v) { __elState(this)["__prop_disabled"] = Boolean(v); });
__protoAccessor(HTMLInputElement.prototype, "files", function () { var s = __elData.get(this); return s && "__prop_files" in s ? s["__prop_files"] : null; }, function (v) { __elState(this)["__prop_files"] = v; });
__protoAccessor(HTMLInputElement.prototype, "form", function () { var s = __elData.get(this); return s && "__prop_form" in s ? s["__prop_form"] : null; }, function (v) { __elState(this)["__prop_form"] = v; });
__protoAccessor(HTMLInputElement.prototype, "formNoValidate", function () { var s = __elData.get(this); return s && "__prop_formNoValidate" in s ? s["__prop_formNoValidate"] : false; }, function (v) { __elState(this)["__prop_formNoValidate"] = Boolean(v); });
__protoAccessor(HTMLInputElement.prototype, "formTarget", function () { var s = __elData.get(this); return s && "__prop_formTarget" in s ? s["__prop_formTarget"] : ""; }, function (v) { __elState(this)["__prop_formTarget"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "indeterminate", function () { var s = __elData.get(this); return s && "__prop_indeterminate" in s ? s["__prop_indeterminate"] : false; }, function (v) { __elState(this)["__prop_indeterminate"] = Boolean(v); });
__protoAccessor(HTMLInputElement.prototype, "inputMode", function () { var s = __elData.get(this); return s && "__prop_inputMode" in s ? s["__prop_inputMode"] : ""; }, function (v) { __elState(this)["__prop_inputMode"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "list", function () { var s = __elData.get(this); return s && "__prop_list" in s ? s["__prop_list"] : null; }, function (v) { __elState(this)["__prop_list"] = v; });
__protoAccessor(HTMLInputElement.prototype, "max", function () { var s = __elData.get(this); return s && "__prop_max" in s ? s["__prop_max"] : ""; }, function (v) { __elState(this)["__prop_max"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "maxLength", function () { var s = __elData.get(this); return s && "__prop_maxLength" in s ? s["__prop_maxLength"] : -1; }, function (v) { __elState(this)["__prop_maxLength"] = Number(v); });
__protoAccessor(HTMLInputElement.prototype, "min", function () { var s = __elData.get(this); return s && "__prop_min" in s ? s["__prop_min"] : ""; }, function (v) { __elState(this)["__prop_min"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "minLength", function () { var s = __elData.get(this); return s && "__prop_minLength" in s ? s["__prop_minLength"] : -1; }, function (v) { __elState(this)["__prop_minLength"] = Number(v); });
__protoAccessor(HTMLInputElement.prototype, "multiple", function () { var s = __elData.get(this); return s && "__prop_multiple" in s ? s["__prop_multiple"] : false; }, function (v) { __elState(this)["__prop_multiple"] = Boolean(v); });
__protoAccessor(HTMLInputElement.prototype, "pattern", function () { var s = __elData.get(this); return s && "__prop_pattern" in s ? s["__prop_pattern"] : ""; }, function (v) { __elState(this)["__prop_pattern"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "placeholder", function () { var s = __elData.get(this); return s && "__prop_placeholder" in s ? s["__prop_placeholder"] : ""; }, function (v) { __elState(this)["__prop_placeholder"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "readOnly", function () { var s = __elData.get(this); return s && "__prop_readOnly" in s ? s["__prop_readOnly"] : false; }, function (v) { __elState(this)["__prop_readOnly"] = Boolean(v); });
__protoMethod(HTMLInputElement.prototype, "reportValidity", function () {});
__protoAccessor(HTMLInputElement.prototype, "required", function () { var s = __elData.get(this); return s && "__prop_required" in s ? s["__prop_required"] : false; }, function (v) { __elState(this)["__prop_required"] = Boolean(v); });
__protoMethod(HTMLInputElement.prototype, "select", function () {});
__protoAccessor(HTMLInputElement.prototype, "selectionDirection", function () { var s = __elData.get(this); return s && "__prop_selectionDirection" in s ? s["__prop_selectionDirection"] : "none"; }, function (v) { __elState(this)["__prop_selectionDirection"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "selectionEnd", function () { var s = __elData.get(this); return s && "__prop_selectionEnd" in s ? s["__prop_selectionEnd"] : 0; }, function (v) { __elState(this)["__prop_selectionEnd"] = Number(v); });
__protoAccessor(HTMLInputElement.prototype, "selectionStart", function () { var s = __elData.get(this); return s && "__prop_selectionStart" in s ? s["__prop_selectionStart"] : 0; }, function (v) { __elState(this)["__prop_selectionStart"] = Number(v); });
__protoMethod(HTMLInputElement.prototype, "setCustomValidity", function () {});
__protoMethod(HTMLInputElement.prototype, "setRangeText", function () {});
__protoMethod(HTMLInputElement.prototype, "setSelectionRange", function () {});
__protoAccessor(HTMLInputElement.prototype, "size", function () { var s = __elData.get(this); return s && "__prop_size" in s ? s["__prop_size"] : 20; }, function (v) { __elState(this)["__prop_size"] = Number(v); });
__protoAccessor(HTMLInputElement.prototype, "step", function () { var s = __elData.get(this); return s && "__prop_step" in s ? s["__prop_step"] : ""; }, function (v) { __elState(this)["__prop_step"] = String(v); });
__protoMethod(HTMLInputElement.prototype, "stepDown", function () {});
__protoMethod(HTMLInputElement.prototype, "stepUp", function () {});
__protoAccessor(HTMLInputElement.prototype, "validationMessage", function () { var s = __elData.get(this); return s && "__prop_validationMessage" in s ? s["__prop_validationMessage"] : ""; }, function (v) { __elState(this)["__prop_validationMessage"] = String(v); });
__protoAccessor(HTMLInputElement.prototype, "valueAsDate", function () { var s = __elData.get(this); return s && "__prop_valueAsDate" in s ? s["__prop_valueAsDate"] : null; }, function (v) { __elState(this)["__prop_valueAsDate"] = v; });
__protoAccessor(HTMLInputElement.prototype, "valueAsNumber", function () { var s = __elData.get(this); return s && "__prop_valueAsNumber" in s ? s["__prop_valueAsNumber"] : NaN; }, function (v) { __elState(this)["__prop_valueAsNumber"] = Number(v); });
__protoAccessor(HTMLInputElement.prototype, "willValidate", function () { var s = __elData.get(this); return s && "__prop_willValidate" in s ? s["__prop_willValidate"] : true; }, function (v) { __elState(this)["__prop_willValidate"] = Boolean(v); });
Object.defineProperty(HTMLMediaElement.prototype, "HAVE_CURRENT_DATA", { value: 2, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "HAVE_ENOUGH_DATA", { value: 4, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "HAVE_FUTURE_DATA", { value: 3, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "HAVE_METADATA", { value: 1, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "HAVE_NOTHING", { value: 0, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "NETWORK_EMPTY", { value: 0, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "NETWORK_IDLE", { value: 1, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "NETWORK_LOADING", { value: 2, writable: true, enumerable: true, configurable: true });
Object.defineProperty(HTMLMediaElement.prototype, "NETWORK_NO_SOURCE", { value: 3, writable: true, enumerable: true, configurable: true });
__protoMethod(HTMLMediaElement.prototype, "addTextTrack", function () {});
__protoAccessor(HTMLMediaElement.prototype, "autoplay", function () { var s = __elData.get(this); return s && "__prop_autoplay" in s ? s["__prop_autoplay"] : false; }, function (v) { __elState(this)["__prop_autoplay"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "controls", function () { var s = __elData.get(this); return s && "__prop_controls" in s ? s["__prop_controls"] : false; }, function (v) { __elState(this)["__prop_controls"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "currentSrc", function () { var s = __elData.get(this); return s && "__prop_currentSrc" in s ? s["__prop_currentSrc"] : ""; }, function (v) { __elState(this)["__prop_currentSrc"] = String(v); });
__protoAccessor(HTMLMediaElement.prototype, "defaultMuted", function () { var s = __elData.get(this); return s && "__prop_defaultMuted" in s ? s["__prop_defaultMuted"] : false; }, function (v) { __elState(this)["__prop_defaultMuted"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "defaultPlaybackRate", function () { var s = __elData.get(this); return s && "__prop_defaultPlaybackRate" in s ? s["__prop_defaultPlaybackRate"] : 1; }, function (v) { __elState(this)["__prop_defaultPlaybackRate"] = Number(v); });
__protoAccessor(HTMLMediaElement.prototype, "ended", function () { var s = __elData.get(this); return s && "__prop_ended" in s ? s["__prop_ended"] : false; }, function (v) { __elState(this)["__prop_ended"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "loop", function () { var s = __elData.get(this); return s && "__prop_loop" in s ? s["__prop_loop"] : false; }, function (v) { __elState(this)["__prop_loop"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "muted", function () { var s = __elData.get(this); return s && "__prop_muted" in s ? s["__prop_muted"] : false; }, function (v) { __elState(this)["__prop_muted"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "playbackRate", function () { var s = __elData.get(this); return s && "__prop_playbackRate" in s ? s["__prop_playbackRate"] : 1; }, function (v) { __elState(this)["__prop_playbackRate"] = Number(v); });
__protoAccessor(HTMLMediaElement.prototype, "preload", function () { var s = __elData.get(this); return s && "__prop_preload" in s ? s["__prop_preload"] : ""; }, function (v) { __elState(this)["__prop_preload"] = String(v); });
__protoAccessor(HTMLMediaElement.prototype, "seeking", function () { var s = __elData.get(this); return s && "__prop_seeking" in s ? s["__prop_seeking"] : false; }, function (v) { __elState(this)["__prop_seeking"] = Boolean(v); });
__protoAccessor(HTMLMediaElement.prototype, "volume", function () { var s = __elData.get(this); return s && "__prop_volume" in s ? s["__prop_volume"] : 1; }, function (v) { __elState(this)["__prop_volume"] = Number(v); });
__protoAccessor(HTMLScriptElement.prototype, "async", function () { var s = __elData.get(this); return s && "__prop_async" in s ? s["__prop_async"] : true; }, function (v) { __elState(this)["__prop_async"] = Boolean(v); });
__protoAccessor(HTMLScriptElement.prototype, "defer", function () { var s = __elData.get(this); return s && "__prop_defer" in s ? s["__prop_defer"] : false; }, function (v) { __elState(this)["__prop_defer"] = Boolean(v); });
__protoAccessor(HTMLScriptElement.prototype, "event", function () { var s = __elData.get(this); return s && "__prop_event" in s ? s["__prop_event"] : ""; }, function (v) { __elState(this)["__prop_event"] = String(v); });
__protoAccessor(HTMLScriptElement.prototype, "htmlFor", function () { var s = __elData.get(this); return s && "__prop_htmlFor" in s ? s["__prop_htmlFor"] : ""; }, function (v) { __elState(this)["__prop_htmlFor"] = String(v); });
__protoAccessor(HTMLScriptElement.prototype, "src", function () { var s = __elData.get(this); return s && "__prop_src" in s ? s["__prop_src"] : ""; }, function (v) { __elState(this)["__prop_src"] = String(v); });
__protoAccessor(HTMLVideoElement.prototype, "playsInline", function () { var s = __elData.get(this); return s && "__prop_playsInline" in s ? s["__prop_playsInline"] : false; }, function (v) { __elState(this)["__prop_playsInline"] = Boolean(v); });
__protoAccessor(HTMLVideoElement.prototype, "poster", function () { var s = __elData.get(this); return s && "__prop_poster" in s ? s["__prop_poster"] : ""; }, function (v) { __elState(this)["__prop_poster"] = String(v); });
__protoAccessor(HTMLVideoElement.prototype, "videoHeight", function () { var s = __elData.get(this); return s && "__prop_videoHeight" in s ? s["__prop_videoHeight"] : 0; }, function (v) { __elState(this)["__prop_videoHeight"] = Number(v); });
__protoAccessor(HTMLVideoElement.prototype, "videoWidth", function () { var s = __elData.get(this); return s && "__prop_videoWidth" in s ? s["__prop_videoWidth"] : 0; }, function (v) { __elState(this)["__prop_videoWidth"] = Number(v); });
Object.defineProperty(Node.prototype, "DOCUMENT_POSITION_CONTAINED_BY", { value: 16, writable: true, enumerable: true, configurable: true });
Object.defineProperty(Node.prototype, "DOCUMENT_POSITION_CONTAINS", { value: 8, writable: true, enumerable: true, configurable: true });
Object.defineProperty(Node.prototype, "DOCUMENT_POSITION_DISCONNECTED", { value: 1, writable: true, enumerable: true, configurable: true });
Object.defineProperty(Node.prototype, "DOCUMENT_POSITION_FOLLOWING", { value: 4, writable: true, enumerable: true, configurable: true });
Object.defineProperty(Node.prototype, "DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC", { value: 32, writable: true, enumerable: true, configurable: true });
Object.defineProperty(Node.prototype, "DOCUMENT_POSITION_PRECEDING", { value: 2, writable: true, enumerable: true, configurable: true });
__protoAccessor(Node.prototype, "baseURI", function () { var s = __elData.get(this); return s && "__prop_baseURI" in s ? s["__prop_baseURI"] : "https://www.youtube.com/"; }, function (v) { __elState(this)["__prop_baseURI"] = String(v); });
__protoMethod(Node.prototype, "compareDocumentPosition", function () {});
__protoMethod(Node.prototype, "isDefaultNamespace", function () {});
__protoMethod(Node.prototype, "lookupNamespaceURI", function () {});
__protoMethod(Node.prototype, "lookupPrefix", function () {});
__protoAccessor(Node.prototype, "nodeValue", function () { var s = __elData.get(this); return s && "__prop_nodeValue" in s ? s["__prop_nodeValue"] : null; }, function (v) { __elState(this)["__prop_nodeValue"] = v; });
DOMImplementation.prototype[Symbol.toStringTag] = "DOMImplementation";
globalThis.HTMLBodyElement = HTMLBodyElement;
globalThis.HTMLHtmlElement = HTMLHtmlElement;
globalThis.HTMLHeadElement = HTMLHeadElement;
globalThis.HTMLTitleElement = HTMLTitleElement;
function __elementClassFor(tagName) {
  switch (tagName) {
    case "IFRAME": return HTMLIFrameElement;
    case "IMG": return HTMLImageElement;
    case "CANVAS": return HTMLCanvasElement;
    case "AUDIO": return HTMLAudioElement;
    case "VIDEO": return HTMLVideoElement;
    case "DIV": return HTMLDivElement;
    case "SPAN": return HTMLSpanElement;
    case "INPUT": return HTMLInputElement;
    case "SCRIPT": return HTMLScriptElement;
    case "A": return HTMLAnchorElement;
    case "BUTTON": return HTMLButtonElement;
    case "SELECT": return HTMLSelectElement;
    case "TEXTAREA": return HTMLTextAreaElement;
    case "OBJECT": return HTMLObjectElement;
    case "EMBED": return HTMLEmbedElement;
    case "SVG": return SVGSVGElement;
    case "BODY": return HTMLBodyElement;
    case "HTML": return HTMLHtmlElement;
    case "HEAD": return HTMLHeadElement;
    case "TITLE": return HTMLTitleElement;
    default: return HTMLElement;
  }
}
function __makeWindowStub() {
  var w = {
    closed: false, length: 0, name: "", opener: null,
    parent: globalThis, top: globalThis, frameElement: null,
    devicePixelRatio: 1, innerWidth: 300, innerHeight: 150,
    outerWidth: 300, outerHeight: 150, scrollX: 0, scrollY: 0,
    isSecureContext: true, origin: "https://www.youtube.com",
    navigator: navigator, screen: screen, history: history,
    location: { href: "about:blank", origin: "null", protocol: "about:", host: "", hostname: "", pathname: "blank", search: "", hash: "" },
    addEventListener: __noop, removeEventListener: __noop, dispatchEvent: function () { return true; },
    postMessage: __noop, focus: __noop, blur: __noop, close: __noop,
    setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout,
    setInterval: globalThis.setInterval, clearInterval: globalThis.clearInterval,
    requestAnimationFrame: globalThis.requestAnimationFrame,
    cancelAnimationFrame: globalThis.cancelAnimationFrame,
    getComputedStyle: getComputedStyle, matchMedia: matchMedia,
    localStorage: __storage(), sessionStorage: __storage(),
  };
  // A child window carries the standard intrinsics as its own properties. They must be
  // the real native functions: the VM's iframe probe checks `contentWindow.String` (and
  // friends) by calling Function.prototype.toString on them, and a JS wrapper function
  // fails that check outright. Sharing the parent's intrinsics passes - the probe does
  // not require a distinct realm, only genuine natives.
  var intrinsics = ["String", "Number", "Boolean", "Array", "Object", "Function", "RegExp", "Error", "EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError", "Date", "Math", "JSON", "Promise", "Symbol", "parseInt", "parseFloat", "isNaN", "isFinite", "encodeURI", "decodeURI", "encodeURIComponent", "decodeURIComponent", "escape", "unescape", "NaN", "Infinity", "undefined"];
  for (var i = 0; i < intrinsics.length; i++) {
    if (intrinsics[i] in globalThis) w[intrinsics[i]] = globalThis[intrinsics[i]];
  }
  w[Symbol.toStringTag] = "Window";
  // A real child window carries the DOM constructors too; VM realm probes reach for
  // e.g. `contentWindow.HTMLImageElement` in cross-realm instanceof checks.
  var domCtors = ["Node", "Element", "HTMLElement", "HTMLDivElement", "HTMLSpanElement", "HTMLIFrameElement", "HTMLImageElement", "HTMLCanvasElement", "HTMLAnchorElement", "HTMLInputElement", "HTMLButtonElement", "HTMLSelectElement", "HTMLTextAreaElement", "HTMLScriptElement", "HTMLMediaElement", "HTMLAudioElement", "HTMLVideoElement", "HTMLBodyElement", "HTMLHtmlElement", "HTMLHeadElement", "HTMLTitleElement", "HTMLObjectElement", "HTMLEmbedElement", "SVGSVGElement", "Document", "HTMLDocument", "Window", "Navigator", "Location", "Screen", "History", "Storage", "EventTarget", "Text", "Comment", "DocumentFragment", "DOMTokenList", "DOMStringMap", "HTMLCollection", "NodeList"];
  for (var ci = 0; ci < domCtors.length; ci++) {
    if (domCtors[ci] in globalThis) w[domCtors[ci]] = globalThis[domCtors[ci]];
  }
  w.navigator = Object.assign({}, navigator);
  w.screen = Object.assign({}, screen);
  w.history = Object.assign({}, history);
  w.globalThis = w;
  w.addEventListener = function (type, cb) { __addListener(w, type, cb); };
  w.removeEventListener = function (type, cb) { __removeListener(w, type, cb); };
  w.dispatchEvent = function (ev) { return __fireEvent(w, ev && ev.type); };
  Object.setPrototypeOf(w, Window.prototype);
  w.window = w;
  w.self = w;
  w.frames = w;
  w.document = __makeDocument();
  w.document.defaultView = w;
  w.document.URL = "about:blank";
  w.document.documentURI = "about:blank";
  w.document.referrer = "";
  w.document.location = w.location;
  return w;
}

// Minimal event-target behaviour: listeners are kept in a WeakMap (no own properties
// appear on the elements), and load events for images/iframes are fired from the timer
// queue, as a browser fires them asynchronously after src/append. BotGuard waits on
// some of these (notably img/iframe load) before it will register its minter.
var __listenerStore = new WeakMap();
function __addListener(target, type, cb) {
  if (!target || typeof cb !== "function") return;
  var byType = __listenerStore.get(target);
  if (!byType) { byType = {}; __listenerStore.set(target, byType); }
  (byType[type] = byType[type] || []).push(cb);
}
function __removeListener(target, type, cb) {
  var byType = __listenerStore.get(target);
  if (!byType || !byType[type]) return;
  var i = byType[type].indexOf(cb);
  if (i >= 0) byType[type].splice(i, 1);
}
function __fireEvent(target, type) {
  var ev = { type: type, target: target, currentTarget: target };
  var byType = __listenerStore.get(target);
  var list = (byType && byType[type]) || [];
  for (var i = 0; i < list.length; i++) {
    try { list[i].call(target, ev); } catch (e) {}
  }
  var handler = target["on" + type];
  if (typeof handler === "function") {
    try { handler.call(target, ev); } catch (e) {}
  }
  return true;
}

var __elData = new WeakMap();
function __elState(el) {
  var s = __elData.get(el);
  if (!s) {
    s = { children: [], childNodes: [], childColl: null, nodeColl: null, isConnected: false };
    __elData.set(el, s);
  }
  return s;
}
function __makeCollection(backing, proto, tag) {
  var target = {};
  Object.setPrototypeOf(target, proto);
  return new Proxy(target, {
    get: function (t, p) {
      if (p === "length") return backing.length;
      if (p === Symbol.toStringTag) return tag;
      if (p === "item") return function (i) { return backing[i] || null; };
      if (p === "namedItem") return function () { return null; };
      if (p === Symbol.iterator) return function () { return backing[Symbol.iterator](); };
      if (typeof p === "string" && /^(0|[1-9]\d*)$/.test(p)) return backing[Number(p)];
      return Reflect.get(t, p, t);
    },
  });
}
function __setConnected(el, value) {
  if (!el || typeof el !== "object") return;
  var s = __elData.get(el);
  if (s) s.isConnected = value;
  var kids = (s && s.childNodes) || el.childNodes || [];
  for (var i = 0; i < kids.length; i++) __setConnected(kids[i], value);
}
function __collectByTag(root, tag) {
  var want = String(tag).toUpperCase();
  var out = [];
  (function walk(el) {
    var s = __elData.get(el);
    var kids = (s && s.childNodes) || el.childNodes || [];
    for (var i = 0; i < kids.length; i++) {
      var k = kids[i];
      if (k && (want === "*" || k.tagName === want)) out.push(k);
      walk(k);
    }
  })(root);
  return out;
}

function __makeElement(tag) {
  var tagName = String(tag || "div").toUpperCase();
  var el = {};
  var state = __elState(el);
  state.tagName = tagName;
  state.nodeName = tagName;
  state.style = __makeStyle();
  state.complete = true;
  state.nodeType = 1;
  state.className = "";
  state.id = "";
  state.children = [];
  state.childNodes = [];
  Object.setPrototypeOf(el, __elementClassFor(tagName).prototype);
  if (tagName === "IMG") {
    state.srcValue = "";
    state.currentSrc = "";
    state.complete = true;
    state.naturalWidth = 0;
    state.naturalHeight = 0;
    el.decoding = "async";
    el.loading = "eager";
    el.alt = "";
    el.srcset = "";
    el.sizes = "";
  }
  if (tagName === "A") {
    state.anchorHref = "";
    state.protocol = ":";
    state.host = ""; state.hostname = ""; state.port = "";
    state.pathname = ""; state.search = ""; state.hash = ""; state.origin = "";
  }
  if (tagName === "IFRAME") {
    state.contentWindow = null;
    state.contentDocument = null;
    state.iframeSrc = "";
    el.srcdoc = "";
    el.name = "";
    el.allowFullScreen = false;
    el.sandbox = { value: "" };
  }
  return el;
}

var __docState = new WeakMap();
function __docStateOf(d) {
  var s = __docState.get(d);
  if (!s) { s = {}; __docState.set(d, s); }
  return s;
}
Object.defineProperty(Document.prototype, "body", {
  get: function () { return __docStateOf(this).body || null; },
  set: function (v) { __docStateOf(this).body = v; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Document.prototype, "documentElement", {
  get: function () { return __docStateOf(this).documentElement || null; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Document.prototype, "head", {
  get: function () { return __docStateOf(this).head || null; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Document.prototype, "readyState", {
  get: function () { return __docStateOf(this).readyState || "complete"; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Document.prototype, "hidden", {
  get: function () { var s = __docStateOf(this); return s.hidden !== undefined ? s.hidden : true; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Document.prototype, "visibilityState", {
  get: function () { return __docStateOf(this).visibilityState || "prerender"; },
  enumerable: true, configurable: true,
});
Object.defineProperty(Document.prototype, "title", {
  get: function () { return __docStateOf(this).title || ""; },
  set: function (v) { __docStateOf(this).title = String(v); },
  enumerable: true, configurable: true,
});

function __makeDocument() {
  var __documentBase = {
  cookie: "", referrer: "https://www.youtube.com/",
  URL: "https://www.youtube.com/", documentURI: "https://www.youtube.com/",
  compatMode: "CSS1Compat",
  characterSet: "UTF-8", charset: "UTF-8", contentType: "text/html",
  currentScript: null,
  fonts: (function () {
    var fonts = {
      ready: Promise.resolve(), status: "loaded", size: 0,
      check: function () { return true; }, add: __noop, delete: function () { return false; },
      clear: __noop, has: function () { return false; }, forEach: __noop,
      load: function () { return Promise.resolve([]); },
    };
    fonts[Symbol.toStringTag] = "FontFaceSet";
    return fonts;
  })(),
  createElement: function (tag) { var el = __makeElement(tag); __elState(el).ownerDocument = document; return el; },
  createElementNS: function (ns, tag) { var el = __makeElement(tag); __elState(el).ownerDocument = document; return el; },
  createTextNode: function (text) {
    var node = {
      data: String(text), nodeValue: String(text), textContent: String(text),
      nodeType: 3, nodeName: "#text", ownerDocument: document,
      parentNode: null, parentElement: null, isConnected: false,
      childNodes: __makeCollection([], NodeList.prototype, "NodeList"),
    };
    Object.setPrototypeOf(node, Text.prototype);
    return node;
  },
  createComment: function (text) {
    var node = {
      data: String(text || ""), nodeValue: String(text || ""), textContent: String(text || ""),
      nodeType: 8, nodeName: "#comment", ownerDocument: document,
      parentNode: null, parentElement: null, isConnected: false,
      childNodes: __makeCollection([], NodeList.prototype, "NodeList"),
    };
    Object.setPrototypeOf(node, Comment.prototype);
    return node;
  },
  createEvent: function (type) {
    var ev = {
      type: String(type || ""), bubbles: false, cancelable: false, defaultPrevented: false,
      target: null, currentTarget: null, eventPhase: 0, timeStamp: Date.now(),
      initEvent: __noop, preventDefault: __noop, stopPropagation: __noop,
      stopImmediatePropagation: __noop, composedPath: function () { return []; },
    };
    Object.setPrototypeOf(ev, Event.prototype);
    return ev;
  },
  createDocumentFragment: function () {
    var frag = __makeElement("fragment");
    Object.setPrototypeOf(frag, DocumentFragment.prototype);
    Object.defineProperty(frag, "tagName", { value: undefined, configurable: true });
    frag.nodeName = "#document-fragment";
    __elState(frag).ownerDocument = document;
    return frag;
  },
  getElementById: function () { return null; },
  getElementsByTagName: function (t) { return __makeCollection(__collectByTag(document.documentElement, t), HTMLCollection.prototype, "HTMLCollection"); },
  getElementsByClassName: function (cls) {
    var want = String(cls).split(/\s+/).filter(Boolean);
    var all = __collectByTag(document.documentElement, "*");
    var matched = all.filter(function (el) {
      var have = String(el.className || "").split(/\s+/);
      return want.every(function (w) { return have.indexOf(w) >= 0; });
    });
    return __makeCollection(matched, HTMLCollection.prototype, "HTMLCollection");
  },
  getElementsByName: function () { return __makeCollection([], NodeList.prototype, "NodeList"); },
  querySelector: function () { return null; },
  querySelectorAll: function () { return []; },
  addEventListener: __noop, removeEventListener: __noop, dispatchEvent: function () { return true; },
  hasFocus: function () { return true; },
  execCommand: function () { return false; },
};
var __docS = __docStateOf(__documentBase);
__docS.readyState = "complete";
__docS.hidden = true;
__docS.visibilityState = "prerender";
__docS.title = "";
__docS.documentElement = __makeElement("html");
__docS.head = __makeElement("head");
__docS.body = __makeElement("body");
__elState(__docS.documentElement).ownerDocument = __documentBase;
__elState(__docS.head).ownerDocument = __documentBase;
__elState(__docS.body).ownerDocument = __documentBase;
__elState(__docS.documentElement).isConnected = true;
__elState(__docS.head).isConnected = true;
__elState(__docS.body).isConnected = true;
__documentBase.scripts = __makeCollection([], HTMLCollection.prototype, "HTMLCollection");
__documentBase.images = __makeCollection([], HTMLCollection.prototype, "HTMLCollection");
__documentBase.links = __makeCollection([], HTMLCollection.prototype, "HTMLCollection");
__documentBase.forms = __makeCollection([], HTMLCollection.prototype, "HTMLCollection");
__documentBase.anchors = __makeCollection([], HTMLCollection.prototype, "HTMLCollection");
  var document = __documentBase;
  Object.setPrototypeOf(document, HTMLDocument.prototype);
  var implementation = {
    hasFeature: function () { return true; },
    createHTMLDocument: function () { return __makeDocument(); },
    createDocument: function () { return __makeDocument(); },
  };
  Object.setPrototypeOf(implementation, DOMImplementation.prototype);
  document.implementation = implementation;
  return document;
}
var document = __makeDocument();
document.defaultView = globalThis;
document.location = location;

var XMLHttpRequest = function () {
  this.open = __noop; this.send = __noop; this.setRequestHeader = __noop;
  this.addEventListener = __noop; this.removeEventListener = __noop;
};
var Blob = function () {};
var Image = function () { return __makeElement("img"); };
var Worker = function () {};
var MutationObserver = function () { this.observe = __noop; this.disconnect = __noop; this.takeRecords = function () { return []; }; };
var ResizeObserver = function () { this.observe = __noop; this.disconnect = __noop; };
var IntersectionObserver = function () { this.observe = __noop; this.disconnect = __noop; this.unobserve = __noop; };
var MessageChannel = function () { this.port1 = {}; this.port2 = {}; };
var addEventListener = __noop;
var removeEventListener = __noop;
var getComputedStyle = function (el) {
  var style = el && el.style ? el.style : null;
  var read = function (name) {
    if (!style) return "";
    var v = style.getPropertyValue ? style.getPropertyValue(name) : "";
    if (v) return v;
    var camel = String(name).replace(/-([a-z])/g, function (m, c) { return c.toUpperCase(); });
    var direct = style[camel];
    return direct != null ? String(direct) : "";
  };
  return {
    getPropertyValue: read,
    getPropertyPriority: function () { return ""; },
    item: function () { return ""; },
    display: read("display"), visibility: read("visibility") || "visible",
    opacity: read("opacity") || "1", position: read("position") || "static",
    cssText: "", length: 0,
  };
};
var matchMedia = function (query) {
  var q = String(query || "");
  var matches = false;
  var m = /\(\s*(min|max)-(width|height)\s*:\s*(\d+)px\s*\)/.exec(q);
  if (m) {
    var actual = m[2] === "width" ? (typeof innerWidth === "number" ? innerWidth : 1024) : (typeof innerHeight === "number" ? innerHeight : 768);
    var limit = parseInt(m[3], 10);
    matches = m[1] === "min" ? actual >= limit : actual <= limit;
  } else if (q.indexOf("prefers-color-scheme") >= 0) {
    matches = q.indexOf("dark") < 0;
  }
  return {
    matches: matches, media: q, onchange: null,
    addEventListener: __noop, removeEventListener: __noop, addListener: __noop, removeListener: __noop,
    dispatchEvent: function () { return true; },
  };
};
var history = { length: 1, pushState: __noop, replaceState: __noop, back: __noop, forward: __noop, go: __noop };
var Event = function () {};
var CustomEvent = function () {};
var fetch = function () {
  return Promise.resolve({
    ok: true, status: 200,
    json: function () { return Promise.resolve({}); },
    text: function () { return Promise.resolve(""); },
    headers: { get: function () { return null; } },
  });
};
globalThis.fetch = fetch;
var __perfOrigin = Date.now();
var __perfLast = 0;
var performance = {
  now: function () {
    var v = Date.now() - __perfOrigin;
    if (v <= __perfLast) v = __perfLast + 0.001;
    __perfLast = v;
    return v;
  },
  timeOrigin: __perfOrigin,
  getEntriesByType: function () { return []; },
  getEntries: function () { return []; },
  mark: function (name) { return { name: name, startTime: performance.now(), duration: 0, entryType: "mark", toJSON: function () { return {}; } }; },
  measure: function (name) { return { name: name, startTime: 0, duration: 0, entryType: "measure", toJSON: function () { return {}; } }; },
  clearMarks: __noop, clearMeasures: __noop, clearResourceTimings: __noop, setResourceTimingBufferSize: __noop,
  eventCounts: { size: 0 },
};
var console = { log: __noop, warn: __noop, error: __noop, info: __noop, debug: __noop, trace: __noop };

try { Object.defineProperty(globalThis, Symbol.toStringTag, { value: "Window", configurable: true }); } catch (e) {}
globalThis.top = globalThis;
globalThis.parent = globalThis;
globalThis.frameElement = null;
globalThis.opener = null;
globalThis.closed = false;
globalThis.length = 0;
globalThis.devicePixelRatio = 1;
globalThis.innerWidth = 1024;
globalThis.innerHeight = 768;
globalThis.outerWidth = 1024;
globalThis.outerHeight = 768;
globalThis.scrollX = 0;
globalThis.scrollY = 0;
globalThis.pageXOffset = 0;
globalThis.pageYOffset = 0;
globalThis.isSecureContext = true;
globalThis.navigator = navigator;
globalThis.location = location;
globalThis.document = document;
globalThis.screen = screen;
globalThis.localStorage = localStorage;
globalThis.sessionStorage = sessionStorage;
globalThis.history = history;
globalThis.getComputedStyle = getComputedStyle;
globalThis.matchMedia = matchMedia;
Object.setPrototypeOf(navigator, Navigator.prototype);
Object.setPrototypeOf(history, History.prototype);
navigator.plugins = __makeCollection([], PluginArray.prototype, "PluginArray");
navigator.mimeTypes = __makeCollection([], MimeTypeArray.prototype, "MimeTypeArray");
Object.setPrototypeOf(location, Location.prototype);
Object.setPrototypeOf(screen, Screen.prototype);
Object.setPrototypeOf(localStorage, Storage.prototype);
Object.setPrototypeOf(sessionStorage, Storage.prototype);
Object.setPrototypeOf(performance, Performance.prototype);
try { Object.setPrototypeOf(globalThis, Window.prototype); } catch (e) {}
globalThis.alert = __noop;
globalThis.open = __noop;
globalThis.close = __noop;
globalThis.focus = __noop;
globalThis.blur = __noop;
globalThis.print = __noop;
globalThis.stop = __noop;
globalThis.scrollTo = __noop;
globalThis.scrollBy = __noop;
globalThis.scroll = __noop;
globalThis.moveTo = __noop;
globalThis.moveBy = __noop;
globalThis.resizeTo = __noop;
globalThis.resizeBy = __noop;
globalThis.postMessage = __noop;
globalThis.reportError = __noop;
globalThis.captureEvents = __noop;
globalThis.releaseEvents = __noop;
globalThis.getSelection = function () { return { rangeCount: 0, anchorNode: null, focusNode: null, getRangeAt: function () { return null; }, addRange: __noop, removeAllRanges: __noop, collapse: __noop, toString: function () { return ""; } }; };
globalThis.name = "";
globalThis.status = "";
globalThis.origin = "https://www.youtube.com";
globalThis.external = {};
globalThis.frames = globalThis;
globalThis.screenX = 0;
globalThis.screenY = 0;
globalThis.screenLeft = 0;
globalThis.screenTop = 0;
globalThis.locationbar = { visible: false };
globalThis.menubar = { visible: false };
globalThis.personalbar = { visible: false };
globalThis.scrollbars = { visible: false };
globalThis.statusbar = { visible: false };
globalThis.toolbar = { visible: false };
globalThis.customElements = { get: function () { return undefined; }, define: __noop, upgrade: __noop, whenDefined: function () { return Promise.resolve(); } };
globalThis.CSS = {
  supports: function (prop, value) {
    if (typeof prop !== "string") return false;
    if (arguments.length > 1) return value !== undefined && String(value).length > 0 && /^-?[a-zA-Z][a-zA-Z0-9-]*$/.test(prop);
    return /^-?[a-zA-Z][a-zA-Z0-9-]*$/.test(prop);
  },
  escape: function (s) { return String(s); },
};
globalThis.CSS[Symbol.toStringTag] = "CSS";
Event.prototype[Symbol.toStringTag] = "Event";
globalThis.customElements[Symbol.toStringTag] = "CustomElementRegistry";
(function () {
  var onProps = ["onabort", "onafterprint", "onauxclick", "onbeforeinput", "onbeforematch", "onbeforeprint", "onbeforetoggle", "onbeforeunload", "onblur", "oncancel", "oncanplay", "oncanplaythrough", "onchange", "onclick", "onclose", "oncontextlost", "oncontextmenu", "oncontextrestored", "oncopy", "oncuechange", "oncut", "ondblclick", "ondrag", "ondragend", "ondragenter", "ondragleave", "ondragover", "ondragstart", "ondrop", "ondurationchange", "onemptied", "onended", "onerror", "onfocus", "onformdata", "onhashchange", "oninput", "oninvalid", "onkeydown", "onkeypress", "onkeyup", "onlanguagechange", "onload", "onloadeddata", "onloadedmetadata", "onloadstart", "onlostpointercapture", "onmessage", "onmessageerror", "onmousedown", "onmouseenter", "onmouseleave", "onmousemove", "onmouseout", "onmouseover", "onmouseup", "onoffline", "ononline", "onpagehide", "onpageshow", "onpaste", "onpause", "onplay", "onplaying", "onpointercancel", "onpointerdown", "onpointerenter", "onpointerleave", "onpointermove", "onpointerout", "onpointerover", "onpointerrawupdate", "onpointerup", "onpopstate", "onprogress", "onratechange", "onreset", "onresize", "onscroll", "onsecuritypolicyviolation", "onseeked", "onseeking", "onselect", "onslotchange", "onstalled", "onstorage", "onsubmit", "onsuspend", "ontimeupdate", "ontoggle", "ontouchcancel", "ontouchend", "ontouchmove", "ontouchstart", "ontransitioncancel", "ontransitionend", "ontransitionrun", "ontransitionstart", "onunhandledrejection", "onunload", "onvolumechange", "onwaiting", "onwheel"];
  for (var i = 0; i < onProps.length; i++) {
    if (!(onProps[i] in globalThis)) globalThis[onProps[i]] = null;
  }
})();

// --- Web API polyfills QuickJS lacks (the VM's WebPO engine needs them to initialise) ---
var TextEncoder = function () {};
TextEncoder.prototype.encode = function (input) {
  var utf8 = unescape(encodeURIComponent(String(input)));
  var arr = new Uint8Array(utf8.length);
  for (var i = 0; i < utf8.length; i++) arr[i] = utf8.charCodeAt(i);
  return arr;
};
TextEncoder.prototype.encodeInto = function (input, dest) {
  var bytes = this.encode(input);
  var n = Math.min(bytes.length, dest.length);
  dest.set(bytes.subarray(0, n));
  return { read: n, written: n };
};
globalThis.TextEncoder = TextEncoder;
var TextDecoder = function () {};
TextDecoder.prototype.decode = function (input) {
  var bytes = input instanceof Uint8Array ? input : new Uint8Array(input || []);
  var bin = "";
  for (var i = 0; i < bytes.length; i += 8192) {
    bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 8192));
  }
  try { return decodeURIComponent(escape(bin)); } catch (err) { return bin; }
};
globalThis.TextDecoder = TextDecoder;

var __b64chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
globalThis.btoa = function (input) {
  var str = String(input);
  for (var i = 0; i < str.length; i++) {
    if (str.charCodeAt(i) > 255) throw new Error("InvalidCharacterError");
  }
  var out = "";
  for (var j = 0; j < str.length; j += 3) {
    var a = str.charCodeAt(j), b = j + 1 < str.length ? str.charCodeAt(j + 1) : 0, c = j + 2 < str.length ? str.charCodeAt(j + 2) : 0;
    out += __b64chars.charAt(a >> 2);
    out += __b64chars.charAt(((a & 3) << 4) | (b >> 4));
    out += j + 1 < str.length ? __b64chars.charAt(((b & 15) << 2) | (c >> 6)) : "=";
    out += j + 2 < str.length ? __b64chars.charAt(c & 63) : "=";
  }
  return out;
};
globalThis.atob = function (input) {
  var str = String(input).replace(/[\t\n\f\r ]/g, "");
  if (str.length % 4 === 1) throw new Error("InvalidCharacterError");
  var pad = 0;
  if (str.length % 4 === 0) {
    if (str.slice(-2) === "==") pad = 2;
    else if (str.slice(-1) === "=") pad = 1;
  }
  var body = pad > 0 ? str.slice(0, -pad) : str;
  if (body.indexOf("=") >= 0) throw new Error("InvalidCharacterError");
  var out = "";
  var acc = 0, nbits = 0;
  for (var i = 0; i < body.length; i++) {
    var v = __b64chars.indexOf(body.charAt(i));
    if (v < 0) throw new Error("InvalidCharacterError");
    acc = (acc << 6) | v; nbits += 6;
    if (nbits >= 8) { nbits -= 8; out += String.fromCharCode((acc >> nbits) & 255); }
  }
  return out;
};

// ES2025 typed-array base64/hex: the VM's WebPO engine encodes with toBase64/toHex when
// present (QuickJS lacks them; V8 has them), and skips registering its minter without.
if (typeof Uint8Array.prototype.toBase64 !== "function") {
  Uint8Array.prototype.toBase64 = function (options) {
    var alphabet = options && options.alphabet === "base64url"
      ? "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
      : "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    var omitPadding = !!(options && options.omitPadding);
    var out = "";
    for (var i = 0; i < this.length; i += 3) {
      var a = this[i];
      var b = i + 1 < this.length ? this[i + 1] : 0;
      var c = i + 2 < this.length ? this[i + 2] : 0;
      out += alphabet.charAt(a >> 2);
      out += alphabet.charAt(((a & 3) << 4) | (b >> 4));
      out += i + 1 < this.length ? alphabet.charAt(((b & 15) << 2) | (c >> 6)) : "=";
      out += i + 2 < this.length ? alphabet.charAt(c & 63) : "=";
    }
    return omitPadding ? out.replace(/=+$/, "") : out;
  };
}
if (typeof Uint8Array.prototype.toHex !== "function") {
  Uint8Array.prototype.toHex = function () {
    var out = "";
    for (var i = 0; i < this.length; i++) {
      var h = this[i].toString(16);
      out += h.length < 2 ? "0" + h : h;
    }
    return out;
  };
}
if (typeof Uint8Array.fromBase64 !== "function") {
  Uint8Array.fromBase64 = function (str, options) {
    var s = String(str).replace(/[\t\n\f\r ]/g, "");
    var alphabet = options && options.alphabet === "base64url"
      ? "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
      : "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    var bytes = [];
    var acc = 0, nbits = 0;
    for (var i = 0; i < s.length; i++) {
      var ch = s.charAt(i);
      if (ch === "=") break;
      var v = alphabet.indexOf(ch);
      if (v < 0) throw new Error("InvalidCharacterError");
      acc = (acc << 6) | v; nbits += 6;
      if (nbits >= 8) { nbits -= 8; bytes.push((acc >> nbits) & 255); }
    }
    return Uint8Array.from(bytes);
  };
}
if (typeof Uint8Array.fromHex !== "function") {
  Uint8Array.fromHex = function (str) {
    var s = String(str);
    if (s.length % 2 !== 0) throw new Error("InvalidCharacterError");
    var out = new Uint8Array(s.length / 2);
    for (var i = 0; i < out.length; i++) {
      var v = parseInt(s.slice(i * 2, i * 2 + 2), 16);
      if (isNaN(v)) throw new Error("InvalidCharacterError");
      out[i] = v;
    }
    return out;
  };
}
if (typeof Array.fromAsync !== "function") {
  Array.fromAsync = function (items) {
    return (async function () {
      var out = [];
      if (items && typeof items[Symbol.asyncIterator] === "function") {
        var iterator = items[Symbol.asyncIterator]();
        while (true) {
          var step = await iterator.next();
          if (step.done) break;
          out.push(step.value);
        }
        return out;
      }
      if (items && typeof items[Symbol.iterator] === "function") {
        for (var value of items) out.push(await value);
        return out;
      }
      var length = items && items.length ? items.length : 0;
      for (var i = 0; i < length; i++) out.push(await items[i]);
      return out;
    })();
  };
}
globalThis.crypto = {
  getRandomValues: function (arr) {
    for (var i = 0; i < arr.length; i++) arr[i] = Math.floor(Math.random() * 256);
    return arr;
  },
  randomUUID: function () {
    return "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, function (ch) {
      var r = (Math.random() * 16) | 0;
      return (ch === "x" ? r : (r & 3) | 8).toString(16);
    });
  },
};

var URLSearchParams = function (init) {
  this.__map = [];
  var self = this;
  function add(k, v) { self.__map.push([String(k), String(v)]); }
  if (typeof init === "string") {
    var q = init.charAt(0) === "?" ? init.slice(1) : init;
    if (q) q.split("&").forEach(function (pair) { var kv = pair.split("="); add(decodeURIComponent(kv[0].replace(/\+/g, " ")), decodeURIComponent((kv[1] || "").replace(/\+/g, " "))); });
  } else if (init && typeof init === "object") {
    for (var k in init) add(k, init[k]);
  }
};
URLSearchParams.prototype.get = function (k) { for (var i = 0; i < this.__map.length; i++) if (this.__map[i][0] === k) return this.__map[i][1]; return null; };
URLSearchParams.prototype.getAll = function (k) { return this.__map.filter(function (p) { return p[0] === k; }).map(function (p) { return p[1]; }); };
URLSearchParams.prototype.has = function (k) { return this.get(k) !== null; };
URLSearchParams.prototype.append = function (k, v) { this.__map.push([String(k), String(v)]); };
URLSearchParams.prototype.set = function (k, v) { this.delete(k); this.append(k, v); };
URLSearchParams.prototype.delete = function (k) { this.__map = this.__map.filter(function (p) { return p[0] !== k; }); };
URLSearchParams.prototype.toString = function () { return this.__map.map(function (p) { return encodeURIComponent(p[0]) + "=" + encodeURIComponent(p[1]); }).join("&"); };
globalThis.URLSearchParams = URLSearchParams;

var URL = function (href, base) {
  var raw = String(href);
  if (base && !/^[a-z][a-z0-9+.-]*:/i.test(raw)) raw = String(base).replace(/[^/]*$/, "") + raw;
  var m = /^(([^:\/?#]+):)?(\/\/([^\/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?/.exec(raw);
  this.protocol = m[2] ? m[2].toLowerCase() + ":" : "https:";
  var authority = m[4] || "";
  var at = authority.lastIndexOf("@");
  if (at >= 0) authority = authority.slice(at + 1);
  var colon = authority.lastIndexOf(":");
  this.hostname = colon >= 0 ? authority.slice(0, colon) : authority;
  this.port = colon >= 0 ? authority.slice(colon + 1) : "";
  this.host = authority;
  this.pathname = m[5] || "/";
  this.search = m[6] || "";
  this.hash = m[7] || "";
  this.origin = this.protocol + "//" + authority;
  this.href = raw;
  this.searchParams = new URLSearchParams(this.search);
};
URL.prototype.toString = function () { return this.href; };
URL.prototype.toJSON = function () { return this.href; };
URL.createObjectURL = function () { return "blob:stub"; };
URL.revokeObjectURL = __noop;
globalThis.URL = URL;

var AbortSignal = function () {
  this.aborted = false;
  this.reason = undefined;
  this.onabort = null;
  this._listeners = [];
};
AbortSignal.prototype.addEventListener = function (type, fn) {
  if (type === "abort" && typeof fn === "function") this._listeners.push(fn);
};
AbortSignal.prototype.removeEventListener = function (type, fn) {
  this._listeners = this._listeners.filter(function (f) { return f !== fn; });
};
AbortSignal.prototype.throwIfAborted = function () {
  if (this.aborted) throw this.reason;
};
AbortSignal.prototype.dispatchEvent = function () { return true; };
globalThis.AbortSignal = AbortSignal;
var AbortController = function () {
  this.signal = new AbortSignal();
};
AbortController.prototype.abort = function (reason) {
  var signal = this.signal;
  if (signal.aborted) return;
  signal.aborted = true;
  if (reason !== undefined) {
    signal.reason = reason;
  } else {
    var err = new Error("The operation was aborted");
    err.name = "AbortError";
    signal.reason = err;
  }
  var event = { type: "abort", target: signal, currentTarget: signal };
  signal._listeners.slice().forEach(function (fn) { try { fn.call(signal, event); } catch (e) {} });
  if (typeof signal.onabort === "function") { try { signal.onabort(event); } catch (e) {} }
};
globalThis.AbortController = AbortController;
globalThis.structuredClone = globalThis.structuredClone || function (v) { return JSON.parse(JSON.stringify(v)); };
