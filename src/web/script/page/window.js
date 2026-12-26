// The window: its address, its history, timers and places to keep things.
(function ($) {
  "use strict";
  const { add, page, fire, document, isNode, keep } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, String, Number, Boolean, Symbol, Math, JSON, TypeError, Date, Proxy, Promise, Set,
    WeakRef, Uint8Array } = globalThis;
  const window = globalThis;

  class Window extends EventTarget {
    constructor() {
      super();
      throw new TypeError("Illegal constructor");
    }
  }
  $.classes({ Window });
  Object.setPrototypeOf(window, Window.prototype);
  const start = $.clock();
  $.now = () => $.clock() - start;
  const { addEventListener, removeEventListener, dispatchEvent } = EventTarget.prototype;
  add(window, { addEventListener, removeEventListener, dispatchEvent });
  for (const name of ["parent", "top"]) Object.defineProperty(window, name, { value: window, writable: true, configurable: true });
  for (const name of ["window", "self", "frames", "globalThis"]) {
    Object.defineProperty(window, name, { value: window, configurable: name !== "window" });
  }
  add(window, { opener: null, frameElement: null, length: 0, closed: false, name: "", status: "", origin: "null", isSecureContext: true });
  $.handlers(window, "beforeunload hashchange message messageerror offline online pagehide pageshow popstate storage unload "
    + "unhandledrejection rejectionhandled");

  // Timers. Texts instead of functions are scripts.
  const actionOf = (action, given) => {
    if (typeof action !== "function") {
      const text = String(action);
      return () => (0, eval)(text);
    }
    return given.length === 0 ? action : () => action.apply(window, given);
  };
  const limit = (delay) => {
    delay = Number(delay);
    return delay > 0 && delay < 2147483648 ? delay : 0;
  };
  add(window, {
    setTimeout(action, delay = 0, ...given) { return page.setTimer(actionOf(action, given), limit(delay), false); },
    setInterval(action, delay = 0, ...given) { return page.setTimer(actionOf(action, given), limit(delay), true); },
    clearTimeout(id) { if (id !== undefined && id !== null) page.clearTimer(id); },
    clearInterval(id) { if (id !== undefined && id !== null) page.clearTimer(id); },
    setImmediate(action, ...given) { return setTimeout(action, 0, ...given); },
    clearImmediate(id) { clearTimeout(id); },
    requestAnimationFrame(action) { return page.nextFrame($.check(action)); },
    cancelAnimationFrame(id) { page.clearFrame(id); },
    queueMicrotask(action) { page.later($.check(action)); },
    requestIdleCallback(action) {
      return setTimeout(() => {
        const end = $.now() + 10;
        action({ didTimeout: false, timeRemaining: () => Math.max(end - $.now(), 0) });
      }, 1);
    },
    cancelIdleCallback(id) { clearTimeout(id); },
  });
  const scheduler = {
    postTask(action, { delay = 0 } = {}) {
      return new Promise((resolve, reject) => setTimeout(() => {
        try {
          resolve(action());
        } catch (error) {
          reject(error);
        }
      }, delay));
    },
    yield() { return new Promise((resolve) => setTimeout(resolve, 0)); },
  };
  add(window, { scheduler });

  // The address. Changing a part of it opens another page.
  const parts = () => new URL(page.address());
  const go = (address, replaces = false) => {
    address = String(address);
    const script = /^\s*javascript:/i.exec(address);
    if (script) (0, eval)(decodeURIComponent(address.slice(script[0].length)));
    else page.go(address, replaces);
  };
  class Location {
    assign(address) { go(address); }
    replace(address) { go(address, true); }
    reload() { page.reload(); }
    toString() { return page.address(); }
    get href() { return page.address(); }
    set href(value) { go(value); }
    get origin() { return parts().origin; }
    get ancestorOrigins() { return add([], { contains() { return false; }, item() { return null; } }); }
  }
  for (const name of ["protocol", "host", "hostname", "port", "pathname", "search", "hash"]) {
    Object.defineProperty(Location.prototype, name, {
      get() { return parts()[name]; },
      set(value) {
        const address = parts();
        address[name] = value;
        if (address.href !== page.address()) go(address.href);
      },
      configurable: true, enumerable: true,
    });
  }
  const location = Object.create(Location.prototype);
  for (const to of [window, document]) {
    Object.defineProperty(to, "location", { get: () => location, set: (value) => go(value), enumerable: true });
  }

  // The history of this page. The browser only knows the numbers of the states.
  const states = [null];
  let now = 0;
  const keepState = (state, address, replaces) => {
    const copy = structuredClone(state);
    const number = states.push(copy === undefined ? null : copy) - 1;
    page.moveTo(address === undefined || address === null ? page.address() : String(address), number, replaces);
    now = number;
  };
  class History {
    get length() { return page.places(); }
    get state() { return states[now] ?? null; }
    get scrollRestoration() { return "auto"; }
    set scrollRestoration(value) {}
    pushState(state, title, address) { keepState(state, address, false); }
    replaceState(state, title, address) { keepState(state, address, true); }
    go(steps = 0) { if (steps) page.move(steps); else page.reload(); }
    back() { page.move(-1); }
    forward() { page.move(1); }
  }
  const history = Object.create(History.prototype);
  $.classes({ Location, History });

  // What the browser says about itself.
  const [width, height] = page.window();
  const brands = [{ brand: "miloExperience", version: "26" }];
  class Navigator {
    get userAgent() { return page.name(); }
    get appVersion() { return page.name().replace(/^Mozilla\//, ""); }
    get appName() { return "Netscape"; }
    get appCodeName() { return "Mozilla"; }
    get product() { return "Gecko"; }
    get productSub() { return "20030107"; }
    get vendor() { return ""; }
    get vendorSub() { return ""; }
    get platform() { return "miloOS"; }
    get language() { return "en-US"; }
    get languages() { return ["en-US", "en"]; }
    get onLine() { return true; }
    get cookieEnabled() { return true; }
    get doNotTrack() { return "1"; }
    get globalPrivacyControl() { return true; }
    get hardwareConcurrency() { return 4; }
    get deviceMemory() { return 4; }
    get maxTouchPoints() { return 0; }
    get webdriver() { return false; }
    get pdfViewerEnabled() { return false; }
    get plugins() { return add([], { item() { return null; }, namedItem() { return null; }, refresh() {} }); }
    get mimeTypes() { return add([], { item() { return null; }, namedItem() { return null; } }); }
    get userAgentData() { return { brands, mobile: false, platform: "miloOS", getHighEntropyValues: async () => ({ brands }) }; }
    get userActivation() { return { hasBeenActive: true, isActive: page.acted() }; }
    get connection() { return undefined; }
    get clipboard() {
      return {
        async writeText(text) { page.copy(String(text)); },
        async readText() { throw new DOMException("Read permission denied.", "NotAllowedError"); },
      };
    }
    get permissions() { return { async query({ name }) { return add(new EventTarget(), { name, state: "denied", onchange: null }); } }; }
    get storage() { return { async estimate() { return { quota: 5 << 20, usage: 0 }; }, async persist() { return false; }, async persisted() { return false; } }; }
    javaEnabled() { return false; }
    vibrate() { return false; }
    sendBeacon(address, body) {
      fetch(address, { method: "POST", body, keepalive: true, mode: "no-cors" }).catch(() => {});
      return true;
    }
  }
  class Screen {
    get width() { return Math.max(width, page.window()[0]); }
    get height() { return Math.max(height, page.window()[1]); }
    get availWidth() { return this.width; }
    get availHeight() { return this.height; }
    get colorDepth() { return 24; }
    get pixelDepth() { return 24; }
    get orientation() { return add(new EventTarget(), { type: "landscape-primary", angle: 0, onchange: null }); }
  }
  const capabilities = Object.create(MediaCapabilities.prototype);
  Object.defineProperty(Navigator.prototype, "mediaCapabilities", { get: () => capabilities, configurable: true });
  $.classes({ Navigator, Screen });
  const navigator = Object.create(Navigator.prototype), screen = Object.create(Screen.prototype);
  for (const [name, value] of Object.entries({ history, navigator, screen, clientInformation: navigator })) {
    Object.defineProperty(window, name, { get: () => value, configurable: true, enumerable: true });
  }
  add(window, {
    get innerWidth() { return page.window()[0]; },
    get innerHeight() { return page.window()[1]; },
    get outerWidth() { return page.window()[0]; },
    get outerHeight() { return page.window()[1]; },
    get scrollX() { return 0; },
    get scrollY() { return page.window()[4]; },
    get pageXOffset() { return 0; },
    get pageYOffset() { return page.window()[4]; },
    get screenX() { return 0; },
    get screenY() { return 0; },
    get screenLeft() { return 0; },
    get screenTop() { return 0; },
    get devicePixelRatio() { return 1; },
    get visualViewport() { return viewport; },
    scrollTo(x, y) { $.scrollTo(x, y); },
    scroll(x, y) { $.scrollTo(x, y); },
    scrollBy(x, y) { $.scrollBy(x, y); },
    focus() {},
    blur() {},
    stop() {},
    print() {},
    close() {},
    moveTo() {},
    moveBy() {},
    resizeTo() {},
    resizeBy() {},
    find() { return false; },
    // Tabs only open if someone just did something.
    open(address = "") {
      if (page.acted() && address) page.open(String(address));
      return null;
    },
    // These wait. The browser goes on in the meantime.
    alert(text = "") { wait(String(text), false); },
    confirm(text = "") { return wait(String(text), true); },
    prompt() { return null; },
    postMessage(data) {
      const copy = structuredClone(data);
      setTimeout(() => fire(window, "MessageEvent", "message", { data: copy, origin: location.origin, source: window }), 0);
    },
    getComputedStyle(node, part) {
      if (!isNode(node) || node.nodeType !== 1) {
        throw new TypeError("Failed to execute 'getComputedStyle' on 'Window': parameter 1 is not of type 'Element'.");
      }
      $.useSheets();
      return page.looks(node, part);
    },
    matchMedia(text) { return new MediaQueryList(String(text)); },
  });
  const wait = (text, isQuestion) => {
    page.ask(text, isQuestion);
    for (;;) {
      const answer = page.answered();
      if (answer !== undefined) return answer;
      if (!page.pause()) return false;
    }
  };
  const viewport = add(new EventTarget(), {
    get width() { return page.window()[0]; },
    get height() { return page.window()[1]; },
    get pageTop() { return page.window()[4]; },
    pageLeft: 0, offsetTop: 0, offsetLeft: 0, scale: 1, onresize: null, onscroll: null,
  });

  const lists = new Set();
  class MediaQueryList extends EventTarget {
    #before;
    constructor(media) {
      super();
      add(this, { media });
      this.#before = this.matches;
      // Only those that something listens to have to stay.
      lists.add(new WeakRef(this));
    }
    get matches() { return page.fitsMedia(this.media); }
    addListener(action) { this.addEventListener("change", action); }
    removeListener(action) { this.removeEventListener("change", action); }
    look() {
      const { matches } = this;
      if (matches === this.#before) return;
      this.#before = matches;
      fire(this, "MediaQueryListEvent", "change", { media: this.media, matches });
    }
  }
  $.handlers(MediaQueryList.prototype, "change");

  // Values that stay for other pages from here, too.
  const kindOf = Symbol("kind");
  class Storage {
    get length() { return page.storeNames(this[kindOf]).length; }
    key(at) { return page.storeNames(this[kindOf])[at] ?? null; }
    getItem(name) { return page.stored(this[kindOf], name); }
    setItem(name, value) {
      if (!page.store(this[kindOf], name, String(value))) {
        throw new DOMException(`Setting the value of '${name}' exceeded the quota.`, "QuotaExceededError");
      }
    }
    removeItem(name) { page.store(this[kindOf], name, null); }
    clear() { for (const name of page.storeNames(this[kindOf])) page.store(this[kindOf], name, null); }
  }
  const storage = (kind) => {
    const own = Object.create(Storage.prototype, { [kindOf]: { value: kind } });
    const isPart = (name) => typeof name === "symbol" || name in Storage.prototype;
    return new Proxy(own, {
      get(own, name) {
        if (!isPart(name)) return own.getItem(name) ?? undefined;
        const value = own[name];
        return typeof value === "function" ? value.bind(own) : value;
      },
      set(own, name, value) {
        own.setItem(name, value);
        return true;
      },
      has(own, name) { return isPart(name) || own.getItem(name) !== null; },
      deleteProperty(own, name) {
        own.removeItem(name);
        return true;
      },
      ownKeys() { return page.storeNames(kind); },
      getOwnPropertyDescriptor(own, name) {
        const value = isPart(name) ? null : own.getItem(name);
        return value === null ? undefined : { value, writable: true, enumerable: true, configurable: true };
      },
    });
  };
  add(window, { localStorage: storage("local"), sessionStorage: storage("session") });
  $.classes({ MediaQueryList, Storage });

  // How long things take.
  const marks = [];
  const entry = (name, entryType, startTime, duration, detail = null) => {
    const one = Object.setPrototypeOf({ name, entryType, startTime, duration, detail }, PerformanceEntry.prototype);
    marks.push(one);
    return one;
  };
  class PerformanceEntry { toJSON() { return { ...this }; } }
  class Performance extends EventTarget {
    now() { return $.now(); }
    get timeOrigin() { return Date.now() - $.now(); }
    get timing() {
      const origin = Math.round(this.timeOrigin);
      const names = "navigationStart fetchStart domainLookupStart domainLookupEnd connectStart connectEnd requestStart "
        + "responseStart responseEnd domLoading domInteractive domContentLoadedEventStart domContentLoadedEventEnd "
        + "domComplete loadEventStart loadEventEnd";
      return Object.fromEntries(names.split(" ").map((name) => [name, origin]));
    }
    get navigation() { return { type: 0, redirectCount: 0 }; }
    mark(name, options = {}) { return entry(String(name), "mark", options.startTime ?? $.now(), 0, options.detail); }
    measure(name, from, to) {
      const options = typeof from === "object" && from ? from : { start: from, end: to };
      const timeOf = (one, usual) => (typeof one === "number" ? one
        : one === undefined ? usual : marks.findLast((mark) => mark.name === one)?.startTime ?? usual);
      const begin = timeOf(options.start, 0), end = timeOf(options.end, $.now());
      return entry(String(name), "measure", begin, end - begin, options.detail);
    }
    clearMarks(name) { this.#clear("mark", name); }
    clearMeasures(name) { this.#clear("measure", name); }
    #clear(kind, name) {
      for (let at = marks.length - 1; at >= 0; at--) {
        if (marks[at].entryType === kind && (name === undefined || marks[at].name === name)) marks.splice(at, 1);
      }
    }
    getEntries() { return marks.slice(); }
    getEntriesByType(kind) {
      if (kind === "navigation") return [{ name: location.href, entryType: kind, type: "navigate", startTime: 0, duration: 0, responseStart: 1, activationStart: 0 }];
      return marks.filter((one) => one.entryType === kind);
    }
    getEntriesByName(name, kind) { return marks.filter((one) => one.name === name && (!kind || one.entryType === kind)); }
    clearResourceTimings() {}
    setResourceTimingBufferSize() {}
    toJSON() { return {}; }
  }
  $.classes({ Performance, PerformanceEntry });
  add(window, { performance: Object.create(Performance.prototype) });

  // Numbers that nobody can guess.
  const hex = (bytes) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  const crypto = {
    getRandomValues(list) {
      const bytes = page.random(list.byteLength);
      new Uint8Array(list.buffer, list.byteOffset, list.byteLength).set(bytes);
      return list;
    },
    randomUUID() {
      const bytes = page.random(16);
      bytes[6] = (bytes[6] & 15) | 64;
      bytes[8] = (bytes[8] & 63) | 128;
      const text = hex(bytes);
      return [text.slice(0, 8), text.slice(8, 12), text.slice(12, 16), text.slice(16, 20), text.slice(20)].join("-");
    },
  };
  add(window, { crypto });
  add(window, {
    CSS: {
      supports(name, value) { return page.knowsLine(name, value); },
      escape(text) {
        return String(text).replace(/[^\w\u0080-\uffff-]/g, (c) => `\\${c}`)
          .replace(/^(-?)(\d)/, (all, line, digit) => `${line}\\3${digit} `);
      },
      registerProperty() {},
    },
  });

  // Copies what is marked in a field or on the page. A script can give something else.
  const copyMarked = (kind) => {
    const focused = page.focused();
    const field = [focused, $.markedField].find((one) => one?.isConnected && one.selectionStart < one.selectionEnd);
    const isSecret = field?.type === "password";
    let text = field ? field.value.slice(field.selectionStart, field.selectionEnd) : window.getSelection().toString();
    const given = new Map();
    const clipboardData = {
      setData(type, value) { given.set(type === "text" ? "text/plain" : type, String(value)); },
      getData(type) { return given.get(type) ?? ""; },
      clearData(type) { given.delete(type); },
      get types() { return [...given.keys()]; },
      files: [], items: [],
    };
    const event = new ClipboardEvent(kind, { bubbles: true, cancelable: true, composed: true });
    Object.defineProperty(event, "clipboardData", { value: clipboardData });
    const isUsual = $.dispatch(field || focused || document.body || document, event);
    if (!isUsual) text = given.get("text/plain") ?? "";
    else if (isSecret) return false;
    if (!text) return false;
    try {
      page.copy(text);
    } catch {
      return false;
    }
    if (kind === "cut" && isUsual && field) field.setRangeText("");
    return true;
  };

  // The page itself.
  add(document, {
    get documentElement() { return page.whole.call(this, "html"); },
    get head() { return page.whole.call(this, "head"); },
    get body() { return page.whole.call(this, "body") ?? page.whole.call(this, "frameset"); },
    set body(value) { this.documentElement.replaceChild(value, this.body); },
    get title() { return (this.querySelector("title")?.textContent ?? "").trim().replace(/\s+/g, " "); },
    set title(text) {
      let title = this.querySelector("title");
      if (!title) {
        if (!this.head) return;
        title = this.head.appendChild(page.createElement("title"));
      }
      title.textContent = text;
    },
    get URL() { return page.address(); },
    get documentURI() { return page.address(); },
    get domain() { return location.hostname; },
    set domain(value) {},
    get referrer() { return ""; },
    get lastModified() { return new Date().toLocaleString("en-US"); },
    get defaultView() { return window; },
    get readyState() { return page.state(); },
    get visibilityState() { return page.isSeen() ? "visible" : "hidden"; },
    get hidden() { return !page.isSeen(); },
    get activeElement() { return $.focusedIn(this) ?? this.body; },
    hasFocus() { return page.isSeen(); },
    get currentScript() { return page.currentScript(); },
    get scrollingElement() { return this.documentElement; },
    get styleSheets() { return $.sheets(this); },
    get fonts() { return fonts; },
    get timeline() { return { currentTime: $.now() }; },
    get dir() { return this.documentElement.dir; },
    set dir(value) { this.documentElement.dir = value; },
    get designMode() { return "off"; },
    get fullscreenElement() { return null; },
    get fullscreenEnabled() { return false; },
    get pointerLockElement() { return null; },
    get pictureInPictureEnabled() { return false; },
    get cookie() { return page.cookies(); },
    set cookie(text) { page.setCookie(String(text)); },
    elementFromPoint(x, y) { return page.at(x, y); },
    elementsFromPoint(x, y) { return page.allAt(x, y); },
    caretRangeFromPoint() { return null; },
    getSelection() { return window.getSelection(); },
    execCommand(name) {
      name = String(name).toLowerCase();
      if (name === "selectall") {
        window.getSelection().selectAllChildren(this.body);
        return true;
      }
      return (name === "copy" || name === "cut") && copyMarked(name);
    },
    queryCommandSupported(name) { return /^(copy|cut|selectall)$/i.test(name); },
    queryCommandEnabled(name) { return this.queryCommandSupported(name); },
    queryCommandState() { return false; },
    exitFullscreen() { return Promise.reject(new TypeError("Document not active")); },
    startViewTransition(action) {
      const done = Promise.resolve().then(typeof action === "function" ? action : action?.update);
      return { ready: done, updateCallbackDone: done, finished: done, skipTransition() {} };
    },
    getAnimations() { return []; },
    write(...given) { page.write(given.join("")); },
    writeln(...given) { page.write(given.join("") + "\n"); },
    open() { return this; },
    close() {},
    clear() {},
  });
  const some = (name, tags) => Object.defineProperty(document, name, {
    get() { return keep(this, name, page.among, tags); }, configurable: true,
  });
  some("forms", "form");
  some("images", "img");
  some("scripts", "script");
  some("embeds", "embed");
  some("plugins", "embed");
  some("applets", "applet");
  Object.defineProperty(document, "links", { get() { return this.querySelectorAll("a[href], area[href]"); }, configurable: true });
  Object.defineProperty(document, "anchors", { get() { return this.querySelectorAll("a[name]"); }, configurable: true });
  Object.defineProperty(document, "all", { get() { return page.byTag.call(this, "*"); }, configurable: true });
  Object.defineProperty(document, "children", { get() { return keep(this, "children", page.children); }, configurable: true });
  $.handlers(document, "readystatechange visibilitychange fullscreenchange");

  // There are only the letters of the system, which are always there.
  class FontFace {
    constructor(family, source, options = {}) { Object.assign(this, { family, ...options, status: "loaded" }); }
    get loaded() { return Promise.resolve(this); }
    load() { return Promise.resolve(this); }
  }
  const fonts = add(new EventTarget(), {
    status: "loaded", size: 0, check() { return true; }, load() { return Promise.resolve([]); },
    add() { return this; }, delete() { return false; }, clear() {}, forEach() {}, has() { return false; },
    [Symbol.iterator]() { return [][Symbol.iterator](); },
  });
  Object.defineProperty(fonts, "ready", { get: () => Promise.resolve(fonts) });
  $.classes({ FontFace });

  // What the browser tells us.
  let over = null, lastClick = { time: 0, node: null, count: 0 };
  const mouse = (kind, node, x, y, button, buttons, held, more) => {
    const options = {
      bubbles: true, cancelable: true, composed: true, view: window, clientX: x, clientY: y, screenX: x, screenY: y,
      button, buttons, ctrlKey: Boolean(held & 1), shiftKey: Boolean(held & 2), altKey: Boolean(held & 4),
      metaKey: Boolean(held & 8), ...more,
    };
    const isPointer = kind.startsWith("pointer") || kind.endsWith("click") || kind === "contextmenu";
    if (isPointer) Object.assign(options, { pointerId: 1, pointerType: "mouse", isPrimary: true, pressure: buttons ? 0.5 : 0 });
    return fire(node || document.documentElement, isPointer ? "PointerEvent" : "MouseEvent", kind, options);
  };
  const enter = (node, x, y, held) => {
    if (node === over) return;
    const before = over ? page.around.call(over) : [], after = node ? page.around.call(node) : [];
    const old = over && over.isConnected ? over : null;
    over = node;
    for (const sort of ["pointer", "mouse"]) {
      if (old) mouse(`${sort}out`, old, x, y, 0, 0, held, { relatedTarget: node });
      for (const one of before) {
        if (one.nodeType === 1 && !after.includes(one)) mouse(`${sort}leave`, one, x, y, 0, 0, held, { bubbles: false, relatedTarget: node });
      }
      if (node) mouse(`${sort}over`, node, x, y, 0, 0, held, { relatedTarget: old });
      for (const one of after.reverse()) {
        if (one.nodeType === 1 && !before.includes(one)) mouse(`${sort}enter`, one, x, y, 0, 0, held, { bubbles: false, relatedTarget: old });
      }
      after.reverse();
    }
  };
  const key = (kind, node, [name, code, number, held, repeat]) => fire(node, "KeyboardEvent", kind, {
    bubbles: true, cancelable: true, composed: true, view: window, key: name, code, repeat: Boolean(repeat),
    keyCode: number, which: number, charCode: kind === "keypress" ? number : 0, ctrlKey: Boolean(held & 1),
    shiftKey: Boolean(held & 2), altKey: Boolean(held & 4), metaKey: Boolean(held & 8),
  });
  const typed = (node, data) => {
    if (node) fire(node, "InputEvent", "input", { bubbles: true, composed: true, data, inputType: data ? "insertText" : "deleteContentBackward" });
  };
  const does = {
    move(node, x, y, button, buttons, held) {
      enter(node, x, y, held);
      mouse("pointermove", node, x, y, -1, buttons, held);
      mouse("mousemove", node, x, y, 0, buttons, held);
    },
    out() { enter(null, 0, 0, 0); },
    down(node, x, y, button, buttons, held) {
      const time = $.now();
      const isAgain = lastClick.node === node && time - lastClick.time < 500;
      lastClick = { time, node, count: isAgain ? lastClick.count + 1 : 1 };
      mouse("pointerdown", node, x, y, button, buttons, held);
      const isFine = mouse("mousedown", node, x, y, button, buttons, held, { detail: lastClick.count });
      if (button !== 0) return;
      if (!isFine || (node && !fire(node, "Event", "selectstart", { bubbles: true, cancelable: true }))) page.stay();
      if (isFine) {
        const found = $.focusFrom(node);
        if (found && /^(input|textarea)$/.test(found.localName)) page.usual("press", found);
      }
    },
    up(node, x, y, button, buttons, held) {
      mouse("pointerup", node, x, y, button, buttons, held);
      mouse("mouseup", node, x, y, button, buttons, held, { detail: lastClick.count });
    },
    click(node, x, y, button, buttons, held) {
      if (node && $.isOff(node)) return;
      mouse("click", node, x, y, 0, 0, held, { detail: lastClick.count });
      if (lastClick.count === 2) mouse("dblclick", node, x, y, 0, 0, held, { detail: 2 });
    },
    wheel(node, x, y, distance) {
      fire(node || document.documentElement, "WheelEvent", "wheel", {
        bubbles: true, cancelable: false, composed: true, view: window, clientX: x, clientY: y, deltaY: distance,
      });
    },
    key(node, id, ...about) {
      const target = node || document.body || document.documentElement;
      if (!target) return;
      const [name, , , held] = about;
      let isFine = key("keydown", target, about);
      const isText = name.length === 1 && !(held & 1) && !(held & 8);
      if (isFine && (isText || name === "Enter")) {
        const code = name === "Enter" ? 13 : name.charCodeAt(0);
        isFine = key("keypress", page.focused() || target, [name, about[1], code, held, about[4]]);
      }
      if (!isFine) return;
      const now = page.focused();
      if (now && (name === "Enter" || name === " ") && now.localName !== "input" && now.localName !== "textarea"
        && now.localName !== "select") {
        // Buttons and links can be clicked with the keyboard, too.
        if (now.localName === "button" || now.localName === "summary" || (name === "Enter" && now.localName === "a")) {
          now.click();
          return;
        }
      }
      if (now && name === " " && now.localName === "input" && /^(checkbox|radio|button|submit|reset)$/.test(now.type)) {
        now.click();
        return;
      }
      page.usual("key", id);
    },
    keyup(node, ...about) {
      const target = node || document.body;
      if (target) key("keyup", target, about);
    },
    typed(node, data) { typed(node, data); },
    // Someone chose something in a list.
    chosen(node) {
      fire(node, "InputEvent", "input", { bubbles: true, composed: true });
      fire(node, "Event", "change", { bubbles: true });
    },
    // The enter key in a text field sends the form, with its first button.
    enter(node) {
      $.typingEnds(node);
      const form = page.formOf.call(node);
      if (!form) return;
      const fields = [...page.fieldsOf.call(form)];
      const button = fields.find((one) => (one.localName === "button" || one.localName === "input") && one.type === "submit")
        || form.querySelector("input[type=image]");
      if (button) button.click();
      else if (fields.filter((one) => one.localName === "input" && !/^(hidden|checkbox|radio)$/.test(one.type)).length === 1) $.submit(form, null);
    },
    focus(node, old) { $.focusMoved(old, node); },
    sound(node, kind) { $.sounds(node, kind); },
    marked() { fire(document, "Event", "selectionchange"); },
    scroll() {
      fire(document, "Event", "scroll", { bubbles: true });
      fire(viewport, "Event", "scroll");
    },
    resize() {
      fire(window, "UIEvent", "resize", { view: window });
      fire(viewport, "Event", "resize");
      for (const one of [...lists]) {
        const list = one.deref();
        if (list) $.safely(() => list.look());
        else lists.delete(one);
      }
    },
    // The browser went to another place in the history of this page.
    moved(node, number, before) {
      now = number;
      fire(window, "PopStateEvent", "popstate", { state: states[number] ?? null });
      const after = page.address();
      if (before.split("#")[1] !== after.split("#")[1]) {
        fire(window, "HashChangeEvent", "hashchange", { oldURL: before, newURL: after });
      }
    },
    load(node) { fire(node, "Event", "load"); },
    error(node) { fire(node, "Event", "error"); },
    seen() { fire(document, "Event", "visibilitychange", { bubbles: true }); },
    ready() {
      // The page itself can say what gets the keys first.
      const focused = page.focused();
      if (focused?.hasAttribute("autofocus")) $.focusMoved(null, focused);
      fire(document, "Event", "readystatechange");
      fire(document, "Event", "DOMContentLoaded", { bubbles: true });
    },
    loaded() {
      fire(document, "Event", "readystatechange");
      fire(window, "Event", "load");
      fire(window, "PageTransitionEvent", "pageshow", { persisted: false });
    },
  };
  $.helper("event", (kind, ...about) => does[kind](...about));
})
