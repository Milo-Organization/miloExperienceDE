// Films that scripts put together from small parts.
(function ($) {
  "use strict";
  const { page, fire, ranges, own } = $;
  const { Number, Object, Symbol, TypeError, DOMException, Map, EventTarget, setTimeout, console, ArrayBuffer, Uint8Array, Math } = globalThis;
  // By their addresses, and those that elements play now.
  const made = new Map(), playing = new Map();
  const wrong = (text, name = "InvalidStateError") => new DOMException(text, name);
  const number = (value) => {
    const number = Number(value);
    if (!Number.isFinite(number)) throw new TypeError("The provided double value is non-finite.");
    return number;
  };

  class SourceBufferList extends $.EventList {}
  $.handlers(SourceBufferList.prototype, "addsourcebuffer removesourcebuffer");

  class SourceBuffer extends EventTarget {
    #media; #stream; #number;
    #offset = 0; #mode = "segments"; #from = 0; #to = Infinity;
    #isUpdating = false;
    // Changes when what it does is not wanted any more.
    #turn = 0;
    // Where the next parts go if their own times do not count.
    #next;
    constructor(key, media, stream) {
      if (key !== own) throw new TypeError("Illegal constructor");
      super();
      this.#media = media;
      this.#stream = stream;
      this.#number = page.addSource(stream);
    }
    get updating() { return this.#isUpdating; }
    get mode() { return this.#mode; }
    set mode(value) {
      this.#check();
      if (value !== "segments" && value !== "sequence") return;
      this.#mode = value;
      this.#next = value === "sequence" ? this.#next ?? 0 : undefined;
    }
    get timestampOffset() { return this.#offset; }
    set timestampOffset(value) {
      const offset = number(value);
      this.#check();
      this.#media.reopen(own);
      this.#offset = offset;
      if (this.#mode === "sequence") this.#next = offset;
    }
    get appendWindowStart() { return this.#from; }
    set appendWindowStart(value) {
      const from = number(value);
      this.#check();
      if (from < 0 || from >= this.#to) throw new TypeError("The start of the window is not before its end.");
      this.#from = from;
    }
    get appendWindowEnd() { return this.#to; }
    set appendWindowEnd(value) {
      const to = Number(value);
      this.#check();
      if (!(to > this.#from)) throw new TypeError("The end of the window is not after its start.");
      this.#to = to;
    }
    get buffered() {
      if (this.#number === 0) throw wrong("This SourceBuffer has been removed from the parent media source.");
      return ranges(page.sourceRanges(this.#stream, this.#number));
    }
    get audioTracks() { return []; }
    get videoTracks() { return []; }
    get textTracks() { return []; }
    #check() {
      if (this.#number === 0) throw wrong("This SourceBuffer has been removed from the parent media source.");
      if (this.#isUpdating) throw wrong("This SourceBuffer is still processing an 'appendBuffer' or 'remove' operation.");
    }
    #work(act) {
      const turn = ++this.#turn;
      this.#isUpdating = true;
      setTimeout(() => {
        if (turn !== this.#turn) return;
        fire(this, "Event", "updatestart");
        if (turn !== this.#turn) return;
        const problem = act();
        this.#isUpdating = false;
        if (problem) fire(this, "Event", "error");
        else fire(this, "Event", "update");
        fire(this, "Event", "updateend");
        if (problem) this.#media.fail(own);
      });
    }
    appendBuffer(data) {
      if (!(data instanceof ArrayBuffer) && !ArrayBuffer.isView(data)) {
        throw new TypeError("The provided value is not of type '(ArrayBuffer or ArrayBufferView)'.");
      }
      this.#check();
      this.#media.reopen(own);
      if (page.isStreamFull(this.#stream)) {
        // What was seen a while ago can go first.
        const now = this.#media.place(own);
        if (now > 20) page.takeOut(this.#stream, this.#number, 0, now - 20);
        if (page.isStreamFull(this.#stream)) {
          throw wrong("The SourceBuffer is full, and cannot free space to append additional buffers.", "QuotaExceededError");
        }
      }
      const bytes = (ArrayBuffer.isView(data) ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength) : new Uint8Array(data)).slice();
      this.#work(() => {
        const result = page.addToSource(this.#stream, this.#number, bytes, this.#offset, this.#next, this.#from, this.#to);
        if (typeof result === "string") {
          console.warn(`A part of a film did not work: ${result}`);
          return true;
        }
        if (result && this.#mode === "sequence") this.#next = result[1];
        return false;
      });
    }
    remove(from, to) {
      from = number(from);
      to = Number(to);
      this.#check();
      if (from < 0 || !(to > from)) throw new TypeError("The end is not after the start.");
      this.#media.reopen(own);
      this.#work(() => { page.takeOut(this.#stream, this.#number, from, to); });
    }
    abort() {
      if (this.#number === 0) throw wrong("This SourceBuffer has been removed from the parent media source.");
      if (this.#media.readyState !== "open") throw wrong("The parent media source is not open.");
      page.resetSource(this.#stream, this.#number);
      this.#from = 0;
      this.#to = Infinity;
      if (!this.#isUpdating) return;
      this.#turn++;
      this.#isUpdating = false;
      fire(this, "Event", "abort");
      fire(this, "Event", "updateend");
    }
    changeType(kind) {
      this.#check();
      if (!MediaSource.isTypeSupported(kind)) throw wrong(`The type provided ('${kind}') is not supported.`, "NotSupportedError");
      page.resetSource(this.#stream, this.#number);
    }
    leave(key) {
      if (key !== own) throw new TypeError("Illegal invocation");
      this.#turn++;
      this.#isUpdating = false;
      page.endSource(this.#stream, this.#number);
      this.#number = 0;
    }
  }
  $.handlers(SourceBuffer.prototype, "updatestart update updateend error abort");

  class MediaSource extends EventTarget {
    #stream = 0; #state = "closed"; #node = null; #address = null;
    #all = new SourceBufferList();
    static canConstructInDedicatedWorker = false;
    static isTypeSupported(kind) { return page.canStream(String(kind)); }
    get readyState() { return this.#state; }
    get sourceBuffers() { return this.#all; }
    get activeSourceBuffers() { return this.#all; }
    get duration() {
      const time = this.#state === "closed" ? -1 : page.streamTime(this.#stream);
      return time < 0 ? NaN : time;
    }
    set duration(value) {
      const time = Number(value);
      if (!(time >= 0)) throw new TypeError("The duration is not a time.");
      this.#check();
      page.setStreamTime(this.#stream, time);
    }
    #check() {
      if (this.#state !== "open") throw wrong("The MediaSource's readyState is not 'open'.");
      for (const one of this.#all) {
        if (one.updating) throw wrong("The 'updating' attribute is true on one or more of this MediaSource's SourceBuffers.");
      }
    }
    addSourceBuffer(kind) {
      if (String(kind) === "") throw new TypeError("The type provided is empty.");
      if (!MediaSource.isTypeSupported(kind)) throw wrong(`The type provided ('${kind}') is unsupported.`, "NotSupportedError");
      if (this.#state !== "open") throw wrong("The MediaSource's readyState is not 'open'.");
      const made = new SourceBuffer(own, this, this.#stream);
      this.#all.set(own, [...this.#all, made], "addsourcebuffer");
      return made;
    }
    removeSourceBuffer(one) {
      if (![...this.#all].includes(one)) throw wrong("This SourceBuffer is not in the list.", "NotFoundError");
      one.leave(own);
      this.#all.set(own, [...this.#all].filter((other) => other !== one), "removesourcebuffer");
    }
    endOfStream(why) {
      this.#check();
      if (why !== undefined) return this.fail(own);
      this.#state = "ended";
      page.endStream(this.#stream, 1);
      setTimeout(() => fire(this, "Event", "sourceended"));
    }
    setLiveSeekableRange() {}
    clearLiveSeekableRange() {}
    // The rest is only for this file.
    fail(key) {
      if (key !== own || this.#state === "closed") return;
      this.#state = "ended";
      page.endStream(this.#stream, 2);
      setTimeout(() => fire(this, "Event", "sourceended"));
    }
    reopen(key) {
      if (key !== own || this.#state !== "ended") return;
      this.#state = "open";
      page.endStream(this.#stream, 0);
      setTimeout(() => fire(this, "Event", "sourceopen"));
    }
    place(key) { return key === own && this.#node ? this.#node.currentTime : 0; }
    prepare(key, address) {
      if (key !== own) return;
      this.#address = address;
      if (!this.#stream) this.#stream = page.makeStream();
      page.keepStream(address, this.#stream);
    }
    open(key, node) {
      if (key !== own || this.#state !== "closed") return;
      this.#node = node;
      this.#state = "open";
      fire(this, "Event", "sourceopen");
    }
    close(key) {
      if (key !== own || this.#state === "closed") return;
      this.#state = "closed";
      this.#node = null;
      for (const one of this.#all) one.leave(own);
      this.#all.set(own, []);
      page.dropStream(this.#stream);
      this.#stream = 0;
      // It can play once more from the start.
      if (made.has(this.#address)) this.prepare(own, this.#address);
      fire(this, "Event", "sourceclose");
    }
  }
  $.handlers(MediaSource.prototype, "sourceopen sourceended sourceclose");

  $.isStream = (what) => what instanceof MediaSource;
  $.keepStream = (address, stream) => {
    made.set(address, stream);
    stream.prepare(own, address);
  };
  // Elements that play it already still do.
  $.forgetStream = (address) => made.delete(address);
  // An element starts with a file, or with none.
  $.streamFor = (node, address) => {
    const next = made.get(address), last = playing.get(node);
    if (next === last) return;
    if (last) last.close(own);
    if (next) {
      playing.set(node, next);
      next.open(own, node);
    } else {
      playing.delete(node);
    }
  };
  $.classes({ MediaSource, SourceBuffer, SourceBufferList });
})
