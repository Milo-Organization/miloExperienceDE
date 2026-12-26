// Things of the web that need no page: the console, copies and texts as bytes.
(function ($) {
  "use strict";
  const { add, kind } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, String, Number, Boolean, Math, JSON, RegExp, Error, TypeError, Date, Promise, Map,
    Set, Uint8Array, ArrayBuffer, DataView } = globalThis;

  // How something looks in the console.
  const quote = (text) => (text.includes("'") ? JSON.stringify(text) : `'${text}'`);
  const show = (value, depth, seen) => {
    switch (typeof value) {
      case "string": return depth === 0 ? value : quote(value);
      case "function": {
        const isClass = /^class\b/.test(Function.prototype.toString.call(value));
        return `[${isClass ? "class" : "Function"}: ${value.name || "(anonymous)"}]`;
      }
      case "object": break;
      default: return Object.is(value, -0) ? "-0" : String(value);
    }
    if (value === null) return "null";
    if (seen.includes(value)) return "[Circular]";
    const inner = (item) => show(item, depth + 1, [...seen, value]);
    switch (kind(value)) {
      case "Error": return value.stack || String(value);
      case "Date": return Number.isNaN(value.getTime()) ? "Invalid Date" : value.toISOString();
      case "Pattern": return String(value);
      case "Promise": return `Promise { <${$.peek(value)}> }`;
      case "Wrapped": return `[${value.constructor?.name}: ${inner(value.valueOf())}]`;
      default:
    }
    const maker = value.constructor;
    const name = typeof maker === "function" ? maker.name : "";
    if (depth > 2) return Array.isArray(value) ? "[Array]" : `[${name || "Object"}]`;
    const parts = [];
    const isList = Array.isArray(value) || kind(value) === "View" || kind(value) === "Given";
    if (isList) {
      for (let at = 0; at < value.length && at < 100; at++) {
        parts.push(at in value ? inner(value[at]) : "<empty>");
      }
      if (value.length > 100) parts.push(`... ${value.length - 100} more items`);
    } else if (kind(value) === "Map") {
      for (const [key, item] of value) parts.push(`${inner(key)} => ${inner(item)}`);
    } else if (kind(value) === "Set") {
      for (const item of value) parts.push(inner(item));
    }
    for (const key of Object.keys(value)) {
      if (isList && String(Number(key)) === key) continue;
      const about = Object.getOwnPropertyDescriptor(value, key);
      const text = about && (about.get || about.set) ? "[Getter]" : inner(value[key]);
      parts.push(`${/^[\w$]+$/.test(key) ? key : quote(key)}: ${text}`);
      if (parts.length > 100) break;
    }
    const size = kind(value) === "Map" || kind(value) === "Set" ? `(${value.size})` : "";
    const start = name && name !== "Object" && name !== "Array" ? `${name}${size} ` : "";
    const [open, close] = isList ? ["[", "]"] : ["{", "}"];
    if (parts.length === 0) return `${start}${open}${close}`;
    const line = parts.join(", ");
    return line.length > 72 || line.includes("\n")
      ? `${start}${open}\n  ${parts.join(",\n").replaceAll("\n", "\n  ")}\n${close}`
      : `${start}${open} ${line} ${close}`;
  };
  $.show = (value) => show(value, 1, []);

  const format = (given) => {
    let rest = given;
    let text = "";
    if (typeof given[0] === "string" && given.length > 1 && given[0].includes("%")) {
      let at = 1;
      text = given[0].replace(/%([sdifoOc%])/g, (all, letter) => {
        if (letter === "%") return "%";
        if (at >= given.length) return all;
        const value = given[at++];
        switch (letter) {
          case "s": return String(value);
          case "d": case "i": return String(Math.trunc(Number(value)));
          case "f": return String(Number(value));
          case "c": return "";
          default: return show(value, 1, []);
        }
      });
      rest = given.slice(at);
    }
    return [text, ...rest.map((value) => show(value, 0, []))].filter((part, at) => at > 0 || part).join(" ");
  };
  let indent = "";
  const write = (start) => (...given) => {
    $.log(start + indent + format(given).replaceAll("\n", "\n" + indent));
  };
  const counts = new Map(), timers = new Map();
  const log = write("");
  const console = add({}, {
    log,
    info: log,
    debug: log,
    dir: (value) => log(value),
    dirxml: log,
    table: (value) => log(value),
    warn: write("Warning: "),
    error: write("Error: "),
    trace: write("Trace: "),
    assert(isGood, ...given) {
      if (!isGood) console.error("Assertion failed" + (given.length ? ":" : ""), ...given);
    },
    group(...given) {
      if (given.length) log(...given);
      indent += "  ";
    },
    groupEnd() { indent = indent.slice(2); },
    count(name = "default") {
      counts.set(name, (counts.get(name) || 0) + 1);
      log(`${name}: ${counts.get(name)}`);
    },
    countReset(name = "default") { counts.delete(name); },
    time(name = "default") { timers.set(name, $.clock()); },
    timeLog(name = "default", ...given) { log(`${name}: ${$.clock() - timers.get(name)} ms`, ...given); },
    timeEnd(name = "default") {
      if (timers.has(name)) log(`${name}: ${$.clock() - timers.get(name)} ms`);
      timers.delete(name);
    },
    clear() {},
    timeStamp() {},
    profile() {},
    profileEnd() {},
  });
  console.groupCollapsed = console.group;
  add(globalThis, { console });

  const copy = (value, known) => {
    if (typeof value === "function" || typeof value === "symbol") {
      throw new DOMException(`${String(value)} could not be cloned.`, "DataCloneError");
    }
    if (value === null || typeof value !== "object") return value;
    if (known.has(value)) return known.get(value);
    const keep = (result) => {
      known.set(value, result);
      return result;
    };
    switch (kind(value)) {
      case "Date": return keep(new Date(value.getTime()));
      case "Pattern": return keep(new RegExp(value.source, value.flags));
      case "Wrapped": return keep(Object(value.valueOf()));
      case "Bytes": return keep(value.slice(0));
      case "View": return keep(value.slice ? value.slice() : new DataView(value.buffer.slice(0)));
      case "Map": {
        const result = keep(new Map());
        for (const [key, item] of value) result.set(copy(key, known), copy(item, known));
        return result;
      }
      case "Set": {
        const result = keep(new Set());
        for (const item of value) result.add(copy(item, known));
        return result;
      }
      case "Error": {
        const maker = globalThis[value.name] || Error;
        const result = keep(new maker(value.message));
        add(result, { stack: value.stack });
        return result;
      }
      case "Node": case "Promise":
        throw new DOMException("The object could not be cloned.", "DataCloneError");
      default:
    }
    const result = keep(Array.isArray(value) ? new Array(value.length) : {});
    for (const key of Object.keys(value)) result[key] = copy(value[key], known);
    return result;
  };

  const codes = {
    IndexSizeError: 1, HierarchyRequestError: 3, InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8, NotSupportedError: 9,
    InvalidStateError: 11, SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14, InvalidAccessError: 15, SecurityError: 18,
    NetworkError: 19, AbortError: 20, QuotaExceededError: 22, TimeoutError: 23, DataCloneError: 25,
  };
  class DOMException extends Error {
    #name;
    constructor(message = "", name = "Error") {
      super(message);
      this.#name = name;
    }
    get name() { return this.#name; }
    get code() { return codes[this.#name] || 0; }
  }

  const isText = (name) => /^(utf-?8|unicode-1-1-utf-8)$/i.test(name);
  class TextEncoder {
    get encoding() { return "utf-8"; }
    encode(text = "") { return $.toBytes(text); }
    encodeInto(text, to) {
      const bytes = $.toBytes(text).subarray(0, to.length);
      to.set(bytes);
      return { read: text.length, written: bytes.length };
    }
  }
  class TextDecoder {
    #name;
    #rest = null;
    constructor(name = "utf-8", options = {}) {
      this.#name = String(name).trim().toLowerCase();
      this.fatal = Boolean(options.fatal);
      this.ignoreBOM = Boolean(options.ignoreBOM);
    }
    get encoding() { return isText(this.#name) ? "utf-8" : this.#name; }
    decode(value, options = {}) {
      if (value === undefined) value = new Uint8Array(0);
      let bytes = value instanceof ArrayBuffer
        ? new Uint8Array(value)
        : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
      if (this.#rest) {
        const both = new Uint8Array(this.#rest.length + bytes.length);
        both.set(this.#rest);
        both.set(bytes, this.#rest.length);
        bytes = both;
        this.#rest = null;
      }
      if (/^utf-?16/.test(this.#name)) {
        let text = "";
        for (let at = 0; at + 1 < bytes.length; at += 2) text += String.fromCharCode(bytes[at] | bytes[at + 1] << 8);
        return text;
      }
      if (options.stream) {
        // A character can be in two parts.
        let start = bytes.length;
        for (let back = 1; back <= 3 && back <= bytes.length; back++) {
          const byte = bytes[bytes.length - back];
          if (byte >= 0xC0) {
            if (back < (byte >= 0xF0 ? 4 : byte >= 0xE0 ? 3 : 2)) start = bytes.length - back;
            break;
          }
          if (byte < 0x80) break;
        }
        if (start < bytes.length) {
          this.#rest = bytes.slice(start);
          bytes = bytes.subarray(0, start);
        }
      }
      const text = $.toText(bytes);
      if (this.fatal && text.includes("\uFFFD")) throw new TypeError("The encoded data was not valid.");
      return this.ignoreBOM ? text : text.replace(/^\uFEFF/, "");
    }
  }

  // Tells when something that nobody needs any more is gone. The engine never does.
  class FinalizationRegistry {
    register() {}
    unregister() { return false; }
  }
  add(globalThis, {
    DOMException, TextEncoder, TextDecoder, FinalizationRegistry,
    structuredClone(value) { return copy(value, new Map()); },
    btoa(text) {
      const result = $.wrap(String(text));
      if (result === null) {
        throw new DOMException("The string to be encoded contains characters outside of the Latin1 range.", "InvalidCharacterError");
      }
      return result;
    },
    atob(text) {
      const result = $.unwrap(String(text));
      if (result === null) {
        throw new DOMException("The string to be decoded is not correctly encoded.", "InvalidCharacterError");
      }
      return result;
    },
  });
})
