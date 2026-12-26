// Elements that pages define themselves, and objects that watch the page.
(function ($) {
  "use strict";
  const { add, page, isNode } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, String, Boolean, Math, TypeError, Promise, Map, Set, parseFloat } = globalThis;

  // The classes of tags, by name and the other way around.
  const known = new Map(), byClass = new Map(), waiting = new Map();
  // Elements that get their meaning right now. Their constructors return them.
  const upgrading = [];
  $.construct = (target) => {
    const about = byClass.get(target);
    if (!about) throw new TypeError("Illegal constructor");
    const place = upgrading.findLastIndex((one) => one.about === about);
    if (place >= 0 && upgrading[place].node) {
      const { node } = upgrading[place];
      upgrading[place].node = null;
      Object.setPrototypeOf(node, target.prototype);
      return node;
    }
    const node = page.createElement(about.name, false);
    page.upgraded.call(node);
    Object.setPrototypeOf(node, target.prototype);
    return node;
  };
  const upgrade = (node) => {
    const about = known.get(node.localName);
    if (!about || page.upgraded.call(node)) return;
    upgrading.push({ about, node });
    try {
      new about.Class();
    } catch (error) {
      $.report(error);
    } finally {
      upgrading.pop();
    }
    const { changed, attributes } = about;
    if (changed) {
      for (const name of page.attributeNames.call(node)) {
        if (attributes.has(name)) changed.call(node, name, null, page.getAttribute.call(node, name), null);
      }
    }
  };
  $.upgradeNew = (node) => { if (known.has(node.localName)) upgrade(node); };
  const safely = (action, ...given) => {
    try {
      action(...given);
    } catch (error) {
      $.report(error);
    }
  };
  $.helper("react", () => {
    // Every one of them can lead to more, which come first then.
    for (const [kind, node, name, old] of page.reactions()) {
      const about = known.get(node.localName);
      switch (kind) {
        case "upgrade": safely(upgrade, node); break;
        case "connected":
          if (about && about.connected && node.isConnected) safely(() => about.connected.call(node));
          break;
        case "disconnected":
          if (about && about.disconnected) safely(() => about.disconnected.call(node));
          break;
        case "attribute":
          if (about && about.changed) {
            safely(() => about.changed.call(node, name, old, page.getAttribute.call(node, name), null));
          }
          break;
        case "script": page.run.call(node); break;
        default:
      }
    }
  });
  class CustomElementRegistry {
    define(name, Class) {
      name = String(name);
      if (typeof Class !== "function") throw new TypeError("The second argument is not a constructor");
      if (!/^[a-z][^A-Z\s/>]*-[^A-Z\s/>]*$/.test(name)) {
        throw new DOMException(`"${name}" is not a valid custom element name`, "SyntaxError");
      }
      if (known.has(name)) {
        throw new DOMException(`the name "${name}" has already been used with this registry`, "NotSupportedError");
      }
      if (byClass.has(Class)) {
        throw new DOMException("this constructor has already been used with this registry", "NotSupportedError");
      }
      const { prototype } = Class;
      const watched = prototype.attributeChangedCallback ? [...(Class.observedAttributes || [])].map(String) : [];
      const about = {
        name, Class, attributes: new Set(watched), connected: prototype.connectedCallback,
        disconnected: prototype.disconnectedCallback, changed: prototype.attributeChangedCallback,
      };
      known.set(name, about);
      byClass.set(Class, about);
      page.define(name, watched);
      for (const node of $.document.querySelectorAll(name)) come(node, about);
      for (const root of $.roots) for (const node of root.querySelectorAll(name)) if (node.isConnected) come(node, about);
      const wait = waiting.get(name);
      if (wait) {
        waiting.delete(name);
        wait.resolve(Class);
      }
    }
    get(name) { return known.get(name)?.Class; }
    getName(Class) { return byClass.get(Class)?.name ?? null; }
    whenDefined(name) {
      if (known.has(name)) return Promise.resolve(known.get(name).Class);
      if (!waiting.has(name)) waiting.set(name, Promise.withResolvers());
      return waiting.get(name).promise;
    }
    upgrade(root) {
      if (root.localName && known.has(root.localName)) upgrade(root);
      for (const node of root.querySelectorAll("*")) if (known.has(node.localName)) upgrade(node);
    }
  }
  const come = (node, about) => {
    safely(upgrade, node);
    if (about.connected) safely(() => about.connected.call(node));
  };
  // The fragments of components, where more elements can be.
  $.roots = new Set();
  const { attachShadow } = Element.prototype;
  add(Element.prototype, {
    attachShadow(options) {
      const root = attachShadow.call(this, options);
      $.roots.add(root);
      return root;
    },
  });
  for (const host of page.declared()) $.roots.add(host.shadowRoot);
  $.classes({ CustomElementRegistry });
  add(globalThis, { customElements: new CustomElementRegistry() });

  // Changes of the page.
  const observers = new Set();
  class MutationRecord {}
  class MutationObserver {
    #action;
    #targets = new Map();
    #records = [];
    constructor(action) { this.#action = $.check(action); }
    observe(node, options = {}) {
      if (!isNode(node)) throw new TypeError("Failed to execute 'observe' on 'MutationObserver': parameter 1 is not of type 'Node'.");
      const attributes = options.attributes ?? (options.attributeOldValue !== undefined || options.attributeFilter !== undefined);
      const characterData = options.characterData ?? options.characterDataOldValue !== undefined;
      if (!options.childList && !attributes && !characterData) {
        throw new TypeError("The options object must set at least one of 'attributes', 'characterData', or 'childList' to true.");
      }
      take();
      this.#targets.set(node, { ...options, attributes, characterData });
      observers.add(this);
      page.watch(true);
    }
    disconnect() {
      take();
      this.#targets.clear();
      this.#records = [];
      observers.delete(this);
      if (observers.size === 0) page.watch(false);
    }
    takeRecords() {
      take();
      const records = this.#records;
      this.#records = [];
      return records;
    }
    see(change) {
      const [kind, target] = change;
      let isFound = false, wantsOld = false;
      for (const [node, options] of this.#targets) {
        if (!options[kind] || (node !== target && !(options.subtree && node.contains(target)))) continue;
        if (kind === "attributes" && options.attributeFilter && ![...options.attributeFilter].includes(change[2])) continue;
        isFound = true;
        wantsOld ||= kind === "attributes" ? Boolean(options.attributeOldValue) : Boolean(options.characterDataOldValue);
      }
      if (!isFound) return;
      const record = {
        type: kind, target, addedNodes: [], removedNodes: [], previousSibling: null, nextSibling: null,
        attributeName: null, attributeNamespace: null, oldValue: null,
      };
      if (kind === "attributes") {
        record.attributeName = change[2];
        if (wantsOld) record.oldValue = change[3];
      } else if (kind === "characterData") {
        if (wantsOld) record.oldValue = change[2];
      } else {
        [, , record.addedNodes, record.removedNodes, record.previousSibling, record.nextSibling] = change;
      }
      this.#records.push(Object.setPrototypeOf(record, MutationRecord.prototype));
    }
    tell() {
      if (this.#records.length === 0) return;
      const records = this.#records;
      this.#records = [];
      safely(() => this.#action.call(this, records, this));
    }
  }
  const take = () => {
    for (const change of page.records()) for (const observer of observers) observer.see(change);
  };
  $.helper("observed", () => {
    take();
    for (const observer of [...observers]) observer.tell();
  });

  // Things that come into the window or get another size. The browser says when
  // something could have moved.
  const seers = new Set(), measurers = new Set();
  const watchLayout = () => page.hearLayout(seers.size + measurers.size > 0);
  let isAsked = false;
  const lookSoon = () => {
    watchLayout();
    if (isAsked) return;
    isAsked = true;
    setTimeout(() => {
      isAsked = false;
      look();
    }, 0);
  };
  const edgesOf = (text) => {
    const all = String(text || "0px").trim().split(/\s+/);
    const [top, right = top, bottom = top, left = right] = all;
    return [top, right, bottom, left].map((one) => (size) => {
      const number = parseFloat(one) || 0;
      return one.endsWith("%") ? (number * size) / 100 : number;
    });
  };
  class IntersectionObserverEntry {
    constructor(all) { Object.assign(this, all); }
  }
  class IntersectionObserver {
    #action;
    #targets = new Map();
    #edges;
    constructor(action, options = {}) {
      this.#action = $.check(action);
      const { root = null, rootMargin = "0px", threshold = 0 } = options || {};
      const thresholds = (Array.isArray(threshold) ? [...threshold] : [threshold]).sort((a, b) => a - b);
      this.#edges = edgesOf(rootMargin);
      add(this, { root, rootMargin, thresholds: thresholds.length ? thresholds : [0] });
    }
    observe(node) {
      if (this.#targets.has(node)) return;
      this.#targets.set(node, null);
      seers.add(this);
      lookSoon();
    }
    unobserve(node) {
      this.#targets.delete(node);
      if (this.#targets.size === 0) seers.delete(this);
      watchLayout();
    }
    disconnect() {
      this.#targets.clear();
      seers.delete(this);
      watchLayout();
    }
    takeRecords() { return []; }
    look(time) {
      const [width, height] = page.window();
      const { root } = this;
      let bounds = [0, 0, width, height];
      if (root && isNode(root) && root.nodeType === 1) bounds = page.area.call(root) || [0, 0, 0, 0];
      const [top, right, bottom, left] = this.#edges;
      const x = bounds[0] - left(bounds[2]), y = bounds[1] - top(bounds[3]);
      const endX = bounds[0] + bounds[2] + right(bounds[2]), endY = bounds[1] + bounds[3] + bottom(bounds[3]);
      const entries = [];
      for (const [node, before] of this.#targets) {
        const area = page.area.call(node) || [0, 0, 0, 0];
        const isThere = node.isConnected && page.area.call(node) !== null;
        const fromX = Math.max(area[0], x), fromY = Math.max(area[1], y);
        const toX = Math.min(area[0] + area[2], endX), toY = Math.min(area[1] + area[3], endY);
        const isIn = isThere && toX >= fromX && toY >= fromY;
        const size = area[2] * area[3];
        const ratio = !isIn ? 0 : size ? ((toX - fromX) * (toY - fromY)) / size : 1;
        // Which of the steps it is on.
        const step = isIn ? this.thresholds.filter((one) => ratio >= one).length : -1;
        if (step === before) continue;
        this.#targets.set(node, step);
        entries.push(new IntersectionObserverEntry({
          time, target: node, isIntersecting: isIn && ratio >= this.thresholds[0], intersectionRatio: ratio,
          boundingClientRect: new DOMRect(...area),
          intersectionRect: isIn ? new DOMRect(fromX, fromY, toX - fromX, toY - fromY) : new DOMRect(),
          rootBounds: new DOMRect(x, y, endX - x, endY - y),
        }));
      }
      if (entries.length > 0) safely(() => this.#action.call(this, entries, this));
    }
  }
  class ResizeObserverEntry {
    constructor(all) { Object.assign(this, all); }
  }
  class ResizeObserver {
    #action;
    #targets = new Map();
    constructor(action) { this.#action = $.check(action); }
    observe(node) {
      if (this.#targets.has(node)) return;
      this.#targets.set(node, "");
      measurers.add(this);
      lookSoon();
    }
    unobserve(node) {
      this.#targets.delete(node);
      if (this.#targets.size === 0) measurers.delete(this);
      watchLayout();
    }
    disconnect() {
      this.#targets.clear();
      measurers.delete(this);
      watchLayout();
    }
    look() {
      const entries = [];
      for (const [node, before] of this.#targets) {
        const area = page.area.call(node) || [0, 0, 0, 0], edges = page.edges.call(node);
        const [, , width, height] = area;
        const now = `${width} ${height}`;
        if (now === before) continue;
        this.#targets.set(node, now);
        const style = node.isConnected ? getComputedStyle(node) : null;
        const inner = (name) => (style ? parseFloat(style[name]) || 0 : 0);
        const left = inner("paddingLeft"), top = inner("paddingTop");
        const wide = Math.max(width - edges[1] - edges[3] - left - inner("paddingRight"), 0);
        const high = Math.max(height - edges[0] - edges[2] - top - inner("paddingBottom"), 0);
        entries.push(new ResizeObserverEntry({
          target: node, contentRect: new DOMRect(left, top, wide, high),
          contentBoxSize: [{ inlineSize: wide, blockSize: high }],
          borderBoxSize: [{ inlineSize: width, blockSize: height }],
          devicePixelContentBoxSize: [{ inlineSize: wide, blockSize: high }],
        }));
      }
      if (entries.length > 0) safely(() => this.#action.call(this, entries, this));
    }
  }
  const look = () => {
    const time = performance.now();
    for (const one of [...measurers]) one.look(time);
    for (const one of [...seers]) one.look(time);
  };
  $.helper("layout", look);
  // There is nothing to say about how fast pages are.
  class PerformanceObserver {
    constructor(action) { $.check(action); }
    observe() {}
    disconnect() {}
    takeRecords() { return []; }
  }
  add(PerformanceObserver, { supportedEntryTypes: [] });
  $.classes({
    MutationObserver, MutationRecord, IntersectionObserver, IntersectionObserverEntry, ResizeObserver,
    ResizeObserverEntry, PerformanceObserver,
  });
  add(globalThis, { WebKitMutationObserver: MutationObserver });
  $.safely = safely;
})
