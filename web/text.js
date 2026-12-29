// `station.js` turns the text of its errors from bytes, and the thread of the speakers of most
// browsers has nothing for it.
globalThis.TextDecoder ??= class {
  decode(bytes = []) {
    return String.fromCharCode(...bytes);
  }
};
