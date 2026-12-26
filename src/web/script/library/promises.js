// Promises, and functions that wait for them.
(function ($) {
  "use strict";
  const { add, check } = $;
  // Pages may put their own things in place of these.
  const { Object, String, Symbol, Error, TypeError } = globalThis;
  const { next, throw: fail, return: stop } = Object.getOwnPropertyDescriptors($.generator);

  class Promise {
    constructor(action) {
      if (typeof action !== "function") {
        throw new TypeError(`Promise resolver ${String(action)} is not a function`);
      }
      const [resolve, reject] = $.becomePromise(this);
      try {
        action(resolve, reject);
      } catch (error) {
        reject(error);
      }
    }
  }
  $.basic("Promise", Promise.prototype);
  add(globalThis, { Promise });
  const isPromise = (value) => $.kind(value) === "Promise";

  // The promise and what decides about it.
  const open = (maker) => {
    const result = {};
    result.promise = new maker((resolve, reject) => {
      result.resolve = resolve;
      result.reject = reject;
    });
    return result;
  };
  // Goes over many promises. "action" gets each of them with its number.
  const many = (maker, items, start, action) => {
    const all = open(maker);
    try {
      let count = 0;
      for (const item of items) action(maker.resolve(item), count++, all);
      start(count, all);
    } catch (error) {
      all.reject(error);
    }
    return all.promise;
  };

  add(Promise.prototype, {
    then: $.then,
    catch(action) { return this.then(undefined, action); },
    finally(action) {
      if (typeof action !== "function") return this.then(action, action);
      const maker = this.constructor || Promise;
      return this.then(
        (value) => maker.resolve(action()).then(() => value),
        (error) => maker.resolve(action()).then(() => { throw error; }),
      );
    },
    [Symbol.toStringTag]: "Promise",
  });
  add(Promise, {
    resolve(value) {
      if (isPromise(value) && value.constructor === this) return value;
      const { promise, resolve } = open(this);
      resolve(value);
      return promise;
    },
    reject(error) {
      const { promise, reject } = open(this);
      reject(error);
      return promise;
    },
    withResolvers() { return open(this); },
    try(action, ...given) { return new this((resolve) => resolve(action(...given))); },
    all(items) {
      const values = [];
      let left = 0;
      return many(this, items, (count, all) => {
        if (count === 0) all.resolve(values);
      }, (promise, at, all) => {
        left++;
        values[at] = undefined;
        promise.then((value) => {
          values[at] = value;
          if (--left === 0) all.resolve(values);
        }, all.reject);
      });
    },
    allSettled(items) {
      const results = [];
      let left = 0;
      return many(this, items, (count, all) => {
        if (count === 0) all.resolve(results);
      }, (promise, at, all) => {
        left++;
        const end = (result) => {
          results[at] = result;
          if (--left === 0) all.resolve(results);
        };
        promise.then(
          (value) => end({ status: "fulfilled", value }),
          (reason) => end({ status: "rejected", reason }),
        );
      });
    },
    race(items) {
      return many(this, items, () => {}, (promise, at, all) => {
        promise.then(all.resolve, all.reject);
      });
    },
    any(items) {
      const errors = [];
      let left = 0;
      const lose = (all) => all.reject(new AggregateError(errors, "All promises were rejected"));
      return many(this, items, (count, all) => {
        if (count === 0) lose(all);
      }, (promise, at, all) => {
        left++;
        promise.then(all.resolve, (error) => {
          errors[at] = error;
          if (--left === 0) lose(all);
        });
      });
    },
    get [Symbol.species]() { return this; },
  });

  class AggregateError extends Error {
    constructor(errors, message, options) {
      super(message, options);
      add(this, { errors: [...errors] });
    }
  }
  add(AggregateError.prototype, { name: "AggregateError" });
  class EvalError extends Error {}
  add(EvalError.prototype, { name: "EvalError" });
  class URIError extends Error {}
  add(URIError.prototype, { name: "URIError" });
  add(globalThis, { AggregateError, EvalError, URIError });

  // Generators that wait. The engine runs them like usual ones, and says with an
  // answer where "done" is nothing that it waits for a promise.
  const [goOn, throwIn, end] = [next.value, fail.value, stop.value];
  const run = (generator, wishes) => {
    const step = (how, value) => {
      let answer;
      try {
        answer = how.call(generator, value);
      } catch (error) {
        return finish("reject", error);
      }
      const { done } = answer;
      Promise.resolve(answer.value).then((value) => {
        if (done === null) step(goOn, value);
        else finish("resolve", { value, done });
      }, (error) => {
        if (done === true) finish("reject", error);
        else step(throwIn, error);
      });
    };
    const finish = (how, value) => {
      wishes.shift()[how](value);
      if (wishes.length > 0) step(wishes[0].how, wishes[0].value);
    };
    step(wishes[0].how, wishes[0].value);
  };
  $.helper("asyncGenerator", (generator, prototype) => {
    const wishes = [];
    const ask = (how, value) => {
      const wish = open(Promise);
      wish.how = how;
      wish.value = value;
      if (wishes.push(wish) === 1) run(generator, wishes);
      return wish.promise;
    };
    return add(Object.create(prototype), {
      next(value) { return ask(goOn, value); },
      throw(error) { return ask(throwIn, error); },
      return(value) { return ask(end, value); },
      [Symbol.asyncIterator]() { return this; },
      [Symbol.iterator]: undefined,
      [Symbol.toStringTag]: "AsyncGenerator",
    });
  });
  // Lets "for await" go over usual things.
  $.helper("asyncFrom", (iterator) => {
    const wait = (answer) => Promise.resolve(answer.value).then((value) => ({ value, done: answer.done }));
    return {
      async next(value) { return wait(iterator.next(value)); },
      async return(value) {
        return iterator.return ? wait(iterator.return(value)) : { value, done: true };
      },
    };
  });
  $.check = check;
})
