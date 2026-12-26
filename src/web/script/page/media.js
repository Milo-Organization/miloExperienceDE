// Sound and films: the elements that play something, and what scripts can do with them.
(function ($) {
  "use strict";
  const { add, page, tag, texts, flags, numbers, addresses, fire } = $;
  // Pages may put their own things in place of these.
  const { Object, String, Number, Symbol, Math, Promise, Map, Set, WeakMap, TypeError, DOMException } = globalThis;
  const get = page.getAttribute, set = page.setAttribute;

  class TimeRanges {
    #parts;
    constructor(key, parts) {
      if (key !== own) throw new TypeError("Illegal constructor");
      this.#parts = parts;
    }
    #get(at, side) {
      const part = this.#parts[at];
      if (!part) throw new DOMException("The index is not in the allowed range.", "IndexSizeError");
      return part[side];
    }
    get length() { return this.#parts.length; }
    start(at) { return this.#get(at, 0); }
    end(at) { return this.#get(at, 1); }
  }
  class MediaError {
    constructor(key, code, message) {
      if (key !== own) throw new TypeError("Illegal constructor");
      add(this, { code, message });
    }
  }
  const own = Symbol("own");
  const errors = { MEDIA_ERR_ABORTED: 1, MEDIA_ERR_NETWORK: 2, MEDIA_ERR_DECODE: 3, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 };
  add(MediaError, errors);
  add(MediaError.prototype, errors);

  // Elements that play stay here, so that their events come even if the page forgot them.
  const playing = new Set();
  // What scripts wait for, by element.
  const waiting = new Map();
  const going = new Set();
  // Where scripts sent it, as they said it, and where that is.
  const exact = new WeakMap();
  const nothing = [false, false, 0, -1, 0, 1, 1, false, false, false, false, false];
  const isSound = (node) => node.localName === "audio" || node.localName === "video";
  const look = (node) => {
    const [isOn, hasEnded, place, time, loaded, volume, speed, isMuted, isWaiting, isLoading, hasFailed, hasFile] =
      isSound(node) ? page.sound.call(node) : nothing;
    return { isOn, hasEnded, place, time, loaded, volume, speed, isMuted, isWaiting, isLoading, hasFailed, hasFile };
  };
  const change = (node, more) => {
    if (!isSound(node)) return;
    const { volume, speed, isMuted } = { ...look(node), ...more };
    page.setSound.call(node, volume, speed, isMuted);
  };
  const ranges = $.ranges = (sides) => {
    const parts = [];
    for (let at = 0; at < sides.length; at += 2) parts.push([sides[at], sides[at + 1]]);
    return new TimeRanges(own, parts);
  };
  const settle = (node, action) => {
    const all = waiting.get(node);
    waiting.delete(node);
    for (const one of all || []) action(one);
  };
  const reject = (node, text, name) => settle(node, (one) => one.reject(new DOMException(text, name)));
  const unknown = "The element has no supported sources.";

  // Something happened to an element.
  $.sounds = (node, kind) => {
    if (kind === "loadstart") $.streamFor(node, page.soundFile.call(node));
    if (kind === "play") playing.add(node);
    if (kind === "seeked") going.delete(node);
    if (kind === "playing") settle(node, (one) => one.resolve());
    if (kind === "error") {
      going.delete(node);
      playing.delete(node);
      reject(node, unknown, "NotSupportedError");
    }
    if (kind === "pause" && !look(node).isOn) {
      playing.delete(node);
      reject(node, "The play() request was interrupted by a call to pause().", "AbortError");
    }
    fire(node, "Event", kind);
  };

  const media = tag("Media", "", {
    canPlayType(kind) {
      kind = String(kind);
      if (!page.canPlay(kind)) return "";
      return /codecs/i.test(kind) || /mp|wav/i.test(kind) ? "probably" : "maybe";
    },
    play() {
      const how = isSound(this) ? page.playSound.call(this) : 2;
      if (how === 1) {
        return Promise.reject(new DOMException("play() failed because the user didn't interact with the document first.",
          "NotAllowedError"));
      }
      if (how === 2) return Promise.reject(new DOMException(unknown, "NotSupportedError"));
      playing.add(this);
      const { isWaiting, time } = look(this);
      if (page.isHeard.call(this) && !isWaiting && time >= 0) return Promise.resolve();
      return new Promise((resolve, reject) => {
        if (!waiting.has(this)) waiting.set(this, []);
        waiting.get(this).push({ resolve, reject });
      });
    },
    pause() {
      if (!isSound(this)) return;
      page.stopSound.call(this);
      reject(this, "The play() request was interrupted by a call to pause().", "AbortError");
    },
    load() {
      if (!isSound(this)) return;
      const had = look(this).hasFile;
      $.streamFor(this, "");
      page.loadSound.call(this);
      going.delete(this);
      playing.delete(this);
      reject(this, "The play() request was interrupted by a new load request.", "AbortError");
      if (had) fire(this, "Event", "emptied");
    },
    fastSeek(time) { this.currentTime = time; },
    addTextTrack(kind, label, language) { return $.addTextTrack(this, kind, label, language); },
    setSinkId() { return Promise.resolve(); },
    get paused() { return !look(this).isOn; },
    get ended() { return look(this).hasEnded; },
    get seeking() { return going.has(this); },
    get duration() {
      const { time } = look(this);
      return time < 0 ? NaN : time;
    },
    get currentTime() {
      const { place } = look(this), last = exact.get(this);
      return last && last.place === place ? last.time : place;
    },
    set currentTime(value) {
      const time = Number(value);
      if (!Number.isFinite(time)) throw new TypeError("The provided double value is non-finite.");
      if (!isSound(this) || !page.moveSound.call(this, time)) return;
      going.add(this);
      const { place } = look(this);
      if (Math.abs(place - time) < 0.001) exact.set(this, { place, time });
    },
    get volume() { return look(this).volume; },
    set volume(value) {
      const volume = Number(value);
      if (!Number.isFinite(volume)) throw new TypeError("The provided double value is non-finite.");
      if (volume < 0 || volume > 1) {
        throw new DOMException(`The volume provided (${volume}) is outside the range [0, 1].`, "IndexSizeError");
      }
      change(this, { volume });
    },
    get muted() { return look(this).isMuted; },
    set muted(value) { change(this, { isMuted: Boolean(value) }); },
    get playbackRate() { return look(this).speed; },
    set playbackRate(value) {
      const speed = Number(value);
      if (!Number.isFinite(speed)) throw new TypeError("The provided double value is non-finite.");
      if (speed < 0.0625 || speed > 16) {
        throw new DOMException("The playback rate is not in the supported range.", "NotSupportedError");
      }
      change(this, { speed });
    },
    get readyState() {
      const { time, place } = look(this);
      if (time < 0) return 0;
      const sides = page.ranges.call(this);
      let ready = 1;
      for (let at = 0; at < sides.length; at += 2) {
        if (place < sides[at] && sides[at] > 1) continue;
        if (place < sides[at + 1]) return 4;
        // There is still the last picture.
        if (place < sides[at + 1] + 0.5) ready = 2;
      }
      return ready;
    },
    get networkState() {
      const { hasFile, hasFailed, isLoading } = look(this);
      if (!isSound(this) || hasFailed) return 3;
      return !hasFile ? 0 : isLoading ? 2 : 1;
    },
    get error() {
      return look(this).hasFailed ? new MediaError(own, 4, "This file cannot play here.") : null;
    },
    get buffered() {
      return ranges(isSound(this) ? page.ranges.call(this) : []);
    },
    get seekable() {
      const { time } = look(this);
      // What has no end can only go to what is there.
      const end = time === Infinity ? page.ranges.call(this).at(-1) ?? 0 : time;
      return new TimeRanges(own, time >= 0 ? [[0, end]] : []);
    },
    get played() {
      const { place } = look(this);
      return new TimeRanges(own, place > 0 ? [[0, place]] : []);
    },
    get textTracks() { return $.textTracks(this); },
    get currentSrc() { return isSound(this) ? page.soundFile.call(this) : this.src; },
    get src() {
      const value = get.call(this, "src");
      return value === null ? "" : $.whole(value);
    },
    set src(value) {
      // The same file again starts over.
      const isSame = get.call(this, "src") === String(value);
      set.call(this, "src", value);
      if (isSame) this.load();
    },
    defaultPlaybackRate: 1, srcObject: null, preservesPitch: false,
  });
  const states = {
    NETWORK_EMPTY: 0, NETWORK_IDLE: 1, NETWORK_LOADING: 2, NETWORK_NO_SOURCE: 3,
    HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4,
  };
  add(media, states);
  add(media.constructor, states);
  texts(media, "preload crossOrigin");
  flags(media, "autoplay controls loop defaultMuted:muted");
  tag("Audio", "audio", {}, media.constructor);
  const video = tag("Video", "video", {
    get videoWidth() { return page.filmSize.call(this)[0]; },
    get videoHeight() { return page.filmSize.call(this)[1]; },
    getVideoPlaybackQuality() { return { totalVideoFrames: 0, droppedVideoFrames: 0 }; },
  }, media.constructor);
  addresses(video, "poster");
  flags(video, "playsInline");
  numbers(video, "width height");
  tag("Track", "track");
  const Audio = function (address) {
    const made = page.createElement("audio");
    set.call(made, "preload", "auto");
    if (address !== undefined) made.src = address;
    return made;
  };
  Audio.prototype = globalThis.HTMLAudioElement.prototype;
  add(globalThis, { Audio });
  // Players ask what they should get.
  class MediaCapabilities {
    async decodingInfo({ type, video, audio } = {}) {
      const known = type === "media-source" ? page.canStream : page.canPlay;
      const supported = [video, audio].every((one) => !one || known(String(one.contentType)));
      const smooth = supported && (!video || video.width * video.height * (video.framerate || 30) <= 1280 * 720 * 60);
      return { supported, smooth, powerEfficient: smooth, keySystemAccess: null };
    }
    async encodingInfo() { return { supported: false, smooth: false, powerEfficient: false }; }
  }
  $.classes({ TimeRanges, MediaError, MediaCapabilities });
})
