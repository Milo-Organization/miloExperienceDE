// Texts that belong to a film at some time. Scripts can keep them, but nobody sees them yet.
(function ($) {
  "use strict";
  const { fire } = $;
  // Pages may put their own things in place of these.
  const { Object, String, Number, Symbol, Math, WeakMap, TypeError, DOMException, EventTarget } = globalThis;
  const own = $.own = Symbol("own");

  // A list that only scripts of this folder change.
  const listOf = (Base) => class extends Base {
    #all = [];
    get length() { return this.#all.length; }
    [Symbol.iterator]() { return this.#all[Symbol.iterator](); }
    set(key, all, kind, options) {
      if (key !== own) throw new TypeError("Illegal invocation");
      for (let at = 0; at < Math.max(all.length, this.#all.length); at++) {
        if (at < all.length) Object.defineProperty(this, at, { value: all[at], configurable: true, enumerable: true });
        else delete this[at];
      }
      this.#all = all;
      if (kind) globalThis.setTimeout(() => fire(this, kind === "addtrack" ? "TrackEvent" : "Event", kind, options));
    }
  };
  $.EventList = listOf(EventTarget);

  class TextTrackCue extends EventTarget {
    constructor(from, to) {
      super();
      Object.assign(this, { id: "", startTime: Number(from), endTime: Number(to), pauseOnExit: false, track: null });
    }
  }
  $.handlers(TextTrackCue.prototype, "enter exit");
  class VTTCue extends TextTrackCue {
    constructor(from, to, text) {
      super(from, to);
      Object.assign(this, { text: String(text), region: null, vertical: "", snapToLines: true, line: "auto",
        lineAlign: "start", position: "auto", positionAlign: "auto", size: 100, align: "center" });
    }
    getCueAsHTML() {
      const all = document.createDocumentFragment();
      all.append(this.text.replace(/<[^>]*>/g, ""));
      return all;
    }
  }
  class TextTrackCueList extends listOf(Object) {
    getCueById(id) { return [...this].find((cue) => cue.id === id && id !== "") || null; }
  }

  class TextTrack extends EventTarget {
    #cues = new TextTrackCueList(); #active = new TextTrackCueList(); #node; #mode = "disabled";
    constructor(key, node, about) {
      if (key !== own) throw new TypeError("Illegal constructor");
      super();
      this.#node = node;
      for (const [name, value] of Object.entries(about)) Object.defineProperty(this, name, { value, enumerable: true });
    }
    get mode() { return this.#mode; }
    set mode(value) {
      if (!["disabled", "hidden", "showing"].includes(value) || value === this.#mode) return;
      this.#mode = value;
      globalThis.setTimeout(() => fire(this.#node.textTracks, "Event", "change"));
    }
    get cues() { return this.#mode === "disabled" ? null : this.#cues; }
    get activeCues() {
      if (this.#mode === "disabled") return null;
      const now = this.#node.currentTime;
      this.#active.set(own, [...this.#cues].filter((cue) => cue.startTime <= now && now < cue.endTime));
      return this.#active;
    }
    addCue(cue) {
      if (cue.track) cue.track.removeCue(cue);
      cue.track = this;
      const all = [...this.#cues, cue];
      this.#cues.set(own, all.sort((one, two) => one.startTime - two.startTime || two.endTime - one.endTime));
    }
    removeCue(cue) {
      const all = [...this.#cues];
      if (!all.includes(cue)) throw new DOMException("The cue is not in this track.", "NotFoundError");
      cue.track = null;
      this.#cues.set(own, all.filter((one) => one !== cue));
    }
  }
  $.handlers(TextTrack.prototype, "cuechange");
  class TextTrackList extends $.EventList {
    getTrackById(id) { return [...this].find((track) => track.id === id) || null; }
  }
  $.handlers(TextTrackList.prototype, "change addtrack removetrack");

  const lists = new WeakMap();
  $.textTracks = (node) => {
    if (!lists.has(node)) lists.set(node, new TextTrackList());
    return lists.get(node);
  };
  $.addTextTrack = (node, kind, label = "", language = "") => {
    const kinds = ["subtitles", "captions", "descriptions", "chapters", "metadata"];
    if (!kinds.includes(kind)) throw new TypeError(`The provided value '${kind}' is not a valid enum value of type TextTrackKind.`);
    const track = new TextTrack(own, node, { kind, label: String(label), language: String(language), id: "" });
    const list = $.textTracks(node);
    list.set(own, [...list, track], "addtrack", { track });
    track.mode = "hidden";
    return track;
  };
  $.classes({ TextTrackCue, VTTCue, TextTrackCueList, TextTrack, TextTrackList });
})
