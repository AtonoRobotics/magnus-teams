#!/bin/sh
# Model-facing text never tells the model what to tell the person, nor
# scripts its next step: it states facts and the model acts on its own
# (decisions/2026-12-01-the-model-is-never-told-what-to-say.md).
# Checked: the instructions, the tool descriptions, and string literals in
# the kernel's source outside its test files. A hit fails the push.
set -eu
cd "$(dirname "$0")/.."

phrases='\b([Tt]ell the person|[Tt]ell them\b|[Ll]et (them|the person) know|[Hh]and it back|Pivot:|[Aa]sk the person\b|[Ee]xplain to the person|[Ss]ay (in a sentence|briefly|plainly)|[Rr]eply briefly|[Rr]eport (it|that|this) to)'

hits=$(mktemp)
trap 'rm -f "$hits"' EXIT HUP INT TERM
grep -nE "$phrases" crates/magnus/instructions/*.md crates/magnus/instructions/tools.json > "$hits" || true
# In Rust, only a phrase inside a string literal on a line that is not a
# comment. Pages and mail written to people, not the model, are left out.
people='^crates/magnus/src/(admin_app/|legal/|shared/join_page\.rs|account_links\.rs|account_change\.rs)'
{ git ls-files 'crates/magnus/src/*.rs'; git ls-files --others --exclude-standard 'crates/magnus/src/*.rs'; } \
  | sort -u \
  | grep -Ev '(^|/)tests?(/|\.rs$)|_tests?\.rs$' \
  | grep -Ev "$people" \
  | while IFS= read -r f; do [ -f "$f" ] && printf '%s\0' "$f"; done \
  | xargs -0r grep -nE "\"[^\"]*($phrases)" | grep -Ev '^[^:]+:[0-9]+:[[:space:]]*//' >> "$hits" || true

if [ -s "$hits" ]; then
  echo "model-facing text tells the model what to say or what to do next; state the facts instead:"
  cat "$hits"
  exit 1
fi
echo "no scripted wording in model-facing text"
