// Magnus's voice played as the service makes it (voice-player.js), with the
// service's own timing as measured on Strix Beta: a sentence's first 0.3 s
// of sound comes 0.3 s after it is asked for, then 0.6 s of sound every
// 0.42 s, and the service makes one sentence at a time. Every sentence is
// heard whole and straight after the last, with no gap anywhere: not after
// a sentence's first chunk, and not between sentences. Sound is played at
// the voice's own rate.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "../ui/voice-player.js"), "utf8");

// --- Time, run by hand.
let now = 0;
let timers = [];
const at = (fn, ms) => { const t = { fn, due: now + ms }; timers.push(t); return t; };
const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
async function advance(ms) {
  const end = now + ms;
  for (;;) {
    const next = timers.filter(t => t.due <= end).sort((a, b) => a.due - b.due)[0];
    if (!next) break;
    now = next.due;
    timers = timers.filter(x => x !== next);
    next.fn();
    await flush();
  }
  now = end;
  await flush();
}

// --- The speakers.
const RATE = 44100;
const played = [];
const contexts = [];
class FakeAudioContext {
  constructor(o) { this.state = "running"; this.sampleRate = o?.sampleRate || 48000; this.destination = {}; contexts.push(this); }
  get currentTime() { return now / 1000; }
  resume() { return Promise.resolve(); }
  createBuffer(_channels, n, rate) { const data = new Float32Array(n); return { duration: n / rate, rate, getChannelData: () => data }; }
  createBufferSource() {
    const src = {
      buffer: null, onended: null,
      connect() {},
      start(t) { src.from = t * 1000; src.to = src.from + src.buffer.duration * 1000; played.push(src); at(() => src.onended?.(), src.to - now); },
      stop() {},
    };
    return src;
  }
}

// --- The service: one sentence made at a time, at its measured pace.
const FIRST_MS = 300, FIRST_SOUND_MS = 300, CHUNK_EVERY_MS = 420, CHUNK_SOUND_MS = 600;
let freeAt = 0;
const asked = [];
function voiceStream(text, soundMs) {
  const st = { text, rate: RATE, error: null, parts: [], ended: false, wake: null, askedAt: now };
  st.read = async () => { while (!st.parts.length && !st.ended) await new Promise(r => { st.wake = r; }); return st.parts.shift() || null; };
  st.stop = () => { st.ended = true; st.parts = []; st.wake?.(); };
  const bytes = ms => new Uint8Array(Math.round(ms / 1000 * RATE) * 2);
  const begin = Math.max(now, freeAt);
  let t = begin + FIRST_MS, left = soundMs - FIRST_SOUND_MS;
  const ready = [];
  ready.push([t, bytes(FIRST_SOUND_MS)]);
  while (left > 0) { const ms = Math.min(CHUNK_SOUND_MS, left); t += CHUNK_EVERY_MS * ms / CHUNK_SOUND_MS; ready.push([t, bytes(ms)]); left -= ms; }
  freeAt = t;
  for (const [when, b] of ready) at(() => { st.parts.push(b); st.wake?.(); }, when - now);
  at(() => { st.ended = true; st.wake?.(); }, t - now);
  asked.push(st);
  // The answer to the request comes with its first sound.
  return new Promise(r => at(() => r(st), begin + FIRST_MS - now));
}

const ctx = vm.createContext({
  console, Uint8Array, Float32Array, Math, Promise, Error, DataView, setTimeout: (fn, ms) => at(fn, ms),
  AudioContext: FakeAudioContext,
  Magnus: { voice: text => voiceStream(text, { "Sure.": 900, "You're free after two on Thursday.": 2400, "Want me to hold it?": 1500 }[text] || 1000) },
});
vm.runInContext(`${source}\nthis.out = { VoicePlayer };`, ctx);
const { VoicePlayer } = ctx.out;

VoicePlayer.unlock();
assert.equal(contexts[0].sampleRate, RATE, "sound is not played at the voice's own rate");

const speaker = VoicePlayer.speaker();
speaker.say("Sure.");
speaker.say("You're free after two on Thursday.");
speaker.say("Want me to hold it?");
await advance(1);
assert.equal(asked.length, 1, "more than one sentence was asked for before any sounded");
await advance(FIRST_MS + 10);
assert.equal(asked.length, 2, "the next sentence was not asked for as soon as the one before began to sound");
const done = speaker.idle();
await advance(10_000);
await done;

const total = 900 + 2400 + 1500;
const heard = played.reduce((t, p) => t + (p.to - p.from), 0);
assert.ok(Math.abs(heard - total) < 5, `${heard} ms of sound was heard, not ${total}`);
for (let i = 1; i < played.length; i++) {
  assert.ok(played[i].from - played[i - 1].to < 1, `a gap of ${Math.round(played[i].from - played[i - 1].to)} ms before sound ${i}: ${JSON.stringify(played.map(p => [Math.round(p.from), Math.round(p.to)]))}`);
}
assert.ok(played[0].from <= FIRST_MS + 300, `the first words waited until ${played[0].from} ms`);
assert.equal(speaker.busy(), false);
console.log("voice player: sentences heard whole and back to back at the service's real pace, the next asked for while the last sounds");
