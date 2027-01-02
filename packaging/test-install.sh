#!/bin/bash
# Installs the apps on a clean Arch-based system with the README's own two
# commands, opens them, and removes them. Then it updates from the published
# packages to these. CI runs it in containers; it changes
# the system it runs on, so don't run it on your own.
#
# Usage: test-install.sh [<folder with the packages and connectivity-publish>]
# Without a folder it installs from the published repository, and updates nothing.
set -euo pipefail

new=${1:-}
readme=$(dirname "$0")/../README.md

mkdir /tmp/work
pacman-key --init
pacman-key --populate
pacman -Syu --noconfirm --needed desktop-file-utils fish python sudo sway

# The README's commands. No input, so a question fails.
mapfile -t commands < <(sed -n '/^```bash$/,/^```$/{/^```/!p}' "$readme")
[ ${#commands[@]} -eq 2 ] || { echo "The README has ${#commands[@]} commands, not two."; exit 1; }

published=${commands[0]}
if [ -n "$new" ]; then
  site=http://localhost:8000
  echo '== A repository with these packages, signed with a throwaway key'
  export GNUPGHOME=$(mktemp -d)
  gpg --batch --quiet --passphrase '' --quick-gen-key 'Test' ed25519 sign never
  fingerprint=$(gpg --with-colons --list-keys | awk -F: '$1 == "fpr" { print $10; exit }')
  mkdir /tmp/empty
  python -m http.server 8000 --directory /tmp/empty >/dev/null 2>&1 &
  server=$!
  trap 'kill $server' EXIT
  sleep 2
  chmod +x "$new/connectivity-publish"
  SIGNING_KEY=$(gpg --armor --export-secret-keys) "$new/connectivity-publish" site $site "$new" /tmp/site
  kill $server
  python -m http.server 8000 --directory /tmp/site >/dev/null 2>&1 &
  server=$!
  sleep 2
  "$new/connectivity-publish" check $site /tmp/site
  unset GNUPGHOME

  # The first command, for that repository.
  commands[0]=$(sed -E "s|https://magnusfladvad.github.io/Connectivity|$site|g; s|[0-9A-F]{40}|$fingerprint|" <<<"${commands[0]}")
  [[ ${commands[0]} == *"$fingerprint"* && ${commands[0]} == *"$site"* ]]
fi

echo '== The first command, twice, in bash and fish: one repository is added'
bash -c "${commands[0]}" </dev/null
fish -c "${commands[0]}" </dev/null
[ "$(grep -c '^\[connectivity\]$' /etc/pacman.conf)" -eq 1 ]
tail -n 4 /etc/pacman.conf

echo '== The second command'
bash -c "${commands[1]}" </dev/null

echo '== The one package is an app, and brings the others'
pacman -Qi connectivity
mapfile -t apps < <(LC_ALL=C pacman -Qi connectivity | sed -n 's/^Depends On *: //p' | grep -o 'connectivity-[^ ]*')
[ ${#apps[@]} -gt 0 ]
apps=(connectivity "${apps[@]}")

for app in "${apps[@]}"; do
  echo "== $app"
  pacman -Qi "$app"
  pacman -Ql "$app"
  pacman -Qkk "$app"
  "$app" --version
  if ldd "/usr/bin/$app" | grep 'not found'; then exit 1; fi
  mapfile -t launchers < <(pacman -Qlq "$app" | grep '\.desktop$')
  [ ${#launchers[@]} -gt 0 ]
  desktop-file-validate "${launchers[@]}"
  pacman -Qlq "$app" | grep -q '/icons/.*[^/]$'
  pacman -Qlq "$app" | grep -q "^/usr/share/licenses/$app/."

  # Its window stays open until the time is up (exit code 124).
  # On a Wayland desktop that nobody sees.
  screen=$(mktemp -d)
  echo "exec sh -c 'timeout 20 dbus-run-session $app; echo \$? >$screen/code; swaymsg exit'" >"$screen/config"
  HOME=/tmp/work XDG_RUNTIME_DIR=$screen WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
    WLR_RENDERER=pixman timeout 60 sway -c "$screen/config"
  code=$(cat "$screen/code")
  [ $code -eq 124 ] || { echo "$app closed by itself ($code)."; exit 1; }

  # Its MCP server answers.
  hello='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}'
  answer=$( (echo "$hello"; sleep 5) | HOME=/tmp/work timeout 20 dbus-run-session "$app" mcp | head -n 1)
  echo "$answer"
  [[ $answer == *'"serverInfo"'* ]]
done

echo '== Removing the one package removes the apps and leaves nothing behind'
mapfile -t files < <(pacman -Qlq "${apps[@]}" | grep -v '/$')
pacman -Rs --noconfirm connectivity
if pacman -Q "${apps[@]}" 2>/dev/null; then echo 'Still installed.'; exit 1; fi
for file in "${files[@]}"; do
  [ ! -e "$file" ] || { echo "Left behind: $file"; exit 1; }
done

if [ -n "$new" ]; then
  echo '== An update from the published packages'
  # Switches to the repository at $1, with nothing kept from the other.
  use() {
    sed -i "/^\[connectivity\]$/,\$ s|^Server = .*|Server = $1/x86_64|" /etc/pacman.conf
    rm -f /var/lib/pacman/sync/connectivity.* /var/cache/pacman/pkg/connectivity*
  }
  bash -c "$published" </dev/null
  use https://magnusfladvad.github.io/Connectivity
  bash -c "${commands[1]}" </dev/null
  mapfile -t old < <(pacman -Qq | grep '^connectivity')
  mapfile -t files < <(pacman -Qlq "${old[@]}" | grep -v '/$')
  pacman -Q "${old[@]}"

  # A made-up account, paused so that nothing is sent, and a service that still
  # runs during the update.
  export HOME=/tmp/updated
  accounts=$HOME/.local/share/connectivity/accounts
  mkdir -p "$accounts"
  cat >"$accounts/accounts.json" <<'END'
{"accounts": [{
  "id": "made-up", "service": "proton", "user": "made-up", "name": "Test", "email": "test@example.org",
  "profile": {}, "signed_in_at": 1, "in_combined": true, "apps": ["drive"], "notify": false,
  "guard": {"state": "paused", "reason": "blocked", "since": 1}
}]}
END
  # Only the services of this home: one from the tests above may still run.
  service() {
    local process
    for process in $(grep -lzxF "HOME=$HOME" /proc/[0-9]*/environ 2>/dev/null); do
      readlink "${process%/environ}/exe" | grep '^/usr/bin/connectivity' || true
    done
  }
  # What an assistant is told about the accounts. It starts the service.
  listed() {
    (
      echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}'
      echo '{"jsonrpc":"2.0","method":"notifications/initialized"}'
      echo '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_accounts","arguments":{}}}'
      sleep 5
    ) | timeout 20 connectivity mcp | python -c '
import json, sys
for line in sys.stdin:
    answer = json.loads(line)
    if answer.get("id") == 2:
        print(json.dumps(json.loads(answer["result"]["content"][0]["text"])["accounts"]))
'
  }
  listed >/tmp/before.json
  [ "$(service)" = /usr/bin/connectivity ] || { echo "No service runs: $(service)"; exit 1; }

  use "$site"
  pacman -Syu --noconfirm </dev/null
  pacman -Q "${apps[@]}"
  for app in "${apps[@]}"; do
    version=$(pacman -Q "$app" | cut -d ' ' -f 2)
    ls "$new/$app-$version-"*.pkg.tar.zst
  done
  if pacman -Qq | grep '^connectivity' | grep -vxF "$(printf '%s\n' "${apps[@]}")"; then
    echo 'An old package is left.'
    exit 1
  fi
  for file in "${files[@]}"; do
    [ ! -e "$file" ] || pacman -Qoq "$file" >/dev/null || { echo "Left behind: $file"; exit 1; }
  done

  # The new service has taken over, and the account is as it was.
  listed >/tmp/after.json
  [ "$(service)" = /usr/bin/connectivity ] || { echo "The old service runs: $(service)"; exit 1; }
  python - <<'END'
import json
before, after = (json.load(open(f"/tmp/{name}.json")) for name in ("before", "after"))
# An update may say more or less about an account, but not something else.
kept = [{key: new[key] for key in old.keys() & new.keys()} for old, new in zip(before, after)]
assert len(before) == len(after) == 1 and kept[0]["id"] == "made-up", f"{before} became {after}"
assert all(old[key] == new[key] for old, new in zip(before, kept) for key in new), f"{before} became {after}"
END
fi
echo 'Everything works.'
