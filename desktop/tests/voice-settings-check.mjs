// Settings › Voice (desktop/ui/voice-settings.js): the voices the server
// offers, the person's own one chosen, a choice saved as their preference
// and heard at once; with no voice on the server, only why there is none.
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
      voices: async () => ({ installed, voices: VOICES, default: "US_Emma" }),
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

  el.onclick({ target: { closest: s => (s === '[data-act="hear"]' ? {} : null) } });
  assert.equal(seen.said.length, 2, "Hear it played nothing");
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
