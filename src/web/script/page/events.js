// Events: things that happen, and functions that wait for them.
(function ($) {
  "use strict";
  const { add, page } = $;
  // Pages may put their own things in place of these.
  const { Object, String, Number, Boolean, Symbol, Error, TypeError, Set } = globalThis;
  const state = Symbol("state"), listeners = Symbol("listeners");
  const heard = new Set();

  // Gives the objects of a class native functions, as methods or as properties.
  $.methods = (to, names) => {
    const all = {};
    for (const name of names.split(" ")) all[name] = page[name];
    add(to, all);
  };
  $.getters = (to, names) => {
    for (const name of names.split(" ")) {
      Object.defineProperty(to, name, { get: page[name], configurable: true });
    }
  };
  // Puts classes into the window, with the names that scripts see in texts.
  $.classes = (all) => {
    for (const name of Object.keys(all)) {
      Object.defineProperty(all[name].prototype, Symbol.toStringTag, { value: name, configurable: true });
    }
    add(globalThis, all);
  };

  class Event {
    constructor(kind, options) {
      this[state] = {
        kind: String(kind), options: options || {}, target: null, current: null, phase: 0, path: [],
        time: $.now ? $.now() : 0,
        isStopped: false, isOver: false, isPrevented: false, isPassive: false, isTrusted: false,
      };
    }
    get type() { return this[state].kind; }
    get target() { return this[state].target; }
    get srcElement() { return this[state].target; }
    get currentTarget() { return this[state].current; }
    get eventPhase() { return this[state].phase; }
    get bubbles() { return Boolean(this[state].options.bubbles); }
    get cancelable() { return Boolean(this[state].options.cancelable); }
    get composed() { return Boolean(this[state].options.composed); }
    get defaultPrevented() { return this[state].isPrevented; }
    get isTrusted() { return this[state].isTrusted; }
    get timeStamp() { return this[state].time; }
    get returnValue() { return !this[state].isPrevented; }
    set returnValue(value) { if (value === false) this.preventDefault(); }
    get cancelBubble() { return this[state].isStopped; }
    set cancelBubble(value) { if (value) this[state].isStopped = true; }
    preventDefault() {
      const about = this[state];
      if (about.options.cancelable && !about.isPassive) about.isPrevented = true;
    }
    stopPropagation() { this[state].isStopped = true; }
    stopImmediatePropagation() {
      this[state].isStopped = true;
      this[state].isOver = true;
    }
    composedPath() { return this[state].path.slice(); }
    initEvent(kind, bubbles = false, cancelable = false) {
      this[state].kind = String(kind);
      this[state].options = { ...this[state].options, bubbles, cancelable };
    }
  }
  const phases = { NONE: 0, CAPTURING_PHASE: 1, AT_TARGET: 2, BUBBLING_PHASE: 3 };
  add(Event, phases);
  add(Event.prototype, phases);

  // Makes a class of events that only have more to say.
  const all = { Event };
  const make = (name, Parent, fields) => {
    const made = class extends Parent {};
    Object.defineProperty(made, "name", { value: name });
    for (const field of Object.keys(fields)) {
      const usual = fields[field];
      Object.defineProperty(made.prototype, field, {
        get() {
          const value = this[state].options[field];
          return value === undefined ? usual : value;
        },
        configurable: true,
      });
    }
    all[name] = made;
    return made;
  };
  const CustomEvent = make("CustomEvent", Event, { detail: null });
  add(CustomEvent.prototype, {
    initCustomEvent(kind, bubbles, cancelable, detail = null) {
      this.initEvent(kind, bubbles, cancelable);
      this[state].options.detail = detail;
    },
  });
  const UIEvent = make("UIEvent", Event, { view: null, detail: 0, which: 0 });
  const held = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  const withHeld = {
    getModifierState(name) {
      return { Control: this.ctrlKey, Shift: this.shiftKey, Alt: this.altKey, Meta: this.metaKey }[name] || false;
    },
  };
  const MouseEvent = make("MouseEvent", UIEvent, {
    screenX: 0, screenY: 0, clientX: 0, clientY: 0, movementX: 0, movementY: 0, button: 0, buttons: 0,
    relatedTarget: null, ...held,
  });
  const box = (event) => {
    const { target } = event;
    return target && target.getBoundingClientRect
      ? target.getBoundingClientRect() : { x: 0, y: 0 };
  };
  add(MouseEvent.prototype, {
    ...withHeld,
    get x() { return this.clientX; },
    get y() { return this.clientY; },
    get pageX() { return this.clientX; },
    get pageY() { return this.clientY + page.window()[4]; },
    get offsetX() { return this.clientX - box(this).x; },
    get offsetY() { return this.clientY - box(this).y; },
    get layerX() { return this.pageX; },
    get layerY() { return this.pageY; },
    get which() { return this.button + 1; },
    initMouseEvent(kind, bubbles, cancelable, view, detail, screenX, screenY, clientX, clientY, ctrlKey,
      altKey, shiftKey, metaKey, button, relatedTarget) {
      this.initEvent(kind, bubbles, cancelable);
      Object.assign(this[state].options, {
        view, detail, screenX, screenY, clientX, clientY, ctrlKey, altKey, shiftKey, metaKey, button,
        relatedTarget,
      });
    },
  });
  const PointerEvent = make("PointerEvent", MouseEvent, {
    pointerId: 0, width: 1, height: 1, pressure: 0, tangentialPressure: 0, tiltX: 0, tiltY: 0, twist: 0,
    pointerType: "", isPrimary: false,
  });
  add(PointerEvent.prototype, {
    getCoalescedEvents() { return []; },
    getPredictedEvents() { return []; },
  });
  make("DragEvent", MouseEvent, { dataTransfer: null });
  const lines = { DOM_DELTA_PIXEL: 0, DOM_DELTA_LINE: 1, DOM_DELTA_PAGE: 2 };
  const WheelEvent = make("WheelEvent", MouseEvent, { deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0 });
  add(WheelEvent, lines);
  add(WheelEvent.prototype, { ...lines, get wheelDelta() { return -this.deltaY; } });
  const KeyboardEvent = make("KeyboardEvent", UIEvent, {
    key: "", code: "", location: 0, repeat: false, isComposing: false, keyCode: 0, charCode: 0, ...held,
  });
  add(KeyboardEvent.prototype, { ...withHeld, get which() { return this.keyCode; } });
  make("InputEvent", UIEvent, { data: null, isComposing: false, inputType: "", dataTransfer: null });
  make("CompositionEvent", UIEvent, { data: "" });
  make("FocusEvent", UIEvent, { relatedTarget: null });
  make("SubmitEvent", Event, { submitter: null });
  make("FormDataEvent", Event, { formData: null });
  make("MessageEvent", Event, { data: null, origin: "", lastEventId: "", source: null, ports: [] });
  make("ErrorEvent", Event, { message: "", filename: "", lineno: 0, colno: 0, error: null });
  make("PromiseRejectionEvent", Event, { promise: null, reason: undefined });
  make("PopStateEvent", Event, { state: null, hasUAVisualTransition: false });
  make("HashChangeEvent", Event, { oldURL: "", newURL: "" });
  make("PageTransitionEvent", Event, { persisted: false });
  make("StorageEvent", Event, { key: null, oldValue: null, newValue: null, url: "", storageArea: null });
  make("ProgressEvent", Event, { lengthComputable: false, loaded: 0, total: 0 });
  make("AnimationEvent", Event, { animationName: "", elapsedTime: 0, pseudoElement: "" });
  make("TransitionEvent", Event, { propertyName: "", elapsedTime: 0, pseudoElement: "" });
  make("ToggleEvent", Event, { oldState: "", newState: "" });
  make("CloseEvent", Event, { wasClean: false, code: 0, reason: "" });
  make("ClipboardEvent", Event, { clipboardData: null });
  make("TrackEvent", Event, { track: null });
  make("MediaQueryListEvent", Event, { media: "", matches: false });
  make("BeforeUnloadEvent", Event, {});
  $.events = all;

  const isNode = (value) => $.kind(value) === "Node";
  // The functions of an object for one kind of event.
  const listFor = (target, kind, isNew) => {
    let own = target[listeners];
    if (!own) {
      if (!isNew) return undefined;
      own = Object.create(null);
      Object.defineProperty(target, listeners, { value: own });
    }
    if (!own[kind] && isNew) {
      own[kind] = [];
      if (!heard.has(kind)) {
        heard.add(kind);
        page.hear(kind);
      }
    }
    return own[kind];
  };

  // An attribute like "onclick" that has a script in it.
  const compiled = Symbol("compiled");
  const fromAttribute = (target, kind) => {
    let holder = target;
    if (target === globalThis) holder = page.whole.call(page.document(), "body");
    if (!holder || !isNode(holder) || page.nodeType.call(holder) !== 1) return null;
    const text = page.getAttribute.call(holder, "on" + kind);
    if (text === null) return null;
    const known = target[compiled] || (target[compiled] = Object.create(null));
    if (!known[kind] || known[kind].text !== text) {
      let action = null;
      try {
        action = new Function("event", text);
      } catch (error) {
        $.report(error);
      }
      known[kind] = { text, action };
    }
    return known[kind].action;
  };
  // Things that are for the window if they are on the body.
  const ofWindow = new Set(["load", "unload", "beforeunload", "resize", "scroll", "hashchange", "popstate",
    "error", "focus", "blur", "message", "online", "offline", "storage", "pageshow", "pagehide"]);
  $.handler = (target, kind) => {
    const list = listFor(target, kind);
    const entry = list && list.find((entry) => entry.isHandler);
    if (entry) return entry.action;
    return fromAttribute(target, kind);
  };
  $.setHandler = (target, kind, action) => {
    if (target !== globalThis && ofWindow.has(kind) && isNode(target)
      && page.localName.call(target) === "body") target = globalThis;
    action = typeof action === "function" || (action && typeof action === "object") ? action : null;
    const list = listFor(target, kind, true);
    const entry = list.find((entry) => entry.isHandler);
    if (entry) entry.action = action;
    else list.push({ action, isHandler: true, capture: false });
  };
  // Gives a class properties like "onclick".
  $.handlers = (to, kinds) => {
    for (const kind of kinds.split(" ")) {
      Object.defineProperty(to, "on" + kind, {
        get() { return $.handler(this || globalThis, kind); },
        set(action) { $.setHandler(this || globalThis, kind, action); },
        configurable: true,
        enumerable: true,
      });
    }
  };

  let now;
  const callAll = (current, event, isCapture) => {
    const about = event[state];
    const { kind } = about;
    let list = listFor(current, kind);
    if (!isCapture && !(list && list.some((entry) => entry.isHandler))) {
      const action = (current === globalThis ? ofWindow.has(kind) : !ofWindow.has(kind) || !isNode(current)
        || page.localName.call(current) !== "body") && fromAttribute(current, kind);
      if (action) list = [{ action, isHandler: true, capture: false }, ...(list || [])];
    }
    if (!list || list.length === 0) return;
    about.current = current;
    for (const entry of list.slice()) {
      if (entry.capture !== isCapture || entry.isGone || !entry.action) continue;
      if (entry.once) removeListener(current, kind, entry.action, entry.capture);
      about.isPassive = entry.passive;
      const before = now;
      now = event;
      try {
        const { action } = entry;
        if (typeof action !== "function") {
          action.handleEvent(event);
        } else if (entry.isHandler) {
          let result;
          if (kind === "error" && current === globalThis && event instanceof all.ErrorEvent) {
            result = action.call(current, event.message, event.filename, event.lineno, event.colno, event.error);
            if (result === true) event.preventDefault();
          } else {
            result = action.call(current, event);
            if (result === false) event.preventDefault();
            else if (kind === "beforeunload" && result !== undefined) event.preventDefault();
          }
        } else {
          action.call(current, event);
        }
      } catch (error) {
        $.report(error);
      }
      now = before;
      about.isPassive = false;
      if (about.isOver) break;
    }
  };
  Object.defineProperty(globalThis, "event", { get: () => now, set() {}, configurable: true });

  // Tells everything about an event that has to know. Returns whether what usually
  // happens should happen.
  const dispatch = (target, event) => {
    const about = event[state];
    const { kind } = about;
    const isPart = isNode(target);
    let path = isPart ? page.around.call(target) : [target];
    if (isPart) {
      if (!event.composed) {
        const root = page.getRootNode.call(target);
        const end = path.indexOf(root);
        if (page.host.call(root)) path.length = end + 1;
      }
      if (kind !== "load" && path[path.length - 1] === page.document()) path.push(globalThis);
    }
    about.path = path;
    // Outside of a component nobody sees what is in it.
    const targets = [];
    let shown = target;
    for (const one of path) {
      targets.push(shown);
      if (isPart && one !== globalThis) {
        const host = page.host.call(one);
        if (host && page.getRootNode.call(shown) === one) shown = host;
      }
    }
    const undo = $.beforeClick && kind === "click" && isPart ? $.beforeClick(event, path) : null;
    const go = (at, isCapture) => {
      about.target = targets[at];
      about.phase = targets[at] === path[at] ? 2 : isCapture ? 1 : 3;
      callAll(path[at], event, isCapture);
    };
    for (let at = path.length - 1; at >= 0 && !about.isStopped; at--) go(at, true);
    for (let at = 0; at < path.length && !about.isStopped; at++) {
      if (at === 0 || targets[at] === path[at] || about.options.bubbles) go(at, false);
    }
    about.target = shown;
    about.current = null;
    about.phase = 0;
    about.isStopped = about.isOver = false;
    if (undo) undo(about.isPrevented);
    return !about.isPrevented;
  };
  $.dispatch = dispatch;
  // Makes an event that no script made, and tells everything about it.
  $.fire = (target, name, kind, options) => {
    const event = new all[name](kind, options);
    event[state].isTrusted = true;
    return dispatch(target, event);
  };
  $.trust = (event) => {
    event[state].isTrusted = true;
    return event;
  };

  const removeListener = (target, kind, action, capture) => {
    const list = listFor(target, kind);
    if (!list) return;
    const at = list.findIndex((entry) => entry.action === action && entry.capture === capture && !entry.isHandler);
    if (at >= 0) {
      list[at].isGone = true;
      list.splice(at, 1);
    }
  };
  const isCapture = (options) => (typeof options === "object" && options !== null
    ? Boolean(options.capture) : Boolean(options));
  // Browsers do not wait for these on the whole page.
  const quick = new Set(["touchstart", "touchmove", "wheel", "mousewheel"]);
  class EventTarget {
    addEventListener(kind, action, options) {
      const target = this ?? globalThis;
      kind = String(kind);
      if (action === null || action === undefined) return;
      const capture = isCapture(options);
      const { once = false, passive, signal } = typeof options === "object" && options ? options : {};
      if (signal && signal.aborted) return;
      const list = listFor(target, kind, true);
      if (list.some((entry) => entry.action === action && entry.capture === capture && !entry.isHandler)) return;
      const isQuick = passive === undefined && quick.has(kind)
        && (target === globalThis || target === page.document());
      list.push({ action, capture, once: Boolean(once), passive: isQuick || Boolean(passive), isHandler: false });
      if (signal) signal.addEventListener("abort", () => removeListener(target, kind, action, capture));
    }
    removeEventListener(kind, action, options) {
      removeListener(this ?? globalThis, String(kind), action, isCapture(options));
    }
    dispatchEvent(event) {
      if (!event || !event[state]) {
        throw new TypeError("Failed to execute 'dispatchEvent' on 'EventTarget': parameter 1 is not of type 'Event'.");
      }
      return dispatch(this ?? globalThis, event);
    }
  }
  $.classes({ ...all, EventTarget });

  // Stops things that take a while.
  const hidden = Symbol("hidden");
  class AbortSignal extends EventTarget {
    constructor(key) {
      super();
      if (key !== hidden) throw new TypeError("Illegal constructor");
      this[state] = { aborted: false, reason: undefined };
    }
    get aborted() { return this[state].aborted; }
    get reason() { return this[state].reason; }
    throwIfAborted() { if (this.aborted) throw this.reason; }
    static abort(reason) {
      const signal = new AbortSignal(hidden);
      abort(signal, reason);
      return signal;
    }
    static timeout(delay) {
      const signal = new AbortSignal(hidden);
      setTimeout(() => abort(signal, new DOMException("signal timed out", "TimeoutError")), delay);
      return signal;
    }
    static any(signals) {
      const signal = new AbortSignal(hidden);
      for (const one of signals) {
        if (one.aborted) {
          abort(signal, one.reason);
          break;
        }
        one.addEventListener("abort", () => abort(signal, one.reason));
      }
      return signal;
    }
  }
  $.handlers(AbortSignal.prototype, "abort");
  const abort = (signal, reason) => {
    if (signal[state].aborted) return;
    signal[state].aborted = true;
    signal[state].reason = reason === undefined
      ? new DOMException("signal is aborted without reason", "AbortError") : reason;
    $.fire(signal, "Event", "abort");
  };
  class AbortController {
    #signal = new AbortSignal(hidden);
    get signal() { return this.#signal; }
    abort(reason) { abort(this.#signal, reason); }
  }
  $.classes({ AbortSignal, AbortController });

  // Errors that nothing caught.
  let isReporting = false;
  const failed = (error, promise) => {
    if (isReporting) return false;
    isReporting = true;
    try {
      if (promise) {
        return !$.fire(globalThis, "PromiseRejectionEvent", "unhandledrejection", {
          promise, reason: error, cancelable: true,
        });
      }
      const message = error instanceof Error ? `Uncaught ${error.name}: ${error.message}` : `Uncaught ${String(error)}`;
      const place = /(\S+?):(\d+):(\d+)\)?$/m.exec((error && error.stack) || "") || [];
      return !$.fire(globalThis, "ErrorEvent", "error", {
        message, error, filename: (place[1] || "").replace(/^\(/, ""), lineno: Number(place[2] || 0),
        colno: Number(place[3] || 0), cancelable: true,
      });
    } finally {
      isReporting = false;
    }
  };
  $.helper("failed", failed);
  $.report = (error) => {
    if (!failed(error)) $.log("Uncaught " + ((error && error.stack) || String(error)));
  };
  $.helper("failure", (message, name) => new DOMException(message, name));
  add(globalThis, { reportError(error) { $.report(error); } });
})
