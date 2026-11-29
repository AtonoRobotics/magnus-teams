// The welcome conversation (decisions/2026-11-28-onboarding-in-magnus.md):
// at first sign-in the opener posts Magnus's welcome in the person's main
// conversation, and finishing the onboarding lands there. In that
// conversation only, Magnus's offers are grouped by the card's `group`:
// "Keep running" (keep_running) and then "Hand off now" (hand_off). Every other
// conversation is drawn as it always is.
"use strict";

const Welcome = (() => {
  /** @typedef {{ welcome_thread: ?string, discovery: "running"|"done"|"none" }} OnboardingState */
  /** @type {?OnboardingState} */
  let info = null;
  /** @type {?Promise<?OnboardingState>} */
  let asking = null;

  /** GET /v1/onboarding again. A server without it has no welcome thread. */
  async function refresh() {
    try { info = await Server.call("GET", "/v1/onboarding", undefined, { background: true }); }
    catch (err) { if (/** @type {any} */ (err)?.status === 404) info = { welcome_thread: null, discovery: "none" }; }
    return info;
  }

  /** How long Finish setup waits for the welcome conversation to open. */
  const WELCOME_WAIT_MS = 20000;
  /** How often it looks again while it waits. */
  const WELCOME_POLL_MS = 1000;

  /**
   * Ask the server to open the welcome (POST /v1/onboarding/start; once
   * ever, even with nothing connected), then wait a little for its thread.
   * A server without the route falls back to reading the state.
   */
  async function start() {
    try { info = await Server.call("POST", "/v1/onboarding/start", undefined, { background: true }); }
    catch (err) { if (/** @type {any} */ (err)?.status !== 404) throw err; return (asking = Promise.resolve(await refresh())); }
    // The welcome opens even with nothing connected ("discovery": "none"), so wait for its thread whatever discovery says.
    for (let waited = 0; !info?.welcome_thread && waited < WELCOME_WAIT_MS; waited += WELCOME_POLL_MS) {
      await new Promise(r => setTimeout(r, WELCOME_POLL_MS));
      await refresh();
    }
    asking = Promise.resolve(info);
    return info;
  }

  /** The state, read once and then kept until refreshed. */
  const ready = () => (asking ||= refresh());

  /** Whether `thread` is the person's welcome conversation. @param {?string} thread */
  const isWelcome = thread => !!thread && info?.welcome_thread === thread;

  /** Whether discovery is still reading the person's mail and calendar. */
  const reading = () => info?.discovery === "running";

  const isOffer = (/** @type {any} */ e) => e?.kind === "suggestion_card";

  /**
   * The entries with the offers together where the first one stood: those
   * that keep running, then those to hand off now.
   * @param {any[]} entries
   */
  function arrange(entries) {
    const offers = entries.filter(isOffer);
    if (!offers.length) return entries;
    const keep = offers.filter(Onboarding.keeps), now = offers.filter(e => !Onboarding.keeps(e));
    const at = entries.findIndex(isOffer), rest = entries.filter(e => !isOffer(e));
    return [...rest.slice(0, at), ...keep, ...now, ...rest.slice(at)];
  }

  /** The heading over the first offer of each group. @param {any} e @param {number} i @param {any[]} entries */
  function heading(e, i, entries) {
    if (!isOffer(e)) return "";
    const kind = Onboarding.keeps(e), prev = entries[i - 1];
    if (isOffer(prev) && Onboarding.keeps(prev) === kind) return "";
    return `<h2 class="welcome-group">${kind ? "Keep running" : "Hand off now"}</h2>`;
  }

  /**
   * The personal chat's conversation, grouped when it is the welcome one.
   * @param {any} conv personalChat(thread) @param {?string} thread
   */
  function wrap(conv, thread) {
    if (!thread) return conv;
    // Changed in place: the conversation keeps its own state on itself.
    const load = conv.load, before = conv.beforeItem;
    conv.load = async (/** @type {any} */ view) => {
      const [entries] = await Promise.all([load.call(conv, view), ready()]);
      return entries && isWelcome(thread) ? arrange(entries) : entries;
    };
    conv.beforeItem = (/** @type {any} */ e, /** @type {number} */ i, /** @type {any[]} */ entries, /** @type {any} */ view) =>
      `${before?.call(conv, e, i, entries, view) || ""}${isWelcome(thread) ? heading(e, i, entries) : ""}`;
    return conv;
  }

  return { refresh, start, ready, isWelcome, reading, arrange, heading, wrap };
})();
