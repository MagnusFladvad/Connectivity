#!/bin/bash
# Installs the apps on a clean Arch-based system with the README's own two
# commands, opens them, and removes them. CI runs it in containers; it changes
# the system it runs on, so don't run it on your own.
#
# Usage: test-install.sh [<folder with the packages and connectivity-publish>]
# Without a folder it installs from the published repository.
set -euo pipefail

new=${1:-}
readme=$(dirname "$0")/../README.md

mkdir /tmp/work
pacman-key --init
pacman-key --populate
pacman -Syu --noconfirm --needed desktop-file-utils fish python sudo xorg-server-xvfb

# The README's commands. No input, so a question fails.
mapfile -t commands < <(sed -n '/^```bash$/,/^```$/{/^```/!p}' "$readme")
[ ${#commands[@]} -eq 2 ] || { echo "The README has ${#commands[@]} commands, not two."; exit 1; }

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
  code=0
  HOME=/tmp/work timeout 20 xvfb-run -a dbus-run-session "$app" || code=$?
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
echo 'Everything works.'
