// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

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
    try { due[j].fn(); } catch (err) {}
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
function __windowClass(parent) {
  function C() {}
  C.prototype = Object.create(parent ? parent.prototype : Object.prototype);
  C.prototype.constructor = C;
  return C;
}
var EventTarget = __windowClass(null);
EventTarget.prototype.addEventListener = __noop;
EventTarget.prototype.removeEventListener = __noop;
EventTarget.prototype.dispatchEvent = function () { return true; };
var Window = __windowClass(EventTarget);
var Document = __windowClass(EventTarget);
var HTMLDocument = __windowClass(Document);
var Navigator = __windowClass(null);
var Location = __windowClass(null);
var Screen = __windowClass(null);
var History = __windowClass(null);
var Storage = __windowClass(null);
var Performance = __windowClass(null);
var DOMImplementation = __windowClass(null);
var CSSStyleDeclaration = __windowClass(null);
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
  userAgentData: {
    brands: [], mobile: false, platform: "macOS",
    getHighEntropyValues: function () { return Promise.resolve({}); },
    toJSON: function () { return {}; },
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
  return {
    getItem: function () { return null; },
    setItem: __noop, removeItem: __noop, clear: __noop,
    key: function () { return null; }, length: 0,
  };
}
var localStorage = __storage();
var sessionStorage = __storage();

function __makeStyle() {
  var style = { cssText: "" };
  style.setProperty = function (name, value) { style[name] = value; };
  style.getPropertyValue = function (name) { return style[name] != null ? String(style[name]) : ""; };
  style.removeProperty = function (name) { var old = style.getPropertyValue(name); delete style[name]; return old; };
  Object.setPrototypeOf(style, CSSStyleDeclaration.prototype);
  return style;
}
// Element classes with a working prototype chain: BotGuard checks `instanceof` on the
// elements it creates (notably IMG and IFRAME) before it will register its WebPO minter.
function __elementClass(parent) {
  function C() {}
  C.prototype = Object.create(parent ? parent.prototype : Object.prototype);
  C.prototype.constructor = C;
  return C;
}
var Node = __elementClass(EventTarget);
var Element = __elementClass(Node);
var HTMLElement = __elementClass(Element);
var HTMLIFrameElement = __elementClass(HTMLElement);
var HTMLImageElement = __elementClass(HTMLElement);
var HTMLCanvasElement = __elementClass(HTMLElement);
var HTMLMediaElement = __elementClass(HTMLElement);
var HTMLAudioElement = __elementClass(HTMLMediaElement);
var HTMLVideoElement = __elementClass(HTMLMediaElement);
var HTMLDivElement = __elementClass(HTMLElement);
var HTMLSpanElement = __elementClass(HTMLElement);
var HTMLInputElement = __elementClass(HTMLElement);
var HTMLScriptElement = __elementClass(HTMLElement);
var HTMLAnchorElement = __elementClass(HTMLElement);
var HTMLButtonElement = __elementClass(HTMLElement);
var HTMLSelectElement = __elementClass(HTMLElement);
var HTMLTextAreaElement = __elementClass(HTMLElement);
var HTMLObjectElement = __elementClass(HTMLElement);
var HTMLEmbedElement = __elementClass(HTMLElement);
var SVGSVGElement = __elementClass(Element);
var HTMLBodyElement = __elementClass(HTMLElement);
var HTMLHtmlElement = __elementClass(HTMLElement);
var HTMLHeadElement = __elementClass(HTMLElement);
var HTMLTitleElement = __elementClass(HTMLElement);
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
Node.prototype[Symbol.toStringTag] = "Node";
Element.prototype[Symbol.toStringTag] = "Element";
HTMLElement.prototype[Symbol.toStringTag] = "HTMLElement";
HTMLIFrameElement.prototype[Symbol.toStringTag] = "HTMLIFrameElement";
HTMLImageElement.prototype[Symbol.toStringTag] = "HTMLImageElement";
HTMLCanvasElement.prototype[Symbol.toStringTag] = "HTMLCanvasElement";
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
    devicePixelRatio: 1, innerWidth: 1024, innerHeight: 768,
    outerWidth: 1024, outerHeight: 768, scrollX: 0, scrollY: 0,
    isSecureContext: true,
    navigator: navigator, screen: screen, history: history,
    location: { href: "about:blank", origin: "null", protocol: "about:", host: "", hostname: "", pathname: "blank", search: "", hash: "" },
    addEventListener: __noop, removeEventListener: __noop, dispatchEvent: function () { return true; },
    postMessage: __noop, focus: __noop, blur: __noop, close: __noop,
    setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout,
    setInterval: globalThis.setInterval, clearInterval: globalThis.clearInterval,
    requestAnimationFrame: globalThis.requestAnimationFrame,
    cancelAnimationFrame: globalThis.cancelAnimationFrame,
    getComputedStyle: function () { return {}; }, matchMedia: matchMedia,
    localStorage: localStorage, sessionStorage: sessionStorage,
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

function __makeElement(tag) {
  var tagName = String(tag || "div").toUpperCase();
  var classes = [];
  var el = {
    tagName: tagName,
    nodeName: tagName,
    style: __makeStyle(), children: [], childNodes: [], dataset: {},
    className: "", id: "", innerHTML: "", textContent: "", value: "",
    width: tagName === "CANVAS" ? 300 : 0,
    height: tagName === "CANVAS" ? 150 : 0,
    offsetWidth: 0, offsetHeight: 0, clientWidth: 0, clientHeight: 0,
    scrollWidth: 0, scrollHeight: 0, scrollLeft: 0, scrollTop: 0,
    // No canvas implementation, as in JSDOM without the canvas package: null, not a fake.
    getContext: function () { return null; },
    toDataURL: function () { return "data:image/png;base64,"; },
    toBlob: function (cb) { if (cb) cb(null); },
    canPlayType: function () { return ""; },
    play: function () { return Promise.resolve(); },
    pause: __noop, load: __noop,
    currentTime: 0, duration: NaN, paused: true, readyState: 0, networkState: 0,
    getBoundingClientRect: function () { return { x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0 }; },
    getClientRects: function () { return []; },
    appendChild: function (c) {
      if (c && c.parentNode) c.parentNode.removeChild(c);
      el.childNodes.push(c); el.children.push(c);
      if (c) {
        c.parentNode = el; c.parentElement = el;
        if (c.tagName === "IFRAME" && !c.contentWindow) {
          c.contentWindow = __makeWindowStub();
          c.contentDocument = c.contentWindow.document;
          c.contentWindow.frameElement = c;
          var cwForLoad = c.contentWindow;
          var frameForLoad = c;
          setTimeout(function () {
            __fireEvent(frameForLoad, "load");
            __fireEvent(cwForLoad, "load");
          }, 0);
        }
      }
      return c;
    },
    removeChild: function (c) {
      var i = el.childNodes.indexOf(c);
      if (i >= 0) el.childNodes.splice(i, 1);
      var j = el.children.indexOf(c);
      if (j >= 0) el.children.splice(j, 1);
      if (c) { c.parentNode = null; c.parentElement = null; }
      return c;
    },
    replaceChild: function (c) { return el.appendChild(c); },
    insertBefore: function (c) { return el.appendChild(c); },
    setAttribute: function (name, value) { el[name] = value; },
    removeAttribute: function (name) { delete el[name]; },
    getAttribute: function (name) { return el[name] != null ? String(el[name]) : null; },
    hasAttribute: function (name) { return el[name] != null; },
    addEventListener: function (type, cb) { __addListener(el, type, cb); },
    removeEventListener: function (type, cb) { __removeListener(el, type, cb); },
    dispatchEvent: function (ev) { return __fireEvent(el, ev && ev.type); },
    querySelector: function () { return null; },
    querySelectorAll: function () { return []; },
    getElementsByTagName: function () { return []; },
    getElementsByClassName: function () { return []; },
    cloneNode: function () { return __makeElement(tag); },
    focus: __noop, blur: __noop, click: __noop,
    parentNode: null, parentElement: null, firstChild: null, lastChild: null, nextSibling: null, previousSibling: null,
    ownerDocument: null, namespaceURI: "http://www.w3.org/1999/xhtml",
    contains: function (other) {
      var queue = el.childNodes.slice();
      while (queue.length) {
        var cur = queue.shift();
        if (cur === other) return true;
        if (cur && cur.childNodes) queue.push.apply(queue, cur.childNodes);
      }
      return other === el;
    },
    matches: function () { return false; },
    closest: function () { return null; },
    classList: {
      add: function () { for (var i = 0; i < arguments.length; i++) if (classes.indexOf(arguments[i]) < 0) classes.push(arguments[i]); el.className = classes.join(" "); },
      remove: function () { for (var i = 0; i < arguments.length; i++) { var j = classes.indexOf(arguments[i]); if (j >= 0) classes.splice(j, 1); } el.className = classes.join(" "); },
      contains: function (c) { return classes.indexOf(c) >= 0; },
      toggle: function (c) { if (classes.indexOf(c) >= 0) { this.remove(c); return false; } this.add(c); return true; },
      item: function (i) { return classes[i] != null ? classes[i] : null; },
      get length() { return classes.length; },
      toString: function () { return classes.join(" "); },
    },
  };
  Object.setPrototypeOf(el, __elementClassFor(tagName).prototype);
  if (tagName === "IMG") {
    var imgSrc = "";
    Object.defineProperty(el, "src", {
      get: function () { return imgSrc; },
      set: function (v) {
        imgSrc = String(v);
        el.currentSrc = imgSrc;
        if (imgSrc === "") {
          el.complete = true;
        } else {
          el.complete = false;
          setTimeout(function () {
            el.complete = true;
            __fireEvent(el, "load");
          }, 0);
        }
      },
      enumerable: true, configurable: true,
    });
    el.complete = true;
    el.naturalWidth = 0;
    el.naturalHeight = 0;
    el.currentSrc = "";
    el.decoding = "async";
    el.loading = "eager";
    el.alt = "";
    el.srcset = "";
    el.sizes = "";
  }
  if (tagName === "A") {
    var anchorHref = "";
    Object.defineProperty(el, "href", {
      get: function () { return anchorHref; },
      set: function (v) {
        anchorHref = String(v);
        try {
          var u = new URL(anchorHref, "https://www.youtube.com/");
          el.protocol = u.protocol; el.host = u.host; el.hostname = u.hostname;
          el.port = u.port; el.pathname = u.pathname; el.search = u.search;
          el.hash = u.hash; el.origin = u.origin;
        } catch (e) {
          el.protocol = ""; el.host = ""; el.hostname = ""; el.port = "";
          el.pathname = ""; el.search = ""; el.hash = ""; el.origin = "";
        }
      },
      enumerable: true, configurable: true,
    });
    el.protocol = ""; el.host = ""; el.hostname = ""; el.port = "";
    el.pathname = ""; el.search = ""; el.hash = ""; el.origin = "";
  }
  if (tagName === "IFRAME") {
    // Null until appended (see appendChild), as in a real document.
    el.contentWindow = null;
    el.contentDocument = null;
    el.src = "";
    el.srcdoc = "";
    el.name = "";
    el.allowFullScreen = false;
    el.sandbox = { value: "" };
  }
  return el;
}


function __makeDocument() {
  var __documentBase = {
  cookie: "", referrer: "https://www.youtube.com/",
  URL: "https://www.youtube.com/", documentURI: "https://www.youtube.com/",
  title: "YouTube",
  compatMode: "CSS1Compat",
  readyState: "complete",
  hidden: false,
  visibilityState: "visible",
  characterSet: "UTF-8", charset: "UTF-8", contentType: "text/html",
  createElement: function (tag) { return __makeElement(tag); },
  createElementNS: function (ns, tag) { return __makeElement(tag); },
  createTextNode: function (text) { return { textContent: String(text), nodeValue: String(text) }; },
  createComment: function () { return {}; },
  createDocumentFragment: function () { return __makeElement("fragment"); },
  getElementById: function () { return null; },
  getElementsByTagName: function () { return []; },
  getElementsByClassName: function () { return []; },
  getElementsByName: function () { return []; },
  querySelector: function () { return null; },
  querySelectorAll: function () { return []; },
  addEventListener: __noop, removeEventListener: __noop, dispatchEvent: function () { return true; },
  hasFocus: function () { return true; },
  execCommand: function () { return false; },
};
__documentBase.documentElement = __makeElement("html");
__documentBase.head = __makeElement("head");
__documentBase.body = __makeElement("body");
__documentBase.documentElement.ownerDocument = __documentBase;
  var document = __documentBase;
  Object.setPrototypeOf(document, HTMLDocument.prototype);
  var implementation = {
    hasFeature: function () { return false; },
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
var getComputedStyle = function () { return new Proxy({}, { get: function () { return ""; } }); };
var matchMedia = function () { return { matches: false, media: "", addEventListener: __noop, removeEventListener: __noop, addListener: __noop, removeListener: __noop }; };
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
var performance = {
  now: function () { return Date.now(); },
  timeOrigin: Date.now() - 1000,
  getEntriesByType: function () { return []; },
  getEntries: function () { return []; },
  mark: __noop, measure: __noop, clearMarks: __noop, clearMeasures: __noop,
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
globalThis.CSS = { supports: function () { return false; }, escape: function (s) { return String(s); } };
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
