// Crisp bundled SVG brand marks for built-in connectors and local desktop
// programs. Kept in a separate module so app.js stays lean and CSP
// (img-src 'self' data:) is respected without external icon fetches.
"use strict";

const AppLogos = (() => {
  const wrap = (body, vb = "0 0 24 24") =>
    `<svg class="ctile-svg" viewBox="${vb}" fill="none" aria-hidden="true">${body}</svg>`;

  /** @type {Record<string, string>} */
  const MARKS = {
    github: wrap('<path fill="currentColor" fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.48 2 2 6.58 2 12.23c0 4.52 2.87 8.35 6.84 9.7.5.1.68-.22.68-.49 0-.24-.01-1.05-.01-1.9-2.78.62-3.37-1.21-3.37-1.21-.45-1.18-1.11-1.49-1.11-1.49-.91-.64.07-.62.07-.62 1 .07 1.53 1.06 1.53 1.06.89 1.57 2.34 1.12 2.91.85.09-.66.35-1.12.63-1.38-2.22-.26-4.55-1.14-4.55-5.06 0-1.12.39-2.03 1.03-2.75-.1-.26-.45-1.3.1-2.71 0 0 .84-.27 2.75 1.05a9.35 9.35 0 0 1 5 0c1.91-1.32 2.75-1.05 2.75-1.05.55 1.41.2 2.45.1 2.71.64.72 1.03 1.63 1.03 2.75 0 3.93-2.34 4.8-4.57 5.05.36.32.68.94.68 1.9 0 1.37-.01 2.47-.01 2.81 0 .27.18.59.69.49A10.22 10.22 0 0 0 22 12.23C22 6.58 17.52 2 12 2Z"/>'),
    gitlab: wrap('<path fill="#E24329" d="m12 21.4 3.68-11.33H8.32L12 21.4Z"/><path fill="#FC6D26" d="M12 21.4 8.32 10.07H3.16L12 21.4Z"/><path fill="#FCA326" d="M3.16 10.07 2.04 13.5a.76.76 0 0 0 .28.85L12 21.4 3.16 10.07Z"/><path fill="#E24329" d="M3.16 10.07h5.16L6.1 3.24a.38.38 0 0 0-.72 0l-2.22 6.83Z"/><path fill="#FC6D26" d="m12 21.4 3.68-11.33h5.16L12 21.4Z"/><path fill="#FCA326" d="m20.84 10.07 1.12 3.43a.76.76 0 0 1-.28.85L12 21.4l8.84-11.33Z"/><path fill="#E24329" d="M20.84 10.07h-5.16L17.9 3.24a.38.38 0 0 1 .72 0l2.22 6.83Z"/>'),
    slack: wrap('<path fill="#E01E5A" d="M6.2 15.1a1.9 1.9 0 1 1-1.9-1.9h1.9v1.9Zm.96 0a1.9 1.9 0 1 1 3.8 0v4.75a1.9 1.9 0 1 1-3.8 0V15.1Z"/><path fill="#36C5F0" d="M9.06 6.2a1.9 1.9 0 1 1 1.9-1.9v1.9H9.06Zm0 .96a1.9 1.9 0 1 1 0 3.8H4.3a1.9 1.9 0 1 1 0-3.8h4.76Z"/><path fill="#2EB67D" d="M17.96 9.06a1.9 1.9 0 1 1 1.9 1.9h-1.9V9.06Zm-.96 0a1.9 1.9 0 1 1-3.8 0V4.3a1.9 1.9 0 1 1 3.8 0v4.76Z"/><path fill="#ECB22E" d="M15.1 17.96a1.9 1.9 0 1 1-1.9 1.9v-1.9h1.9Zm0-.96a1.9 1.9 0 1 1 0-3.8h4.76a1.9 1.9 0 1 1 0 3.8H15.1Z"/>'),
    google: wrap('<path fill="#EA4335" d="M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1 7.7 1 3.99 3.47 2.18 7.07l3.66 2.84c.87-2.6 3.3-4.53 6.16-4.53Z"/><path fill="#4285F4" d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.77h3.57c2.08-1.92 3.28-4.74 3.28-8.1Z"/><path fill="#FBBC05" d="M5.84 14.09a6.97 6.97 0 0 1 0-4.18V7.07H2.18a11 11 0 0 0 0 9.86l3.66-2.84Z"/><path fill="#34A853" d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.77c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84C3.99 20.53 7.7 23 12 23Z"/>'),
    microsoft: wrap('<rect x="3" y="3" width="8.5" height="8.5" fill="#F25022"/><rect x="12.5" y="3" width="8.5" height="8.5" fill="#7FBA00"/><rect x="3" y="12.5" width="8.5" height="8.5" fill="#00A4EF"/><rect x="12.5" y="12.5" width="8.5" height="8.5" fill="#FFB900"/>'),
    asana: wrap('<circle cx="12" cy="7.5" r="3.2" fill="#fff"/><circle cx="7.2" cy="15.8" r="3.2" fill="#fff"/><circle cx="16.8" cy="15.8" r="3.2" fill="#fff"/>'),
    cloudflare: wrap('<path fill="#fff" d="M16.9 15.8H6.5a2.8 2.8 0 0 1-.35-5.58 4.6 4.6 0 0 1 8.83-1.26 3.2 3.2 0 0 1 1.92 6.84Z"/>'),
    huggingface: wrap('<circle cx="12" cy="12" r="8.5" fill="#FFD21E"/><circle cx="9.2" cy="10.2" r="1.2" fill="#1F2937"/><circle cx="14.8" cy="10.2" r="1.2" fill="#1F2937"/><path stroke="#1F2937" stroke-width="1.5" stroke-linecap="round" d="M8.8 14.1c.85 1.15 2 1.7 3.2 1.7s2.35-.55 3.2-1.7"/>'),
    sentry: wrap('<path fill="currentColor" d="M13.2 4.2a1.4 1.4 0 0 0-2.4 0L3.3 17.1a1.4 1.4 0 0 0 1.2 2.1h3.2v-2H5.6l6.4-11 4.2 7.2h-2.1v2h3.5a1.4 1.4 0 0 0 1.2-2.1L13.2 4.2ZM9.4 13.6a5.4 5.4 0 0 1 1.6 3.6h2a7.4 7.4 0 0 0-2.6-5.2l-1 1.6Z"/>'),
    shopify: wrap('<path fill="#95BF47" d="M17.8 6.8 16.5 6a.7.7 0 0 0-.7.05c-.2.15-.3.38-.25.63l.1.52h-1.8c-.2-1.6-1.15-2.7-2.4-2.7-1.35 0-2.3 1.2-2.45 2.7H7.2a.7.7 0 0 0-.7.63L5 18.8a.7.7 0 0 0 .68.8h12.64a.7.7 0 0 0 .68-.8l-1.2-11.4Zm-6.35-1.1c.65 0 1.15.65 1.3 1.5h-2.6c.15-.85.65-1.5 1.3-1.5Z"/><path fill="#fff" d="M12.2 11.4c-.6-.2-.9-.4-.9-.7 0-.35.3-.55.75-.55.5 0 .9.2 1.2.4l.45-.95a2.6 2.6 0 0 0-1.65-.5c-1.15 0-1.95.65-1.95 1.6 0 .8.6 1.25 1.45 1.55.65.25.85.45.85.8 0 .4-.35.65-.9.65-.55 0-1.05-.25-1.4-.55l-.5.95c.45.4 1.15.65 1.85.65 1.25 0 2.05-.65 2.05-1.65 0-.8-.55-1.3-1.25-1.7Z"/>'),
    supabase: wrap('<path fill="#3ECF8E" d="M13.3 20.6c-.45.57-1.37.26-1.38-.47L11.75 12h7.4c1.34 0 2.08 1.56 1.24 2.61L13.3 20.6Z"/><path fill="#1E9E68" d="M10.7 3.4c.45-.57 1.37-.26 1.38.47L12.25 12h-7.4c-1.34 0-2.08-1.56-1.24-2.61L10.7 3.4Z"/>'),
    vercel: wrap('<path fill="currentColor" d="m12 4 9.2 16H2.8L12 4Z"/>'),
    blender: wrap('<circle cx="13.2" cy="13.2" r="5.5" stroke="#fff" stroke-width="2.2"/><circle cx="13.2" cy="13.2" r="2.2" fill="#38BDF8"/><path stroke="#fff" stroke-width="2.2" stroke-linecap="round" d="M11 8 6.5 5.5M8.2 11.5H4.2M9.2 15.8 5.8 18.5"/>'),
    freecad: wrap('<path fill="#fff" d="M6 4h11v3.5H9.8v3.2h5.5V14H9.8v6H6V4Z"/><circle cx="16.5" cy="16.5" r="3" fill="#EF4444"/>'),
    fusion: wrap('<path fill="#fff" d="M7 5h10l-2.2 3.5H10.5v2.7h4.8l-2 3.3h-2.8V19H7V5Z"/>'),
    "autodesk-fusion": wrap('<path fill="#fff" d="M7 5h10l-2.2 3.5H10.5v2.7h4.8l-2 3.3h-2.8V19H7V5Z"/>'),
    solidworks: wrap('<rect x="4.5" y="4.5" width="15" height="15" rx="3" fill="#fff"/><path fill="#DC2626" d="M14.8 9.2c-.5-.35-1.15-.55-1.95-.55-1.4 0-2.35.7-2.35 1.75 0 1 .75 1.45 1.9 1.75.75.2 1.1.4 1.1.8 0 .45-.45.75-1.15.75-.75 0-1.4-.25-1.95-.65l-.7 1.35c.65.45 1.55.75 2.6.75 1.55 0 2.6-.75 2.6-1.85 0-1-.7-1.5-1.95-1.8-.75-.2-1.05-.38-1.05-.75 0-.4.4-.65 1-.65.6 0 1.15.2 1.6.5l.35-1.35Z"/>'),
    linear: wrap('<circle cx="12" cy="12" r="9.5" fill="#5E6AD2"/><path d="M6.8 14.8 9.2 17.2M6.2 11.4l6.4 6.4M7.5 8.5l8 8" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/><path d="M12 5.5a6.5 6.5 0 0 1 6.5 6.5" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/>'),
    canva: wrap('<circle cx="12" cy="12" r="9.5" fill="#7D2AE8"/><path d="M15.4 14.3c-.9 1.3-2.3 2.1-3.9 2.1-2.5 0-4.3-1.9-4.3-4.5 0-2.8 2-4.8 4.6-4.8 1.4 0 2.5.6 3.2 1.6" stroke="#fff" stroke-width="2" stroke-linecap="round"/>'),
  };

  /** @type {Array<[RegExp, string, string]>} */
  const RULES = [
    [/outlook|onedrive|microsoft|excel/, "microsoft", "mail"],
    [/mail|gmail|email|inbox|google|calendar|meeting|invite|schedule conflict|\bdrive\b|spreadsheet|xlsx|docs|slides|tasks/, "google", "mail"],
    [/github|\bpr\b|pull request/, "github", "code"],
    [/gitlab/, "gitlab", "code"],
    [/slack|\bchannel\b/, "slack", "chat"],
    [/linear/, "linear", "code"],
    [/asana/, "asana", "work"],
    [/canva|poster|brand template/, "canva", "design"],
    [/sentry/, "sentry", "code"],
    [/shopify/, "shopify", "work"],
    [/supabase/, "supabase", "code"],
    [/vercel/, "vercel", "code"],
    [/cloudflare/, "cloudflare", "code"],
  ];

  /** @param {string} name */
  function svg(name) {
    return MARKS[String(name || "").toLowerCase()] || "";
  }

  /** @param {string} text */
  function forText(text) {
    const hay = String(text || "").toLowerCase();
    for (const [re, id, cls] of RULES) {
      if (re.test(hay) && MARKS[id]) return { id, cls, svg: MARKS[id] };
    }
    return null;
  }

  return { svg, forText };
})();
