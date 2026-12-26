// "Intl": how numbers and dates are written. This only knows English.
(function ($) {
  "use strict";
  const { add } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, String, Number, Symbol, Math, RangeError, Date, Proxy } = globalThis;
  const defaultLocale = "en-US";
  const months = ["January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December"];
  const days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  const signs = { USD: "$", EUR: "€", GBP: "£", JPY: "¥", CAD: "CA$", AUD: "A$", INR: "₹", KRW: "₩", CNY: "CN¥", BRL: "R$", MXN: "MX$" };
  const pick = (locales) => {
    const first = Array.isArray(locales) ? locales[0] : locales;
    return first === undefined ? defaultLocale : String(first);
  };
  const joined = (parts) => parts.map((part) => part.value).join("");

  class Format {
    constructor(locales, options = {}) {
      add(this, { locale: pick(locales), options: { ...options } });
    }
    resolvedOptions() {
      return { locale: this.locale, numberingSystem: "latn", ...this.defaults?.(), ...this.options };
    }
    static supportedLocalesOf(locales) { return locales === undefined ? [] : [].concat(locales); }
  }

  const grouped = (digits) => digits.replace(/\B(?=(\d{3})+$)/g, ",");
  class NumberFormat extends Format {
    constructor(locales, options) {
      super(locales, options);
      // Pages often take this function away from its object.
      add(this, { format: (value) => joined(this.formatToParts(value)) });
    }
    defaults() { return { style: "decimal", minimumFractionDigits: 0, maximumFractionDigits: 3 }; }
    formatToParts(value) {
      const { options } = this;
      const parts = [];
      let number = Number(value);
      const isMoney = options.style === "currency", isPercent = options.style === "percent";
      if (isPercent) number *= 100;
      const isNegative = number < 0 || Object.is(number, -0);
      number = Math.abs(number);
      let ending = "";
      let most = options.maximumFractionDigits, least = options.minimumFractionDigits;
      if (options.notation === "compact") {
        const steps = options.compactDisplay === "long"
          ? [" trillion", " billion", " million", " thousand"] : ["T", "B", "M", "K"];
        for (let at = 0, size = 1e12; at < 4; at++, size /= 1000) {
          if (number >= size) {
            number /= size;
            ending = steps[at];
            break;
          }
        }
        most ??= number < 100 && (ending || number % 1) ? (number < 10 ? 1 : (number < 100 ? 0 : 0)) : 0;
        least ??= 0;
      }
      const usual = isMoney ? (options.currency === "JPY" || options.currency === "KRW" ? 0 : 2) : 0;
      least ??= Math.min(usual, most ?? usual);
      most ??= Math.max(least, isMoney ? usual : isPercent ? 0 : 3);
      const sign = isNegative && number !== 0 ? "-"
        : options.signDisplay === "always" || (options.signDisplay === "exceptZero" && number !== 0) ? "+" : "";
      if (sign) parts.push({ type: sign === "-" ? "minusSign" : "plusSign", value: sign });
      if (isMoney) {
        const code = String(options.currency).toUpperCase();
        const text = options.currencyDisplay === "code" ? code + " " : signs[code] || code + " ";
        parts.push({ type: "currency", value: text });
      }
      if (Number.isNaN(number)) parts.push({ type: "nan", value: "NaN" });
      else if (number === Infinity) parts.push({ type: "infinity", value: "∞" });
      else {
        let text;
        if (options.maximumSignificantDigits !== undefined || options.minimumSignificantDigits !== undefined) {
          const digits = options.maximumSignificantDigits ?? 21;
          text = String(Number(number.toPrecision(Math.min(digits, 21))));
          if (text.includes("e")) text = $.fixed(Number(text), 0);
        } else {
          text = $.fixed(number, most);
          if (text.includes(".")) {
            const [whole, rest] = text.split(".");
            const short = rest.replace(/0+$/, "").padEnd(least, "0");
            text = short ? whole + "." + short : whole;
          }
        }
        let [whole, rest] = text.split(".");
        whole = whole.padStart(options.minimumIntegerDigits || 1, "0");
        const pieces = options.useGrouping === false ? [whole] : grouped(whole).split(",");
        pieces.forEach((piece, at) => {
          if (at > 0) parts.push({ type: "group", value: "," });
          parts.push({ type: "integer", value: piece });
        });
        if (rest) parts.push({ type: "decimal", value: "." }, { type: "fraction", value: rest });
      }
      if (ending) parts.push({ type: "compact", value: ending });
      if (isPercent) parts.push({ type: "percentSign", value: "%" });
      if (options.style === "unit") {
        const short = { kilobyte: "kB", megabyte: "MB", gigabyte: "GB", byte: "byte", kilometer: "km", meter: "m", celsius: "°C", percent: "%", second: "sec", minute: "min", hour: "hr", day: "day" };
        const name = options.unitDisplay === "long" ? options.unit + (Math.abs(Number(value)) === 1 ? "" : "s") : short[options.unit] || options.unit;
        parts.push({ type: "literal", value: " " }, { type: "unit", value: name });
      }
      return parts;
    }
    formatRange(from, to) { return `${this.format(from)} – ${this.format(to)}`; }
  }

  const two = (value) => String(value).padStart(2, "0");
  const styles = {
    full: { weekday: "long", year: "numeric", month: "long", day: "numeric" },
    long: { year: "numeric", month: "long", day: "numeric" },
    medium: { year: "numeric", month: "short", day: "numeric" },
    short: { year: "2-digit", month: "numeric", day: "numeric" },
  };
  const hasAny = (options, names) => names.some((name) => options[name] !== undefined);
  const dateNames = ["weekday", "era", "year", "month", "day", "dateStyle"];
  const timeNames = ["hour", "minute", "second", "fractionalSecondDigits", "dayPeriod", "timeStyle"];
  class DateTimeFormat extends Format {
    constructor(locales, options) {
      super(locales, options);
      add(this, { format: (value) => joined(this.formatToParts(value)) });
    }
    defaults() { return { calendar: "gregory", timeZone: "UTC" }; }
    formatToParts(value = Date.now()) {
      const date = new Date(value);
      if (Number.isNaN(date.getTime())) throw new RangeError("Invalid time value");
      let options = this.options;
      if (options.dateStyle) options = { ...options, ...styles[options.dateStyle] };
      if (options.timeStyle) {
        options = { ...options, hour: "numeric", minute: "2-digit" };
        if (options.timeStyle !== "short") options.second = "2-digit";
      }
      if (!hasAny(options, dateNames) && !hasAny(options, timeNames)) {
        options = { ...options, year: "numeric", month: "numeric", day: "numeric" };
      }
      const parts = [];
      const put = (type, value) => parts.push({ type, value: String(value) });
      const { weekday, year, month, day, hour, minute, second } = options;
      const yearText = year === "2-digit" ? two(date.getFullYear() % 100) : date.getFullYear();
      const dayText = day === "2-digit" ? two(date.getDate()) : date.getDate();
      const isBritish = /^en-(GB|AU|NZ|IE|IN)/.test(this.locale);
      if (weekday) {
        const name = days[date.getDay()];
        put("weekday", weekday === "long" ? name : weekday === "narrow" ? name[0] : name.slice(0, 3));
        if (year || month || day) put("literal", ", ");
      }
      if (month === "long" || month === "short" || month === "narrow") {
        const name = months[date.getMonth()];
        const text = month === "long" ? name : month === "narrow" ? name[0] : name.slice(0, 3);
        if (isBritish && day) {
          put("day", dayText);
          put("literal", " ");
          put("month", text);
          if (year) put("literal", " ");
        } else {
          put("month", text);
          if (day) {
            put("literal", " ");
            put("day", dayText);
          }
          if (year) put("literal", day ? ", " : " ");
        }
        if (year) put("year", yearText);
      } else {
        const number = date.getMonth() + 1;
        const list = [];
        if (month) list.push(["month", month === "2-digit" || (isBritish && day) ? two(number) : number]);
        if (day) list.push(["day", isBritish ? two(date.getDate()) : dayText]);
        if (isBritish) list.reverse();
        if (year) list.push(["year", yearText]);
        list.forEach(([type, value], at) => {
          if (at > 0) put("literal", "/");
          put(type, value);
        });
      }
      if (hour || minute || second) {
        if (parts.length) put("literal", options.dateStyle === "full" || options.dateStyle === "long" ? " at " : ", ");
        const isLong = options.hour12 === false || options.hourCycle === "h23" || (isBritish && options.hour12 === undefined);
        const list = [];
        if (hour) {
          const number = isLong ? date.getHours() : date.getHours() % 12 || 12;
          list.push(["hour", hour === "2-digit" || isLong ? two(number) : number]);
        }
        if (minute) list.push(["minute", hour ? two(date.getMinutes()) : date.getMinutes()]);
        if (second) list.push(["second", minute ? two(date.getSeconds()) : date.getSeconds()]);
        list.forEach(([type, value], at) => {
          if (at > 0) put("literal", ":");
          put(type, value);
        });
        if (hour && !isLong) {
          put("literal", " ");
          put("dayPeriod", date.getHours() < 12 ? "AM" : "PM");
        }
        if (options.timeZoneName) {
          put("literal", " ");
          put("timeZoneName", "UTC");
        }
      }
      return parts;
    }
    formatRange(from, to) { return `${this.format(from)} – ${this.format(to)}`; }
    formatRangeToParts(from, to) {
      return [...this.formatToParts(from), { type: "literal", value: " – " }, ...this.formatToParts(to)];
    }
  }

  class Collator extends Format {
    constructor(locales, options) {
      super(locales, options);
      const { numeric, sensitivity } = this.options;
      add(this, {
        compare: (one, two) => {
          one = String(one);
          two = String(two);
          if (sensitivity === "base" || sensitivity === "accent") {
            one = one.toLowerCase();
            two = two.toLowerCase();
          }
          if (!numeric) return $.compare(one, two);
          const split = (text) => text.match(/\d+|\D+/g) || [];
          const [left, right] = [split(one), split(two)];
          for (let at = 0; at < left.length && at < right.length; at++) {
            const isBoth = /^\d/.test(left[at]) && /^\d/.test(right[at]);
            const order = isBoth ? left[at] - right[at] : $.compare(left[at], right[at]);
            if (order) return Math.sign(order);
          }
          return Math.sign(left.length - right.length);
        },
      });
    }
    defaults() { return { usage: "sort", sensitivity: "variant" }; }
  }

  class PluralRules extends Format {
    select(value) {
      const number = Math.abs(Number(value));
      if (this.options.type === "ordinal") {
        const [last, both] = [number % 10, number % 100];
        if (last === 1 && both !== 11) return "one";
        if (last === 2 && both !== 12) return "two";
        if (last === 3 && both !== 13) return "few";
        return "other";
      }
      return number === 1 ? "one" : "other";
    }
    defaults() { return { type: "cardinal", pluralCategories: ["one", "other"] }; }
  }

  class RelativeTimeFormat extends Format {
    format(value, unit) {
      unit = String(unit).replace(/s$/, "");
      value = Number(value);
      if (this.options.numeric === "auto") {
        const special = { day: ["yesterday", "today", "tomorrow"] }[unit]
          || [`last ${unit}`, `this ${unit}`, `next ${unit}`];
        if (Math.abs(value) <= 1 && !["hour", "minute"].includes(unit)) {
          return unit === "second" && value === 0 ? "now" : special[value + 1];
        }
      }
      const count = Math.abs(value);
      const text = `${new NumberFormat(this.locale).format(count)} ${unit}${count === 1 ? "" : "s"}`;
      return value < 0 || Object.is(value, -0) ? `${text} ago` : `in ${text}`;
    }
    formatToParts(value, unit) { return [{ type: "literal", value: this.format(value, unit) }]; }
  }

  class ListFormat extends Format {
    format(items) {
      const list = [...items];
      const word = this.options.type === "disjunction" ? "or" : "and";
      if (this.options.type === "unit") return list.join(", ");
      if (list.length < 3) return list.join(` ${word} `);
      return `${list.slice(0, -1).join(", ")}, ${word} ${list.at(-1)}`;
    }
    formatToParts(items) { return [{ type: "literal", value: this.format(items) }]; }
  }

  class Segmenter extends Format {
    segment(text) {
      const { granularity = "grapheme" } = this.options;
      const pattern = granularity === "word" ? /[\p{L}\p{N}_']+|\s+|[^]/gu
        : granularity === "sentence" ? /[^.!?]+[.!?]*\s*/g
          : /\P{M}(?:\p{M}|\u200D\P{M})*|\p{M}/gu;
      const parts = Array.from(String(text).matchAll(pattern), (found) => ({
        segment: found[0],
        index: found.index,
        input: text,
        ...(granularity === "word" && { isWordLike: /[\p{L}\p{N}]/u.test(found[0]) }),
      }));
      return { [Symbol.iterator]: () => parts[Symbol.iterator](), containing: (at = 0) => parts.findLast((part) => part.index <= at) };
    }
    defaults() { return { granularity: "grapheme" }; }
  }

  class DisplayNames extends Format {
    of(code) { return String(code); }
  }

  class Locale {
    constructor(tag, options = {}) {
      const parts = String(tag).split("-");
      add(this, { tag: String(tag) });
      this.language = options.language || parts[0].toLowerCase();
      this.region = options.region || parts.slice(1).find((part) => /^([a-z]{2}|\d{3})$/i.test(part))?.toUpperCase();
      this.baseName = this.tag;
    }
    maximize() { return this; }
    minimize() { return this; }
    toString() { return this.tag; }
  }

  // All of these also work without "new".
  const open = (maker) => new Proxy(maker, { apply: (target, self, given) => new target(...given) });
  const Intl = add({}, {
    NumberFormat: open(NumberFormat), DateTimeFormat: open(DateTimeFormat), Collator: open(Collator),
    PluralRules, RelativeTimeFormat, ListFormat, Segmenter, DisplayNames, Locale,
    getCanonicalLocales(locales) { return locales === undefined ? [] : [].concat(locales); },
    supportedValuesOf() { return []; },
    [Symbol.toStringTag]: "Intl",
  });
  add(globalThis, { Intl });

  add(Number.prototype, {
    toLocaleString(locales, options) { return new NumberFormat(locales, options).format(this); },
  });
  add(Date.prototype, {
    toLocaleString(locales, options = {}) {
      if (Number.isNaN(this.getTime())) return "Invalid Date";
      if (!hasAny(options, dateNames) && !hasAny(options, timeNames)) {
        options = { ...options, year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "2-digit", second: "2-digit" };
      }
      return new DateTimeFormat(locales, options).format(this);
    },
    toLocaleDateString(locales, options = {}) {
      if (Number.isNaN(this.getTime())) return "Invalid Date";
      if (!hasAny(options, dateNames)) options = { ...options, year: "numeric", month: "numeric", day: "numeric" };
      return new DateTimeFormat(locales, options).format(this);
    },
    toLocaleTimeString(locales, options = {}) {
      if (Number.isNaN(this.getTime())) return "Invalid Date";
      if (!hasAny(options, timeNames)) options = { ...options, hour: "numeric", minute: "2-digit", second: "2-digit" };
      return new DateTimeFormat(locales, options).format(this);
    },
  });
  add(Array.prototype, {
    toLocaleString(...given) {
      return Array.from(this, (item) => (item === undefined || item === null ? "" : item.toLocaleString(...given))).join(",");
    },
  });
  const plainCompare = String.prototype.localeCompare;
  add(String.prototype, {
    localeCompare(other, locales, options) {
      if (options === undefined) return plainCompare.call(this, String(other));
      return new Collator(locales, options).compare(this, other);
    },
  });
})
