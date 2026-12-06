// The share review (desktop/ui/chat-share.js) as Magnus's share card opens
// it: the people Magnus named are picked, so Share is ready, the documents
// made in the chat are listed as going with it, and one that used the
// person's private data is listed with the private answers, going with it
// unless they choose to leave it out.
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
const here = new URL(".", import.meta.url).pathname;

const esc = s => String(s).replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const scope = vm.createContext({ esc, enc: encodeURIComponent, icon: () => "", console });
vm.runInContext(readFileSync(`${here}../ui/chat-share.js`, "utf8"), scope, { filename: "chat-share.js" });
const ChatShare = vm.runInContext("ChatShare", scope);

const people = [{ id: "jill", name: "Jillian" }, { id: "mo", name: "Mo" }];
const preview = {
  private_answers: [],
  documents: [{ id: "art_1", title: "Shared plan", apps: [] }, { id: "art_2", title: "Supplier notes", apps: ["Gmail"] }],
  project: { id: "ws1", name: "Magnus Logistics" },
};

const picked = ChatShare.dialogHtml(people, preview, "Create a shared word document", ["jill"]);
assert.match(picked, /value="jill" checked/, "Jillian is picked");
assert.doesNotMatch(picked, /value="mo" checked/);
assert.doesNotMatch(picked, /data-share-go disabled/, "with someone picked, Share is ready");
assert.doesNotMatch(picked, /name="where"/, "picked people share it with them, not into the project");
assert.match(picked, /Its 2 documents go with it/);
assert.match(picked, /Shared plan/);
assert.match(picked, /Gmail:<\/span> The document “Supplier notes”/, "a private document is listed with its app");
assert.match(picked, /name="private" value="all" checked/, "it goes with the chat unless the person leaves it out: private data never stops a share");
assert.doesNotMatch(picked, /value="out" checked/);

const plain = ChatShare.dialogHtml(people, { private_answers: [], documents: [] }, "A chat");
assert.match(plain, /data-share-go disabled/, "with no one picked, Share waits");
assert.doesNotMatch(plain, /go with it/);
console.log("chat share ok");
