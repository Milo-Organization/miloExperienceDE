// The first part of what scripts find already there: iterators and objects.
// "$" has the tools of the engine, which pages never see.
(function ($) {
  "use strict";
  const { add } = $;

  // Everything that goes over something else can be used in loops itself.
  function Iterator() {
    if (new.target === undefined || new.target === Iterator) {
      throw new TypeError("Abstract class Iterator not directly constructable");
    }
  }
  const all = Iterator.prototype;
  add(globalThis, { Iterator });
  Object.setPrototypeOf($.cursor, all);
  Object.setPrototypeOf($.generator, all);
  $.Iterator = Iterator;

  const check = (action) => {
    if (typeof action !== "function") throw new TypeError(String(action) + " is not a function");
    return action;
  };
  $.check = check;

  add(all, {
    [Symbol.iterator]() { return this; },
    *map(action) {
      check(action);
      let at = 0;
      for (const item of this) yield action(item, at++);
    },
    *filter(action) {
      check(action);
      let at = 0;
      for (const item of this) if (action(item, at++)) yield item;
    },
    *take(count) {
      let left = Math.trunc(count);
      if (left <= 0) return;
      for (const item of this) {
        yield item;
        if (--left <= 0) return;
      }
    },
    *drop(count) {
      let left = Math.trunc(count);
      for (const item of this) if (left-- <= 0) yield item;
    },
    *flatMap(action) {
      check(action);
      let at = 0;
      for (const item of this) yield* action(item, at++);
    },
    reduce(action, ...rest) {
      check(action);
      let has = rest.length > 0, result = rest[0], at = 0;
      for (const item of this) {
        if (has) result = action(result, item, at);
        else [has, result] = [true, item];
        at++;
      }
      if (!has) throw new TypeError("Reduce of a done iterator with no initial value");
      return result;
    },
    toArray() { return [...this]; },
    forEach(action) {
      check(action);
      let at = 0;
      for (const item of this) action(item, at++);
    },
    some(action) {
      check(action);
      let at = 0;
      for (const item of this) if (action(item, at++)) return true;
      return false;
    },
    every(action) {
      check(action);
      let at = 0;
      for (const item of this) if (!action(item, at++)) return false;
      return true;
    },
    find(action) {
      check(action);
      let at = 0;
      for (const item of this) if (action(item, at++)) return item;
      return undefined;
    },
  });
  add(Iterator, {
    from(value) {
      const make = value[Symbol.iterator];
      const inner = typeof make === "function" ? make.call(value) : value;
      if (inner instanceof Iterator) return inner;
      return add(Object.create(all), {
        next(...given) { return inner.next(...given); },
        return(...given) { return inner.return ? inner.return(...given) : { value: undefined, done: true }; },
      });
    },
  });

  add(Object, {
    fromEntries(entries) {
      const result = {};
      for (const entry of entries) {
        Object.defineProperty(result, entry[0], {
          value: entry[1], writable: true, enumerable: true, configurable: true,
        });
      }
      return result;
    },
    groupBy(items, action) {
      const groups = Object.create(null);
      let at = 0;
      for (const item of items) {
        const key = action(item, at++);
        if (key in groups) groups[key].push(item);
        else groups[key] = [item];
      }
      return groups;
    },
  });

  // Classes that make new things of their own kind.
  for (const known of [Array, Map, Set, RegExp, ArrayBuffer]) {
    add(known, { get [Symbol.species]() { return this; } });
  }

  // What "JSON.parse" does with its second function.
  $.helper("reviveJson", (holder, name, action) => {
    const walk = (holder, name) => {
      const value = holder[name];
      if (value !== null && typeof value === "object") {
        for (const key of Object.keys(value)) {
          const next = walk(value, key);
          if (next === undefined) delete value[key];
          else value[key] = next;
        }
      }
      return action.call(holder, name, value);
    };
    return walk(holder, name);
  });
})
