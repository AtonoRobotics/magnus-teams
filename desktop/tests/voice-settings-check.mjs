// Settings › Voice (desktop/ui/voice-settings.js): the voices and paces the
// server offers, the person's own chosen, a choice saved as their
// preference and heard at once; with no voice on the server, only why there
// is none.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "../ui/voice-settings.js"), "utf8");
const VOICES = [
  { id: "US_Emma", name: "Emma", about: "American English, a woman's voice" },
  { id: "UK_Charlotte", name: "Charlotte", about: "British English, a woman's voice" },
  { id: "UK_George", name: "George", about: "British English, a man's voice" },
];

/** The section, drawn against a server with `installed` and the person's `prefs`. */
async function section(installed, prefs) {
  const seen = { set: [], said: [], toasts: [] };
  const el = { html: "" };
  const ctx = vm.createContext({
    App: {},
    Server: {
      voices: async () => ({ installed, voices: VOICES, default: "US_Emma", speeds: { slowest: 0.75, fastest: 1.3, normal: 1 } }),
      preferences: { get: async () => ({ ...prefs }), set: async c => { seen.set.push(c); Object.assign(prefs, c); return { ...prefs }; } },
    },
    VoicePlayer: { unlock() {}, speaker: () => ({ say: t => seen.said.push(t), idle: async () => {}, stop() {} }) },
    paint: (e, html) => { e.html = html; },
    esc: s => String(s),
    toast: m => seen.toasts.push(m),
    onLeave() {},
  });
  vm.runInContext(`${source}\nthis.voiceSection = voiceSection;`, ctx);
  await ctx.voiceSection(el);
  return { el, seen };
}

{
  const { el, seen } = await section(true, { voice: "UK_Charlotte" });
  for (const v of VOICES) assert.ok(el.html.includes(`data-voice="${v.id}"`) && el.html.includes(v.name) && el.html.includes(v.about), `${v.name} is not offered`);
  assert.match(el.html, /data-voice="UK_Charlotte" checked/, "the person's own voice is not the one chosen");
  assert.doesNotMatch(el.html, /data-voice="US_Emma" checked/);

  const picked = { dataset: { voice: "UK_George" } };
  await el.onchange({ target: { closest: s => (s === "input[data-voice]" ? picked : null) } });
  assert.deepEqual(seen.set.map(c => JSON.stringify(c)), [JSON.stringify({ voice: "UK_George" })], "the choice was not saved as the person's preference");
  assert.equal(seen.said.length, 1, "the chosen voice was not heard");
  assert.deepEqual(seen.toasts, ["Saved."]);

  const button = act => ({ target: { closest: s => (s === "[data-act]" ? { getAttribute: a => ({ "data-act": act, "data-value": "1" })[a] } : null) } });
  el.onclick(button("hear"));
  assert.equal(seen.said.length, 2, "Hear it played nothing");

  assert.match(el.html, /data-voice-speed min="0.75" max="1.3" step="0.05" value="1"/, "the speed is not offered from slowest to fastest at the person's own");
  assert.doesNotMatch(el.html, /normal-speed/, "Normal speed was offered at normal speed");
  const slider = { value: "1.2" };
  await el.onchange({ target: { closest: s => (s === "input[data-voice-speed]" ? slider : null) } });
  assert.equal(JSON.stringify(seen.set.at(-1)), JSON.stringify({ voice_speed: 1.2 }), "the speed was not saved as a number");
  assert.equal(seen.said.length, 3, "the new speed was not heard");
  assert.match(el.html, /value="1.2"/);
  assert.match(el.html, /1\.2×/);
  assert.match(el.html, /data-act="normal-speed"/, "a changed speed cannot go back to normal");
  await el.onclick(button("normal-speed"));
  await new Promise(r => setTimeout(r, 0));
  assert.equal(JSON.stringify(seen.set.at(-1)), JSON.stringify({ voice_speed: 1 }));
}
{
  const { el } = await section(true, {});
  assert.match(el.html, /data-voice="US_Emma" checked/, "someone who chose nothing is not shown the default");
}
{
  const { el } = await section(false, {});
  assert.match(el.html, /data-no-voice/);
  assert.doesNotMatch(el.html, /data-voice=/, "voices were offered on a server with none");
}
console.log("voice-settings-check: ok");
