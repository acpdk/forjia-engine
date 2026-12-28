// The thread of the speakers. The game mixes on its own thread and sends blocks of stereo samples of
// 32 bits, left and right in turns; here they wait for their turn.

/// Blocks of 128 frames between two reports to the game.
const REPORT_EVERY = 4;

class Speakers extends AudioWorkletProcessor {
  constructor() {
    super();
    this.blocks = [];
    this.at = 0; // The next sample of the first block.
    this.heard = 0; // Frames, in all.
    this.cuts = 0; // Times that there was nothing to play.
    this.isPlaying = false;
    this.calls = 0;
    this.port.onmessage = ({ data }) => this.blocks.push(data);
  }

  process(_, [[left, right]]) {
    let frame = 0;
    while (frame < left.length && this.blocks.length > 0) {
      const [block] = this.blocks;
      left[frame] = block[this.at];
      right[frame] = block[this.at + 1];
      frame += 1;
      this.at += 2;
      if (this.at >= block.length) {
        this.blocks.shift();
        this.at = 0;
      }
    }
    this.heard += frame;
    const isWhole = frame === left.length;
    if (this.isPlaying && !isWhole) {
      this.cuts += 1;
    }
    this.isPlaying = isWhole;
    this.calls += 1;
    if (this.calls % REPORT_EVERY === 0 || !isWhole) {
      this.port.postMessage([this.heard, this.cuts]);
    }
    return true;
  }
}

registerProcessor("speakers", Speakers);
