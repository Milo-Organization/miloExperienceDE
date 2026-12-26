// Addresses, and everything that asks servers.
(function ($) {
  "use strict";
  const { add, page, fire } = $;
  // Pages may put their own things in place of these.
  const { Object, String, Boolean, Symbol, JSON, TypeError, Date, Promise, Map, Uint8Array, ArrayBuffer,
    parseInt } = globalThis;

  const encode = (text) => encodeURIComponent(text).replace(/%20/g, "+")
    .replace(/[!'()~]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase());
  const decode = (text) => {
    text = text.replace(/\+/g, " ");
    try {
      return decodeURIComponent(text);
    } catch {
      return text;
    }
  };
  class URLSearchParams {
    #list = [];
    #tell = null;
    constructor(from = "", tell = null) {
      if (typeof from === "object" && from !== null) {
        if (typeof from[Symbol.iterator] === "function") {
          for (const [name, value] of from) this.#list.push([String(name), String(value)]);
        } else for (const name of Object.keys(from)) this.#list.push([name, String(from[name])]);
      } else this.#read(String(from));
      if (typeof tell === "function") this.#tell = tell;
    }
    #read(text) {
      this.#list = [];
      for (const part of text.replace(/^\?/, "").split("&")) {
        if (!part) continue;
        const at = part.indexOf("=");
        this.#list.push(at < 0 ? [decode(part), ""] : [decode(part.slice(0, at)), decode(part.slice(at + 1))]);
      }
    }
    #changed() { if (this.#tell) this.#tell(this.toString()); }
    get size() { return this.#list.length; }
    append(name, value) {
      this.#list.push([String(name), String(value)]);
      this.#changed();
    }
    delete(name, value) {
      this.#list = this.#list.filter(([one, own]) => one !== String(name) || (value !== undefined && own !== String(value)));
      this.#changed();
    }
    get(name) { return this.#list.find(([one]) => one === String(name))?.[1] ?? null; }
    getAll(name) { return this.#list.filter(([one]) => one === String(name)).map(([, value]) => value); }
    has(name, value) {
      return this.#list.some(([one, own]) => one === String(name) && (value === undefined || own === String(value)));
    }
    set(name, value) {
      const at = this.#list.findIndex(([one]) => one === String(name));
      if (at < 0) this.#list.push([String(name), String(value)]);
      else {
        this.#list[at][1] = String(value);
        this.#list = this.#list.filter(([one], place) => place <= at || one !== String(name));
      }
      this.#changed();
    }
    sort() {
      this.#list.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
      this.#changed();
    }
    forEach(action, self) { for (const [name, value] of this.#list) action.call(self, value, name, this); }
    *entries() { for (const [name, value] of this.#list) yield [name, value]; }
    *keys() { for (const [name] of this.#list) yield name; }
    *values() { for (const [, value] of this.#list) yield value; }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return this.#list.map(([name, value]) => `${encode(name)}=${encode(value)}`).join("&"); }
  }

  const usual = { "http:": "80", "https:": "443", "ws:": "80", "wss:": "443", "ftp:": "21", "file:": "" };
  const blobs = new Map();
  class URL {
    #protocol; #user; #password; #host; #port; #path; #search; #hash; #hasHost; #query = null;
    constructor(address, base) {
      const parts = page.takeApart(address, base === undefined ? undefined : String(base));
      if (!parts) throw new TypeError(`Failed to construct 'URL': Invalid URL`);
      this.#take(parts);
    }
    #take(parts) {
      [this.#protocol, this.#user, this.#password, this.#host, this.#port, this.#path, this.#search, this.#hash,
        this.#hasHost] = parts;
    }
    static canParse(address, base) { return page.takeApart(address, base) !== null; }
    static parse(address, base) { return URL.canParse(address, base) ? new URL(address, base) : null; }
    static createObjectURL(blob) {
      const address = `blob:${location.origin}/${crypto.randomUUID()}`;
      if ($.isStream(blob)) {
        $.keepStream(address, blob);
        return address;
      }
      blobs.set(address, blob);
      if (/script|^$/.test(blob.type)) page.keepScript(address, blob.bytesNow);
      if (/^audio|^video|octet-stream|^$/.test(blob.type)) page.keepSound(address, blob.bytesNow);
      return address;
    }
    static revokeObjectURL(address) {
      blobs.delete(address);
      $.forgetStream(String(address));
      page.keepScript(String(address));
      page.keepSound(String(address));
    }
    get href() {
      const user = this.#user || this.#password ? `${this.#user}${this.#password ? ":" + this.#password : ""}@` : "";
      const host = this.#hasHost ? `//${user}${this.host}` : "";
      return this.#protocol + host + this.#path + (this.#search === null ? "" : `?${this.#search}`)
        + (this.#hash === null ? "" : `#${this.#hash}`);
    }
    set href(value) {
      const parts = page.takeApart(value);
      if (!parts) throw new TypeError("Failed to set the 'href' property on 'URL': Invalid URL");
      this.#take(parts);
      this.#query = null;
    }
    // Reads the whole address again with one part changed.
    #with(change) {
      const parts = page.takeApart(change);
      if (parts) this.#take(parts);
    }
    get origin() {
      if (this.#protocol === "blob:") return URL.canParse(this.#path) ? new URL(this.#path).origin : "null";
      return this.#protocol in usual && this.#protocol !== "file:" ? `${this.#protocol}//${this.host}` : "null";
    }
    get protocol() { return this.#protocol; }
    set protocol(value) { this.#with(`${String(value).replace(/:.*$/, "")}:${this.href.slice(this.#protocol.length)}`); }
    get username() { return this.#user; }
    set username(value) { this.#user = encodeURIComponent(value); }
    get password() { return this.#password; }
    set password(value) { this.#password = encodeURIComponent(value); }
    get host() { return this.#host + (this.#port ? `:${this.#port}` : ""); }
    set host(value) {
      const [, host, port] = /^([^/?#:]*|\[[^\]]*\])(?::(\d*))?/.exec(String(value));
      if (!host) return;
      this.#host = host.toLowerCase();
      if (port !== undefined) this.port = port;
    }
    get hostname() { return this.#host; }
    set hostname(value) { if (value) this.#host = String(value).toLowerCase(); }
    get port() { return this.#port; }
    set port(value) {
      const text = String(value);
      this.#port = text === "" || text === usual[this.#protocol] ? "" : String(parseInt(text, 10) || "");
    }
    get pathname() { return this.#path; }
    set pathname(value) {
      const text = String(value).replace(/\?/g, "%3F").replace(/#/g, "%23");
      const parts = page.takeApart(`${this.#protocol}//x${text.startsWith("/") ? "" : "/"}${text}`);
      if (parts) this.#path = parts[5];
    }
    get search() { return this.#search ? `?${this.#search}` : ""; }
    set search(value) {
      const text = String(value).replace(/^\?/, "");
      this.#search = text === "" ? null : page.takeApart(`http://x/?${text.replace(/#/g, "%23")}`)[6];
      this.#query = null;
    }
    get hash() { return this.#hash ? `#${this.#hash}` : ""; }
    set hash(value) {
      const text = String(value).replace(/^#/, "");
      this.#hash = text === "" ? null : page.takeApart(`http://x/#${text}`)[7];
    }
    get searchParams() {
      this.#query ??= new URLSearchParams(this.#search ?? "", (text) => { this.#search = text || null; });
      return this.#query;
    }
    toString() { return this.href; }
    toJSON() { return this.href; }
  }
  // A whole address for one in an attribute.
  $.whole = (text) => {
    text = String(text);
    const parts = page.takeApart(text, page.base());
    return parts ? new URL(text, page.base()).href : text;
  };

  const bytesOf = (value) => (value instanceof ArrayBuffer
    ? new Uint8Array(value) : new Uint8Array(value.buffer, value.byteOffset, value.byteLength));
  class Blob {
    #bytes;
    constructor(parts = [], options = {}) {
      const all = [];
      for (const part of parts) {
        if (part instanceof Blob) all.push(part.#bytes);
        else if (part instanceof ArrayBuffer || ArrayBuffer.isView(part)) all.push(bytesOf(part).slice());
        else all.push($.toBytes(String(part)));
      }
      if (all.length === 1) this.#bytes = all[0];
      else {
        this.#bytes = new Uint8Array(all.reduce((size, one) => size + one.length, 0));
        let at = 0;
        for (const one of all) {
          this.#bytes.set(one, at);
          at += one.length;
        }
      }
      add(this, { type: String(options.type ?? "").toLowerCase() });
    }
    get size() { return this.#bytes.length; }
    get bytesNow() { return this.#bytes; }
    slice(start = 0, end = this.size, type = "") { return new Blob([this.#bytes.slice(start, end)], { type }); }
    async text() { return $.toText(this.#bytes); }
    async arrayBuffer() { return this.#bytes.slice().buffer; }
    async bytes() { return this.#bytes.slice(); }
    stream() { return streamOf(this.#bytes); }
  }
  class File extends Blob {
    constructor(parts, name, options = {}) {
      super(parts, options);
      add(this, { name: String(name), lastModified: options.lastModified ?? Date.now(), webkitRelativePath: "" });
    }
  }
  class FileReader extends EventTarget {
    constructor() {
      super();
      add(this, { readyState: 0, result: null, error: null });
    }
    #read(blob, turn) {
      this.readyState = 1;
      setTimeout(() => {
        this.result = turn(blob.bytesNow);
        this.readyState = 2;
        const options = { loaded: blob.size, total: blob.size, lengthComputable: true };
        fire(this, "ProgressEvent", "load", options);
        fire(this, "ProgressEvent", "loadend", options);
      }, 0);
    }
    readAsText(blob) { this.#read(blob, (bytes) => $.toText(bytes)); }
    readAsArrayBuffer(blob) { this.#read(blob, (bytes) => bytes.slice().buffer); }
    readAsDataURL(blob) { this.#read(blob, (bytes) => `data:${blob.type || "application/octet-stream"};base64,${btoa(latin(bytes))}`); }
    readAsBinaryString(blob) { this.#read(blob, latin); }
    abort() {}
  }
  add(FileReader, { EMPTY: 0, LOADING: 1, DONE: 2 });
  $.handlers(FileReader.prototype, "load loadend loadstart progress error abort");
  const latin = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at += 4096) text += String.fromCharCode(...bytes.subarray(at, at + 4096));
    return text;
  };

  class FormData {
    #list = [];
    constructor(form, by) {
      if (form) {
        const answers = page.answers.call(form, by);
        for (let at = 0; at < answers.length; at += 2) this.#list.push([answers[at], answers[at + 1]]);
        fire(form, "FormDataEvent", "formdata", { formData: this, bubbles: true });
      }
    }
    #value(value, name) {
      if (!(value instanceof Blob)) return String(value);
      return value instanceof File && name === undefined ? value : new File([value], name ?? "blob", { type: value.type });
    }
    append(name, value, file) { this.#list.push([String(name), this.#value(value, file)]); }
    delete(name) { this.#list = this.#list.filter(([one]) => one !== String(name)); }
    get(name) { return this.#list.find(([one]) => one === String(name))?.[1] ?? null; }
    getAll(name) { return this.#list.filter(([one]) => one === String(name)).map(([, value]) => value); }
    has(name) { return this.#list.some(([one]) => one === String(name)); }
    set(name, value, file) {
      const at = this.#list.findIndex(([one]) => one === String(name));
      const entry = [String(name), this.#value(value, file)];
      if (at < 0) this.#list.push(entry);
      else {
        this.#list = this.#list.filter(([one], place) => place <= at || one !== String(name));
        this.#list[at] = entry;
      }
    }
    forEach(action, self) { for (const [name, value] of this.#list) action.call(self, value, name, this); }
    *entries() { yield* this.#list.map((one) => [...one]); }
    *keys() { for (const [name] of this.#list) yield name; }
    *values() { for (const [, value] of this.#list) yield value; }
    [Symbol.iterator]() { return this.entries(); }
  }

  // Bytes that come one piece after the other.
  class ReadableStreamDefaultReader {
    constructor(stream) {
      if (stream.reader) throw new TypeError("The stream is already locked");
      add(this, { stream });
      stream.reader = this;
      add(this, { closed: stream.finished.promise });
    }
    read() { return this.stream.take(); }
    cancel(reason) { return this.stream.end(reason); }
    releaseLock() { this.stream.reader = null; }
  }
  class ReadableStream {
    constructor(source = {}) {
      const finished = Promise.withResolvers();
      finished.promise.catch(() => {});
      add(this, { reader: null, source, waiting: [], ready: [], isOver: false, problem: null, isPulling: false, finished });
      const stream = this;
      add(this, {
        controller: {
          get desiredSize() { return stream.isOver ? 0 : 1 - stream.ready.length; },
          enqueue(value) {
            if (stream.waiting.length > 0) stream.waiting.shift().resolve({ value, done: false });
            else stream.ready.push(value);
          },
          close() {
            stream.isOver = true;
            stream.finished.resolve();
            for (const one of stream.waiting.splice(0)) one.resolve({ value: undefined, done: true });
          },
          error(error) {
            stream.isOver = true;
            stream.problem = { error };
            stream.finished.reject(error);
            for (const one of stream.waiting.splice(0)) one.reject(error);
          },
          byobRequest: null,
        },
      });
      add(this, { started: Promise.resolve(source.start ? source.start(this.controller) : undefined) });
      this.started.catch((error) => this.controller.error(error));
    }
    get locked() { return this.reader !== null; }
    getReader() { return new ReadableStreamDefaultReader(this); }
    take() {
      if (this.ready.length > 0) return Promise.resolve({ value: this.ready.shift(), done: false });
      if (this.problem) return Promise.reject(this.problem.error);
      if (this.isOver) return Promise.resolve({ value: undefined, done: true });
      const wish = Promise.withResolvers();
      this.waiting.push(wish);
      this.pull();
      return wish.promise;
    }
    async pull() {
      if (this.isPulling || !this.source.pull) return;
      this.isPulling = true;
      try {
        await this.started;
        while (this.waiting.length > 0 && !this.isOver) await this.source.pull(this.controller);
      } catch (error) {
        this.controller.error(error);
      }
      this.isPulling = false;
    }
    async end(reason) {
      this.isOver = true;
      this.ready.length = 0;
      for (const one of this.waiting.splice(0)) one.resolve({ value: undefined, done: true });
      if (this.source.cancel) await this.source.cancel(reason);
    }
    cancel(reason) { return this.end(reason); }
    tee() {
      const reader = this.getReader(), copies = [];
      let isReading = false;
      const pull = async () => {
        if (isReading) return;
        isReading = true;
        const { value, done } = await reader.read();
        isReading = false;
        for (const copy of copies) if (done) copy.controller.close(); else copy.controller.enqueue(value);
      };
      copies.push(new ReadableStream({ pull }), new ReadableStream({ pull }));
      return copies;
    }
    async pipeTo(to) {
      const writer = to.getWriter();
      for await (const value of this) await writer.write(value);
      await writer.close();
    }
    pipeThrough({ readable, writable }) {
      this.pipeTo(writable).catch(() => {});
      return readable;
    }
    async *[Symbol.asyncIterator]() {
      const reader = this.getReader();
      for (;;) {
        const { value, done } = await reader.read();
        if (done) return;
        yield value;
      }
    }
    values() { return this[Symbol.asyncIterator](); }
  }
  class WritableStream {
    constructor(sink = {}) {
      add(this, { sink, locked: false });
      add(this, { started: Promise.resolve(sink.start?.({ error() {} })) });
    }
    getWriter() {
      const { sink, started } = this;
      let last = started;
      const next = (action) => (last = last.then(action));
      return {
        ready: Promise.resolve(), closed: Promise.resolve(), desiredSize: 1,
        write: (value) => next(() => sink.write?.(value)), close: () => next(() => sink.close?.()),
        abort: (reason) => next(() => sink.abort?.(reason)), releaseLock() {},
      };
    }
  }
  class TransformStream {
    constructor(change = {}) {
      let out;
      const readable = new ReadableStream({ start(controller) { out = controller; } });
      const controller = {
        enqueue: (value) => out.enqueue(value), terminate: () => out.close(), error: (error) => out.error(error),
      };
      const writable = new WritableStream({
        start: () => change.start?.(controller),
        write: (value) => (change.transform ? change.transform(value, controller) : out.enqueue(value)),
        close: async () => {
          await change.flush?.(controller);
          out.close();
        },
      });
      add(this, { readable, writable });
    }
  }
  class TextDecoderStream extends TransformStream {
    constructor(name) {
      const decoder = new TextDecoder(name);
      super({ transform(value, controller) { controller.enqueue(decoder.decode(value, { stream: true })); } });
    }
  }
  class TextEncoderStream extends TransformStream {
    constructor() { super({ transform(value, controller) { controller.enqueue($.toBytes(value)); } }); }
  }
  const streamOf = (bytes) => new ReadableStream({
    start(controller) {
      if (bytes.length > 0) controller.enqueue(bytes);
      controller.close();
    },
  });

  const cleanName = (name) => {
    name = String(name).toLowerCase();
    if (!/^[!#$%&'*+\-.^_`|~\w]+$/.test(name)) throw new TypeError("Invalid header name");
    return name;
  };
  class Headers {
    #all = new Map();
    constructor(from) {
      if (!from) return;
      const pairs = typeof from[Symbol.iterator] === "function" ? from : Object.entries(from);
      for (const [name, value] of pairs) this.append(name, value);
    }
    append(name, value) {
      name = cleanName(name);
      value = String(value).trim();
      this.#all.set(name, this.#all.has(name) ? `${this.#all.get(name)}, ${value}` : value);
    }
    delete(name) { this.#all.delete(cleanName(name)); }
    get(name) { return this.#all.get(cleanName(name)) ?? null; }
    has(name) { return this.#all.has(cleanName(name)); }
    set(name, value) { this.#all.set(cleanName(name), String(value).trim()); }
    getSetCookie() { return []; }
    forEach(action, self) { for (const [name, value] of this) action.call(self, value, name, this); }
    *entries() { yield* [...this.#all].sort(([a], [b]) => (a < b ? -1 : 1)); }
    *keys() { for (const [name] of this.entries()) yield name; }
    *values() { for (const [, value] of this.entries()) yield value; }
    [Symbol.iterator]() { return this.entries(); }
  }

  // What gets sent, as bytes, and what kind of thing it is.
  const pack = (body) => {
    if (body === null || body === undefined) return [null, null];
    if (body instanceof URLSearchParams) return [$.toBytes(body.toString()), "application/x-www-form-urlencoded;charset=UTF-8"];
    if (body instanceof Blob) return [body.bytesNow, body.type || null];
    if (body instanceof ArrayBuffer || ArrayBuffer.isView(body)) return [bytesOf(body).slice(), null];
    if (body instanceof FormData) {
      const line = "----WebForm" + crypto.randomUUID().replace(/-/g, "");
      const quote = (text) => text.replace(/"/g, "%22").replace(/\r?\n/g, "%0D%0A");
      const parts = [];
      for (const [name, value] of body) {
        parts.push(`--${line}\r\nContent-Disposition: form-data; name="${quote(name)}"`);
        if (typeof value === "string") parts.push(`\r\n\r\n${value}\r\n`);
        else parts.push(`; filename="${quote(value.name)}"\r\nContent-Type: ${value.type || "application/octet-stream"}\r\n\r\n`, value, "\r\n");
      }
      parts.push(`--${line}--\r\n`);
      return [new Blob(parts).bytesNow, `multipart/form-data; boundary=${line}`];
    }
    return [$.toBytes(String(body)), "text/plain;charset=UTF-8"];
  };
  const nothing = new Uint8Array(0);
  const withBody = {
    bytesOnce() {
      if (this.wasRead) return Promise.reject(new TypeError("body stream already read"));
      add(this, { wasRead: true });
      const { stream } = this;
      if (!stream) return Promise.resolve(this.own ?? nothing);
      return (async () => {
        const parts = [];
        for await (const part of stream) parts.push(typeof part === "string" ? $.toBytes(part) : part);
        return new Blob(parts).bytesNow;
      })();
    },
    text() { return this.bytesOnce().then((bytes) => $.toText(bytes).replace(/^\uFEFF/, "")); },
    json() { return this.text().then((text) => JSON.parse(text)); },
    arrayBuffer() { return this.bytesOnce().then((bytes) => bytes.slice().buffer); },
    bytes() { return this.bytesOnce().then((bytes) => bytes.slice()); },
    blob() { return this.bytesOnce().then((bytes) => new Blob([bytes], { type: this.headers.get("content-type") ?? "" })); },
    async formData() {
      const data = new FormData();
      for (const [name, value] of new URLSearchParams(await this.text())) data.append(name, value);
      return data;
    },
    get bodyUsed() { return this.wasRead; },
    get body() {
      if (!this.stream) {
        if (this.own === null) return null;
        add(this, { stream: streamOf(this.own) });
      }
      return this.stream;
    },
  };
  const setBody = (to, body, headers) => {
    if (body instanceof ReadableStream) {
      add(to, { own: nothing, stream: body, wasRead: false });
      return;
    }
    const [bytes, kind] = pack(body);
    if (kind && !headers.has("content-type")) headers.set("content-type", kind);
    add(to, { own: bytes, stream: null, wasRead: false });
  };
  class Request {
    // Pages can cover the values that everyone sees, but what gets sent is this.
    #is;
    constructor(from, options = {}) {
      const old = from instanceof Request ? from.#is : null;
      const method = String(options.method ?? old?.method ?? "GET");
      const headers = new Headers(options.headers ?? old?.headers);
      this.#is = {
        url: old ? old.url : $.whole(from), headers,
        method: /^(get|head|post|put|delete|options|patch)$/i.test(method) ? method.toUpperCase() : method,
        mode: options.mode ?? old?.mode ?? "cors", credentials: options.credentials ?? old?.credentials ?? "same-origin",
        cache: options.cache ?? old?.cache ?? "default", redirect: options.redirect ?? old?.redirect ?? "follow",
        referrer: options.referrer ?? old?.referrer ?? "about:client", integrity: options.integrity ?? old?.integrity ?? "",
        keepalive: Boolean(options.keepalive ?? old?.keepalive), destination: "",
        referrerPolicy: options.referrerPolicy ?? old?.referrerPolicy ?? "",
        signal: options.signal ?? old?.signal ?? new AbortController().signal,
      };
      const hasBody = options.body !== undefined && options.body !== null;
      if (hasBody && /^(GET|HEAD)$/.test(this.#is.method)) {
        throw new TypeError("Request with GET/HEAD method cannot have body.");
      }
      if (hasBody || !old) {
        setBody(this, options.body, headers);
        return;
      }
      // The body goes over to the new one.
      if (from.wasRead) throw new TypeError("Cannot construct a Request with a Request object that has already been used.");
      setBody(this, from.stream ?? from.own, headers);
      if (from.stream || from.own) add(from, { wasRead: true });
    }
    clone() {
      if (this.wasRead) throw new TypeError("Request body is already used");
      const { stream, own } = this;
      let body = own;
      if (stream) {
        const [one, two] = stream.tee();
        add(this, { stream: one });
        body = two;
      }
      const copy = new Request(this.#is.url, { ...this.#is });
      setBody(copy, body, copy.#is.headers);
      return copy;
    }
    static inside(request) { return request.#is; }
    get url() { return this.#is.url; }
    get method() { return this.#is.method; }
    get headers() { return this.#is.headers; }
    get mode() { return this.#is.mode; }
    get credentials() { return this.#is.credentials; }
    get cache() { return this.#is.cache; }
    get redirect() { return this.#is.redirect; }
    get referrer() { return this.#is.referrer; }
    get referrerPolicy() { return this.#is.referrerPolicy; }
    get integrity() { return this.#is.integrity; }
    get keepalive() { return this.#is.keepalive; }
    get destination() { return this.#is.destination; }
    get signal() { return this.#is.signal; }
  }
  const { inside } = Request;
  delete Request.inside;
  add(Request.prototype, withBody);
  class Response {
    constructor(body = null, options = {}) {
      const { status = 200, statusText = "", headers } = options;
      add(this, {
        status, statusText: String(statusText), headers: new Headers(headers), type: "default", url: "", redirected: false,
        ok: status >= 200 && status < 300,
      });
      setBody(this, body, this.headers);
    }
    clone() {
      if (this.wasRead) throw new TypeError("Response body is already used");
      const { status, statusText, headers, type, url, redirected } = this;
      let body = this.own;
      if (this.stream) {
        const [one, two] = this.stream.tee();
        add(this, { stream: one });
        body = two;
      }
      const copy = new Response(body, { status: status || 200, statusText, headers });
      return add(copy, { type, url, redirected, status, ok: this.ok });
    }
    static error() { return add(new Response(), { type: "error", status: 0, ok: false }); }
    static redirect(address, status = 302) { return new Response(null, { status, headers: { location: $.whole(address) } }); }
    static json(value, options = {}) {
      const headers = new Headers(options.headers);
      if (!headers.has("content-type")) headers.set("content-type", "application/json");
      return new Response(JSON.stringify(value), { ...options, headers });
    }
  }
  add(Response.prototype, withBody);

  // Asks a server, or answers right here if the address already has it all.
  const waiting = new Map();
  const ask = (method, address, headers, body, how, gives, given) => {
    const { promise, resolve, reject } = given ?? Promise.withResolvers();
    const fail = () => {
      reject(new TypeError("Failed to fetch"));
      return { promise };
    };
    if (address.startsWith("data:")) {
      const found = /^data:([^,]*?)(;base64)?,(.*)$/s.exec(address.replace(/#.*$/, ""));
      if (!found) return fail();
      const text = unescape(found[3]);
      const bytes = found[2] ? Uint8Array.from(atob(text), (c) => c.charCodeAt(0)) : Uint8Array.from(text, (c) => c.charCodeAt(0));
      resolve({ status: 200, statusText: "OK", url: address, headers: ["content-type", found[1] || "text/plain;charset=US-ASCII"], bytes });
      return { promise };
    }
    if (address.startsWith("blob:")) {
      const blob = blobs.get(address);
      if (!blob) return fail();
      resolve({ status: 200, statusText: "OK", url: address, headers: ["content-type", blob.type], bytes: blob.bytesNow });
      return { promise };
    }
    let id;
    try {
      id = page.send(method, address, [...headers].flat(), body, how, gives);
    } catch {
      return fail();
    }
    waiting.set(id, { resolve, reject });
    return {
      promise,
      stop() {
        waiting.delete(id);
        page.stop(id);
      },
    };
  };
  $.helper("answer", (id, status, statusText, url, headers, bytes) => {
    const wait = waiting.get(id);
    waiting.delete(id);
    if (!wait) return;
    if (status === null) wait.reject(new TypeError(`Failed to fetch: ${statusText}`));
    else wait.resolve({ status, statusText, url, headers, bytes });
  });
  const pairs = (list) => {
    const all = [];
    for (let at = 0; at + 1 < list.length; at += 2) all.push([list[at], list[at + 1]]);
    return all;
  };
  const fetch = async function fetch(from, options) {
    const request = new Request(from, options);
    const { signal, method, url, headers, mode, credentials } = inside(request);
    if (signal) signal.throwIfAborted();
    const body = request.stream ? await request.bytesOnce() : request.own;
    const { promise, stop } = ask(method, url, headers, body, mode, credentials);
    const answer = await (signal ? new Promise((resolve, reject) => {
      signal.addEventListener("abort", () => {
        if (stop) stop();
        reject(signal.reason);
      }, { once: true });
      promise.then(resolve, reject);
    }) : promise);
    const hasNothing = [101, 204, 205, 304].includes(answer.status);
    const response = new Response(hasNothing ? null : answer.bytes, {
      status: answer.status, statusText: answer.statusText, headers: pairs(answer.headers),
    });
    const isHere = page.takeApart(answer.url) && new URL(answer.url).origin === location.origin;
    if (mode === "no-cors" && !isHere) {
      return add(new Response(null), { type: "opaque", status: 0, ok: false });
    }
    const plain = (address) => address.replace(/#.*$/, "");
    return add(response, { type: isHere ? "basic" : "cors", url: answer.url, redirected: plain(answer.url) !== plain(url) });
  };

  class XMLHttpRequestEventTarget extends EventTarget {}
  $.handlers(XMLHttpRequestEventTarget.prototype, "abort error load loadend loadstart progress timeout");
  class XMLHttpRequest extends XMLHttpRequestEventTarget {
    #method; #address; #headers; #answer = null; #stop = null; #number = 0; #isWaiting = true; #kind = null;
    constructor() {
      super();
      add(this, { readyState: 0, status: 0, statusText: "", responseURL: "", responseType: "", timeout: 0,
        withCredentials: false, upload: new XMLHttpRequestEventTarget() });
    }
    #go(state) {
      this.readyState = state;
      fire(this, "Event", "readystatechange");
    }
    open(method, address, isWaiting = true) {
      this.abort();
      this.#method = String(method).toUpperCase();
      this.#address = $.whole(address);
      this.#headers = new Headers();
      this.#isWaiting = isWaiting;
      this.#answer = null;
      Object.assign(this, { status: 0, statusText: "", responseURL: "" });
      this.#go(1);
    }
    setRequestHeader(name, value) {
      if (this.readyState !== 1) throw new DOMException("The object's state must be OPENED.", "InvalidStateError");
      this.#headers.append(name, value);
    }
    overrideMimeType(kind) { this.#kind = kind; }
    send(body = null) {
      if (this.readyState !== 1) throw new DOMException("The object's state must be OPENED.", "InvalidStateError");
      const [bytes, kind] = pack(/^(GET|HEAD)$/.test(this.#method) ? null : body);
      if (kind && !this.#headers.has("content-type")) this.#headers.set("content-type", kind);
      const number = ++this.#number;
      const end = (kind) => {
        if (number !== this.#number) return;
        this.#number++;
        this.#stop = null;
        this.#go(4);
        const size = this.#answer ? this.#answer.bytes.length : 0;
        const options = { loaded: size, total: size, lengthComputable: size > 0 };
        fire(this, "ProgressEvent", kind, options);
        fire(this, "ProgressEvent", "loadend", options);
      };
      const take = (answer) => {
        if (number !== this.#number) return;
        this.#answer = { ...answer, headers: new Headers(pairs(answer.headers)) };
        Object.assign(this, { status: answer.status, statusText: answer.statusText, responseURL: answer.url });
        this.#go(2);
        if (number !== this.#number) return;
        this.#go(3);
        const size = answer.bytes.length;
        fire(this, "ProgressEvent", "progress", { loaded: size, total: size, lengthComputable: size > 0 });
        end("load");
      };
      // A script that does not want to wait stops here until the answer is there.
      let isOver = false, problem = null, result = null;
      const direct = this.#isWaiting ? undefined : {
        promise: null,
        resolve(answer) { [isOver, result] = [true, answer]; },
        reject(error) { [isOver, problem] = [true, error]; },
      };
      const { promise, stop } = ask(this.#method, this.#address, this.#headers, bytes, "cors",
        this.withCredentials ? "include" : "same-origin", direct);
      this.#stop = stop;
      if (direct) {
        while (!isOver && page.pause(true));
        if (result) take(result);
        else end("error");
        if (problem) throw new DOMException("A network error occurred.", "NetworkError");
        return;
      }
      if (this.timeout > 0) {
        setTimeout(() => {
          if (number !== this.#number) return;
          if (stop) stop();
          end("timeout");
        }, this.timeout);
      }
      fire(this, "ProgressEvent", "loadstart");
      promise.then(take, () => end("error"));
    }
    abort() {
      if (this.#stop) this.#stop();
      this.#stop = null;
      const wasOn = this.readyState > 0 && this.readyState < 4 && this.#answer === null && this.#number > 0;
      this.#number++;
      if (wasOn) {
        fire(this, "ProgressEvent", "abort");
        fire(this, "ProgressEvent", "loadend");
      }
      this.readyState = 0;
    }
    getResponseHeader(name) { return this.#answer ? this.#answer.headers.get(name) : null; }
    getAllResponseHeaders() {
      return this.#answer ? [...this.#answer.headers].map(([name, value]) => `${name}: ${value}\r\n`).join("") : "";
    }
    get responseText() {
      if (this.responseType !== "" && this.responseType !== "text") {
        throw new DOMException("The value is only accessible if the object's 'responseType' is '' or 'text'.", "InvalidStateError");
      }
      return this.#text();
    }
    #text() {
      if (!this.#answer) return "";
      this.#answer.text ??= $.toText(this.#answer.bytes);
      return this.#answer.text;
    }
    get response() {
      if (this.responseType === "" || this.responseType === "text") return this.#text();
      if (!this.#answer || this.readyState !== 4) return null;
      const answer = this.#answer;
      switch (this.responseType) {
        case "json":
          if (answer.json === undefined) {
            try {
              answer.json = JSON.parse(this.#text());
            } catch {
              answer.json = null;
            }
          }
          return answer.json;
        case "arraybuffer": return (answer.buffer ??= answer.bytes.slice().buffer);
        case "blob": return (answer.blob ??= new Blob([answer.bytes], { type: this.#kind ?? answer.headers.get("content-type") ?? "" }));
        case "document": return (answer.document ??= $.readPage(this.#text()));
        default: return null;
      }
    }
    get responseXML() { return this.#answer ? (this.#answer.xml ??= $.readXml(this.#text() || " ")) : null; }
  }
  const steps = { UNSENT: 0, OPENED: 1, HEADERS_RECEIVED: 2, LOADING: 3, DONE: 4 };
  add(XMLHttpRequest, steps);
  add(XMLHttpRequest.prototype, steps);
  $.handlers(XMLHttpRequest.prototype, "readystatechange");

  // Two ends that send each other messages.
  class MessagePort extends EventTarget {
    postMessage(data) {
      const copy = structuredClone(data), to = this.other;
      if (to) setTimeout(() => fire(to, "MessageEvent", "message", { data: copy }), 0);
    }
    start() {}
    close() { add(this, { other: null }); }
  }
  $.handlers(MessagePort.prototype, "message messageerror close");
  class MessageChannel {
    constructor() {
      const [port1, port2] = [new MessagePort(), new MessagePort()];
      add(port1, { other: port2 });
      add(port2, { other: port1 });
      Object.assign(this, { port1, port2 });
    }
  }
  class BroadcastChannel extends EventTarget {
    constructor(name) {
      super();
      add(this, { name: String(name) });
    }
    postMessage() {}
    close() {}
  }
  $.handlers(BroadcastChannel.prototype, "message messageerror");

  // These do not work yet. They say so the way that they would without a network.
  const broken = (names, more) => {
    const made = class extends EventTarget {
      constructor(address) {
        super();
        add(this, { url: String(address), readyState: 0, bufferedAmount: 0, protocol: "", extensions: "", binaryType: "blob" });
        setTimeout(() => {
          this.readyState = 3;
          fire(this, "Event", "error");
          if (names.includes("close")) fire(this, "CloseEvent", "close", { code: 1006 });
        }, 0);
      }
      send() {}
      close() {}
      postMessage() {}
      terminate() {}
    };
    add(made, more);
    add(made.prototype, more);
    $.handlers(made.prototype, names);
    return made;
  };
  const WebSocket = broken("open message error close", { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
  const EventSource = broken("open message error", { CONNECTING: 0, OPEN: 1, CLOSED: 2 });
  const Worker = broken("message messageerror error", {});

  $.classes({
    URL, URLSearchParams, Blob, File, FileReader, FormData, Headers, Request, Response, ReadableStream,
    ReadableStreamDefaultReader, WritableStream, TransformStream, TextDecoderStream, TextEncoderStream,
    XMLHttpRequestEventTarget, XMLHttpRequest, MessagePort, MessageChannel, BroadcastChannel, WebSocket, EventSource,
    Worker,
  });
  add(globalThis, { fetch, webkitURL: URL });
  $.helper("import", (name, from) => page.import(String(name), from));
})
