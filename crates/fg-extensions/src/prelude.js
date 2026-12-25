// What an extension finds: `gfiles` and `console`. Everything goes through `ask`, which the program answers that started
// this process, after a look at what the extension may do.
(ask, language) => {
  const call = (name, about, body) => {
    const [answer, bytes] = ask(JSON.stringify(about === undefined ? name : { [name]: about }), body);
    const said = JSON.parse(answer);
    if ("No" in said) throw new Error(said.No);
    return { value: said.Here, bytes: new Uint8Array(bytes) };
  };
  const encode = (text) => {
    const escaped = unescape(encodeURIComponent(String(text).toWellFormed()));
    const bytes = new Uint8Array(escaped.length);
    for (let at = 0; at < escaped.length; at++) bytes[at] = escaped.charCodeAt(at);
    return bytes;
  };
  // Decoded here and not by the engine, which would throw at bytes that are no text.
  const decode = (bytes) => {
    let text = "";
    let at = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? 3 : 0;
    const part = [];
    while (at < bytes.length) {
      const first = bytes[at++];
      const more = first < 0x80 ? 0 : first >> 5 === 6 ? 1 : first >> 4 === 14 ? 2 : first >> 3 === 30 ? 3 : -1;
      let code = more < 0 ? 0xfffd : more ? first & (0x3f >> more) : first;
      for (let left = more; left > 0; left--) {
        if (at >= bytes.length || bytes[at] >> 6 !== 2) { code = 0xfffd; break; }
        code = (code << 6) | (bytes[at++] & 0x3f);
      }
      part.push(code > 0x10ffff ? 0xfffd : code);
      if (part.length === 4096) text += String.fromCodePoint(...part.splice(0));
    }
    return text + String.fromCodePoint(...part);
  };
  const base64 = (bytes) => {
    const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const out = [];
    for (let at = 0; at < bytes.length; at += 3) {
      const [a, b, c] = [bytes[at], bytes[at + 1], bytes[at + 2]];
      out.push(
        letters[a >> 2] +
          letters[((a & 3) << 4) | ((b ?? 0) >> 4)] +
          (b === undefined ? "=" : letters[((b & 15) << 2) | ((c ?? 0) >> 6)]) +
          (c === undefined ? "=" : letters[c & 63]),
      );
    }
    return out.join("");
  };
  const asBytes = (what) =>
    what instanceof Uint8Array ? what : what instanceof ArrayBuffer ? new Uint8Array(what) : encode(what);
  const told = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value}\n${value.stack ?? ""}`;
    try {
      return JSON.stringify(value) ?? String(value);
    } catch {
      return String(value);
    }
  };
  const log = (...values) => void call("Log", undefined, encode(values.map(told).join(" ")));

  globalThis.console = Object.freeze({ log, info: log, warn: log, error: log, debug: log });
  globalThis.gfiles = Object.freeze({
    language,
    read: (path, { most = null } = {}) => call("Read", { path, most }).bytes,
    readText: (path, options) => decode(gfiles.read(path, options)),
    list: (path) => call("List", path).value,
    write: (path, what) => call("Write", path, asBytes(what)).value,
    makeFolder: (path) => call("MakeFolder", path).value,
    rename: (path, name) => call("Rename", { path, name }).value,
    fetch: (url, { method = "GET", headers = {}, body } = {}) => {
      const about = { url: String(url), method, headers: Object.entries(headers).map(([name, value]) => [name, String(value)]) };
      const { value, bytes } = call("Fetch", about, body === undefined ? undefined : asBytes(body));
      const text = () => decode(bytes);
      return { ...value, ok: value.status >= 200 && value.status < 300, bytes, text, json: () => JSON.parse(text()) };
    },
    copyText: (text) => void call("Copy", undefined, encode(text)),
    progress: (done, total) => void call("Progress", { done: Number(done) || 0, total: Number(total) || 0 }),
    asset: (name) => call("Asset", name).bytes,
    encode,
    decode,
    base64,
  });
}
