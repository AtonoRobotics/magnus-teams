#!/bin/sh
# Offline checks for CI/release script hardening:
# - ci/on-strix-beta.sh NAME validation
# - ci/strix-beta-host.sh override validation
# - ci/fast-wait-previous.sh validation and transient retry / fail-closed
# - release/hand-over.sh & release/fetch-build.sh validation, SHA256SUMS, and commit checks
# - release/publish.sh version validation & clean staging on signer failure
# - release/can-publish.sh key permissions & release/signing-key.sh --throwaway
# - ci/egress-check.sh catching clients declared after #[cfg(test)] mod { ... }
# - workflow SHA pinning and persist-credentials: false
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
fail=0
bad() { echo "FAIL: $*" >&2; fail=1; }

# 1. ci/on-strix-beta.sh rejects traversal/empty/leading-dash NAMEs before SSH.
for bad_name in "" "." ".." "-rf" "a/b"; do
  if sh "$root/ci/on-strix-beta.sh" "$bad_name" echo hi >/dev/null 2>&1; then
    bad "ci/on-strix-beta.sh accepted invalid NAME '$bad_name'"
  fi
done

# 2. ci/strix-beta-host.sh rejects whitespace or leading hyphen in overrides.
for bad_target in "me@host -oProxyCommand=x" "-oProxyCommand=x" "me@host;rm"; do
  if STRIX_BETA="$bad_target" sh "$root/ci/strix-beta-host.sh" >/dev/null 2>&1; then
    bad "ci/strix-beta-host.sh accepted invalid STRIX_BETA '$bad_target'"
  fi
done

# 3. ci/fast-wait-previous.sh validation and transient API retry / fail-closed.
mkdir -p "$tmp/waitbin"
cat > "$tmp/waitbin/gh" <<'EOF'
#!/bin/sh
n=$(cat "$WAIT_STATE/calls" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" > "$WAIT_STATE/calls"
if [ -f "$WAIT_STATE/always_fail" ]; then exit 1; fi
if [ "$n" -le 2 ]; then exit 1; fi
echo "completed"
EOF
chmod +x "$tmp/waitbin/gh"

if PATH="$tmp/waitbin:$PATH" sh "$root/ci/fast-wait-previous.sh" "../bad" "0123456789012345678901234567890123456789" >/dev/null 2>&1; then
  bad "fast-wait-previous.sh accepted invalid repo"
fi
if PATH="$tmp/waitbin:$PATH" sh "$root/ci/fast-wait-previous.sh" "o/r" "not-a-sha" >/dev/null 2>&1; then
  bad "fast-wait-previous.sh accepted invalid sha"
fi
mkdir -p "$tmp/wait_retry"
if ! WAIT_STATE="$tmp/wait_retry" FAST_WAIT_POLL_INTERVAL_SECONDS=0 PATH="$tmp/waitbin:$PATH" \
  sh "$root/ci/fast-wait-previous.sh" "o/r" "0123456789abcdef0123456789abcdef01234567" >/dev/null 2>&1; then
  bad "fast-wait-previous.sh failed on transient gh api blips instead of retrying"
fi
mkdir -p "$tmp/wait_fail"
touch "$tmp/wait_fail/always_fail"
if WAIT_STATE="$tmp/wait_fail" FAST_WAIT_POLL_INTERVAL_SECONDS=0 PATH="$tmp/waitbin:$PATH" \
  sh "$root/ci/fast-wait-previous.sh" "o/r" "0123456789abcdef0123456789abcdef01234567" >/dev/null 2>&1; then
  bad "fast-wait-previous.sh succeeded when gh api kept failing"
fi

# 4. release/hand-over.sh & release/fetch-build.sh validation, SHA256SUMS, and commit check.
repo=$tmp/repo
mkdir -p "$repo/target/release" "$repo/dist" "$repo/brokered" "$repo/release" "$repo/ci" \
  "$tmp/img/0123456789abcdef" "$tmp/fakehome"
cp "$root/release/hand-over.sh" "$repo/release/"
cp "$root/release/fetch-build.sh" "$repo/release/"
cp "$root/ci/strix-beta-host.sh" "$repo/ci/"
printf 'prog1\n' > "$repo/release/server-programs"
printf 'bin1' > "$repo/target/release/prog1"
printf 'app1' > "$repo/dist/Magnus_1.0.0_amd64.AppImage"
printf 'cpio1' > "$repo/brokered/abc.cpio"
printf 'vmlinux1' > "$tmp/img/0123456789abcdef/vmlinux"
printf 'rootfs1' > "$tmp/img/0123456789abcdef/rootfs.ext4"
printf 'comp1' > "$tmp/img/0123456789abcdef/computer.ext4"
git -C "$repo" init -q
git -C "$repo" config user.name test
git -C "$repo" config user.email test@example.com
git -C "$repo" add release ci
git -C "$repo" commit -qm "init"
head_sha=$(git -C "$repo" rev-parse HEAD)

if HOME="$tmp/fakehome" sh -c "cd '$repo' && sh release/hand-over.sh '' '$tmp/img/0123456789abcdef' '$repo/brokered'" >/dev/null 2>&1; then
  bad "hand-over.sh accepted empty RUN_ID"
fi
HOME="$tmp/fakehome" sh -c "cd '$repo' && sh release/hand-over.sh 42 '$tmp/img/0123456789abcdef' '$repo/brokered'" >/dev/null
hand=$tmp/fakehome/magnus-teams-release/42
[ "$(tr -d ' \n' < "$hand/commit")" = "$head_sha" ] || bad "hand-over.sh did not record git HEAD commit"
(cd "$hand" && sha256sum -c SHA256SUMS >/dev/null) || bad "hand-over.sh wrote invalid SHA256SUMS"

# Stub ssh/rsync for offline fetch-build.sh test.
mkdir -p "$tmp/fetchbin"
cat > "$tmp/fetchbin/ssh" <<'EOF'
#!/bin/sh
host_seen=0
while [ $# -gt 0 ]; do
  case $1 in
    -o) shift ;;
    --) shift; host_seen=1; break ;;
    -*) ;;
    *) [ "$host_seen" = 0 ] && { shift; break; } ;;
  esac
  shift
done
cmd="$*"
case $cmd in
  *cat*image-hash*) printf '%s\n' "${FAKE_HASH:-0123456789abcdef}" ;;
  *"[ -d "*) exit 1 ;;
  *) exit 0 ;;
esac
EOF
cat > "$tmp/fetchbin/rsync" <<'EOF'
#!/bin/sh
args=
for a in "$@"; do :; done
eval "dest=\$$#"
mkdir -p "$dest"
for a in "$@"; do
  case $a in
    *:*)
      rel=${a#*:}
      src=$FAKE_REMOTE_HOME/$rel
      cp -r "$src" "$dest/" ;;
  esac
done
EOF
chmod +x "$tmp/fetchbin/ssh" "$tmp/fetchbin/rsync"

if STRIX_BETA=me@host PATH="$tmp/fetchbin:$PATH" HOME="$tmp/fakehome" \
  sh "$repo/release/fetch-build.sh" "" "$tmp/fetched" >/dev/null 2>&1; then
  bad "fetch-build.sh accepted empty RUN_ID"
fi
for bad_hash in "short" "0123456789abcde/" "../etc/passwd123" "$(printf '0123456789abcdef\nFOO=bar')"; do
  if FAKE_HASH="$bad_hash" FAKE_REMOTE_HOME="$tmp/fakehome" STRIX_BETA=me@host \
    MAGNUS_SANDBOX_STORE="$tmp/store" PATH="$tmp/fetchbin:$PATH" HOME="$tmp/fakehome" \
    sh -c "cd '$repo' && sh release/fetch-build.sh 42 '$tmp/fetched_bad'" >/dev/null 2>&1; then
    bad "fetch-build.sh accepted malicious image-hash '$bad_hash'"
  fi
done
got_store=$(FAKE_HASH="0123456789abcdef" FAKE_REMOTE_HOME="$tmp/fakehome" STRIX_BETA=me@host \
  MAGNUS_SANDBOX_STORE="$tmp/store" PATH="$tmp/fetchbin:$PATH" HOME="$tmp/fakehome" \
  sh -c "cd '$repo' && sh release/fetch-build.sh 42 '$tmp/fetched_ok'")
[ "$got_store" = "$tmp/store/0123456789abcdef" ] || bad "fetch-build.sh returned unexpected store path: $got_store"

# 5. release/publish.sh version validation & clean staging when signer fails.
pub_repo=$tmp/pubrepo
mkdir -p "$pub_repo/dist" "$pub_repo/updates" "$pub_repo/bin"
printf 'keydata' > "$tmp/pub.key"
printf 'notes' > "$tmp/notes.txt"
printf 'app' > "$pub_repo/dist/Magnus_1.2.3_amd64.AppImage"
printf 'exe' > "$pub_repo/dist/Magnus_1.2.3_x64-setup.exe"
cat > "$pub_repo/bin/cargo" <<'EOF'
#!/bin/sh
exit 9
EOF
chmod +x "$pub_repo/bin/cargo"
git -C "$pub_repo" init -q
git -C "$pub_repo" config user.name test
git -C "$pub_repo" config user.email test@example.com
touch "$pub_repo/x"
git -C "$pub_repo" add x
git -C "$pub_repo" commit -qm "c"

for bad_ver in "../1.0.0" "1.0.0/../../x" "1.0" "1.0.0 foo"; do
  if MAGNUS_RELEASE_KEY="$tmp/pub.key" PATH="$pub_repo/bin:$PATH" \
    sh -c "cd '$pub_repo' && sh '$root/release/publish.sh' desktop '$bad_ver' '$pub_repo/updates' '$tmp/notes.txt' '$pub_repo/dist' test" >/dev/null 2>&1; then
    bad "publish.sh accepted invalid version '$bad_ver'"
  fi
done
if MAGNUS_RELEASE_KEY="$tmp/pub.key" PATH="$pub_repo/bin:$PATH" \
  sh -c "cd '$pub_repo' && sh '$root/release/publish.sh' desktop 1.2.3 '$pub_repo/updates' '$tmp/notes.txt' '$pub_repo/dist' test" >/dev/null 2>&1; then
  bad "publish.sh succeeded even when cargo tauri signer failed"
fi
if ls "$pub_repo/updates/desktop/test/"* 2>/dev/null | grep -vq '\.lock$'; then
  bad "publish.sh left unsigned artifacts or manifest behind when signing failed"
fi

# 6. release/can-publish.sh & release/signing-key.sh.
printf 'cfg' > "$tmp/cfg.toml"
printf 'real-secret' > "$tmp/real.key"
chmod 0644 "$tmp/real.key"
if MAGNUS_RELEASE_KEY="$tmp/real.key" sh "$root/release/can-publish.sh" "$tmp/cfg.toml" 1 >/dev/null 2>&1; then
  bad "can-publish.sh allowed world-readable 0644 release key when MUST=1"
fi
chmod 0600 "$tmp/real.key"
[ "$(MAGNUS_RELEASE_KEY="$tmp/real.key" sh "$root/release/can-publish.sh" "$tmp/cfg.toml" 1)" = 1 ] || bad "can-publish.sh rejected valid 0600 key"

mkdir -p "$tmp/signbin"
cat > "$tmp/signbin/cargo" <<'EOF'
#!/bin/sh
# cargo tauri signer generate --ci -p "" -f -w DEST
prev=
for a in "$@"; do
  [ "$prev" = -w ] && out=$a
  prev=$a
done
printf 'throwaway-key' > "$out"
EOF
chmod +x "$tmp/signbin/cargo"
out=$(MAGNUS_RELEASE_KEY="$tmp/real.key" PATH="$tmp/signbin:$PATH" sh "$root/release/signing-key.sh" --throwaway "$tmp/throwdir")
gen_key=$(printf '%s\n' "$out" | sed -n '1p')
gen_flag=$(printf '%s\n' "$out" | sed -n '2p')
[ "$gen_key" = "$tmp/throwdir/key" ] && [ "$gen_flag" = 0 ] || bad "signing-key.sh --throwaway returned real key: $out"
[ "$(stat -c '%a' "$gen_key")" = 600 ] || bad "signing-key.sh generated key without 0600 mode"

# 7. ci/egress-check.sh catches HTTP client construction AFTER #[cfg(test)] mod { ... }.
egress_repo=$tmp/egress_repo
mkdir -p "$egress_repo/ci" "$egress_repo/crates/sample/src" "$egress_repo/crates/magnus/src" \
  "$egress_repo/crates/adapter-anthropic/src" "$egress_repo/crates/adapter-openai/src" \
  "$egress_repo/crates/local/src" "$egress_repo/desktop/src-tauri/src"
cp "$root/ci/egress-check.sh" "$egress_repo/ci/"
for p in crates/magnus/src/egress_client.rs crates/adapter-anthropic/src/lib.rs \
  crates/adapter-openai/src/lib.rs crates/local/src/lib.rs \
  desktop/src-tauri/src/bridge.rs desktop/src-tauri/src/pin.rs; do
  printf 'fn ok() { let _ = reqwest::Client::new(); }\n' > "$egress_repo/$p"
done
cat > "$egress_repo/crates/sample/src/lib.rs" <<'EOF'
#[cfg(test)]
mod tests {
    fn dummy() { let _ = 1; }
}

pub fn post_test_leak() {
    let _ = reqwest::Client::new();
}
EOF
if sh "$egress_repo/ci/egress-check.sh" >/dev/null 2>&1; then
  bad "egress-check.sh missed client construction after inline #[cfg(test)] mod"
fi

# 8. Workflows pin every uses: to 40-char SHA and disable persist-credentials.
for wf in "$root/.github/workflows/fast.yml" "$root/.github/workflows/release.yml"; do
  if grep -E 'uses: ' "$wf" | grep -Evq 'uses: [^@]+@[0-9a-f]{40}([[:space:]]*#.*)?$'; then
    bad "$wf has unpinned GitHub Action reference"
  fi
  c=$(grep -c 'uses: actions/checkout@' "$wf")
  p=$(grep -c 'persist-credentials: false' "$wf")
  [ "$c" -gt 0 ] && [ "$c" -eq "$p" ] || bad "$wf checkout steps do not all set persist-credentials: false ($p/$c)"
done

[ "$fail" = 0 ] && echo "release scripts check passed"
exit "$fail"
