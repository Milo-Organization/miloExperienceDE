// The parts of texts, numbers and patterns that are easier to write as a script.
(function ($) {
  "use strict";
  const { add } = $;
  // Pages may put their own things in place of these.
  const { String, Number, Symbol, Math, RegExp, TypeError, RangeError, SyntaxError } = globalThis;

  add(String, {
    raw(parts, ...values) {
      const { raw } = parts;
      let text = "";
      for (let at = 0; at < raw.length; at++) {
        text += raw[at];
        if (at + 1 < raw.length && at < values.length) text += values[at];
      }
      return text;
    },
  });

  const tag = (name, key) => function (value) {
    const more = key === undefined ? "" : ` ${key}="${String(value).replaceAll('"', "&quot;")}"`;
    return `<${name}${more}>${this}</${name}>`;
  };
  add(String.prototype, {
    trimLeft: String.prototype.trimStart,
    trimRight: String.prototype.trimEnd,
    isWellFormed() {
      return !/[\uD800-\uDFFF]/u.test(String(this));
    },
    toWellFormed() {
      return String(this).replace(/[\uD800-\uDFFF]/gu, "\uFFFD");
    },
    anchor: tag("a", "name"),
    bold: tag("b"),
    link: tag("a", "href"),
    sub: tag("sub"),
    sup: tag("sup"),
  });

  // Patterns also work through these, which some scripts use directly.
  // They may put their own things in place of all of these, so this keeps the real ones.
  const { exec } = RegExp.prototype;
  const { match, matchAll, replace, search, split } = String.prototype;
  const found = (pattern, text) => {
    const result = pattern.exec(text);
    if (result !== null && typeof result !== "object") throw new TypeError("exec must return an object or null");
    return result;
  };
  // All that a pattern with its own "exec" finds.
  const allFound = (pattern, text) => {
    const all = [];
    if (pattern.global) pattern.lastIndex = 0;
    for (;;) {
      const result = found(pattern, text);
      if (result === null) return all;
      all.push(result);
      if (!pattern.global) return all;
      if (String(result[0]) === "") pattern.lastIndex += 1;
    }
  };
  // "$1" and so on in what goes in place of something.
  const filled = (by, text, result, at) => replace.call(by, /\$(?:([$&`'])|(\d\d?)|<([^>]*)>)/g, (all, sign, number, name) => {
    if (sign === "$") return "$";
    if (sign === "&") return result[0];
    if (sign === "`") return text.slice(0, at);
    if (sign === "'") return text.slice(at + String(result[0]).length);
    if (name !== undefined) return result.groups ? result.groups[name] ?? "" : all;
    return number > 0 && number < result.length ? result[Number(number)] ?? "" : all;
  });
  add(RegExp.prototype, {
    [Symbol.match](text) {
      text = String(text);
      if (this.exec === exec) return match.call(text, this);
      if (!this.global) return found(this, text);
      const all = allFound(this, text);
      return all.length ? all.map((result) => String(result[0])) : null;
    },
    [Symbol.matchAll](text) { return matchAll.call(String(text), this); },
    [Symbol.replace](text, by) {
      text = String(text);
      if (this.exec === exec) return replace.call(text, this, by);
      let done = 0, out = "";
      for (const result of allFound(this, text)) {
        const at = Math.max(Math.min(Number(result.index) || 0, text.length), 0);
        const given = [...result, at, text];
        if (result.groups) given.push(result.groups);
        const now = typeof by === "function" ? String(by(...given)) : filled(String(by), text, result, at);
        if (at < done) continue;
        out += text.slice(done, at) + now;
        done = at + String(result[0]).length;
      }
      return out + text.slice(done);
    },
    [Symbol.search](text) {
      text = String(text);
      if (this.exec === exec) return search.call(text, this);
      const { lastIndex } = this;
      this.lastIndex = 0;
      const result = found(this, text);
      this.lastIndex = lastIndex;
      return result ? result.index : -1;
    },
    [Symbol.split](text, most) {
      text = String(text);
      if (this.exec !== exec && text === "") return found(this, text) ? [] : [text];
      return split.call(text, this, most);
    },
  });
  add(RegExp, {
    escape(text) {
      return String(text).replace(/[\\^$.*+?()[\]{}|\/]/g, "\\$&");
    },
  });

  // Numbers of this engine are never longer than usual ones, so this only knows
  // those that fit.
  function BigInt(value) {
    if (new.target) throw new TypeError("BigInt is not a constructor");
    if (typeof value === "string") value = value.trim() === "" ? 0 : Number(value);
    if (typeof value === "boolean") return value ? 1 : 0;
    if (typeof value !== "number") throw new TypeError(`Cannot convert ${String(value)} to a BigInt`);
    if (Number.isNaN(value)) throw new SyntaxError("Cannot convert to a BigInt");
    if (!Number.isInteger(value)) {
      throw new RangeError(`The number ${value} cannot be converted to a BigInt because it is not an integer`);
    }
    return value;
  }
  add(BigInt, {
    asIntN(bits, value) {
      const all = 2 ** bits, rest = ((value % all) + all) % all;
      return rest >= all / 2 ? rest - all : rest;
    },
    asUintN(bits, value) {
      const all = 2 ** bits;
      return ((value % all) + all) % all;
    },
  });
  add(globalThis, { BigInt });
})
