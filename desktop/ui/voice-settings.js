// Settings › Voice: the voice Magnus speaks in, when it reads an answer
// aloud and in voice conversations. The choice is the person's own and
// kept on the server (`voice` in /v1/preferences), so every app and browser
// they use hears the same one. Choosing a voice plays a short sample in it.
"use strict";

/** What a chosen voice says, so the person hears it before talking. */
const VOICE_SAMPLE = "Hi, this is how I sound when I read to you or talk with you.";

/** @typedef {{ id: string, name: string, about: string }} VoiceChoice */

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
    /** @type {{ installed: boolean, voices: VoiceChoice[], default: string }} */
    const v = await Server.voices();
    App.prefs = await Server.preferences.get();
    const mine = App.prefs.voice || v.default;
    if (!v.installed) {
      paint(el, `<h2>Voice</h2><p class="muted" data-no-voice>This server has no voice of its own yet, so Magnus speaks in this device's voice. Once your administrator adds one, you can choose it here.</p>`);
      return;
    }
    paint(el, `<h2>Voice</h2><p class="muted">The voice Magnus speaks in when it reads an answer aloud and when you talk with it. Choosing one plays a sample.</p>
      <div class="card" role="radiogroup" aria-label="Magnus's voice">${v.voices.map(c => `<label class="row toggle"><input type="radio" name="voice" data-voice="${esc(c.id)}" ${c.id === mine ? "checked" : ""}>
        <span><span>${esc(c.name)}</span><span class="small muted" style="display:block">${esc(c.about)}</span></span></label>`).join("")}</div>
      <div class="row" style="margin-top:8px"><button type="button" data-act="hear">Hear it</button></div>`);
  };
  el.onchange = async e => {
    const r = /** @type {HTMLInputElement} */ (e.target).closest?.("input[data-voice]");
    if (!r) return;
    try {
      App.prefs = await Server.preferences.set({ voice: r.dataset.voice });
      toast("Saved.");
      await hear();
    } catch (err) { toast(/** @type {Error} */ (err).message); await draw(); }
  };
  el.onclick = e => {
    if (/** @type {Element} */ (e.target).closest?.('[data-act="hear"]')) hear();
  };
  onLeave(() => playing?.stop());
  await draw();
}
