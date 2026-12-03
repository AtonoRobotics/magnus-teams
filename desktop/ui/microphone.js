// The microphone, opened for talking with Magnus or recording a message.
// When the system refuses it, the person is told which switch is off and
// where it is, instead of only that it failed.
"use strict";

const Microphone = (() => {
  const agent = typeof navigator !== "undefined" ? navigator.userAgent || "" : "";
  /** Where this system keeps its microphone switch. */
  function where() {
    if (/Windows/.test(agent)) return "Turn it on in Windows Settings, Privacy & security, Microphone, with “Let desktop apps access your microphone” on, then try again.";
    if (/Mac OS X|Macintosh/.test(agent)) return "Turn it on in System Settings, Privacy & Security, Microphone, then try again.";
    return "Allow it in your system's privacy settings, then try again.";
  }
  /** What a refusal means, in the person's terms. @param {any} err */
  function why(err) {
    switch (err?.name) {
      case "NotFoundError": case "OverconstrainedError": return "Magnus cannot hear you: this computer has no microphone it can use.";
      case "NotReadableError": case "AbortError": return `Magnus cannot hear you: another app has the microphone, or the system has it switched off. ${where()}`;
      default: return `Magnus cannot hear you: the microphone is off for this app. ${where()}`;
    }
  }
  return {
    /** A stream from the microphone, or an error saying what to do. @param {boolean | MediaTrackConstraints} audio */
    async open(audio = true) {
      if (!navigator.mediaDevices?.getUserMedia) throw new Error("Magnus cannot hear you: this app has no microphone on this system.");
      try { return await navigator.mediaDevices.getUserMedia({ audio }); } catch (err) { throw new Error(why(err)); }
    },
  };
})();
