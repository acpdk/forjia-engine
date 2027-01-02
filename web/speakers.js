// The thread of the speakers. The whole mix is made here, so a slow picture never cuts the sound, and
// what the game tells is heard in the next block. `station.js` is `crates/forja-station`.
import "./text.js";
import { initSync, Station } from "./station.js";

/// Blocks between two reports to the game: less than a tenth of a second.
const REPORT_EVERY = 32;

class Speakers extends AudioWorkletProcessor {
  constructor() {
    super();
    this.memory = null;
    this.station = null;
    this.samples = new Float32Array(0);
    this.calls = 0;
    // First the program, and then what the game says.
    this.port.onmessage = ({ data }) => {
      if (this.station) {
        this.station.obey(data);
      } else {
        this.memory = initSync({ module: data }).memory;
        this.station = new Station();
      }
    };
  }

  process(_, [[left, right]]) {
    if (!this.station) {
      return true;
    }
    const at = this.station.mix(left.length);
    const isMoved = this.samples.byteOffset !== at || this.samples.length !== 2 * left.length;
    // The memory of the program gets another buffer when it grows.
    if (isMoved || this.samples.buffer !== this.memory.buffer) {
      this.samples = new Float32Array(this.memory.buffer, at, 2 * left.length);
    }
    for (let frame = 0; frame < left.length; frame += 1) {
      left[frame] = this.samples[2 * frame];
      right[frame] = this.samples[2 * frame + 1];
    }
    this.calls += 1;
    const report = this.calls % REPORT_EVERY === 0 ? this.station.report() : undefined;
    if (report) {
      this.port.postMessage(report);
    }
    return true;
  }
}

registerProcessor("speakers", Speakers);
