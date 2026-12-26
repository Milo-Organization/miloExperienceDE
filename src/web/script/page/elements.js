// What each kind of element can do: links, pictures, forms and so on.
(function ($) {
  "use strict";
  const { add, page, keep, isNode, fire } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, String, Number, Boolean, Symbol, Math, RegExp, Date, Proxy, Promise, Set, parseInt,
    parseFloat } = globalThis;
  const get = page.getAttribute, set = page.setAttribute, has = page.hasAttribute, drop = page.removeAttribute;

  // Properties that show an attribute. "htmlFor:for" has another name for it.
  const names = (list) => list.split(" ").map((name) => {
    const [own, attribute] = name.split(":");
    return [own, attribute || own.toLowerCase()];
  });
  const property = (to, name, get, set) => {
    Object.defineProperty(to, name, { get, set, configurable: true, enumerable: true });
  };
  const texts = (to, list) => {
    for (const [name, attribute] of names(list)) {
      property(to, name, function () { return get.call(this, attribute) ?? ""; },
        function (value) { set.call(this, attribute, value); });
    }
  };
  const flags = (to, list) => {
    for (const [name, attribute] of names(list)) {
      property(to, name, function () { return has.call(this, attribute); },
        function (value) { if (value) set.call(this, attribute, ""); else drop.call(this, attribute); });
    }
  };
  const numbers = (to, list, usual = 0) => {
    for (const [name, attribute] of names(list)) {
      property(to, name, function () {
        const number = parseInt(get.call(this, attribute), 10);
        return Number.isNaN(number) ? usual : number;
      }, function (value) { set.call(this, attribute, Math.trunc(value)); });
    }
  };
  const addresses = (to, list) => {
    for (const [name, attribute] of names(list)) {
      property(to, name, function () {
        const value = get.call(this, attribute);
        return value === null ? "" : $.whole(value);
      }, function (value) { set.call(this, attribute, value); });
    }
  };
  // One of a few words.
  const choices = (to, name, words, missing, bad = missing) => {
    property(to, name, function () {
      const value = get.call(this, name.toLowerCase());
      if (value === null) return missing;
      return words.includes(value.toLowerCase()) ? value.toLowerCase() : bad;
    }, function (value) { set.call(this, name.toLowerCase(), value); });
  };
  Object.assign($, { texts, flags, numbers, addresses, choices });

  // Places and sizes.
  class DOMRectReadOnly {
    constructor(x = 0, y = 0, width = 0, height = 0) {
      Object.assign(this, { x, y, width, height });
    }
    get left() { return Math.min(this.x, this.x + this.width); }
    get top() { return Math.min(this.y, this.y + this.height); }
    get right() { return Math.max(this.x, this.x + this.width); }
    get bottom() { return Math.max(this.y, this.y + this.height); }
    toJSON() {
      const { x, y, width, height, left, top, right, bottom } = this;
      return { x, y, width, height, left, top, right, bottom };
    }
    static fromRect({ x, y, width, height } = {}) { return new this(x, y, width, height); }
  }
  class DOMRect extends DOMRectReadOnly {}
  class DOMPoint {
    constructor(x = 0, y = 0, z = 0, w = 1) { Object.assign(this, { x, y, z, w }); }
    static fromPoint({ x, y, z, w } = {}) { return new this(x, y, z, w); }
  }
  // Only for things that stay flat.
  class DOMMatrix {
    constructor(start) {
      let all = [1, 0, 0, 1, 0, 0];
      if (Array.isArray(start)) all = start.length === 16 ? [0, 1, 4, 5, 12, 13].map((at) => start[at]) : start;
      const found = typeof start === "string" && /^matrix\(([^)]*)\)$/.exec(start.trim());
      if (found) all = found[1].split(",").map(Number);
      const [a, b, c, d, e, f] = all;
      Object.assign(this, { a, b, c, d, e, f, m11: a, m12: b, m21: c, m22: d, m41: e, m42: f, is2D: true });
    }
    get isIdentity() { return [this.a, this.b, this.c, this.d, this.e, this.f].join() === "1,0,0,1,0,0"; }
    multiply(other) {
      const { a, b, c, d, e, f } = this;
      return new DOMMatrix([
        a * other.a + c * other.b, b * other.a + d * other.b, a * other.c + c * other.d, b * other.c + d * other.d,
        a * other.e + c * other.f + e, b * other.e + d * other.f + f,
      ]);
    }
    translate(x = 0, y = 0) { return this.multiply(new DOMMatrix([1, 0, 0, 1, x, y])); }
    scale(x = 1, y = x) { return this.multiply(new DOMMatrix([x, 0, 0, y, 0, 0])); }
    inverse() {
      const { a, b, c, d, e, f } = this, size = a * d - b * c;
      return new DOMMatrix([d / size, -b / size, -c / size, a / size, (c * f - d * e) / size, (b * e - a * f) / size]);
    }
    toString() { return `matrix(${[this.a, this.b, this.c, this.d, this.e, this.f].join(", ")})`; }
  }
  $.classes({ DOMRectReadOnly, DOMRect, DOMPoint, DOMMatrix });
  add(globalThis, { WebKitCSSMatrix: DOMMatrix });

  const nowhere = [0, 0, 0, 0];
  const areaOf = (node) => {
    $.useSheets();
    return page.area.call(node) || nowhere;
  };
  const isWhole = (node) => node === $.document.documentElement;
  const smooth = (options) => Boolean(options && options.behavior === "smooth");
  $.scrollTo = (x, y) => {
    if (typeof x === "object" && x !== null) {
      if (x.top !== undefined) page.scrollTo(Number(x.top) || 0, smooth(x));
    } else if (y !== undefined) page.scrollTo(Number(y) || 0, false);
  };
  $.scrollBy = (x, y) => {
    const now = page.window()[4];
    if (typeof x === "object" && x !== null) page.scrollTo(now + (Number(x.top) || 0), smooth(x));
    else page.scrollTo(now + (Number(y) || 0), false);
  };
  add(Element.prototype, {
    getBoundingClientRect() { return new DOMRect(...areaOf(this)); },
    getClientRects() {
      $.useSheets();
      const area = page.area.call(this);
      return area ? [new DOMRect(...area)] : [];
    },
    get clientWidth() {
      if (isWhole(this)) return page.window()[0];
      const [, , width] = areaOf(this), edges = page.edges.call(this);
      return Math.max(width - edges[1] - edges[3], 0);
    },
    get clientHeight() {
      if (isWhole(this)) return page.window()[1];
      const [, , , height] = areaOf(this), edges = page.edges.call(this);
      return Math.max(height - edges[0] - edges[2], 0);
    },
    get clientTop() { return page.edges.call(this)[0]; },
    get clientLeft() { return page.edges.call(this)[3]; },
    get scrollWidth() { return isWhole(this) ? page.window(true)[2] : this.clientWidth; },
    get scrollHeight() {
      if (isWhole(this) || this.localName === "body") return page.window(true)[3];
      const [, top, , height] = areaOf(this);
      let end = top + height;
      for (let child = this.firstElementChild; child; child = child.nextElementSibling) {
        const area = page.area.call(child);
        if (area) end = Math.max(end, area[1] + area[3]);
      }
      return end - top;
    },
    get scrollTop() { return isWhole(this) ? page.window()[4] : 0; },
    set scrollTop(value) { if (isWhole(this)) page.scrollTo(Number(value) || 0, false); },
    get scrollLeft() { return 0; },
    set scrollLeft(value) {},
    scrollTo(x, y) { if (isWhole(this)) $.scrollTo(x, y); },
    scroll(x, y) { if (isWhole(this)) $.scrollTo(x, y); },
    scrollBy(x, y) { if (isWhole(this)) $.scrollBy(x, y); },
    scrollIntoView(options) {
      $.useSheets();
      const area = page.area.call(this);
      if (!area) return;
      const [, height, , , scroll] = page.window();
      const block = typeof options === "object" && options ? options.block || "start" : options === false ? "end" : "start";
      const [, top, , own] = area;
      let to = scroll + top;
      if (block === "center") to -= (height - own) / 2;
      else if (block === "end") to -= height - own;
      else if (block === "nearest") {
        if (top >= 0 && top + own <= height) return;
        if (top > 0) to -= height - own;
      }
      page.scrollTo(to, smooth(options));
    },
    scrollIntoViewIfNeeded() { this.scrollIntoView({ block: "nearest" }); },
  });

  // The focus. Events about it only go out if it really moves.
  let atFocus = null;
  const valueOf = (node) => (node && /^(input|textarea)$/.test(node.localName) ? page.value.call(node) : null);
  const focusMoved = (old, now) => {
    if (old === now) return;
    if (old) {
      if (atFocus !== null && old.isConnected && valueOf(old) !== atFocus) {
        fire(old, "Event", "change", { bubbles: true });
      }
      fire(old, "FocusEvent", "blur", { relatedTarget: now, composed: true });
      fire(old, "FocusEvent", "focusout", { relatedTarget: now, bubbles: true, composed: true });
    }
    atFocus = valueOf(now);
    if (now) {
      fire(now, "FocusEvent", "focus", { relatedTarget: old, composed: true });
      fire(now, "FocusEvent", "focusin", { relatedTarget: old, bubbles: true, composed: true });
    }
  };
  $.focusMoved = focusMoved;
  // Sends "change" if someone typed something new and is done with it.
  $.typingEnds = (node) => {
    const value = valueOf(node);
    if (page.focused() === node && atFocus !== null && value !== atFocus) {
      atFocus = value;
      fire(node, "Event", "change", { bubbles: true });
    }
  };
  const fieldNames = new Set(["input", "textarea", "select", "button"]);
  const canFocus = (node) => {
    if (node.nodeType !== 1 || !node.isConnected) return false;
    const { localName } = node;
    if (fieldNames.has(localName)) return !node.disabled && node.type !== "hidden";
    return has.call(node, "tabindex") || ((localName === "a" || localName === "area") && has.call(node, "href"))
      || localName === "summary" || localName === "iframe" || node.isContentEditable;
  };
  const focus = (node) => {
    const old = page.focused();
    if (old === node) return;
    page.focus(node);
    focusMoved(old, node);
  };
  $.focusFrom = (node) => {
    let found = null;
    for (const one of node ? page.around.call(node) : []) {
      if (canFocus(one)) {
        found = one;
        break;
      }
    }
    focus(found);
    return found;
  };
  $.focusedIn = (root) => {
    let node = page.focused();
    while (node) {
      const top = node.getRootNode();
      if (top === root) return node;
      node = top.host || null;
    }
    return null;
  };

  // HTML elements. "new" works for those that a page defines itself.
  class HTMLElement extends Element {
    constructor() { return $.construct(new.target); }
    get dataset() { return keep(this, "dataset", page.dataset); }
    get style() { return keep(this, "style", page.style); }
    set style(value) { set.call(this, "style", value); }
    get tabIndex() {
      const value = parseInt(get.call(this, "tabindex"), 10);
      return Number.isNaN(value) ? (canFocus(this) ? 0 : -1) : value;
    }
    set tabIndex(value) { set.call(this, "tabindex", Math.trunc(value)); }
    get hidden() { return has.call(this, "hidden"); }
    set hidden(value) { if (value) set.call(this, "hidden", ""); else drop.call(this, "hidden"); }
    get draggable() { return get.call(this, "draggable") === "true"; }
    set draggable(value) { set.call(this, "draggable", Boolean(value)); }
    get spellcheck() { return get.call(this, "spellcheck") !== "false"; }
    set spellcheck(value) { set.call(this, "spellcheck", Boolean(value)); }
    get translate() { return get.call(this, "translate") !== "no"; }
    set translate(value) { set.call(this, "translate", value ? "yes" : "no"); }
    get contentEditable() { return get.call(this, "contenteditable") ?? "inherit"; }
    set contentEditable(value) { set.call(this, "contenteditable", value); }
    get isContentEditable() {
      const around = page.closest.call(this, "[contenteditable]");
      return Boolean(around) && get.call(around, "contenteditable") !== "false";
    }
    get offsetParent() { return page.offsetParent.call(this); }
    get offsetWidth() { return areaOf(this)[2]; }
    get offsetHeight() { return areaOf(this)[3]; }
    get offsetTop() { return offset(this, 1, 0); }
    get offsetLeft() { return offset(this, 0, 3); }
    get innerText() { return $.innerText(this); }
    set innerText(value) {
      const parts = String(value).split(/\r?\n/);
      if (parts.length === 1) {
        page.setText.call(this, parts[0]);
        return;
      }
      this.replaceChildren(...parts.flatMap((part, at) => (at ? [page.createElement("br"), part] : [part])));
    }
    get outerText() { return this.innerText; }
    set outerText(value) { this.replaceWith(String(value)); }
    get popover() { return has.call(this, "popover") ? get.call(this, "popover") || "auto" : null; }
    set popover(value) { if (value === null) drop.call(this, "popover"); else set.call(this, "popover", value); }
    showPopover() {
      if (has.call(this, "popover-open")) return;
      if (!fire(this, "ToggleEvent", "beforetoggle", { oldState: "closed", newState: "open", cancelable: true })) return;
      set.call(this, "popover-open", "");
      fire(this, "ToggleEvent", "toggle", { oldState: "closed", newState: "open" });
    }
    hidePopover() {
      if (!has.call(this, "popover-open")) return;
      fire(this, "ToggleEvent", "beforetoggle", { oldState: "open", newState: "closed" });
      drop.call(this, "popover-open");
      fire(this, "ToggleEvent", "toggle", { oldState: "open", newState: "closed" });
    }
    togglePopover(wanted = !has.call(this, "popover-open")) {
      if (wanted) this.showPopover();
      else this.hidePopover();
      return has.call(this, "popover-open");
    }
    click() {
      if (this.disabled) return;
      $.dispatch(this, new PointerEvent("click", {
        bubbles: true, cancelable: true, composed: true, view: globalThis, detail: 0, pointerId: -1,
      }));
    }
    focus(options) {
      if (!canFocus(this)) return;
      focus(this);
      if (!options || !options.preventScroll) this.scrollIntoView({ block: "nearest" });
    }
    blur() { if (page.focused() === this) focus(null); }
    attachInternals() { return new ElementInternals(this); }
  }
  texts(HTMLElement.prototype, "title lang dir accessKey nonce inputMode enterKeyHint autocapitalize");
  flags(HTMLElement.prototype, "inert autofocus");
  const offset = (node, at, edge) => {
    const area = page.area.call(node);
    if (!area) return 0;
    const parent = page.offsetParent.call(node);
    if (!parent || parent.localName === "body") return area[at] + (at === 1 ? page.window()[4] : 0);
    return area[at] - areaOf(parent)[at] - page.edges.call(parent)[edge];
  };

  const blocks = new Set(("address article aside blockquote dd details div dl dt fieldset figcaption figure footer form "
    + "h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section summary table tr ul").split(" "));
  const silent = new Set(["script", "style", "template", "noscript", "head", "title", "textarea", "select"]);
  $.innerText = (element) => {
    let text = "";
    const line = (count) => {
      const known = /\n*$/.exec(text)[0].length;
      if (text) text += "\n".repeat(Math.max(count - known, 0));
    };
    const go = (node, keepsLines) => {
      for (let child = node.firstChild; child; child = child.nextSibling) {
        if (child.nodeType === 3) {
          if (keepsLines) text += child.data;
          else {
            const part = child.data.replace(/[ \t\n\r]+/g, " ");
            text += /(^|\s)$/.test(text) ? part.replace(/^ /, "") : part;
          }
          continue;
        }
        if (child.nodeType !== 1) continue;
        const { localName } = child;
        if (localName === "br") {
          text = text.replace(/ $/, "") + "\n";
          continue;
        }
        if (silent.has(localName) || (child.isConnected && getComputedStyle(child).display === "none")) continue;
        const isBlock = blocks.has(localName);
        const count = localName === "p" ? 2 : 1;
        if (isBlock) {
          text = text.replace(/ $/, "");
          line(count);
        }
        go(child, keepsLines || localName === "pre");
        if (localName === "td" || localName === "th") text += "\t";
        if (isBlock) {
          text = text.replace(/[ \t]$/, "");
          line(count);
        }
      }
    };
    go(element, element.localName === "pre");
    return text.replace(/^\n+|[\n ]+$/g, "");
  };

  // The classes of all tags. Most only have a few attributes of their own.
  const all = { HTMLElement };
  const { prototype } = page;
  const tag = (name, tags, more = {}, Parent = HTMLElement) => {
    const full = `HTML${name}Element`;
    const made = class extends Parent {};
    Object.defineProperty(made, "name", { value: full });
    // Copying these the usual way would already ask for what they give.
    for (const part of more.also || []) add(made.prototype, part);
    delete more.also;
    add(made.prototype, more);
    all[full] = made;
    for (const one of tags.split(" ")) if (one) prototype(one, made.prototype);
    return made.prototype;
  };
  prototype("#element", HTMLElement.prototype);
  for (const name of ("abbr address article aside b bdi bdo cite code dd dfn dt em figcaption figure footer header "
    + "hgroup i kbd main mark nav noscript rp rt ruby s samp search section small strong sub summary sup u var wbr "
    + "acronym basefont big center noframes strike tt nobr").split(" ")) {
    prototype(name, HTMLElement.prototype);
  }
  prototype("#unknown", tag("Unknown", ""));
  tag("Html", "html");
  tag("Head", "head");
  tag("Title", "title", {
    get text() { return this.textContent; },
    set text(value) { this.textContent = value; },
  });
  texts(tag("Meta", "meta"), "name content media scheme httpEquiv:http-equiv");
  const base = tag("Base", "base");
  addresses(base, "href");
  texts(base, "target");
  $.handlers(tag("Body", "body"), "beforeunload hashchange message messageerror offline online pagehide pageshow popstate storage unload");
  for (const [name, tags] of [
    ["Div", "div"], ["Span", "span"], ["Paragraph", "p"], ["Heading", "h1 h2 h3 h4 h5 h6"], ["BR", "br"], ["HR", "hr"],
    ["Pre", "pre listing xmp"], ["UList", "ul"], ["DList", "dl"], ["Menu", "menu"], ["Directory", "dir"],
    ["Font", "font"], ["Picture", "picture"], ["DataList", "datalist"], ["Param", "param"], ["Map", "map"],
    ["Marquee", "marquee"], ["FrameSet", "frameset"],
  ]) tag(name, tags);
  add(all.HTMLDataListElement.prototype, { get options() { return page.byTag.call(this, "option"); } });
  texts(all.HTMLMapElement.prototype, "name");
  const quote = tag("Quote", "blockquote q");
  addresses(quote, "cite");
  const olist = tag("OList", "ol");
  numbers(olist, "start", 1);
  flags(olist, "reversed");
  texts(olist, "type");
  numbers(tag("LI", "li"), "value");
  const mod = tag("Mod", "ins del");
  addresses(mod, "cite");
  texts(mod, "dateTime");
  texts(tag("Time", "time"), "dateTime");
  texts(tag("Data", "data"), "value");

  // Links, which can take their addresses apart.
  const linkParts = {
    toString() { return this.href; },
    get text() { return this.textContent; },
    set text(value) { this.textContent = value; },
    get relList() { return keep(this, "relList", page.words, "rel"); },
    set relList(value) { set.call(this, "rel", value); },
    get origin() {
      try {
        return new URL(this.href).origin;
      } catch { return ""; }
    },
  };
  for (const [part, missing] of [["protocol", ":"], ["host", ""], ["hostname", ""], ["port", ""], ["pathname", ""],
    ["search", ""], ["hash", ""], ["username", ""], ["password", ""]]) {
    Object.defineProperty(linkParts, part, {
      get() {
        try {
          return new URL(this.href)[part];
        } catch { return missing; }
      },
      set(value) {
        try {
          const address = new URL(this.href);
          address[part] = value;
          this.href = address.href;
        } catch {}
      },
      enumerable: true,
    });
  }
  for (const [name, tags] of [["Anchor", "a"], ["Area", "area"]]) {
    const to = tag(name, tags, linkParts);
    addresses(to, "href");
    texts(to, "target download ping rel hreflang type referrerPolicy name rev charset coords shape alt");
  }

  // Sheets. The rules only get written down again if a script changes them.
  class StyleSheet {
    get type() { return "text/css"; }
    get parentStyleSheet() { return null; }
    get title() { return null; }
  }
  // Cuts a sheet into its rules.
  const cut = (text) => {
    const rules = [];
    let depth = 0, start = 0;
    for (let at = 0; at < text.length; at++) {
      const c = text[at];
      if (c === "/" && text[at + 1] === "*") {
        const end = text.indexOf("*/", at + 2);
        if (end < 0) break;
        if (depth === 0 && !text.slice(start, at).trim()) start = end + 2;
        at = end + 1;
      } else if (c === '"' || c === "'") {
        for (at++; at < text.length && text[at] !== c; at++) if (text[at] === "\\") at++;
      } else if (c === "{") depth++;
      else if ((c === "}" && --depth <= 0) || (c === ";" && depth === 0)) {
        depth = 0;
        const rule = text.slice(start, at + 1).trim();
        if (rule.length > 1) rules.push(rule);
        start = at + 1;
      }
    }
    return rules;
  };
  class CSSRule {
    constructor(text, sheet) {
      add(this, { text, parentStyleSheet: sheet, parentRule: null });
    }
    get cssText() { return this.text; }
    get type() { return 0; }
  }
  const inside = (text) => text.slice(text.indexOf("{") + 1, text.lastIndexOf("}"));
  class CSSStyleRule extends CSSRule {
    get type() { return 1; }
    get selectorText() { return this.text.slice(0, this.text.indexOf("{")).trim(); }
    set selectorText(value) { this.change(`${value} {${inside(this.text)}}`); }
    change(text) {
      this.text = text;
      this.parentStyleSheet.touch();
    }
    // A hidden element reads the lines and writes them again.
    get style() {
      return keep(this, "style", () => {
        const holder = page.createElement("i");
        page.setAttribute.call(holder, "style", inside(this.text));
        const style = page.style.call(holder);
        const write = () => this.change(`${this.selectorText} { ${style.cssText} }`);
        return new Proxy(style, {
          get(own, name) {
            const value = own[name];
            if (typeof value !== "function") return value;
            return (...given) => {
              const result = value.apply(own, given);
              if (name === "setProperty" || name === "removeProperty") write();
              return result;
            };
          },
          set(own, name, value) {
            own[name] = value;
            write();
            return true;
          },
        });
      });
    }
  }
  class CSSGroupingRule extends CSSRule {
    get cssRules() { return ruleList(cut(inside(this.text)), this.parentStyleSheet); }
    get conditionText() { return this.text.slice(this.text.search(/[\s(]/), this.text.indexOf("{")).trim(); }
    insertRule(rule, at = 0) {
      const rules = cut(inside(this.text));
      rules.splice(at, 0, rule);
      this.text = `${this.text.slice(0, this.text.indexOf("{"))}{${rules.join("\n")}}`;
      this.parentStyleSheet.touch();
      return at;
    }
    deleteRule(at) {
      const rules = cut(inside(this.text));
      rules.splice(at, 1);
      this.text = `${this.text.slice(0, this.text.indexOf("{"))}{${rules.join("\n")}}`;
      this.parentStyleSheet.touch();
    }
  }
  class CSSMediaRule extends CSSGroupingRule {
    get type() { return 4; }
    get media() { return mediaList(this.conditionText); }
  }
  class CSSSupportsRule extends CSSGroupingRule { get type() { return 12; } }
  class CSSKeyframesRule extends CSSGroupingRule {
    get type() { return 7; }
    get name() { return this.text.replace(/^@\S+\s+/, "").split(/[\s{]/)[0]; }
  }
  class CSSFontFaceRule extends CSSRule { get type() { return 5; } }
  class CSSImportRule extends CSSRule { get type() { return 3; } }
  const mediaList = (text) => add([text].filter(Boolean), { mediaText: text });
  const makeRule = (text, sheet) => {
    const name = (/^@([-\w]+)/.exec(text) || [])[1];
    const Kind = !name ? CSSStyleRule : name === "media" ? CSSMediaRule : name === "supports" ? CSSSupportsRule
      : /keyframes$/.test(name) ? CSSKeyframesRule : name === "font-face" ? CSSFontFaceRule
        : name === "import" ? CSSImportRule : name === "layer" || name === "container" ? CSSGroupingRule : CSSRule;
    return new Kind(text, sheet);
  };
  class CSSRuleList extends Array { item(at) { return this[at] ?? null; } }
  const ruleList = (texts, sheet) => {
    const list = new CSSRuleList();
    for (const text of texts) list.push(makeRule(text, sheet));
    return list;
  };
  // Sheets that scripts changed, but that do not count yet.
  const touched = [];
  $.useSheets = () => {
    if (touched.length) for (const sheet of touched.splice(0)) sheet.use();
  };
  class CSSStyleSheet extends StyleSheet {
    #rules = null;
    #isTouched = false;
    #roots = new Set();
    constructor(options, owner = null) {
      super();
      add(this, { ownerNode: owner, ownerRule: null, disabled: false });
      add(this, { media: mediaList(owner ? get.call(owner, "media") || "" : "") });
    }
    get href() { return this.ownerNode && this.ownerNode.href ? this.ownerNode.href : null; }
    #list() {
      if (!this.#rules) {
        const text = this.ownerNode && this.ownerNode.localName === "style" ? this.ownerNode.textContent : "";
        this.#rules = ruleList(cut(text), this);
      }
      return this.#rules;
    }
    get cssRules() { return this.#list(); }
    get rules() { return this.#list(); }
    get text() { return this.#list().map((rule) => rule.text).join("\n"); }
    // Many changes at once only count once.
    touch() {
      if (this.#isTouched) return;
      this.#isTouched = true;
      if (touched.push(this) === 1) page.later($.useSheets);
    }
    use() {
      this.#isTouched = false;
      if (this.ownerNode) page.setRules.call(this.ownerNode, this.#list().map((rule) => rule.text));
      for (const root of [...this.#roots]) $.adopt(root, $.adopted(root));
    }
    forget() { this.#rules = null; }
    usedIn(root, isUsed) {
      if (isUsed) this.#roots.add(root);
      else this.#roots.delete(root);
    }
    insertRule(text, at = 0) {
      const list = this.#list();
      if (at > list.length) throw new DOMException("The index is larger than the number of rules.", "IndexSizeError");
      const rule = makeRule(String(text).trim(), this);
      if (at === list.length) list.push(rule);
      else list.splice(at, 0, rule);
      this.touch();
      return at;
    }
    deleteRule(at) {
      this.#list().splice(at, 1);
      this.touch();
    }
    addRule(selector, style, at = this.#list().length) { return this.insertRule(`${selector} { ${style} }`, at); }
    removeRule(at) { this.deleteRule(at); }
    replaceSync(text) {
      this.#rules = ruleList(cut(String(text)), this);
      this.touch();
    }
    replace(text) {
      this.replaceSync(text);
      return Promise.resolve(this);
    }
  }
  const sheetOf = (node) => (node.isConnected ? keep(node, "sheet", () => new CSSStyleSheet({}, node)) : null);
  const adopted = Symbol("adopted");
  // Scripts can also add one to the list that they get.
  const adoptedList = (root, sheets) => add([...sheets], {
    push(...more) {
      $.adopt(root, [...this, ...more]);
      return $.adopted(root).length;
    },
  });
  $.adopted = (root) => root[adopted] || (root[adopted] = adoptedList(root, []));
  $.adopt = (root, sheets) => {
    for (const old of $.adopted(root)) old.usedIn(root, false);
    root[adopted] = adoptedList(root, sheets);
    for (const sheet of root[adopted]) sheet.usedIn(root, true);
    page.adoptSheets.call(root, root[adopted].filter((sheet) => !sheet.disabled).map((sheet) => sheet.text));
  };
  $.sheets = (root) => {
    const all = [];
    for (const node of root.querySelectorAll("style, link[rel~=stylesheet]")) all.push(sheetOf(node));
    return add(all, { item(at) { return this[at] ?? null; } });
  };
  $.classes({
    StyleSheet, CSSStyleSheet, CSSRule, CSSStyleRule, CSSGroupingRule, CSSMediaRule, CSSSupportsRule,
    CSSKeyframesRule, CSSFontFaceRule, CSSImportRule, CSSRuleList,
  });
  const style = tag("Style", "style", { get sheet() { return sheetOf(this); } });
  texts(style, "media type");
  flags(style, "disabled");
  const link = tag("Link", "link", {
    get sheet() { return /\bstylesheet\b/i.test(this.rel) ? sheetOf(this) : null; },
    get relList() { return keep(this, "relList", page.words, "rel"); },
    set relList(value) { set.call(this, "rel", value); },
    get sizes() { return keep(this, "sizes", page.words, "sizes"); },
    set sizes(value) { set.call(this, "sizes", value); },
  });
  addresses(link, "href");
  texts(link, "rel media type as hreflang integrity referrerPolicy imageSrcset imageSizes fetchPriority charset");
  flags(link, "disabled");

  const script = tag("Script", "script", {
    get text() { return page.textContent.call(this); },
    set text(value) { page.setText.call(this, value); },
    get async() { return !this.isInOrder; },
    set async(value) {
      add(this, { isInOrder: !value });
      if (value) set.call(this, "async", "");
      else {
        drop.call(this, "async");
        page.inOrder.call(this);
      }
    },
    get noModule() { return has.call(this, "nomodule"); },
    set noModule(value) { if (value) set.call(this, "nomodule", ""); else drop.call(this, "nomodule"); },
  });
  addresses(script, "src");
  texts(script, "type charset integrity referrerPolicy fetchPriority event htmlFor:for");
  flags(script, "defer");
  Object.defineProperty(script, "crossOrigin", {
    get() { return get.call(this, "crossorigin"); },
    set(value) { if (value === null) drop.call(this, "crossorigin"); else set.call(this, "crossorigin", value); },
    configurable: true,
  });
  add(all.HTMLScriptElement, {
    supports(kind) { return kind === "classic" || kind === "module" || kind === "importmap"; },
  });

  tag("Template", "template", {
    get content() { return page.content.call(this); },
  });
  texts(tag("Slot", "slot", {
    assignedNodes(options) {
      const root = this.getRootNode(), { host } = root;
      if (!host) return [];
      const { name } = this;
      const nodes = [...host.childNodes].filter((node) => (node.nodeType === 1 ? node.slot === name : node.nodeType === 3 && !name));
      return nodes.length === 0 && options && options.flatten ? [...this.childNodes] : nodes;
    },
    assignedElements(options) { return this.assignedNodes(options).filter((node) => node.nodeType === 1); },
    assign() {},
  }), "name");

  // Pictures.
  const image = tag("Image", "img", {
    get width() { return page.area.call(this)?.[2] ?? (parseInt(get.call(this, "width"), 10) || this.naturalWidth); },
    set width(value) { set.call(this, "width", Math.trunc(value)); },
    get height() { return page.area.call(this)?.[3] ?? (parseInt(get.call(this, "height"), 10) || this.naturalHeight); },
    set height(value) { set.call(this, "height", Math.trunc(value)); },
    get naturalWidth() { return page.picture.call(this)[0]; },
    get naturalHeight() { return page.picture.call(this)[1]; },
    get complete() { return page.picture.call(this)[2] !== 0; },
    get currentSrc() { return this.src; },
    get x() { return areaOf(this)[0]; },
    get y() { return areaOf(this)[1]; },
    decode() {
      return new Promise((resolve, reject) => {
        const state = page.picture.call(this)[2];
        const fail = () => reject(new DOMException("The source image cannot be decoded.", "EncodingError"));
        if (state === 1) resolve();
        else if (state === 2) fail();
        else {
          this.addEventListener("load", () => resolve(), { once: true });
          this.addEventListener("error", fail, { once: true });
        }
      });
    },
  });
  addresses(image, "src longDesc");
  texts(image, "alt srcset sizes useMap decoding loading referrerPolicy fetchPriority name align border");
  flags(image, "isMap");
  numbers(image, "hspace vspace");
  const Image = function (width, height) {
    const made = page.createElement("img");
    if (width !== undefined) made.width = width;
    if (height !== undefined) made.height = height;
    return made;
  };
  Image.prototype = image;
  add(globalThis, { Image });
  texts(tag("Source", "source"), "type srcset sizes media");
  addresses(all.HTMLSourceElement.prototype, "src");

  // Things that this browser cannot show. Pages can find that out.
  const canvas = tag("Canvas", "canvas", {
    getContext() { return null; },
    toDataURL() { return "data:,"; },
    toBlob(action) { setTimeout(() => action(null), 0); },
  });
  numbers(canvas, "width", 300);
  numbers(canvas, "height", 150);
  const frame = tag("IFrame", "iframe", {
    get contentWindow() { return null; },
    get contentDocument() { return null; },
    get sandbox() { return keep(this, "sandbox", page.words, "sandbox"); },
    set sandbox(value) { set.call(this, "sandbox", value); },
    getSVGDocument() { return null; },
  });
  addresses(frame, "src");
  texts(frame, "name width height allow srcdoc referrerPolicy loading frameBorder scrolling align");
  flags(frame, "allowFullscreen");
  const object = tag("Object", "object", { get contentDocument() { return null; } });
  addresses(object, "data");
  texts(object, "type name width height");
  const embed = tag("Embed", "embed");
  addresses(embed, "src");
  texts(embed, "type width height");
  tag("Frame", "frame");

  // Parts that open and close.
  flags(tag("Details", "details"), "open");
  texts(all.HTMLDetailsElement.prototype, "name");
  flags(tag("Dialog", "dialog", {
    get returnValue() { return this.answer ?? ""; },
    set returnValue(value) { add(this, { answer: String(value) }); },
    show() { set.call(this, "open", ""); },
    showModal() {
      if (this.open) return;
      set.call(this, "open", "");
      set.call(this, "modal-open", "");
      const first = this.querySelector("[autofocus]") || [...this.querySelectorAll("*")].find(canFocus);
      if (first) first.focus();
    },
    close(value) {
      if (!this.open) return;
      if (value !== undefined) this.returnValue = value;
      drop.call(this, "open");
      drop.call(this, "modal-open");
      setTimeout(() => fire(this, "Event", "close"), 0);
    },
    requestClose(value) { if (fire(this, "Event", "cancel", { cancelable: true })) this.close(value); },
  }), "open");

  // Tables.
  const rowsOf = (node) => [...node.children].filter((child) => child.localName === "tr");
  const insert = (parent, list, name, at) => {
    if (at > list.length) throw new DOMException("The index is greater than the number of rows.", "IndexSizeError");
    const made = page.createElement(name);
    if (at < 0 || at === list.length) parent.appendChild(made);
    else list[at].parentNode.insertBefore(made, list[at]);
    return made;
  };
  const section = tag("TableSection", "tbody thead tfoot", {
    get rows() { return rowsOf(this); },
    insertRow(at = -1) { return insert(this, this.rows, "tr", at); },
    deleteRow(at) { this.rows.at(at)?.remove(); },
  });
  const part = (table, name) => [...table.children].find((child) => child.localName === name) || null;
  const makePart = (table, name) => part(table, name) || table.appendChild(page.createElement(name));
  tag("Table", "table", {
    get caption() { return part(this, "caption"); },
    get tHead() { return part(this, "thead"); },
    get tFoot() { return part(this, "tfoot"); },
    get tBodies() { return [...this.children].filter((child) => child.localName === "tbody"); },
    get rows() {
      const groups = [this.tHead, ...[...this.children].filter((child) => !/^t(head|foot)$/.test(child.localName)), this.tFoot];
      return groups.flatMap((group) => (group ? (group.localName === "tr" ? [group] : rowsOf(group)) : []));
    },
    createCaption() { return makePart(this, "caption"); },
    createTHead() { return makePart(this, "thead"); },
    createTFoot() { return makePart(this, "tfoot"); },
    createTBody() { return this.appendChild(page.createElement("tbody")); },
    deleteCaption() { this.caption?.remove(); },
    deleteTHead() { this.tHead?.remove(); },
    deleteTFoot() { this.tFoot?.remove(); },
    insertRow(at = -1) {
      const { rows } = this;
      if (rows.length === 0) return makePart(this, "tbody").insertRow();
      return at < 0 || at === rows.length ? rows.at(-1).parentNode.insertRow() : insert(this, rows, "tr", at);
    },
    deleteRow(at) { this.rows.at(at)?.remove(); },
  });
  texts(all.HTMLTableElement.prototype, "align border cellPadding cellSpacing width bgColor summary");
  tag("TableRow", "tr", {
    get cells() { return [...this.children].filter((child) => /^t[dh]$/.test(child.localName)); },
    get rowIndex() {
      const table = this.closest("table");
      return table ? table.rows.indexOf(this) : -1;
    },
    get sectionRowIndex() { return rowsOf(this.parentNode).indexOf(this); },
    insertCell(at = -1) { return insert(this, this.cells, "td", at); },
    deleteCell(at) { this.cells.at(at)?.remove(); },
  });
  const cell = tag("TableCell", "td th", {
    get cellIndex() { return this.parentNode && this.parentNode.cells ? this.parentNode.cells.indexOf(this) : -1; },
  });
  numbers(cell, "colSpan rowSpan", 1);
  texts(cell, "headers scope abbr align width height noWrap");
  tag("TableCaption", "caption");
  numbers(tag("TableCol", "col colgroup"), "span", 1);

  // Forms.
  class ValidityState {
    constructor(problems) { Object.assign(this, problems, { valid: !Object.values(problems).some(Boolean) }); }
  }
  const custom = Symbol("custom");
  const check = (field) => {
    const value = field.value ?? "", { type } = field;
    const isEmpty = type === "checkbox" ? !field.checked
      : type === "radio" ? ![...field.ownerDocument.getElementsByName(field.name)].some((one) => one.checked) && !field.checked
        : value === "";
    const number = Number(value), isNumber = type === "number" || type === "range";
    const limit = (name) => (isNumber && value !== "" && has.call(field, name) ? Number(get.call(field, name)) : NaN);
    let isMismatch = false;
    if (has.call(field, "pattern") && value !== "") {
      try {
        isMismatch = !new RegExp(`^(?:${get.call(field, "pattern")})$`, "u").test(value);
      } catch {}
    }
    const isTyped = has.call(field, "maxlength") || has.call(field, "minlength");
    return new ValidityState({
      valueMissing: field.required === true && isEmpty,
      typeMismatch: value !== "" && ((type === "email" && !/^[^\s@]+@[^\s@]+$/.test(value))
        || (type === "url" && !URL.canParse(value))),
      patternMismatch: isMismatch,
      tooLong: false,
      tooShort: isTyped && value !== "" && value.length < Number(get.call(field, "minlength") || 0),
      rangeUnderflow: number < limit("min"),
      rangeOverflow: number > limit("max"),
      stepMismatch: false,
      badInput: false,
      customError: Boolean(field[custom]),
    });
  };
  const messages = {
    valueMissing: "Please fill out this field.", typeMismatch: "Please enter a valid value.",
    patternMismatch: "Please match the requested format.", tooShort: "Please use more characters.",
    rangeUnderflow: "The value is too small.", rangeOverflow: "The value is too large.",
  };
  const validity = {
    get willValidate() { return !this.disabled && !["hidden", "reset", "button"].includes(this.type); },
    get validity() { return check(this); },
    get validationMessage() {
      if (this[custom]) return this[custom];
      const found = check(this);
      return messages[Object.keys(messages).find((name) => found[name])] || "";
    },
    checkValidity() {
      if (!this.willValidate || check(this).valid) return true;
      fire(this, "Event", "invalid", { cancelable: true });
      return false;
    },
    reportValidity() {
      const isFine = this.checkValidity();
      if (!isFine) this.focus();
      return isFine;
    },
    setCustomValidity(text) { this[custom] = String(text); },
    get form() { return page.formOf.call(this); },
    get labels() {
      const around = this.closest("label");
      const named = this.id ? [...$.document.querySelectorAll("label")].filter((label) => label.htmlFor === this.id) : [];
      return around && !named.includes(around) ? [around, ...named] : named;
    },
  };
  const typing = {
    get selectionStart() { return page.cursor.call(this)?.[0] ?? null; },
    set selectionStart(value) { this.setSelectionRange(value, Math.max(value, this.selectionEnd)); },
    get selectionEnd() { return page.cursor.call(this)?.[1] ?? null; },
    set selectionEnd(value) { this.setSelectionRange(Math.min(value, this.selectionStart), value); },
    get selectionDirection() { return "none"; },
    set selectionDirection(value) {},
    setSelectionRange(start, end) {
      end = Math.max(end ?? 0, 0);
      page.setCursor.call(this, Math.min(start ?? 0, end), end);
      $.markedField = this;
    },
    select() { this.setSelectionRange(0, this.value.length); },
    setRangeText(text, start = this.selectionStart, end = this.selectionEnd) {
      const { value } = this;
      this.value = value.slice(0, start) + text + value.slice(end);
      this.setSelectionRange(start + String(text).length, start + String(text).length);
    },
  };
  const kinds = ["text", "button", "checkbox", "color", "date", "datetime-local", "email", "file", "hidden", "image",
    "month", "number", "password", "radio", "range", "reset", "search", "submit", "tel", "time", "url", "week"];
  const input = tag("Input", "input", {
    also: [validity],
    get value() {
      if (this.type === "file") return "";
      if (this.type === "checkbox" || this.type === "radio") return get.call(this, "value") ?? "on";
      return page.value.call(this) ?? get.call(this, "value") ?? "";
    },
    set value(value) {
      if (this.type === "checkbox" || this.type === "radio") set.call(this, "value", value);
      else if (this.type !== "file") page.setValue.call(this, value);
    },
    get checked() { return page.isOn.call(this); },
    set checked(value) { page.setOn.call(this, value); },
    get indeterminate() { return has.call(this, "indeterminate"); },
    set indeterminate(value) { if (value) set.call(this, "indeterminate", ""); else drop.call(this, "indeterminate"); },
    get valueAsNumber() { return this.value === "" ? NaN : Number(this.value); },
    set valueAsNumber(value) { this.value = Number.isNaN(value) ? "" : String(value); },
    get valueAsDate() {
      const date = new Date(this.value);
      return Number.isNaN(date.getTime()) ? null : date;
    },
    set valueAsDate(value) { this.value = value ? value.toISOString().slice(0, 10) : ""; },
    get files() { return this.type === "file" ? add([], { item() { return null; } }) : null; },
    set files(value) {},
    get list() { return this.getRootNode().getElementById?.(get.call(this, "list") || "") ?? null; },
    get size() { return parseInt(get.call(this, "size"), 10) || 20; },
    set size(value) { set.call(this, "size", value); },
    stepUp(count = 1) { this.value = String((Number(this.value) || 0) + count * (Number(this.step) || 1)); },
    stepDown(count = 1) { this.stepUp(-count); },
    showPicker() {},
  });
  Object.defineProperties(input, Object.getOwnPropertyDescriptors(typing));
  choices(input, "type", kinds, "text");
  texts(input, "name placeholder autocomplete pattern min max step accept alt defaultValue:value formAction formMethod "
    + "formTarget formEnctype dirName align");
  flags(input, "disabled required readOnly multiple defaultChecked:checked formNoValidate");
  numbers(input, "maxLength minLength", -1);
  numbers(input, "width height");
  addresses(input, "src");
  const area = tag("TextArea", "textarea", {
    also: [validity],
    get type() { return "textarea"; },
    get value() { return page.value.call(this) ?? page.textContent.call(this); },
    set value(value) { page.setValue.call(this, value); },
    get defaultValue() { return page.textContent.call(this); },
    set defaultValue(value) { page.setText.call(this, value); },
    get textLength() { return this.value.length; },
  });
  Object.defineProperties(area, Object.getOwnPropertyDescriptors(typing));
  texts(area, "name placeholder autocomplete wrap");
  flags(area, "disabled required readOnly");
  numbers(area, "maxLength minLength", -1);
  numbers(area, "rows", 2);
  numbers(area, "cols", 20);
  const button = tag("Button", "button", validity);
  choices(button, "type", ["submit", "reset", "button"], "submit");
  texts(button, "name value formAction formMethod formTarget formEnctype");
  flags(button, "disabled formNoValidate");
  Object.defineProperty(button, "popoverTargetElement", {
    get() { return this.getRootNode().getElementById?.(get.call(this, "popovertarget") || "") ?? null; },
    configurable: true,
  });

  const optionsOf = (select) => [...page.byTag.call(select, "option")];
  class HTMLOptionsCollection extends HTMLCollection {}
  const select = tag("Select", "select", {
    also: [validity],
    get type() { return this.multiple ? "select-multiple" : "select-one"; },
    get options() {
      const list = page.byTag.call(this, "option"), owner = this;
      if (!list.owner) {
        add(list, {
          owner,
          add(option, before) { owner.add(option, before); },
          remove(at) { owner.remove(at); },
          get selectedIndex() { return owner.selectedIndex; },
          set selectedIndex(at) { owner.selectedIndex = at; },
        });
      }
      return list;
    },
    get length() { return optionsOf(this).length; },
    set length(count) { optionsOf(this).slice(count).forEach((option) => option.remove()); },
    get value() {
      const found = optionsOf(this)[this.selectedIndex];
      return found ? found.value : "";
    },
    set value(value) { this.selectedIndex = optionsOf(this).findIndex((option) => option.value === String(value)); },
    get selectedIndex() {
      if (this.multiple) return optionsOf(this).findIndex((option) => option.selected);
      return page.chosen.call(this);
    },
    set selectedIndex(at) {
      if (this.multiple) optionsOf(this).forEach((option, place) => { option.selected = place === at; });
      page.setChosen.call(this, at);
    },
    get selectedOptions() { return optionsOf(this).filter((option) => option.selected); },
    item(at) { return optionsOf(this)[at] ?? null; },
    namedItem(name) { return optionsOf(this).find((option) => option.id === name || option.name === name) ?? null; },
    add(option, before = null) {
      const next = typeof before === "number" ? optionsOf(this)[before] ?? null : before;
      (next ? next.parentNode : this).insertBefore(option, next);
    },
    remove(at) {
      if (at === undefined) page.remove.call(this);
      else optionsOf(this)[at]?.remove();
    },
    showPicker() { page.usual("click", this); },
    [Symbol.iterator]() { return optionsOf(this).values(); },
  });
  texts(select, "name autocomplete");
  flags(select, "disabled required multiple");
  numbers(select, "size");
  const own = Symbol("own");
  const option = tag("Option", "option", {
    get value() { return get.call(this, "value") ?? this.text; },
    set value(value) { set.call(this, "value", value); },
    get text() { return page.textContent.call(this).trim().replace(/\s+/g, " "); },
    set text(value) { page.setText.call(this, value); },
    get label() { return get.call(this, "label") || this.text; },
    set label(value) { set.call(this, "label", value); },
    get index() {
      const select = this.closest("select");
      return select ? optionsOf(select).indexOf(this) : 0;
    },
    get form() { return this.closest("select")?.form ?? null; },
    get selected() {
      const select = this.closest("select");
      if (!select || select.multiple) return this[own] ?? this.defaultSelected;
      return page.chosen.call(select) === this.index;
    },
    set selected(value) {
      const select = this.closest("select");
      this[own] = Boolean(value);
      if (select && !select.multiple && (value || this.selected)) page.setChosen.call(select, value ? this.index : 0);
    },
  });
  flags(option, "disabled defaultSelected:selected");
  const Option = function (text = "", value, isDefault = false, isOn = false) {
    const made = page.createElement("option");
    if (text !== "") made.text = text;
    if (value !== undefined) made.value = value;
    if (isDefault) made.defaultSelected = true;
    if (isOn) made[own] = true;
    if (isOn) set.call(made, "selected", "");
    return made;
  };
  Option.prototype = option;
  add(globalThis, { Option });
  const group = tag("OptGroup", "optgroup");
  texts(group, "label");
  flags(group, "disabled");
  const label = tag("Label", "label", {
    get control() {
      const name = get.call(this, "for");
      if (name !== null) return this.getRootNode().getElementById?.(name) ?? null;
      return page.querySelector.call(this, "input:not([type=hidden]), select, textarea, button, meter, output, progress");
    },
    get form() { return this.control?.form ?? null; },
  });
  texts(label, "htmlFor:for");
  const fieldset = tag("FieldSet", "fieldset", {
    also: [validity],
    get type() { return "fieldset"; },
    get elements() { return page.among.call(this, "input select textarea button output fieldset"); },
  });
  texts(fieldset, "name");
  flags(fieldset, "disabled");
  tag("Legend", "legend", { get form() { return this.closest("form"); } });
  const output = tag("Output", "output", {
    also: [validity],
    get type() { return "output"; },
    get value() { return this.textContent; },
    set value(value) { this.textContent = value; },
  });
  texts(output, "name defaultValue:value htmlFor:for");
  const amount = (name, usual) => ({
    get() {
      const number = parseFloat(get.call(this, name));
      return Number.isNaN(number) ? usual : number;
    },
    set(value) { set.call(this, name, value); },
    configurable: true,
  });
  const progress = tag("Progress", "progress", {
    get position() { return has.call(this, "value") ? this.value / this.max : -1; },
  });
  Object.defineProperties(progress, { value: amount("value", 0), max: amount("max", 1) });
  Object.defineProperties(tag("Meter", "meter"), {
    value: amount("value", 0), min: amount("min", 0), max: amount("max", 1), low: amount("low", 0),
    high: amount("high", 1), optimum: amount("optimum", 0.5),
  });

  class HTMLFormControlsCollection extends Array {
    item(at) { return this[at] ?? null; }
    namedItem(name) { return this[name] ?? null; }
  }
  const elementsOf = (form) => {
    const list = new HTMLFormControlsCollection();
    for (const field of page.fieldsOf.call(form)) {
      list.push(field);
      for (const name of new Set([field.id, field.name])) {
        if (!name || /^\d+$/.test(name)) continue;
        const known = Object.getOwnPropertyDescriptor(list, name);
        if (!known) add(list, { [name]: field });
        else if (Array.isArray(known.value)) known.value.push(field);
        else add(list, { [name]: Object.defineProperty([known.value, field], "value", {
          get() { return this.find((one) => one.checked)?.value ?? ""; },
        }) });
      }
    }
    return list;
  };
  const form = tag("Form", "form", {
    get elements() { return elementsOf(this); },
    get length() { return page.fieldsOf.call(this).length; },
    get action() { return page.target.call(this); },
    set action(value) { set.call(this, "action", value); },
    submit() { page.submit(this, null); },
    requestSubmit(by = null) { $.submit(this, by); },
    reset() {
      if (!fire(this, "Event", "reset", { bubbles: true, cancelable: true })) return;
      for (const field of page.fieldsOf.call(this)) page.forget.call(field);
    },
    checkValidity() { return [...page.fieldsOf.call(this)].map((field) => !field.checkValidity || field.checkValidity()).every(Boolean); },
    reportValidity() {
      for (const field of page.fieldsOf.call(this)) {
        if (field.reportValidity && !field.reportValidity()) return false;
      }
      return true;
    },
    [Symbol.iterator]() { return elementsOf(this)[Symbol.iterator](); },
  });
  texts(form, "name target acceptCharset:accept-charset autocomplete enctype encoding:enctype rel");
  choices(form, "method", ["get", "post", "dialog"], "get");
  flags(form, "noValidate");
  // What a click on a button of a form does.
  $.submit = (form, by) => {
    if (!form.isConnected) return;
    const isFree = form.noValidate || (by && by.formNoValidate);
    if (!isFree && !form.reportValidity()) return;
    if (!fire(form, "SubmitEvent", "submit", { submitter: by, bubbles: true, cancelable: true })) return;
    if (form.method === "dialog") form.closest("dialog")?.close(by ? by.value : undefined);
    else page.submit(form, by);
  };
  class ElementInternals {
    constructor(element) { add(this, { element, states: new Set() }); }
    get form() { return this.element.closest("form"); }
    get shadowRoot() { return this.element.shadowRoot; }
    get willValidate() { return true; }
    get validity() { return new ValidityState({}); }
    get validationMessage() { return ""; }
    get labels() { return []; }
    setFormValue() {}
    setValidity() {}
    checkValidity() { return true; }
    reportValidity() { return true; }
  }

  // What a click does by itself. The first part happens before anything hears of it.
  const isOff = (node) => fieldNames.has(node.localName) && (node.disabled || page.matches.call(node, "fieldset[disabled] *"));
  const actorOf = (path) => {
    for (const node of path) {
      if (node === globalThis || node.nodeType !== 1) continue;
      const { localName } = node;
      if (fieldNames.has(localName) || localName === "label" || localName === "summary"
        || ((localName === "a" || localName === "area") && has.call(node, "href"))) return node;
    }
    return null;
  };
  $.beforeClick = (event, path) => {
    const actor = actorOf(path);
    if (!actor || isOff(actor)) return null;
    const { localName } = actor;
    const type = localName === "input" ? actor.type : "";
    if (type !== "checkbox" && type !== "radio") {
      return (isPrevented) => { if (!isPrevented) act(actor, localName, type, event); };
    }
    // React puts its own "checked" on elements, which must not notice this.
    const isOn = () => page.isOn.call(actor), turn = (value, one = actor) => page.setOn.call(one, value);
    const was = isOn(), wasMixed = actor.indeterminate;
    const before = type === "radio" && actor.name
      ? [...actor.getRootNode().querySelectorAll("input")].find((one) => one.type === "radio"
        && one.name === actor.name && one.form === actor.form && one.checked) : null;
    if (wasMixed) actor.indeterminate = false;
    turn(type === "radio" || !was);
    return (isPrevented) => {
      if (isPrevented) {
        turn(was);
        if (wasMixed) actor.indeterminate = true;
        if (before && before !== actor) turn(true, before);
      } else if (isOn() !== was && actor.isConnected) {
        fire(actor, "InputEvent", "input", { bubbles: true, composed: true });
        fire(actor, "Event", "change", { bubbles: true });
      }
    };
  };
  let isInLabel = false;
  const act = (node, localName, type, event) => {
    switch (localName) {
      case "a": case "area":
        page.usual("click", node);
        break;
      case "select":
        if (event.isTrusted) page.usual("click", node);
        break;
      case "summary": {
        const details = node.parentNode;
        if (details && details.localName === "details") {
          details.open = !details.open;
          const states = details.open ? { oldState: "closed", newState: "open" } : { oldState: "open", newState: "closed" };
          setTimeout(() => fire(details, "ToggleEvent", "toggle", states), 0);
        }
        break;
      }
      case "label": {
        const { control } = node;
        if (!control || isInLabel || control.contains(event.target) || isOff(control)) break;
        isInLabel = true;
        try {
          if (event.isTrusted) focus(control);
          control.click();
        } finally {
          isInLabel = false;
        }
        break;
      }
      default: {
        const kind = localName === "button" ? node.type : type;
        const { form } = node;
        if (kind === "submit" || kind === "image") {
          if (form) $.submit(form, node);
        } else if (kind === "reset") {
          if (form) form.reset();
        }
        const target = localName === "button" && node.popoverTargetElement;
        if (target) {
          const how = get.call(node, "popovertargetaction");
          target.togglePopover(how === "show" ? true : how === "hide" ? false : undefined);
        }
      }
    }
  };

  $.classes({ ...all, ValidityState, HTMLOptionsCollection, HTMLFormControlsCollection, ElementInternals });
  // Other files have more elements.
  $.tag = (...about) => {
    const made = tag(...about);
    $.classes({ [made.constructor.name]: made.constructor });
    return made;
  };

  // Drawings. Their values are objects, because they can move elsewhere.
  class SVGAnimatedString {
    #node;
    #name;
    constructor(node, name) {
      this.#node = node;
      this.#name = name;
    }
    get baseVal() {
      const value = get.call(this.#node, this.#name);
      return value ?? (this.#name === "href" ? get.call(this.#node, "xlink:href") : null) ?? "";
    }
    set baseVal(value) { set.call(this.#node, this.#name, value); }
    get animVal() { return this.baseVal; }
    toString() { return this.baseVal; }
  }
  class SVGElement extends Element {
    get dataset() { return keep(this, "dataset", page.dataset); }
    get style() { return keep(this, "style", page.style); }
    set style(value) { set.call(this, "style", value); }
    get className() { return new SVGAnimatedString(this, "class"); }
    set className(value) { set.call(this, "class", value); }
    get ownerSVGElement() { return this.parentNode ? this.parentNode.closest?.("svg") ?? null : null; }
    get viewportElement() { return this.ownerSVGElement; }
    get tabIndex() { return parseInt(get.call(this, "tabindex"), 10) || -1; }
    set tabIndex(value) { set.call(this, "tabindex", value); }
    get href() { return new SVGAnimatedString(this, "href"); }
    focus() { if (canFocus(this)) focus(this); }
    blur() { if (page.focused() === this) focus(null); }
    getBBox() {
      const [, , width, height] = areaOf(this);
      return new DOMRect(0, 0, width, height);
    }
    getCTM() { return new DOMMatrix(); }
    getScreenCTM() {
      const [x, y] = areaOf(this);
      return new DOMMatrix([1, 0, 0, 1, x, y]);
    }
    getTotalLength() { return 0; }
    getPointAtLength() { return new DOMPoint(); }
    getComputedTextLength() { return areaOf(this)[2]; }
    createSVGPoint() { return add(new DOMPoint(), { matrixTransform() { return this; } }); }
    createSVGMatrix() { return new DOMMatrix(); }
  }
  class SVGGraphicsElement extends SVGElement {}
  class SVGSVGElement extends SVGGraphicsElement {}
  class SVGPathElement extends SVGGraphicsElement {}
  $.classes({ SVGAnimatedString, SVGElement, SVGGraphicsElement, SVGSVGElement, SVGPathElement });
  prototype("#drawing", SVGElement.prototype);
  const everywhere = "abort animationcancel animationend animationiteration animationstart auxclick beforeinput "
    + "beforetoggle blur cancel canplay canplaythrough change click close contextmenu copy cuechange cut dblclick drag "
    + "dragend dragenter dragleave dragover dragstart drop durationchange emptied ended error focus formdata "
    + "gotpointercapture input invalid keydown keypress keyup load loadeddata loadedmetadata loadstart "
    + "lostpointercapture mousedown mouseenter mouseleave mousemove mouseout mouseover mouseup paste pause play "
    + "playing pointercancel pointerdown pointerenter pointerleave pointermove pointerout pointerover pointerup "
    + "progress ratechange reset resize scroll scrollend seeked seeking select selectionchange selectstart slotchange "
    + "stalled submit suspend timeupdate toggle transitioncancel transitionend transitionrun transitionstart "
    + "volumechange waiting wheel";
  for (const to of [HTMLElement.prototype, SVGElement.prototype, Document.prototype, globalThis]) $.handlers(to, everywhere);

  // Reads a value and gives an element the meaning of its tag, if scripts gave it one.
  $.create = (name, options) => {
    const made = page.createElement(name, false);
    if (options && options.is) set.call(made, "is", options.is);
    if (name.includes("-")) $.upgradeNew(made);
    return made;
  };
  $.canFocus = canFocus;
  $.isOff = isOff;
})
