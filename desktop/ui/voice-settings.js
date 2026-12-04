// Settings › Voice: the voice Magnus speaks in, and how fast, when it reads
// an answer aloud and in voice conversations. The choices are the person's
// own and kept on the server (`voice` and `voice_speed` in
// /v1/preferences), so every app and browser they use hears the same.
// Choosing a voice or a speed plays a short sample.
"use strict";

/** What a chosen voice says, so the person hears it before talking. */
const VOICE_SAMPLE = "Hi, this is how I sound when I read to you or talk with you.";

/** @typedef {{ id: string, name: string, about: string }} VoiceChoice */
/** @typedef {{ slowest: number, fastest: number, normal: number }} VoiceSpeeds */
/** The steps the speed moves in. */
const VOICE_SPEED_STEP = 0.05;
/** A speed as it is shown: 1.15×. @param {number} x */
const speedLabel = x => `${(Math.round(x * 100) / 100).toFixed(2).replace(/0$/, "")}×`;

async function voiceSection(/** @type {HTMLElement} */ el) {
  /** @type {?{ stop: () => void }} */
  let playing = null;
  const hear = async () => {
    playing?.stop();
    VoicePlayer.unlock();
    const s = VoicePlayer.speaker();
    playing = s;
    s.say(VOICE_SAMPLE);
    try { await s.idle(); } catch (err) { toast(/** @type {Error} */ (err).message); }
  };
  const draw = async () => {
    /** @type {{ installed: boolean, voices: VoiceChoice[], default: string, speeds: VoiceSpeeds }} */
    const v = await Server.voices();
    App.prefs = await Server.preferences.get();
    const mine = App.prefs.voice || v.default;
    const pace = App.prefs.voice_speed ?? v.speeds.normal;
    if (!v.installed) {
      paint(el, `<h2>Voice</h2><p class="muted" data-no-voice>This server has no voice of its own yet, so Magnus speaks in this device's voice. Once your administrator adds one, you can choose it here.</p>`);
      return;
    }
    paint(el, `<h2>Voice</h2><p class="muted">The voice Magnus speaks in when it reads an answer aloud and when you talk with it. Choosing one plays a sample.</p>
      <div class="card" role="radiogroup" aria-label="Magnus's voice">${v.voices.map(c => `<label class="row toggle"><input type="radio" name="voice" data-voice="${esc(c.id)}" ${c.id === mine ? "checked" : ""}>
        <span><span>${esc(c.name)}</span><span class="small muted" style="display:block">${esc(c.about)}</span></span></label>`).join("")}</div>
      <h3 id="voice-speed-h">Speed</h3>
      <div class="card"><div class="row"><span class="small muted">Slower</span>
        <input type="range" data-voice-speed min="${v.speeds.slowest}" max="${v.speeds.fastest}" step="${VOICE_SPEED_STEP}" value="${pace}" aria-labelledby="voice-speed-h" aria-valuetext="${esc(speedLabel(pace))}">
        <span class="small muted">Faster</span><output data-voice-speed-shown>${esc(speedLabel(pace))}</output>
        ${pace !== v.speeds.normal ? `<button type="button" class="link small" data-act="normal-speed" data-value="${v.speeds.normal}">Normal speed</button>` : ""}</div></div>
      <div class="row" style="margin-top:8px"><button type="button" data-act="hear">Hear it</button></div>`);
  };
  /** Keep `change` as the person's own, then let them hear it. @param {Record<string, any>} change */
  const choose = async change => {
    try {
      App.prefs = await Server.preferences.set(change);
      toast("Saved.");
      if ("voice_speed" in change) await draw();
      await hear();
    } catch (err) { toast(/** @type {Error} */ (err).message); await draw(); }
  };
  el.onchange = e => {
    const t = /** @type {HTMLInputElement} */ (e.target);
    const r = t.closest?.("input[data-voice]");
    if (r) return choose({ voice: /** @type {HTMLInputElement} */ (r).dataset.voice });
    const sp = t.closest?.("input[data-voice-speed]");
    if (sp) return choose({ voice_speed: Number(/** @type {HTMLInputElement} */ (sp).value) });
  };
  // While the slider moves, the speed it would be is shown beside it.
  el.oninput = e => {
    const sp = /** @type {HTMLInputElement} */ (e.target).closest?.("input[data-voice-speed]");
    const shown = sp && el.querySelector?.("[data-voice-speed-shown]");
    if (shown) shown.textContent = speedLabel(Number(/** @type {HTMLInputElement} */ (sp).value));
  };
  el.onclick = e => {
    const b = /** @type {Element} */ (e.target).closest?.("[data-act]");
    if (b?.getAttribute("data-act") === "hear") hear();
    if (b?.getAttribute("data-act") === "normal-speed") choose({ voice_speed: Number(b.getAttribute("data-value")) });
  };
  onLeave(() => playing?.stop());
  await draw();
}
