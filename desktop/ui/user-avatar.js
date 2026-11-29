// A person's avatar as the app draws it: their initials, a preset, or an
// uploaded photo, wherever a shared project shows who is there.
"use strict";

const UserAvatar = (() => {
  const PRESETS = [
    { id: "indigo", label: "Indigo", bg: "linear-gradient(135deg,#7C8CFF,#3B5BDB)" },
    { id: "emerald", label: "Emerald", bg: "linear-gradient(135deg,#34D399,#059669)" },
    { id: "amber", label: "Amber", bg: "linear-gradient(135deg,#FBBF24,#D97706)" },
    { id: "rose", label: "Rose", bg: "linear-gradient(135deg,#FB7185,#E11D48)" },
    { id: "silver", label: "Silver", bg: "linear-gradient(135deg,#E4E4E7,#52525B)" },
  ];

  /** @param {string} name */
  function initials(name) {
    return String(name || "?").trim().split(/\s+/).map(w => w[0] || "").join("").slice(0, 2).toUpperCase() || "?";
  }

  /**
   * Renders a user's avatar (`default`, `preset`, or `photo`) with safe fallback.
   * @param {string} name
   * @param {{ kind?: "default"|"preset"|"photo", id?: string, blob_id?: string } | null | undefined} avatar
   * @param {string} [size]
   */
  function html(name, avatar, size = "md") {
    const sz = size === "sm" ? " user-avatar-sm" : size === "lg" ? " user-avatar-lg" : "";
    const letters = esc(initials(name));
    if (avatar && avatar.kind === "photo" && avatar.blob_id) {
      const src = `/v1/files/${enc(avatar.blob_id)}`;
      return `<span class="user-avatar${sz} is-photo" title="${esc(name)}"><img src="${esc(src)}" alt="${esc(name)}" loading="lazy"></span>`;
    }
    if (avatar && avatar.kind === "preset" && avatar.id) {
      // Profiles keep the ids presets had in the retired look ("aurora-indigo").
      const id = avatar.id.replace(/^aurora-/, "");
      const p = PRESETS.find(x => x.id === id) || PRESETS[0];
      return `<span class="user-avatar${sz} is-preset" style="background:${p.bg}" aria-hidden="true" title="${esc(name)}">${letters}</span>`;
    }
    return `<span class="user-avatar${sz}" aria-hidden="true" title="${esc(name)}">${letters}</span>`;
  }

  return { PRESETS, initials, html };
})();
