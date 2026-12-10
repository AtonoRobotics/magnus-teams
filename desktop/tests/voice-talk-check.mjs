// Voice conversations (voice-talk.js): what an answer sounds like, and one
// conversation driven end to end with a stand-in microphone, recorder, voice
// and answer stream. Speech followed by silence is written down and sent as
// the person's message, marked as said aloud; the answer is spoken a
// sentence at a time as it streams, each sentence's sound played as it
// arrives and straight after the last; speaking over Magnus stops its voice
// and the server's making of it; the talk button shows only where a
// conversation can hold one. Only the turn itself is written down, with a
// moment before it, in the language the system speaks; the next sentence is
// asked for while the one before plays; an answer that ends before its last
// words stream here is still spoken to the end.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const source = ["microphone.js", "voice-player.js", "voice-talk.js"].map(f => readFileSync(join(here, "../ui", f), "utf8")).join("\n");

// --- Time, run by hand.
let now = 0;
let timers = [];
const at = (fn, ms, every) => { const t = { fn, due: now + ms, every }; timers.push(t); return t; };
const clear = t => { timers = timers.filter(x => x !== t); };
const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
async function advance(ms) {
  const end = now + ms;
  for (;;) {
    const next = timers.filter(t => t.due <= end).sort((a, b) => a.due - b.due)[0];
    if (!next) break;
    now = next.due;
    if (next.every) next.due += next.every; else clear(next);
    next.fn();
    await flush();
  }
  now = end;
  await flush();
}

// --- The microphone's loudness, set by the test, and the speakers.
let loud = 0;
/** The microphone's rate here, and the samples it hands over at a time. */
const MIC_RATE = 16000;
class FakeAnalyser { constructor() { this.fftSize = 0; } getFloatTimeDomainData(a) { a.fill(loud); } }
/** Each sound played: when it starts and ends (ms), and whether it was cut. */
const played = [];
class FakeAudioContext {
  constructor() { this.state = "running"; this.sampleRate = MIC_RATE; this.destination = {}; }
  get currentTime() { return now / 1000; }
  resume() { return Promise.resolve(); }
  createAnalyser() { return new FakeAnalyser(); }
  createMediaStreamSource() { return { connect() {} }; }
  createGain() { return { gain: { value: 1 }, connect() {} }; }
  /** The microphone's samples, handed over every `frames` of them at the loudness set. */
  createScriptProcessor(frames) {
    const node = { onaudioprocess: null, connect() {} };
    at(() => node.onaudioprocess?.({ inputBuffer: { getChannelData: () => new Float32Array(frames).fill(loud) } }), frames / MIC_RATE * 1000, frames / MIC_RATE * 1000);
    return node;
  }
  createBuffer(_channels, n, rate) { const data = new Float32Array(n); return { duration: n / rate, getChannelData: () => data }; }
  createBufferSource() {
    const src = {
      buffer: null, onended: null, timer: null, cut: false, from: 0, to: 0,
      connect() {},
      start(t) { src.from = t * 1000; src.to = src.from + src.buffer.duration * 1000; played.push(src); src.timer = at(() => src.onended?.(), src.to - now); },
      stop() { if (src.cut || src.to <= now) return; src.cut = true; clear(src.timer); at(() => src.onended?.(), 0); },
    };
    return src;
  }
  close() { return Promise.resolve(); }
}
/** Each sentence sounds for this long, and its sound takes this long to make: faster than it is heard, as the real voice is. */
const SENTENCE_MS = 1500;
const MAKING_MS = 600;
/** The voice's rate here: a sample a millisecond. */
const RATE = 1000;
/** Each sentence's sound, as the server's voice streams it: half at once, half when made. */
const streams = [];
function voiceStream(text) {
  const half = new Uint8Array(SENTENCE_MS); // SENTENCE_MS / 2 samples of two bytes
  const st = { text, rate: RATE, error: null, parts: [half], ended: false, stopped: false, wake: null };
  st.read = async () => { while (!st.parts.length && !st.ended) await new Promise(r => { st.wake = r; }); return st.parts.shift() || null; };
  st.stop = () => { st.stopped = true; st.ended = true; st.parts = []; st.wake?.(); };
  at(() => { if (st.stopped) return; st.parts.push(new Uint8Array(SENTENCE_MS)); st.ended = true; st.wake?.(); }, MAKING_MS);
  streams.push(st);
  return st;
}

// --- The server, the bridge and the page.
const calls = { transcribe: 0, sent: [], spoken: [], heard: [] };
/** How long the sound sent to be written down lasts, in ms, from its WAV. */
function wavMs(b64) {
  const b = Buffer.from(b64, "base64");
  assert.equal(b.toString("ascii", 0, 4), "RIFF", "what was sent is not WAV");
  return b.readUInt32LE(40) / 2 / b.readUInt32LE(24) * 1000;
}
let summary = "";
let liveText = null;
let taskStatus = "running";
let task = 0;
const button = { hidden: true, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; }, onclick: null, title: "" };
const strip = { dataset: {}, style: { setProperty() {} }, remove() {} };
const form = {
  classList: { toggle() {} },
  insertBefore(el) { form.strip = el; },
  strip: null,
};
const $ = (sel, root) => {
  if (sel === "[data-voice-talk]") return button;
  if (sel === "[data-talk-strip]") return root === form ? form.strip : null;
  if (sel === ".say-bar") return {};
  if (sel === ".talk-end" || sel === ".talk-state") return { textContent: "", onclick: null };
  return null;
};
const toasts = [];
const ctx = vm.createContext({
  console, Uint8Array, Float32Array, Math, String, Promise, Error, Number,
  atob: () => "", btoa: s => Buffer.from(s, "binary").toString("base64"), performance: { now: () => now },
  setInterval: (fn, ms) => at(fn, ms, ms), clearInterval: clear, setTimeout: (fn, ms) => at(fn, ms), clearTimeout: clear,
  window: { setTimeout: (fn, ms) => at(fn, ms) },
  navigator: { language: "en-US", mediaDevices: { getUserMedia: async () => ({ getTracks: () => [{ stop() {} }] }) } },
  AudioContext: FakeAudioContext, DataView,
  document: { createElement: () => ({ ...strip, set innerHTML(v) {}, setAttribute() {} }) },
  App: { me: { voice: true } },
  MessageDrafts: { changed() {} },
  toast: m => toasts.push(m),
  $,
  Server: {
    transcribe: async (data, language) => { calls.transcribe++; calls.heard.push({ ms: wavMs(data), language }); return { text: "When am I free on Thursday?" }; },
    tasks: { get: async () => ({ status: taskStatus, summary }) },
  },
  Magnus: {
    live: (task, onText) => { liveText = onText; return () => { liveText = null; }; },
    voice: async text => { calls.spoken.push(text); return voiceStream(text); },
  },
});
vm.runInContext(`${source}\nthis.out = { VoiceTalk, talkSentences, talkSpeakable, talkIsNoise };`, ctx);
const { VoiceTalk, talkSentences, talkSpeakable, talkIsNoise } = ctx.out;

// --- What an answer sounds like.
assert.equal(talkSpeakable("**Thursday** at [two](https://cal.example/x), see `notes`."), "Thursday at two, see notes.");
assert.equal(talkSpeakable("| a | b |\n|---|---|\n| 1 | 2 |\nDone."), "Done.");
assert.equal(talkSpeakable("Here:\n```js\nlet x = 1;\n```\nThat's it."), "Here: That's it.");
assert.equal(talkSpeakable("Read https://example.com/page now."), "Read a link now.");
assert.deepEqual([...talkSentences("Sure. I checked your cal", false).sentences], ["Sure."]);
assert.equal(talkSentences("Sure. I checked your cal", false).used, "Sure. ".length);
assert.deepEqual([...talkSentences("Sure. I checked your calendar", true).sentences], ["Sure.", "I checked your calendar"]);
assert.deepEqual([...talkSentences("Look:\n```\ncode that is still", true).sentences], ["Look:"], "an open code block was read out");
assert.ok(talkIsNoise("Thank you.") && talkIsNoise("[BLANK_AUDIO]") && talkIsNoise("...") && !talkIsNoise("Thank you, book it."));

// --- No button where a conversation cannot hold one.
VoiceTalk.mount(form, {}, { talk: false });
assert.equal(button.hidden, true, "a conversation that cannot talk offered to");

// --- One conversation, end to end.
const record = {};
const conv = {
  talk: true,
  send: async o => { calls.sent.push(o); o.record.spokenTask = `task_${++task}`; taskStatus = "running"; return null; },
  refresh: async () => {},
};
const leave = VoiceTalk.mount(form, record, conv);
assert.equal(button.hidden, false, "the talk button was not offered");
await button.onclick();
await flush();
assert.equal(VoiceTalk.active(), true, "the conversation did not start");

// Room noise first, a long while, then a sentence said, then silence.
loud = 0.004; await advance(8000);
assert.equal(calls.transcribe, 0, "room noise was taken for speech");
loud = 0.2; await advance(600);
loud = 0.004; await advance(1500);
assert.equal(calls.transcribe, 1, "what was said was not written down");
assert.equal(calls.sent.length, 1, "what was said was not sent");
// The bug: the eight seconds of room before the turn were sent with it, and
// written down too. Now: the turn, the moment before it, the pause after.
const sent = calls.heard[0];
assert.ok(sent.ms >= 600 + 1200 && sent.ms <= 600 + 500 + 1200 + 400, `the turn sent was ${sent.ms} ms of sound, not the turn`);
assert.equal(sent.language, "en", "speech to text was not told the language");
assert.equal(calls.sent[0].text, "When am I free on Thursday?");
assert.equal(calls.sent[0].voice, true, "the message was not marked as said aloud");

// The answer streams; each finished sentence is spoken as it comes.
assert.ok(liveText, "the answer was not followed");
liveText("Sure. You're free after two");
await advance(100);
assert.deepEqual(calls.spoken, ["Sure."]);
assert.ok(played.length === 1 && played[0].from - now <= 300, `the first words did not play as soon as they came: ${JSON.stringify(played.map(p => [p.from, p.to]))} at ${now}`);
liveText(" on Thursday. Want me to hold it?");
await flush();
assert.equal(calls.spoken.length, 2, "the next sentence was not asked for while the one before was sounding");
assert.ok(!streams[0].ended, "the next sentence was asked for only after the one before had all come");
taskStatus = "completed";
await advance(3 * SENTENCE_MS + 1000);
assert.deepEqual(calls.spoken, ["Sure.", "You're free after two on Thursday.", "Want me to hold it?"]);
assert.equal(played.length, 6, "not every sentence was played");
assert.equal(played.reduce((t, p) => t + (p.to - p.from), 0), 3 * SENTENCE_MS, "not all of the sound was heard");
for (let i = 1; i < played.length; i++) assert.equal(played[i].from, played[i - 1].to, `a gap before sound ${i}`);
assert.ok(played.every(p => !p.cut));

// A second turn; speaking over Magnus stops its voice, and what it had not said yet is not said.
loud = 0.2; await advance(600);
loud = 0.004; await advance(1500);
assert.equal(calls.sent.length, 2, "the second turn was not sent");
liveText("Okay, I'll hold Thursday at two. I'll also let Dana know. Anything else?");
await advance(200);
const playing = played[played.length - 1], asked = calls.spoken.length, making = streams[streams.length - 1];
loud = 0.3; await advance(400);
assert.equal(playing.cut, true, "Magnus kept talking over the person");
assert.equal(making.stopped, true, "the server went on making a voice nobody hears");
const cutAt = now;
loud = 0.004; await advance(4 * SENTENCE_MS);
assert.equal(calls.spoken.length, asked, "Magnus went on with what it had not said after being interrupted");
assert.ok(played.every(p => p.from <= cutAt), "sound played after the interruption");

// A third turn whose answer ends before its last words stream here: the
// rest is taken from the answer as written, and spoken to the end.
const turns = calls.sent.length;
loud = 0.2; await advance(600);
loud = 0.004; await advance(1500);
assert.equal(calls.sent.length, turns + 1, "the third turn was not sent");
const before = calls.spoken.length;
liveText("Done. I booked");
summary = "Done. I booked it for two.";
taskStatus = "completed";
await advance(1000 + 3 * SENTENCE_MS);
assert.deepEqual(calls.spoken.slice(before), ["Done.", "I booked it for two."], "the end of the answer was not spoken");

// Leaving the chat ends the conversation, after a re-render's grace.
leave();
await advance(2000);
assert.equal(VoiceTalk.active(), false, "the conversation outlived the chat");
assert.deepEqual(toasts, [], `unexpected messages: ${toasts.join(" | ")}`);
console.log("voice conversations: speech heard and sent as said aloud, answers spoken as they stream, interruptions stop the voice");
