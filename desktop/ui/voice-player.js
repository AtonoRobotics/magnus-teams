// Magnus's voice, played as the server makes it. A speaker takes text a
// piece at a time and asks the server's voice for each in turn, the next
// when the last has all arrived (the voice makes one at a time, faster
// than it is heard); each piece of sound is played straight after the one
// before, so speech starts with its first words and runs on without gaps.
// Read aloud (app.js) and voice conversations (voice-talk.js) both use it.
"use strict";

/** How far ahead of now the first sound is put, so it is not cut. */
const VOICE_LEAD_S = 0.05;
/** Tries for a piece while the voice is busy (429), and the wait between them. */
const VOICE_BUSY_TRIES = 8;
const VOICE_BUSY_WAIT_MS = 400;

const VoicePlayer = (() => {
  /** @type {?AudioContext} */
  let ctx = null;

  function context() {
    if (!ctx) ctx = new AudioContext();
    if (ctx.state === "suspended") ctx.resume().catch(() => {});
    return ctx;
  }

  /** 16-bit little-endian samples as a sound at `rate`. @param {AudioContext} ac @param {Uint8Array} b @param {number} rate */
  function decode(ac, b, rate) {
    const view = new DataView(b.buffer, b.byteOffset, b.length);
    const n = b.length >> 1;
    const buf = ac.createBuffer(1, n, rate);
    const out = buf.getChannelData(0);
    for (let i = 0; i < n; i++) out[i] = view.getInt16(i * 2, true) / 32768;
    return buf;
  }

  /** The server's voice for `text`, asked again while it is busy. @param {string} text @param {() => boolean} wanted */
  async function ask(text, wanted, tries = VOICE_BUSY_TRIES) {
    try { return await Magnus.voice(text); } catch (err) {
      if (/** @type {any} */ (err).status !== 429 || tries <= 1 || !wanted()) throw err;
      await new Promise(r => setTimeout(r, VOICE_BUSY_WAIT_MS));
      return ask(text, wanted, tries - 1);
    }
  }

  /**
   * A speaker: `say` queues text, `stop` silences it and drops what is
   * queued, `busy` is true while there is sound to come, and `idle`
   * resolves when all that was said has been heard (or rejects with the
   * first failure). `onChange` hears when it starts and stops being busy.
   * @param {{ onChange?: () => void }} [o]
   */
  function speaker(o = {}) {
    /** @type {string[]} */
    let queue = [];
    let gen = 0, fetching = false, at = 0, heard = 0;
    /** @type {Set<AudioBufferSourceNode>} */
    const sources = new Set();
    /** @type {?{ stop: () => void }} */
    let sound = null;
    /** @type {{ resolve: () => void, reject: (e: any) => void }[]} */
    let waiting = [];
    let wasBusy = false;

    const busy = () => fetching || queue.length > 0 || sources.size > 0;
    function changed() {
      const now = busy();
      if (!now) { const w = waiting; waiting = []; w.forEach(x => x.resolve()); }
      if (now !== wasBusy) { wasBusy = now; o.onChange?.(); }
    }
    function fail(/** @type {any} */ err) {
      const w = waiting; waiting = [];
      stop();
      w.forEach(x => x.reject(err));
    }

    /** Play each piece of `text` as it comes. */
    async function next() {
      if (fetching || !queue.length) return changed();
      const mine = gen, text = /** @type {string} */ (queue.shift());
      fetching = true; changed();
      try {
        const s = await ask(text, () => gen === mine);
        if (gen !== mine) { s.stop(); return; }
        sound = s;
        const ac = context();
        /** @type {?Uint8Array} */
        let odd = null;
        for (;;) {
          let b = await s.read();
          if (gen !== mine) return;
          if (!b) break;
          if (odd) { const j = new Uint8Array(odd.length + b.length); j.set(odd); j.set(b, odd.length); b = j; odd = null; }
          if (b.length % 2) { odd = b.slice(-1); b = b.subarray(0, b.length - 1); }
          if (!b.length) continue;
          const src = ac.createBufferSource();
          src.buffer = decode(ac, b, s.rate);
          src.connect(ac.destination);
          at = Math.max(at, ac.currentTime + VOICE_LEAD_S);
          src.start(at);
          at += src.buffer.duration;
          sources.add(src);
          src.onended = () => { sources.delete(src); heard++; changed(); };
        }
        if (s.error) throw new Error(`Magnus's voice broke off: ${s.error}`);
      } catch (err) {
        if (gen === mine) fail(err);
        return;
      } finally {
        if (gen === mine) { fetching = false; sound = null; }
      }
      next();
    }

    function stop() {
      gen++;
      queue = [];
      sound?.stop(); sound = null;
      fetching = false;
      for (const src of sources) { try { src.stop(); } catch { /* not started */ } }
      sources.clear();
      at = 0;
      changed();
    }

    return {
      /** @param {string} text */
      say(text) { queue.push(text); if (!fetching) next(); else changed(); },
      stop,
      busy,
      /** Whether any of what was said has been heard yet. */
      started: () => heard > 0 || sources.size > 0,
      /** @returns {Promise<void>} */
      idle() { return busy() ? new Promise((resolve, reject) => waiting.push({ resolve, reject })) : Promise.resolve(); },
    };
  }

  return {
    speaker,
    /** Make sound playable from a click, before the first sound comes later. */
    unlock() { try { context(); } catch { /* no Web Audio: the speaker fails when used */ } },
  };
})();
