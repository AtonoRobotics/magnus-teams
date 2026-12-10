// Voice conversations: the person talks with Magnus, hands free, in their
// own chat. What they say is written down by the server's voice service and
// sent as their message, marked as said aloud (POST /v1/chat, `voice`), so
// the turn knows its answer is heard. The answer is spoken a sentence at a
// time as it is written, and the microphone keeps listening: speaking over
// Magnus stops its voice. The thread shows every turn as text, as always.
// One conversation is held at a time; it outlives a re-render of the
// composer that started it, and ends when the person leaves the chat.
// What is written down is only the person's turn: the microphone's sound is
// kept from a moment before they start to after they stop, as 16 kHz WAV.
// A recorder that ran between turns had sent up to twenty seconds of room
// and of Magnus's own voice before each turn, and Whisper wrote those down
// too, or lost the person's words among them.
"use strict";

/** Loudness over the room's own, as a ratio, that counts as speech. */
const TALK_SPEECH_RATIO = 3;
/** The quietest level (RMS, 0 to 1) that counts as speech in a silent room. */
const TALK_MIN_LEVEL = 0.012;
/** While Magnus speaks, what the person says must be this much louder. */
const TALK_OVER_VOICE_RATIO = 2.2;
/** How often the microphone's level is read. */
const TALK_TICK_MS = 50;
/** Silence after speech that ends what the person says: a pause to think is not the end. */
const TALK_END_SILENCE_MS = 1200;
/** Sound kept from before speech was noticed, so its first word is whole. */
const TALK_PRE_ROLL_MS = 500;
/** Samples the microphone hands over at a time. */
const TALK_TAP_FRAMES = 2048;
/** The rate a turn is sent at: Whisper hears 16 kHz. */
const TALK_SEND_RATE_HZ = 16000;
/** Speech shorter than this is a noise, not a turn. */
const TALK_MIN_SPEECH_MS = 300;
/** A gap this long before speech is long enough means it was a noise. */
const TALK_NOISE_GAP_MS = 250;
/** Speech over Magnus's voice this long stops it. */
const TALK_BARGE_IN_MS = 280;
/** The longest one turn is recorded. */
const TALK_MAX_TURN_MS = 120_000;
/** How often the answer's state is read while it is written. */
const TALK_POLL_MS = 1000;
/** How long a conversation waits for its composer to come back after a re-render. */
const TALK_REMOUNT_MS = 1500;

const TALK_STATES = {
  listening: "Listening",
  hearing: "Hearing you",
  writing: "Writing down what you said",
  thinking: "Magnus is thinking",
  speaking: "Magnus is speaking · talk to interrupt",
};

/**
 * What a piece of an answer sounds like: no markdown, no code, no tables;
 * a link is its words.
 * @param {string} text
 */
function talkSpeakable(text) {
  return text
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/^\s*\|.*\|\s*$/gm, " ")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/https?:\/\/\S+/g, "a link")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+[.)])\s+/gm, "")
    .replace(/[*_~#|]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * The complete sentences at the start of `text`, and where they end; with
 * `all`, the rest too. A fenced block still open is held back.
 * @param {string} text @param {boolean} all
 * @returns {{ sentences: string[], used: number }}
 */
function talkSentences(text, all) {
  let usable = text;
  const fences = text.match(/```/g)?.length || 0;
  if (fences % 2 === 1) usable = text.slice(0, text.lastIndexOf("```"));
  let used = usable.length;
  if (!all || usable.length < text.length) {
    const ends = [...usable.matchAll(/[.!?…]["'”’)\]]*\s+|\n+/g)];
    used = ends.length ? /** @type {number} */ (ends[ends.length - 1].index) + ends[ends.length - 1][0].length : 0;
  }
  const sentences = talkSpeakable(usable.slice(0, used)).split(/(?<=[.!?…])\s+/).map(s => s.trim()).filter(s => /[\p{L}\p{N}]/u.test(s));
  return { sentences, used };
}

/**
 * `chunks` of float samples at `rate`, as 16-bit mono WAV at
 * `TALK_SEND_RATE_HZ`: each sample sent is the mean of those it stands for.
 * @param {Float32Array[]} chunks @param {number} rate
 */
function talkWav(chunks, rate) {
  const total = chunks.reduce((n, c) => n + c.length, 0);
  const all = new Float32Array(total);
  let o = 0;
  for (const c of chunks) { all.set(c, o); o += c.length; }
  const step = Math.max(1, rate / TALK_SEND_RATE_HZ), out = Math.floor(total / step);
  const sendRate = Math.round(rate / step);
  const bytes = new Uint8Array(44 + out * 2), v = new DataView(bytes.buffer);
  const text = (/** @type {number} */ at, /** @type {string} */ t) => { for (let i = 0; i < t.length; i++) bytes[at + i] = t.charCodeAt(i); };
  text(0, "RIFF"); v.setUint32(4, 36 + out * 2, true); text(8, "WAVE");
  text(12, "fmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
  v.setUint32(24, sendRate, true); v.setUint32(28, sendRate * 2, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true);
  text(36, "data"); v.setUint32(40, out * 2, true);
  for (let i = 0; i < out; i++) {
    const from = Math.floor(i * step), to = Math.max(from + 1, Math.floor((i + 1) * step));
    let sum = 0;
    for (let j = from; j < to; j++) sum += all[j];
    const x = Math.max(-1, Math.min(1, sum / (to - from)));
    v.setInt16(44 + i * 2, Math.round(x * 32767), true);
  }
  return bytes;
}

/** Bytes as base64. @param {Uint8Array} bytes */
function talkBase64(bytes) {
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

/** What speech to text writes for silence or a cough. @param {string} text */
function talkIsNoise(text) {
  return !/[\p{L}\p{N}]/u.test(text) || /^\W*(thank you|thanks for watching|you|bye)\W*$/i.test(text) || /^\s*[[(].*[\])]\s*$/.test(text);
}

const VoiceTalk = (() => {
  /** The conversation being held, if any. @type {any} */
  let s = null;
  /** The composer showing it. @type {?{ form: HTMLFormElement, record: any, conv: any }} */
  let host = null;
  let leaving = 0;

  const supported = () => typeof App !== "undefined" && !!App.me?.voice && !!navigator.mediaDevices?.getUserMedia && typeof AudioContext !== "undefined" && typeof AudioContext.prototype.createScriptProcessor === "function";

  function render() {
    if (!host) return;
    const button = /** @type {?HTMLButtonElement} */ ($("[data-voice-talk]", host.form));
    if (button) {
      button.setAttribute("aria-pressed", s ? "true" : "false");
      button.title = s ? "End the voice conversation" : "Talk with Magnus";
      button.setAttribute("aria-label", button.title);
    }
    host.form.classList.toggle("talking", !!s);
    let strip = /** @type {?HTMLElement} */ ($("[data-talk-strip]", host.form));
    if (!s) { strip?.remove(); return; }
    if (!strip) {
      strip = document.createElement("div");
      strip.className = "talk-strip";
      strip.dataset.talkStrip = "";
      strip.setAttribute("role", "status");
      strip.innerHTML = `<span class="talk-orb" aria-hidden="true"></span><span class="talk-state"></span><button type="button" class="talk-end">End</button>`;
      /** @type {HTMLButtonElement} */ ($(".talk-end", strip)).onclick = () => end();
      host.form.insertBefore(strip, $(".say-bar", host.form));
    }
    strip.dataset.state = s.state;
    /** @type {HTMLElement} */ ($(".talk-state", strip)).textContent = TALK_STATES[s.state] || "";
  }

  function setState(/** @type {string} */ state) {
    if (!s || s.state === state) return;
    s.state = state;
    render();
  }

  /** The state when nothing is happening but listening. */
  function settle() {
    if (!s) return;
    if (s.speaker.busy()) setState("speaking");
    else if (s.heard) setState("hearing");
    else if (s.writing) setState("writing");
    else if (s.answer && !s.answer.done) setState("thinking");
    else setState("listening");
  }

  function level() {
    s.analyser.getFloatTimeDomainData(s.samples);
    let sum = 0;
    for (const v of s.samples) sum += v * v;
    return Math.sqrt(sum / s.samples.length);
  }

  /** The microphone's sound as it comes: kept whole in a turn, else only its last moment. @param {AudioProcessingEvent} e */
  function capture(e) {
    if (!s) return;
    s.pcm.push(new Float32Array(e.inputBuffer.getChannelData(0)));
    s.kept += TALK_TAP_FRAMES;
    if (s.voiceFrom || s.heard) return;
    const pre = s.rate * TALK_PRE_ROLL_MS / 1000;
    while (s.pcm.length > 1 && s.kept - s.pcm[0].length >= pre) s.kept -= /** @type {Float32Array} */ (s.pcm.shift()).length;
  }

  /** The turn heard so far, sent to be written down; listening starts afresh. */
  function cut() {
    const chunks = s.pcm;
    s.pcm = []; s.kept = 0;
    if (chunks.length) heard(talkWav(chunks, s.rate));
  }

  function tick() {
    if (!s) return;
    const now = performance.now(), at = level();
    if (!s.heard && at < s.floor * 2) s.floor = Math.max(0.003, s.floor * 0.995 + at * 0.005);
    const loud = at > Math.max(TALK_MIN_LEVEL, s.floor * TALK_SPEECH_RATIO) * (s.speaker.busy() ? TALK_OVER_VOICE_RATIO : 1);
    const strip = host && $("[data-talk-strip]", host.form);
    if (strip) /** @type {HTMLElement} */ (strip).style.setProperty("--talk-level", String(Math.min(1, at / 0.12)));
    if (loud) {
      if (!s.voiceFrom) s.voiceFrom = now;
      s.voiceAt = now;
    } else if (s.voiceFrom && !s.heard && now - s.voiceAt > TALK_NOISE_GAP_MS) s.voiceFrom = 0;
    if (s.voiceFrom && !s.heard && now - s.voiceFrom >= (s.speaker.busy() ? TALK_BARGE_IN_MS : TALK_MIN_SPEECH_MS)) {
      if (s.speaker.busy()) hushAnswer();
      s.heard = true;
      settle();
    }
    if (s.heard && (now - s.voiceAt > TALK_END_SILENCE_MS || now - s.voiceFrom > TALK_MAX_TURN_MS)) {
      s.heard = false; s.voiceFrom = 0;
      cut(); settle();
    }
  }

  /** What the person said: written down, then sent as their message. @param {Uint8Array} wav */
  async function heard(wav) {
    const mine = s;
    if (!mine) return;
    mine.writing++; settle();
    try {
      const said = String((await Server.transcribe(talkBase64(wav), Microphone.language()))?.text || "").trim();
      if (s !== mine || !said || talkIsNoise(said)) return;
      await send(said);
    } catch (err) {
      if (s === mine) toast(`What you said was not written down: ${/** @type {Error} */ (err).message || err}`);
    } finally {
      if (s === mine) { mine.writing--; settle(); }
    }
  }

  async function send(/** @type {string} */ text) {
    if (!host) return;
    const { form, record: rec, conv } = host;
    rec.sending = true; rec.pendingRun = true; rec.cancelRequested = false; MessageDrafts.changed();
    let then = null;
    try {
      then = await conv.send({ text, files: [], form, record: rec, voice: true });
    } catch (err) {
      rec.pendingRun = false;
      toast(/** @type {any} */ (err).status >= 400 && /** @type {any} */ (err).status < 500 ? /** @type {Error} */ (err).message : "Your words may not have been sent; check the conversation.");
      conv.refresh().catch(() => {});
      return;
    } finally { rec.sending = false; MessageDrafts.changed(); }
    if (rec.spokenTask) follow(rec.spokenTask);
    if (then) await then();
  }

  /** Speak the answer to `task` as it is written. @param {string} task */
  function follow(task) {
    if (!s) return;
    s.answer?.stop();
    const a = { task, text: "", used: 0, spoke: false, done: false, stop: () => {} };
    s.answer = a;
    settle();
    const take = (/** @type {boolean} */ all) => {
      if (s?.answer !== a) return;
      const { sentences, used } = talkSentences(a.text.slice(a.used), all);
      a.used += used;
      for (const t of sentences) { a.spoke = true; say(t); }
    };
    const unlive = Magnus.live(task, t => { a.text += t; take(false); });
    const poll = setInterval(async () => {
      let t;
      try { t = await Server.tasks.get(task); } catch { return; }
      if (s?.answer !== a || t?.status === "running") return;
      a.stop();
      // The answer can end before the last of it has streamed here: what
      // was not yet heard is taken from the answer as written.
      const whole = String(t?.summary || "");
      if (a.text && whole.length > a.text.length && whole.startsWith(a.text)) a.text = whole;
      take(true);
      if (!a.spoke) { const said = talkSpeakable(String(t?.summary || t?.status_line || "")); if (said) say(said); }
      a.done = true;
      settle();
    }, TALK_POLL_MS);
    a.stop = () => { clearInterval(poll); unlive(); };
  }

  /** Speak `text` after what is already being said. @param {string} text */
  function say(text) {
    if (!s) return;
    const mine = s;
    if (!mine.speaker.busy()) mine.speaker.idle().catch(err => { if (s === mine) toast(`Magnus's voice failed: ${err.message || err}`); });
    mine.speaker.say(text);
  }

  /** Stop speaking the answer; it goes on being written in the thread. */
  function hushAnswer() {
    s.speaker.stop();
    if (s.answer) { s.answer.stop(); s.answer.done = true; }
  }

  async function start() {
    if (s || !host) return;
    /** @type {MediaStream} */
    let stream;
    try { stream = await Microphone.open({ echoCancellation: true, noiseSuppression: true, autoGainControl: true }); }
    catch (err) { toast(/** @type {Error} */ (err).message); return; }
    if (s) { stream.getTracks().forEach(t => t.stop()); return; }
    if (typeof hush === "function") hush();
    VoicePlayer.unlock();
    const ctx = new AudioContext();
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 1024;
    const source = ctx.createMediaStreamSource(stream);
    source.connect(analyser);
    // The microphone's samples, handed over as they come; it sounds nowhere.
    const tap = ctx.createScriptProcessor(TALK_TAP_FRAMES, 1, 1);
    const mute = ctx.createGain();
    mute.gain.value = 0;
    source.connect(tap); tap.connect(mute); mute.connect(ctx.destination);
    s = { stream, ctx, analyser, samples: new Float32Array(analyser.fftSize), floor: 0.01, state: "listening", rate: ctx.sampleRate, pcm: [], kept: 0, heard: false, voiceFrom: 0, voiceAt: 0, writing: 0, answer: null, speaker: VoicePlayer.speaker({ onChange: () => settle() }), timer: 0, tap };
    tap.onaudioprocess = capture;
    s.timer = setInterval(tick, TALK_TICK_MS);
    render();
  }

  function end() {
    if (!s) return;
    const was = s;
    hushAnswer();
    clearInterval(was.timer);
    s = null;
    was.tap.onaudioprocess = null;
    was.stream.getTracks().forEach((/** @type {MediaStreamTrack} */ t) => t.stop());
    was.ctx.close().catch(() => {});
    render();
  }

  return {
    /**
     * Show the talk button in a composer whose conversation can hold a
     * voice conversation, and the conversation held, if any.
     * @param {HTMLFormElement} form @param {any} record @param {any} conv
     * @returns {() => void} the composer is gone
     */
    mount(form, record, conv) {
      const button = /** @type {?HTMLButtonElement} */ ($("[data-voice-talk]", form));
      if (!button) return () => {};
      if (!conv.talk || !supported()) { button.hidden = true; return () => {}; }
      button.hidden = false;
      clearTimeout(leaving);
      host = { form, record, conv };
      button.onclick = () => (s ? end() : start());
      render();
      return () => {
        if (host?.form !== form) return;
        host = null;
        leaving = window.setTimeout(() => { if (!host) end(); }, TALK_REMOUNT_MS);
      };
    },
    end,
    active: () => !!s,
  };
})();
