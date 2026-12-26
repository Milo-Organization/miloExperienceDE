// The parts of the page: nodes, elements, text and the document around it all.
(function ($) {
  "use strict";
  const { add, page, methods, getters, classes } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, String, Number, Boolean, Symbol, Math, TypeError, Promise } = globalThis;
  const isNode = (value) => $.kind(value) === "Node";
  $.isNode = isNode;
  const illegal = () => { throw new TypeError("Illegal constructor"); };

  class Node extends EventTarget {
    constructor() {
      super();
      illegal();
    }
    get childNodes() { return keep(this, "childNodes", page.childNodes); }
    get nodeValue() { return this.nodeType === 3 || this.nodeType === 8 ? page.data.call(this) : null; }
    set nodeValue(value) { if (this.nodeType === 3 || this.nodeType === 8) page.setData.call(this, value); }
    get textContent() { return page.textContent.call(this); }
    set textContent(value) { page.setText.call(this, value); }
    get ownerDocument() { return this.nodeType === 9 ? null : document; }
    get baseURI() { return page.base(); }
    hasChildNodes() { return this.firstChild !== null; }
    replaceChild(child, old) {
      const next = old.nextSibling === child ? child.nextSibling : old.nextSibling;
      page.removeChild.call(this, old);
      page.insertBefore.call(this, child, next);
      return old;
    }
    normalize() {
      for (let child = this.firstChild; child;) {
        const next = child.nextSibling;
        if (child.nodeType === 3) {
          if (child.data === "") child.remove();
          else if (next && next.nodeType === 3) {
            child.data += next.data;
            next.remove();
            continue;
          }
        } else child.normalize();
        child = next;
      }
    }
    isSameNode(other) { return this === other; }
    isEqualNode(other) {
      return other !== null && other !== undefined && this.nodeType === other.nodeType
        && this.nodeName === other.nodeName && this.nodeValue === other.nodeValue
        && (this.nodeType !== 1 || page.outerHTML.call(this) === page.outerHTML.call(other))
        && page.innerHTML.call(this) === page.innerHTML.call(other);
    }
    lookupNamespaceURI() { return html; }
    lookupPrefix() { return null; }
    isDefaultNamespace(name) { return name === html; }
  }
  const html = "http://www.w3.org/1999/xhtml", drawing = "http://www.w3.org/2000/svg";
  getters(Node.prototype, "nodeType nodeName parentNode parentElement firstChild lastChild previousSibling "
    + "nextSibling isConnected");
  methods(Node.prototype, "contains compareDocumentPosition getRootNode insertBefore appendChild removeChild cloneNode");
  const kinds = {
    ELEMENT_NODE: 1, ATTRIBUTE_NODE: 2, TEXT_NODE: 3, CDATA_SECTION_NODE: 4,
    PROCESSING_INSTRUCTION_NODE: 7, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_TYPE_NODE: 10,
    DOCUMENT_FRAGMENT_NODE: 11, DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2,
    DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16,
    DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32,
  };
  add(Node, kinds);
  add(Node.prototype, kinds);

  // Things that belong to a node and always stay the same ones.
  const kept = Symbol("kept");
  const keep = (node, name, make, ...given) => {
    let all = node[kept];
    if (!all) Object.defineProperty(node, kept, { value: (all = Object.create(null)) });
    return all[name] || (all[name] = make.apply(node, given));
  };
  $.keep = keep;

  // One node for everything that functions like "append" get.
  const together = (given) => {
    if (given.length === 1 && isNode(given[0])) return given[0];
    const all = page.createDocumentFragment();
    for (const one of given) page.appendChild.call(all, isNode(one) ? one : page.createTextNode(String(one)));
    return all;
  };
  const aroundChild = {
    before(...given) {
      const parent = this.parentNode;
      if (!parent) return;
      let before = this.previousSibling;
      while (before && given.includes(before)) before = before.previousSibling;
      const all = together(given);
      parent.insertBefore(all, before ? before.nextSibling : parent.firstChild);
    },
    after(...given) {
      const parent = this.parentNode;
      if (!parent) return;
      let next = this.nextSibling;
      while (next && given.includes(next)) next = next.nextSibling;
      parent.insertBefore(together(given), next);
    },
    replaceWith(...given) {
      const parent = this.parentNode;
      if (!parent) return;
      let next = this.nextSibling;
      while (next && given.includes(next)) next = next.nextSibling;
      const all = together(given);
      if (this.parentNode === parent) page.removeChild.call(parent, this);
      parent.insertBefore(all, next);
    },
    remove: page.remove,
  };
  const withChildren = {
    append(...given) { page.appendChild.call(this, together(given)); },
    prepend(...given) { page.insertBefore.call(this, together(given), this.firstChild); },
    replaceChildren(...given) {
      const all = together(given);
      page.setText.call(this, "");
      page.appendChild.call(this, all);
    },
    get children() { return keep(this, "children", page.children); },
  };
  const holder = (to) => {
    add(to, withChildren);
    getters(to, "firstElementChild lastElementChild childElementCount");
    methods(to, "querySelector querySelectorAll");
  };

  class CharacterData extends Node {
    get data() { return page.data.call(this); }
    set data(value) { page.setData.call(this, value); }
    get length() { return this.data.length; }
    substringData(at, count) { return this.data.substr(at, count); }
    appendData(text) { this.data += text; }
    insertData(at, text) { this.replaceData(at, 0, text); }
    deleteData(at, count) { this.replaceData(at, count, ""); }
    replaceData(at, count, text) {
      const { data } = this;
      if (at > data.length) throw new DOMException("The offset is larger than the node's length.", "IndexSizeError");
      this.data = data.slice(0, at) + text + data.slice(at + count);
    }
  }
  add(CharacterData.prototype, aroundChild);
  getters(CharacterData.prototype, "previousElementSibling nextElementSibling");
  // Makes the class of a node that "new" can make, too.
  const maker = (Parent, make) => {
    const Made = function (text = "") { return make(text); };
    Object.setPrototypeOf(Made, Parent);
    Made.prototype = Object.create(Parent.prototype, { constructor: { value: Made, configurable: true, writable: true } });
    return Made;
  };
  const Text = maker(CharacterData, (text) => page.createTextNode(text));
  const Comment = maker(CharacterData, (text) => page.createComment(text));
  // Pages in HTML have none of these, but some scripts expect their classes.
  class CDATASection extends Text {}
  class ProcessingInstruction extends CharacterData {}
  add(Text.prototype, {
    splitText(at) {
      const rest = page.createTextNode(this.data.slice(at));
      this.data = this.data.slice(0, at);
      if (this.parentNode) this.parentNode.insertBefore(rest, this.nextSibling);
      return rest;
    },
    get wholeText() { return this.data; },
    get assignedSlot() { return null; },
  });
  Object.defineProperty(Text, "name", { value: "Text" });
  Object.defineProperty(Comment, "name", { value: "Comment" });

  // Attributes as objects of their own. Hardly anything needs them.
  class Attr extends Node {
    get nodeType() { return 2; }
    get nodeName() { return this.name; }
    get localName() { return this.name; }
    get nodeValue() { return this.value; }
    get textContent() { return this.value; }
    get specified() { return true; }
    get namespaceURI() { return null; }
    get prefix() { return null; }
    get value() {
      return this.ownerElement ? page.getAttribute.call(this.ownerElement, this.name) ?? "" : this.text;
    }
    set value(value) {
      if (this.ownerElement) page.setAttribute.call(this.ownerElement, this.name, value);
      else this.text = String(value);
    }
  }
  const attribute = (name, ownerElement, text = "") => add(Object.create(Attr.prototype), { name, ownerElement, text });
  class NamedNodeMap {
    getNamedItem(name) { return this[String(name).toLowerCase()] || null; }
    getNamedItemNS(space, name) { return this.getNamedItem(name); }
    item(at) { return this[at] || null; }
    setNamedItem(one) { return this.owner.setAttributeNode(one); }
    removeNamedItem(name) {
      const old = this.getNamedItem(name);
      this.owner.removeAttribute(name);
      return old;
    }
    *[Symbol.iterator]() { for (let at = 0; at < this.length; at++) yield this[at]; }
  }

  const readName = (name) => {
    name = String(name);
    const at = name.indexOf(":");
    return at < 0 ? name : name.slice(at + 1);
  };
  // What an element shows in place of its children. HTML can have that too.
  const declared = Symbol("declared");
  const shadowOf = (node) => {
    if (node[kept] && node[kept].shadow) return node[kept].shadow;
    if (!page.shadow.call(node, false)) return null;
    const shadow = keep(node, "shadow", page.shadow, false);
    return add(shadow, { mode: "open", delegatesFocus: false, slotAssignment: "named", [declared]: true });
  };
  // Finds names without what comes before a colon.
  const byTagIn = function (space, name) {
    const found = page.byTag.call(this, name);
    if (name === "*" || found.length > 0 || space === html) return found;
    return [...page.byTag.call(this, "*")].filter((one) => one.localName === name
      && (space === "*" || one.namespaceURI === space));
  };
  class Element extends Node {
    get tagName() { return this.nodeName; }
    get namespaceURI() {
      if (!page.isDrawing.call(this)) return html;
      const { prefix } = this;
      const name = prefix ? `xmlns:${prefix}` : "xmlns";
      for (let node = this; node && node.nodeType === 1; node = node.parentNode) {
        const space = page.getAttribute.call(node, name);
        if (space !== null) return space || null;
      }
      // Only documents that scripts read have elements in no space.
      let top = this;
      while (top.parentNode) top = top.parentNode;
      return top instanceof XMLDocument ? null : drawing;
    }
    get prefix() { return /^([^:]+):/.exec(this.nodeName)?.[1] ?? null; }
    get id() { return page.getAttribute.call(this, "id") ?? ""; }
    set id(value) { page.setAttribute.call(this, "id", value); }
    get className() { return page.getAttribute.call(this, "class") ?? ""; }
    set className(value) { page.setAttribute.call(this, "class", value); }
    get classList() { return keep(this, "classList", page.words, "class"); }
    set classList(value) { this.className = value; }
    get part() { return keep(this, "part", page.words, "part"); }
    get slot() { return page.getAttribute.call(this, "slot") ?? ""; }
    set slot(value) { page.setAttribute.call(this, "slot", value); }
    get attributes() {
      const names = page.attributeNames.call(this);
      const all = add(Object.create(NamedNodeMap.prototype), { owner: this, length: names.length });
      names.forEach((name, at) => {
        const one = attribute(name, this);
        all[at] = one;
        if (!(name in all)) add(all, { [name]: one });
      });
      return all;
    }
    get innerHTML() { return page.innerHTML.call(this); }
    set innerHTML(value) { page.setInner.call(this, value); }
    get outerHTML() { return page.outerHTML.call(this); }
    set outerHTML(value) {
      const parent = this.parentNode;
      if (!parent) return;
      parent.replaceChild(page.read.call(isNode(parent) && parent.nodeType === 1 ? parent : this, value), this);
    }
    get shadowRoot() {
      const shadow = shadowOf(this);
      return shadow && shadow.mode === "open" ? shadow : null;
    }
    attachShadow(options) {
      const old = shadowOf(this);
      if (old && old[declared]) {
        // It came with the page, and now a script takes it over.
        old[declared] = false;
        old.replaceChildren();
        return old;
      }
      if (old) {
        throw new DOMException("Shadow root cannot be created on a host which already hosts a shadow tree.", "NotSupportedError");
      }
      const shadow = keep(this, "shadow", page.shadow, true);
      add(shadow, {
        mode: options.mode, delegatesFocus: Boolean(options.delegatesFocus),
        slotAssignment: options.slotAssignment || "named",
      });
      return shadow;
    }
    get assignedSlot() {
      const parent = this.parentNode;
      const shadow = parent && parent.shadowRoot;
      if (!shadow) return null;
      const name = this.slot;
      return [...shadow.querySelectorAll("slot")].find((slot) => slot.name === name) || null;
    }
    getAttributeNames() { return page.attributeNames.call(this); }
    getAttributeNS(space, name) { return this.getAttribute(name) ?? this.getAttribute(readName(name)); }
    setAttributeNS(space, name, value) { this.setAttribute(name, value); }
    hasAttributeNS(space, name) { return this.hasAttribute(name); }
    removeAttributeNS(space, name) { this.removeAttribute(name); }
    toggleAttribute(name, wanted = !this.hasAttribute(name)) {
      if (!wanted) this.removeAttribute(name);
      else if (!this.hasAttribute(name)) this.setAttribute(name, "");
      return Boolean(wanted);
    }
    getAttributeNode(name) {
      return page.hasAttribute.call(this, name) ? attribute(String(name).toLowerCase(), this) : null;
    }
    setAttributeNode(one) {
      const old = this.getAttributeNode(one.name);
      this.setAttribute(one.name, one.value);
      return old;
    }
    removeAttributeNode(one) {
      this.removeAttribute(one.name);
      return one;
    }
    insertAdjacentElement(where, one) {
      switch (String(where).toLowerCase()) {
        case "beforebegin":
          if (!this.parentNode) return null;
          this.parentNode.insertBefore(one, this);
          break;
        case "afterbegin": this.insertBefore(one, this.firstChild); break;
        case "beforeend": this.appendChild(one); break;
        case "afterend":
          if (!this.parentNode) return null;
          this.parentNode.insertBefore(one, this.nextSibling);
          break;
        default: throw new DOMException(`The value provided ('${where}') is not one of 'beforebegin', 'afterbegin', 'beforeend', or 'afterend'.`, "SyntaxError");
      }
      return one;
    }
    insertAdjacentText(where, text) { this.insertAdjacentElement(where, page.createTextNode(text)); }
    insertAdjacentHTML(where, text) {
      const isInside = /^(afterbegin|beforeend)$/i.test(where);
      const around = isInside ? this : this.parentNode;
      this.insertAdjacentElement(where, page.read.call(around && around.nodeType === 1 ? around : this, text));
    }
    webkitMatchesSelector(text) { return page.matches.call(this, text); }
    msMatchesSelector(text) { return page.matches.call(this, text); }
    checkVisibility() {
      return page.area.call(this) !== null && getComputedStyle(this).visibility !== "hidden";
    }
    setHTMLUnsafe(text) { this.innerHTML = text; }
    getHTML() { return this.innerHTML; }
    getElementsByTagNameNS(space, name) { return byTagIn.call(this, space, name); }
    getElementsByTagName(name) { return page.byTag.call(this, name); }
    getElementsByClassName(names) { return page.byClass.call(this, names); }
    // Nothing moves here, so everything is at its end right away.
    animate(frames) {
      const last = Array.isArray(frames) ? frames[frames.length - 1] : {};
      return new Animation(this, last);
    }
    getAnimations() { return []; }
    requestFullscreen() { return Promise.reject(new TypeError("Fullscreen request denied")); }
    requestPointerLock() {}
    setPointerCapture() {}
    releasePointerCapture() {}
    hasPointerCapture() { return false; }
  }
  getters(Element.prototype, "localName previousElementSibling nextElementSibling");
  methods(Element.prototype, "getAttribute hasAttribute hasAttributes setAttribute removeAttribute matches closest");
  add(Element.prototype, aroundChild);
  holder(Element.prototype);
  Object.defineProperty(Element.prototype, Symbol.unscopables, { value: { remove: true, append: true, prepend: true } });

  class Animation extends EventTarget {
    constructor(target, last) {
      super();
      add(this, {
        effect: { target, getKeyframes: () => [last] }, playState: "finished", currentTime: 0, startTime: 0,
        playbackRate: 1, pending: false, id: "", finished: Promise.resolve(this), ready: Promise.resolve(this),
      });
      queueMicrotask(() => setTimeout(() => $.fire(this, "Event", "finish"), 0));
    }
    play() {}
    pause() {}
    cancel() {}
    finish() {}
    reverse() {}
    commitStyles() {}
    persist() {}
    updatePlaybackRate() {}
  }
  $.handlers(Animation.prototype, "finish cancel remove");

  const DocumentFragment = maker(Node, () => page.createDocumentFragment());
  Object.defineProperty(DocumentFragment, "name", { value: "DocumentFragment" });
  holder(DocumentFragment.prototype);
  methods(DocumentFragment.prototype, "getElementById");
  class ShadowRoot extends DocumentFragment {
    get host() { return page.host.call(this); }
    get innerHTML() { return page.innerHTML.call(this); }
    set innerHTML(value) { page.setInner.call(this, value); }
    get activeElement() { return $.focusedIn(this); }
    get adoptedStyleSheets() { return $.adopted ? $.adopted(this) : []; }
    set adoptedStyleSheets(value) { $.adopt(this, value); }
    get styleSheets() { return $.sheets ? $.sheets(this) : []; }
    elementFromPoint(x, y) { return document.elementFromPoint(x, y); }
    elementsFromPoint(x, y) { return document.elementsFromPoint(x, y); }
    getSelection() { return globalThis.getSelection(); }
  }

  // Lists of nodes and words. The engine knows what is in them.
  const overList = {
    [Symbol.iterator]: Array.prototype.values,
    item(at) { return this[at] ?? null; },
  };
  const everyOne = {
    forEach(action, self) {
      const { length } = this;
      for (let at = 0; at < length; at++) action.call(self, this[at], at, this);
    },
    keys: Array.prototype.keys,
    values: Array.prototype.values,
    entries: Array.prototype.entries,
  };
  class NodeList {}
  add(NodeList.prototype, { ...overList, ...everyOne });
  class HTMLCollection {
    namedItem(name) { return [...this].find((one) => one.id === name || one.getAttribute("name") === name) || null; }
  }
  add(HTMLCollection.prototype, overList);
  class DOMTokenList {
    get value() { return page.wordsText.call(this); }
    set value(text) { page.setWords.call(this, text); }
    replace(old, word) {
      if (!page.hasWord.call(this, old)) return false;
      page.setWords.call(this, [...this].map((one) => (one === old ? word : one)).join(" "));
      return true;
    }
    toggle(word, wanted) {
      const has = page.hasWord.call(this, word);
      if (wanted === undefined ? !has : wanted) {
        if (!has) page.addWords.call(this, word);
        return true;
      }
      if (has) page.removeWords.call(this, word);
      return false;
    }
    supports() { return true; }
    toString() { return this.value; }
  }
  add(DOMTokenList.prototype, {
    ...overList, ...everyOne, contains: page.hasWord, add: page.addWords, remove: page.removeWords,
  });
  class DOMStringMap {}
  class CSSStyleDeclaration {
    get cssText() { return page.styleText.call(this); }
    set cssText(text) { page.setStyleText.call(this, text); }
    get cssFloat() { return this.getPropertyValue("float"); }
    set cssFloat(value) { this.setProperty("float", value); }
    get parentRule() { return null; }
    item(at) { return this[at] ?? ""; }
  }
  add(CSSStyleDeclaration.prototype, {
    [Symbol.iterator]: Array.prototype.values, getPropertyValue: page.getLine, getPropertyPriority: page.linePriority,
    setProperty: page.setLine, removeProperty: page.removeLine,
  });

  // Going through a part of the page one by one.
  const NodeFilter = {
    FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3, SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 1, SHOW_TEXT: 4,
    SHOW_COMMENT: 128, SHOW_DOCUMENT: 256, SHOW_DOCUMENT_FRAGMENT: 1024,
  };
  class TreeWalker {
    constructor(root, whatToShow, filter) {
      add(this, { root, whatToShow, filter, currentNode: root });
    }
    #ask(node) {
      if (!(this.whatToShow >>> (node.nodeType - 1) & 1)) return 3;
      const { filter } = this;
      if (!filter) return 1;
      const answer = typeof filter === "function" ? filter(node) : filter.acceptNode(node);
      return answer === true ? 1 : Number(answer) || 3;
    }
    #found(node) { return (this.currentNode = node); }
    nextNode() {
      let node = this.currentNode, answer = 1;
      for (;;) {
        while (answer !== 2 && node.firstChild) {
          node = node.firstChild;
          answer = this.#ask(node);
          if (answer === 1) return this.#found(node);
        }
        while (!node.nextSibling) {
          if (node === this.root) return null;
          node = node.parentNode;
          if (!node || node === this.root) return null;
        }
        if (node === this.root) return null;
        node = node.nextSibling;
        answer = this.#ask(node);
        if (answer === 1) return this.#found(node);
      }
    }
    previousNode() {
      let node = this.currentNode;
      while (node !== this.root) {
        let before = node.previousSibling;
        while (before) {
          node = before;
          let answer = this.#ask(node);
          while (answer !== 2 && node.lastChild) {
            node = node.lastChild;
            answer = this.#ask(node);
          }
          if (answer === 1) return this.#found(node);
          before = node.previousSibling;
        }
        if (node === this.root || !node.parentNode) return null;
        node = node.parentNode;
        if (this.#ask(node) === 1) return this.#found(node);
      }
      return null;
    }
    parentNode() {
      for (let node = this.currentNode; node && node !== this.root;) {
        node = node.parentNode;
        if (node && this.#ask(node) === 1) return this.#found(node);
      }
      return null;
    }
    #child(first, next) {
      for (let node = this.currentNode[first]; node; node = node[next]) {
        if (this.#ask(node) === 1) return this.#found(node);
      }
      return null;
    }
    firstChild() { return this.#child("firstChild", "nextSibling"); }
    lastChild() { return this.#child("lastChild", "previousSibling"); }
    #sibling(next) {
      if (this.currentNode === this.root) return null;
      for (let node = this.currentNode[next]; node; node = node[next]) {
        if (this.#ask(node) === 1) return this.#found(node);
      }
      return null;
    }
    nextSibling() { return this.#sibling("nextSibling"); }
    previousSibling() { return this.#sibling("previousSibling"); }
  }
  class NodeIterator {
    #walker;
    #isAtStart = true;
    constructor(root, whatToShow, filter) {
      add(this, { root, whatToShow, filter, referenceNode: root });
      this.#walker = new TreeWalker(root, whatToShow, filter);
    }
    nextNode() {
      if (this.#isAtStart) {
        this.#isAtStart = false;
        if (this.whatToShow >>> (this.root.nodeType - 1) & 1) return this.root;
      }
      return this.#walker.nextNode();
    }
    previousNode() { return this.#walker.previousNode(); }
    detach() {}
  }

  // A piece of the page between two places.
  class AbstractRange {}
  const indexOf = (node) => {
    let at = 0;
    for (let one = node.previousSibling; one; one = one.previousSibling) at++;
    return at;
  };
  const isText = (node) => node.nodeType === 3 || node.nodeType === 8;
  const sizeOf = (node) => (isText(node) ? node.length : node.childNodes.length);
  const compare = (a, atA, b, atB) => {
    if (a === b) return Math.sign(atA - atB);
    const how = a.compareDocumentPosition(b);
    if (how & 16) {
      let child = b;
      while (child.parentNode !== a) child = child.parentNode;
      return indexOf(child) < atA ? 1 : -1;
    }
    if (how & 8) return -compare(b, atB, a, atA);
    return how & 4 ? -1 : 1;
  };
  class Range extends AbstractRange {
    constructor() {
      super();
      add(this, { startContainer: document, startOffset: 0, endContainer: document, endOffset: 0 });
    }
    get collapsed() { return this.startContainer === this.endContainer && this.startOffset === this.endOffset; }
    get commonAncestorContainer() {
      let node = this.startContainer;
      while (!node.contains(this.endContainer)) node = node.parentNode;
      return node;
    }
    setStart(node, at) {
      add(this, { startContainer: node, startOffset: at });
      if (compare(node, at, this.endContainer, this.endOffset) > 0) add(this, { endContainer: node, endOffset: at });
    }
    setEnd(node, at) {
      add(this, { endContainer: node, endOffset: at });
      if (compare(this.startContainer, this.startOffset, node, at) > 0) add(this, { startContainer: node, startOffset: at });
    }
    setStartBefore(node) { this.setStart(node.parentNode, indexOf(node)); }
    setStartAfter(node) { this.setStart(node.parentNode, indexOf(node) + 1); }
    setEndBefore(node) { this.setEnd(node.parentNode, indexOf(node)); }
    setEndAfter(node) { this.setEnd(node.parentNode, indexOf(node) + 1); }
    selectNode(node) {
      this.setStartBefore(node);
      this.setEndAfter(node);
    }
    selectNodeContents(node) {
      this.setStart(node, 0);
      this.setEnd(node, sizeOf(node));
    }
    collapse(isToStart = false) {
      if (isToStart) this.setEnd(this.startContainer, this.startOffset);
      else this.setStart(this.endContainer, this.endOffset);
    }
    cloneRange() {
      const { startContainer, startOffset, endContainer, endOffset } = this;
      return add(new Range(), { startContainer, startOffset, endContainer, endOffset });
    }
    // Takes everything out or copies it.
    #take(isCopy) {
      const result = page.createDocumentFragment();
      const { startContainer: start, startOffset, endContainer: end, endOffset } = this;
      if (start === end && isText(start)) {
        const part = start.cloneNode(false);
        part.data = start.data.slice(startOffset, endOffset);
        result.appendChild(part);
        if (!isCopy) start.replaceData(startOffset, endOffset - startOffset, "");
        return result;
      }
      const top = this.commonAncestorContainer;
      const go = (node, to) => {
        for (const child of [...node.childNodes]) {
          const at = indexOf(child);
          const isBefore = compare(node, at + 1, start, startOffset) <= 0;
          const isAfter = compare(node, at, end, endOffset) >= 0;
          if (isBefore || isAfter) continue;
          const isWhole = compare(node, at, start, startOffset) >= 0 && compare(node, at + 1, end, endOffset) <= 0;
          if (isWhole) {
            to.appendChild(isCopy ? child.cloneNode(true) : child);
          } else if (isText(child)) {
            const from = child === start ? startOffset : 0;
            const until = child === end ? endOffset : child.length;
            const part = child.cloneNode(false);
            part.data = child.data.slice(from, until);
            to.appendChild(part);
            if (!isCopy) child.replaceData(from, until - from, "");
          } else {
            const part = child.cloneNode(false);
            to.appendChild(part);
            go(child, part);
          }
        }
      };
      go(top, result);
      if (!isCopy) this.collapse(true);
      return result;
    }
    cloneContents() { return this.#take(true); }
    extractContents() { return this.#take(false); }
    deleteContents() { this.#take(false); }
    insertNode(node) {
      const { startContainer: start, startOffset } = this;
      if (isText(start)) {
        const rest = startOffset < start.length ? start.splitText(startOffset) : start.nextSibling;
        start.parentNode.insertBefore(node, rest);
      } else start.insertBefore(node, start.childNodes[startOffset] || null);
    }
    surroundContents(node) {
      node.appendChild(this.extractContents());
      this.insertNode(node);
      this.selectNode(node);
    }
    createContextualFragment(text) {
      const { startContainer: start } = this;
      const around = start.nodeType === 1 ? start : start.parentElement || document.body;
      return page.read.call(around, text, true);
    }
    compareBoundaryPoints(how, other) {
      const start = [this.startContainer, this.startOffset], end = [this.endContainer, this.endOffset];
      const [mine, from] = [[start, "start"], [end, "start"], [end, "end"], [start, "end"]][how];
      return compare(...mine, other[from + "Container"], other[from + "Offset"]);
    }
    comparePoint(node, at) {
      if (compare(node, at, this.startContainer, this.startOffset) < 0) return -1;
      return compare(node, at, this.endContainer, this.endOffset) > 0 ? 1 : 0;
    }
    isPointInRange(node, at) { return this.comparePoint(node, at) === 0; }
    intersectsNode(node) {
      const parent = node.parentNode;
      if (!parent) return true;
      const at = indexOf(node);
      return compare(parent, at, this.endContainer, this.endOffset) < 0
        && compare(parent, at + 1, this.startContainer, this.startOffset) > 0;
    }
    detach() {}
    getBoundingClientRect() {
      const node = this.startContainer;
      return (node.nodeType === 1 ? node : node.parentElement || document.documentElement).getBoundingClientRect();
    }
    getClientRects() { return [this.getBoundingClientRect()]; }
    toString() { return this.cloneContents().textContent; }
  }
  add(Range, { START_TO_START: 0, START_TO_END: 1, END_TO_END: 2, END_TO_START: 3 });
  // The first or the last text in a range, and the place in it where the range ends.
  const textEnd = (range, isStart) => {
    const node = isStart ? range.startContainer : range.endContainer;
    const at = isStart ? range.startOffset : range.endOffset;
    if (isText(node)) return [node, at];
    const texts = [];
    const go = (one) => {
      if (one.nodeType === 3) texts.push(one);
      for (const child of one.childNodes) go(child);
    };
    go(range.commonAncestorContainer);
    if (!isStart) texts.reverse();
    const text = texts.find((one) => page.isMarkable.call(one) && range.intersectsNode(one));
    return text ? [text, isStart ? 0 : text.length] : null;
  };
  // What is marked. People change this too, so it asks before every answer.
  class Selection {
    #ranges = [];
    #seen = 0;
    #isBackward = false;
    // Whether a person marked this, and not a script.
    #isTheirs = false;
    get #now() {
      const count = page.markCount();
      if (count === this.#seen) return this.#ranges;
      this.#seen = count;
      this.#ranges = [];
      this.#isTheirs = true;
      const marked = page.marked();
      if (marked) {
        const [from, start, to, end] = marked;
        this.#isBackward = compare(from, start, to, end) > 0;
        const range = new Range();
        if (this.#isBackward) {
          range.setStart(to, end);
          range.setEnd(from, start);
        } else {
          range.setStart(from, start);
          range.setEnd(to, end);
        }
        this.#ranges.push(range);
      }
      return this.#ranges;
    }
    // A script changed it, so the page shows that.
    #put(ranges) {
      this.#seen = page.markCount();
      this.#ranges = ranges;
      this.#isBackward = this.#isTheirs = false;
      const range = ranges[0];
      const start = range && !range.collapsed ? textEnd(range, true) : null;
      const end = start && textEnd(range, false);
      if (start && end) page.mark(...start, ...end);
      else page.mark(null, 0, null, 0);
    }
    get rangeCount() { return this.#now.length; }
    get isCollapsed() { return this.#now.every((range) => range.collapsed); }
    get type() { return this.#now.length === 0 ? "None" : this.isCollapsed ? "Caret" : "Range"; }
    get #ends() {
      const range = this.#now[0];
      if (!range) return [null, 0, null, 0];
      const { startContainer, startOffset, endContainer, endOffset } = range;
      return this.#isBackward ? [endContainer, endOffset, startContainer, startOffset]
        : [startContainer, startOffset, endContainer, endOffset];
    }
    get anchorNode() { return this.#ends[0]; }
    get anchorOffset() { return this.#ends[1]; }
    get focusNode() { return this.#ends[2]; }
    get focusOffset() { return this.#ends[3]; }
    get baseNode() { return this.#ends[0]; }
    get baseOffset() { return this.#ends[1]; }
    get extentNode() { return this.#ends[2]; }
    get extentOffset() { return this.#ends[3]; }
    getRangeAt(at) {
      const range = this.#now[at];
      if (!range) throw new DOMException("There is no such range.", "IndexSizeError");
      return range;
    }
    addRange(range) { if (this.#now.length === 0) this.#put([range]); }
    removeRange(range) { this.#put(this.#now.filter((one) => one !== range)); }
    removeAllRanges() { this.#put([]); }
    empty() { this.#put([]); }
    collapse(node, at = 0) {
      if (!node) return this.#put([]);
      const range = new Range();
      range.setStart(node, at);
      range.collapse(true);
      this.#put([range]);
    }
    setPosition(node, at) { this.collapse(node, at); }
    setBaseAndExtent(from, start, to, end) {
      const isBackward = compare(from, start, to, end) > 0;
      const range = new Range();
      if (isBackward) {
        range.setStart(to, end);
        range.setEnd(from, start);
      } else {
        range.setStart(from, start);
        range.setEnd(to, end);
      }
      this.#put([range]);
      this.#isBackward = isBackward;
    }
    selectAllChildren(node) { this.setBaseAndExtent(node, 0, node, sizeOf(node)); }
    #collapseTo(isStart) {
      const range = this.#now[0]?.cloneRange();
      if (!range) return;
      range.collapse(isStart);
      this.#put([range]);
    }
    collapseToStart() { this.#collapseTo(true); }
    collapseToEnd() { this.#collapseTo(false); }
    extend(node, at = 0) {
      const [from, start] = this.#ends;
      if (from) this.setBaseAndExtent(from, start, node, at);
    }
    modify() {}
    deleteFromDocument() { this.#now[0]?.deleteContents(); }
    containsNode(node) { return this.#now.some((range) => range.intersectsNode(node)); }
    toString() {
      const ranges = this.#now;
      return this.#isTheirs ? page.markedText() : ranges.join("");
    }
  }
  const selection = new Selection();
  add(globalThis, { getSelection() { return selection; } });

  class DocumentType extends Node {
    get nodeType() { return 10; }
    get nodeName() { return "html"; }
    get name() { return "html"; }
    get publicId() { return ""; }
    get systemId() { return ""; }
    get parentNode() { return document; }
  }
  const documentType = Object.create(DocumentType.prototype);
  const DOMImplementation = class {
    hasFeature() { return true; }
    createHTMLDocument(title = "") {
      return $.readPage(`<!doctype html><html><head><title>${String(title).replace(/</g, "&lt;")}</title></head><body></body></html>`);
    }
    createDocument(space, name) { return $.readXml(name ? `<${name} xmlns="${String(space ?? "")}"/>` : ""); }
    createDocumentType() { return documentType; }
  };
  const implementation = new DOMImplementation();

  // What all documents can, the page and those that only exist for scripts.
  const make = {
    createElement(name, options) { return $.create(String(name), options); },
    createElementNS(space, name) {
      return space === drawing || space === "http://www.w3.org/1998/Math/MathML"
        ? page.createElement(readName(name), true) : $.create(readName(name));
    },
    createTextNode: page.createTextNode,
    createComment: page.createComment,
    createDocumentFragment: page.createDocumentFragment,
    createCDATASection: page.createTextNode,
    createProcessingInstruction(name, text) { return page.createComment(`?${name} ${text}`); },
    createAttribute(name) { return attribute(String(name).toLowerCase(), null); },
    createAttributeNS(space, name) { return attribute(String(name), null); },
    createEvent(name) {
      const kind = String(name).toLowerCase();
      const found = Object.keys($.events).find((known) => known.toLowerCase() === kind.replace(/s$/, ""));
      return new $.events[found || (kind.startsWith("html") ? "Event" : "CustomEvent")]("");
    },
    createRange() { return new Range(); },
    createTreeWalker(root, what = 0xFFFFFFFF, filter = null) { return new TreeWalker(root, what, filter); },
    createNodeIterator(root, what = 0xFFFFFFFF, filter = null) { return new NodeIterator(root, what, filter); },
    createExpression() { throw new DOMException("XPath is not supported.", "NotSupportedError"); },
    evaluate() { throw new DOMException("XPath is not supported.", "NotSupportedError"); },
    importNode(node, isDeep) { return node.cloneNode(isDeep); },
    adoptNode(node) {
      if (node.parentNode) node.parentNode.removeChild(node);
      return node;
    },
    getElementsByTagName(name) { return page.byTag.call(this, name); },
    getElementsByTagNameNS: byTagIn,
    getElementsByClassName(names) { return page.byClass.call(this, names); },
    getElementsByName(name) { return page.byName.call(this, name); },
    get implementation() { return implementation; },
    get doctype() { return documentType; },
    get contentType() { return "text/html"; },
    get characterSet() { return "UTF-8"; },
    get charset() { return "UTF-8"; },
    get inputEncoding() { return "UTF-8"; },
    get compatMode() { return "CSS1Compat"; },
  };
  class Document extends Node {
    get adoptedStyleSheets() { return $.adopted ? $.adopted(this) : []; }
    set adoptedStyleSheets(value) { $.adopt(this, value); }
  }
  holder(Document.prototype);
  methods(Document.prototype, "getElementById");
  add(Document.prototype, make);
  class HTMLDocument extends Document {}
  class XMLDocument extends Document {}

  // Pages that nobody sees, for scripts that read HTML.
  const other = Object.create(HTMLDocument.prototype);
  add(other, {
    get nodeType() { return 9; },
    get nodeName() { return "#document"; },
    get documentElement() { return this.firstElementChild; },
    get head() { return this.querySelector("head"); },
    get body() { return this.querySelector("body"); },
    get title() { return this.querySelector("title")?.textContent.trim() ?? ""; },
    set title(text) {
      const title = this.querySelector("title") || this.head.appendChild(this.createElement("title"));
      title.textContent = text;
    },
    get defaultView() { return null; },
    get location() { return null; },
    get URL() { return page.address(); },
    get readyState() { return "complete"; },
    get styleSheets() { return []; },
    open() { this.replaceChildren(); },
    write(text) { page.appendChild.call(this, page.read.call(document.documentElement, text)); },
    close() {},
  });
  const otherXml = Object.create(XMLDocument.prototype);
  Object.defineProperties(otherXml, Object.getOwnPropertyDescriptors(other));
  add(otherXml, { get contentType() { return "application/xml"; }, get doctype() { return null; } });
  // Returns null for what is not XML.
  $.readXml = (text) => {
    const result = text === "" ? page.createDocumentFragment() : page.readXml(text);
    if (typeof result === "string") {
      $.xmlProblem = result;
      return null;
    }
    Object.setPrototypeOf(result, otherXml);
    return result;
  };
  $.readPage = (text) => {
    const result = page.readPage(text);
    Object.setPrototypeOf(result, other);
    return result;
  };
  class DOMParser {
    parseFromString(text, kind) {
      text = String(text);
      if (String(kind) === "text/html") return $.readPage(text);
      const result = $.readXml(text || " ");
      if (result) return result;
      const problem = $.readXml('<parsererror xmlns="http://www.mozilla.org/newlayout/xml/parsererror.xml"/>');
      problem.documentElement.textContent = `XML Parsing Error: ${$.xmlProblem}`;
      return problem;
    }
  }
  class XMLSerializer {
    serializeToString(node) { return page.outerHTML.call(node); }
  }

  classes({
    Node, CharacterData, Text, Comment, CDATASection, ProcessingInstruction, Attr, NamedNodeMap, Element, DocumentFragment, ShadowRoot, Animation,
    NodeList, HTMLCollection, DOMTokenList, DOMStringMap, CSSStyleDeclaration, TreeWalker, NodeIterator,
    AbstractRange, Range, Selection, DocumentType, DOMImplementation, Document, HTMLDocument, XMLDocument,
    DOMParser, XMLSerializer,
  });
  add(globalThis, { NodeFilter });
  const { prototype } = page;
  prototype("#text", Text.prototype);
  prototype("#comment", Comment.prototype);
  prototype("#document", HTMLDocument.prototype);
  prototype("#fragment", DocumentFragment.prototype);
  prototype("#shadow", ShadowRoot.prototype);
  prototype("#nodes", NodeList.prototype);
  prototype("#elements", HTMLCollection.prototype);
  prototype("#words", DOMTokenList.prototype);
  prototype("#style", CSSStyleDeclaration.prototype);
  prototype("#data", DOMStringMap.prototype);
  const document = page.document();
  $.document = document;
  Object.defineProperty(globalThis, "document", { value: document, enumerable: true });
})
