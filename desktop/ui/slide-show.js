// A presentation shown as a slideshow (decisions/2026-12-10-presentations-render-in-magnus.md):
// the deck as the editor draws it, edits not yet saved included, full
// screen and one slide at a time, as PowerPoint presents. → , Space, Page
// Down or a click go on; ← , Page Up or Backspace go back; Home and End go to
// the first and last; Escape ends it. Nothing in the deck runs.
const SlideShow = (() => {
  const ON = new Set(["ArrowRight", "ArrowDown", " ", "PageDown", "Enter", "n"]);
  const BACK = new Set(["ArrowLeft", "ArrowUp", "PageUp", "Backspace", "p"]);
  /** How long the slide number shows after a change, in milliseconds. */
  const COUNT_SHOWN_MS = 1500;
  const STYLE = `html, body.show { margin: 0; height: 100%; background: #000; overflow: hidden; }
    body.show { display: grid; place-items: center; padding: 0; cursor: default; }
    body.show section.slide { display: none; margin: 0; box-shadow: none; max-width: none; }
    body.show section.slide.on { display: block; }`;

  /**
   * Present a deck's page, from slide `from` (0 on).
   * @param {string} page the page as the editor holds it @param {string} title @param {number} [from]
   */
  function present(page, title, from = 0) {
    const box = document.createElement("div");
    box.className = "slideshow";
    box.setAttribute("role", "dialog");
    box.setAttribute("aria-label", `${title}: slideshow`);
    const frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-same-origin");
    frame.title = title;
    const count = document.createElement("p");
    count.className = "slideshow-count";
    count.setAttribute("aria-live", "polite");
    box.append(frame, count);
    document.body.append(box);
    let at = from, timer = 0;
    /** @type {HTMLElement[]} */
    let slides = [];
    const fit = () => {
      const s = slides[at];
      if (!s) return;
      s.style.width = "100vw";
      const ratio = s.offsetWidth / Math.max(1, s.offsetHeight);
      s.style.width = `min(100vw, ${100 * ratio}vh)`;
    };
    /** @param {number} n */
    const show = n => {
      at = Math.max(0, Math.min(slides.length - 1, n));
      slides.forEach((s, i) => s.classList.toggle("on", i === at));
      fit();
      count.textContent = `${at + 1} / ${slides.length}`;
      count.classList.add("shown");
      clearTimeout(timer);
      timer = window.setTimeout(() => count.classList.remove("shown"), COUNT_SHOWN_MS);
    };
    const end = () => {
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("resize", fit);
      if (document.fullscreenElement === box) document.exitFullscreen().catch(() => {});
      box.remove();
    };
    /** @param {KeyboardEvent} e */
    function key(e) {
      if (e.key === "Escape") end();
      else if (ON.has(e.key)) show(at + 1);
      else if (BACK.has(e.key)) show(at - 1);
      else if (e.key === "Home") show(0);
      else if (e.key === "End") show(slides.length - 1);
      else return;
      e.preventDefault();
    }
    frame.onload = () => {
      const doc = /** @type {Document} */ (frame.contentDocument);
      doc.querySelectorAll("[contenteditable]").forEach(el => el.removeAttribute("contenteditable"));
      const style = doc.createElement("style");
      style.textContent = STYLE;
      doc.head.append(style);
      doc.body.classList.add("still", "show");
      slides = /** @type {HTMLElement[]} */ ([...doc.querySelectorAll("section.slide")]);
      if (!slides.length) { end(); return; }
      doc.addEventListener("keydown", key, true);
      doc.addEventListener("click", e => show(at + (e.clientX < doc.documentElement.clientWidth / 4 ? -1 : 1)));
      show(at);
    };
    frame.srcdoc = page;
    document.addEventListener("keydown", key, true);
    window.addEventListener("resize", fit);
    document.addEventListener("fullscreenchange", () => { if (!document.fullscreenElement && box.isConnected) end(); });
    box.requestFullscreen?.().catch(() => { /* shown over the window */ });
    return { show, end, at: () => at };
  }

  return { present };
})();
if (typeof module !== "undefined") module.exports = SlideShow;
