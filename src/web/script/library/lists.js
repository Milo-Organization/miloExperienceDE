// The parts of lists that call functions of a page. Written here and not in the
// engine, so that these functions can also stop for a while.
(function ($) {
  "use strict";
  const { add, check, kind } = $;
  // Pages may put their own things in place of these.
  const { Object, Array, Number, Symbol, Math, TypeError, RangeError, Map, Set, Uint8Array } = globalThis;
  const { isArray } = Array;
  const { min, max, trunc } = Math;

  const size = (list) => {
    const length = trunc(Number(list.length));
    return length > 0 ? length : 0;
  };
  // A new list of the same class.
  const like = (list, length) => {
    if (!isArray(list)) return [];
    const maker = list.constructor;
    if (maker === Array || typeof maker !== "function") return [];
    const species = maker[Symbol.species];
    if (species === undefined || species === null || species === Array) return [];
    return new species(length);
  };
  const place = (at, length, otherwise) => {
    if (at === undefined) return otherwise;
    at = trunc(Number(at)) || 0;
    return at < 0 ? max(length + at, 0) : min(at, length);
  };

  // Puts a list in order. Things that are the same stay in their order.
  const sort = (items, compare) => {
    const count = items.length;
    if (count < 2) return items;
    // Short parts first, by putting each thing in its place.
    const step = 8;
    for (let start = 0; start < count; start += step) {
      const end = min(start + step, count);
      for (let at = start + 1; at < end; at++) {
        const item = items[at];
        let to = at;
        while (to > start && compare(items[to - 1], item) > 0) {
          items[to] = items[to - 1];
          to--;
        }
        items[to] = item;
      }
    }
    // Then two parts at a time become one.
    let from = items, to = new Array(count);
    for (let width = step; width < count; width *= 2) {
      for (let start = 0; start < count; start += width * 2) {
        const middle = min(start + width, count), end = min(start + width * 2, count);
        let left = start, right = middle;
        for (let at = start; at < end; at++) {
          if (left < middle && (right >= end || !(compare(from[left], from[right]) > 0))) {
            to[at] = from[left++];
          } else {
            to[at] = from[right++];
          }
        }
      }
      [from, to] = [to, from];
    }
    return from;
  };
  const sorted = (list, compare) => {
    if (compare === undefined) return $.sort(list);
    check(compare);
    const items = [];
    let nothing = 0;
    for (let at = 0, length = size(list); at < length; at++) {
      const item = list[at];
      if (item !== undefined) items.push(item);
      else if (at in list) nothing++;
    }
    const result = sort(items, compare);
    while (nothing-- > 0) result.push(undefined);
    return result;
  };
  $.sorted = sorted;

  const flat = (to, list, depth) => {
    for (let at = 0, length = size(list); at < length; at++) {
      if (!(at in list)) continue;
      const item = list[at];
      if (depth > 0 && isArray(item)) flat(to, item, depth - 1);
      else to.push(item);
    }
    return to;
  };

  const shared = {
    forEach(action, self) {
      const list = Object(this);
      check(action);
      for (let at = 0, length = size(list); at < length; at++) {
        const item = list[at];
        if (item !== undefined || at in list) action.call(self, item, at, list);
      }
    },
    some(action, self) {
      const list = Object(this);
      check(action);
      for (let at = 0, length = size(list); at < length; at++) {
        const item = list[at];
        if ((item !== undefined || at in list) && action.call(self, item, at, list)) return true;
      }
      return false;
    },
    every(action, self) {
      const list = Object(this);
      check(action);
      for (let at = 0, length = size(list); at < length; at++) {
        const item = list[at];
        if ((item !== undefined || at in list) && !action.call(self, item, at, list)) return false;
      }
      return true;
    },
    find(action, self) {
      const list = Object(this);
      check(action);
      for (let at = 0, length = size(list); at < length; at++) {
        const item = list[at];
        if (action.call(self, item, at, list)) return item;
      }
      return undefined;
    },
    findIndex(action, self) {
      const list = Object(this);
      check(action);
      for (let at = 0, length = size(list); at < length; at++) {
        if (action.call(self, list[at], at, list)) return at;
      }
      return -1;
    },
    findLast(action, self) {
      const list = Object(this);
      check(action);
      for (let at = size(list) - 1; at >= 0; at--) {
        const item = list[at];
        if (action.call(self, item, at, list)) return item;
      }
      return undefined;
    },
    findLastIndex(action, self) {
      const list = Object(this);
      check(action);
      for (let at = size(list) - 1; at >= 0; at--) {
        if (action.call(self, list[at], at, list)) return at;
      }
      return -1;
    },
    reduce(action, first) {
      const list = Object(this), length = size(list);
      check(action);
      let at = 0;
      if (arguments.length < 2) {
        while (at < length && !(at in list)) at++;
        if (at >= length) throw new TypeError("Reduce of empty array with no initial value");
        first = list[at++];
      }
      for (; at < length; at++) {
        const item = list[at];
        if (item !== undefined || at in list) first = action(first, item, at, list);
      }
      return first;
    },
    reduceRight(action, first) {
      const list = Object(this);
      check(action);
      let at = size(list) - 1;
      if (arguments.length < 2) {
        while (at >= 0 && !(at in list)) at--;
        if (at < 0) throw new TypeError("Reduce of empty array with no initial value");
        first = list[at--];
      }
      for (; at >= 0; at--) {
        const item = list[at];
        if (item !== undefined || at in list) first = action(first, item, at, list);
      }
      return first;
    },
  };

  add(Array.prototype, shared);
  add(Array.prototype, {
    map(action, self) {
      const list = Object(this), length = size(list);
      check(action);
      const result = like(list, length);
      for (let at = 0; at < length; at++) {
        const item = list[at];
        if (item !== undefined || at in list) result[at] = action.call(self, item, at, list);
      }
      if (result.length !== length) result.length = length;
      return result;
    },
    filter(action, self) {
      const list = Object(this);
      check(action);
      const result = like(list, 0);
      for (let at = 0, length = size(list); at < length; at++) {
        const item = list[at];
        if ((item !== undefined || at in list) && action.call(self, item, at, list)) {
          result.push(item);
        }
      }
      return result;
    },
    flat(depth = 1) { return flat([], Object(this), depth); },
    flatMap(action, self) {
      const list = Object(this), result = [];
      check(action);
      for (let at = 0, length = size(list); at < length; at++) {
        if (!(at in list)) continue;
        const item = action.call(self, list[at], at, list);
        if (isArray(item)) flat(result, item, 0);
        else result.push(item);
      }
      return result;
    },
    sort(compare) {
      const list = Object(this), result = sorted(list, compare);
      for (let at = 0; at < result.length; at++) list[at] = result[at];
      for (let at = result.length, length = size(list); at < length; at++) delete list[at];
      return list;
    },
    toSorted(compare) {
      if (compare !== undefined) check(compare);
      return sorted([...Array.from(this)], compare);
    },
    toReversed() { return Array.from(this).reverse(); },
    toSpliced(...given) {
      const list = Array.from(this);
      list.splice(...given);
      return list;
    },
    with(at, value) {
      const list = Array.from(this);
      at = trunc(at) || 0;
      if (at < 0) at += list.length;
      if (at < 0 || at >= list.length) throw new RangeError("Invalid index : " + at);
      list[at] = value;
      return list;
    },
    copyWithin(to, from, end) {
      const list = Object(this), length = size(list);
      const part = Array.prototype.slice.call(list, from, end);
      to = place(to, length, 0);
      for (let at = 0; at < part.length && to < length; at++, to++) list[to] = part[at];
      return list;
    },
  });
  const hidden = Object.create(null);
  for (const name of ["at", "copyWithin", "entries", "fill", "find", "findIndex", "findLast",
    "findLastIndex", "flat", "flatMap", "includes", "keys", "toReversed", "toSorted", "toSpliced", "values"]) {
    hidden[name] = true;
  }
  add(Array.prototype, { [Symbol.unscopables]: hidden });

  add(Array, {
    from(items, action, self) {
      if (items === undefined || items === null) {
        throw new TypeError(items + " is not iterable");
      }
      if (action !== undefined) check(action);
      const isOwn = typeof this === "function" && this !== Array;
      const result = isOwn ? new this() : [];
      let at = 0;
      const make = items[Symbol.iterator];
      if (make !== undefined && make !== null) {
        for (const item of items) {
          result[at] = action ? action.call(self, item, at) : item;
          at++;
        }
      } else {
        const list = Object(items);
        for (const length = size(list); at < length; at++) {
          result[at] = action ? action.call(self, list[at], at) : list[at];
        }
      }
      if (result.length !== at) result.length = at;
      return result;
    },
    async fromAsync(items, action, self) {
      const result = [];
      for await (const item of items[Symbol.asyncIterator] || items[Symbol.iterator] ? items : Array.from(items)) {
        result.push(action ? await action.call(self, item, result.length) : item);
      }
      return result;
    },
  });

  // Lists with numbers of one size.
  const views = Object.getPrototypeOf(Uint8Array.prototype);
  const View = Object.getPrototypeOf(Uint8Array);
  const make = (list, from) => new list.constructor(from);
  add(views, shared);
  for (const name of ["at", "entries", "fill", "includes", "indexOf", "join", "keys",
    "lastIndexOf", "reverse", "values", "copyWithin", "toString"]) {
    add(views, { [name]: Array.prototype[name] });
  }
  add(views, {
    [Symbol.iterator]: Array.prototype.values,
    map(action, self) {
      const result = make(this, this.length);
      for (let at = 0; at < this.length; at++) result[at] = action.call(self, this[at], at, this);
      return result;
    },
    filter(action, self) {
      return make(this, Array.prototype.filter.call(this, action, self));
    },
    sort(compare = (a, b) => a - b) {
      const result = sorted(this, compare);
      for (let at = 0; at < result.length; at++) this[at] = result[at];
      return this;
    },
    toSorted(compare) { return this.slice().sort(compare); },
    toReversed() { return this.slice().reverse(); },
    with(at, value) {
      const result = this.slice();
      result[at < 0 ? at + this.length : at] = value;
      return result;
    },
    toLocaleString() { return Array.prototype.toLocaleString.call(this); },
  });
  add(View, {
    from(items, action, self) { return new this(Array.from(items, action, self)); },
    of(...items) { return new this(items); },
    get [Symbol.species]() { return this; },
  });

  // Maps and sets.
  const each = {
    forEach(action, self) {
      check(action);
      for (const [key, value] of this.entries()) action.call(self, value, key, this);
    },
  };
  add(Map.prototype, each);
  add(Set.prototype, each);
  add(Map, {
    groupBy(items, action) {
      const groups = new Map();
      let at = 0;
      for (const item of items) {
        const key = action(item, at++), group = groups.get(key);
        if (group) group.push(item);
        else groups.set(key, [item]);
      }
      return groups;
    },
  });
  const keysOf = (other) => ({ [Symbol.iterator]: () => other.keys() });
  add(Set.prototype, {
    union(other) { return new Set([...this, ...keysOf(other)]); },
    intersection(other) { return new Set([...this].filter((item) => other.has(item))); },
    difference(other) { return new Set([...this].filter((item) => !other.has(item))); },
    symmetricDifference(other) {
      const result = new Set(this);
      for (const item of keysOf(other)) {
        if (this.has(item)) result.delete(item);
        else result.add(item);
      }
      return result;
    },
    isSubsetOf(other) { return [...this].every((item) => other.has(item)); },
    isSupersetOf(other) { return [...keysOf(other)].every((item) => this.has(item)); },
    isDisjointFrom(other) { return ![...this].some((item) => other.has(item)); },
  });
  $.kindOf = kind;
})
