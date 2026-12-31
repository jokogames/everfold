#!/usr/bin/env bash
# Tells the Discord server that a version is out, once it truly answers online (discord.yml).
#
#   deploy/discord.sh look <version>   check that it is online, print the message, send nothing
#   deploy/discord.sh send <version>   the same, then post it
#
# SITE: the game's page, https://<host>/everfold/. DISCORD_WEBHOOK_URL: the channel's webhook, a
# secret: whoever has it can post there, so it is never printed, nor what Discord answers about it.
# The message is short: the bold start of each English line of deploy/notes.md, and the links.
set -euo pipefail
cd "$(dirname "$0")/.."

mode="${1:?look or send}"
version="${2:?the version, without v}"
site="${SITE:?the address of the page}"
webhook="${DISCORD_WEBHOOK_URL:-}"
release="https://github.com/${GITHUB_REPOSITORY:-jokogames/everfold}/releases/tag/v$version"

code() { curl -sL -m 20 -o /dev/null -w '%{http_code}' "$@" || true; }

online() {
    local page
    page=$(curl -fsS -m 20 "$site") || return 1
    [[ "$page" == *"data-joko-version>$version<"* ]] || return 1
    [[ "$(code "${site}play/")" == 200 ]] || return 1
    [[ "$(code "$release")" == 200 ]] || return 1
    # A real WebSocket handshake: the game server refuses anything else, as if it were not there. The
    # connection then stays open, until the time given here ends it.
    [[ "$(code --http1.1 -m 5 -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' \
        -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' "${site}play/ws")" == 101 ]] || return 1
}
for try in 1 2 3 4 5 6; do
    online && break
    ((try < 6)) || { echo "::error::$version does not answer at $site: nothing is announced"; exit 1; }
    sleep 10
done
echo "$version is online at $site"

# English comes first in the notes, French after the line of dashes.
news=$(tr -d '\r' < deploy/notes.md | sed -n '/^---$/q; s/^- \*\*\([^*]*\)\*\*.*/- \1/p' | head -n 8)
text="${news:+$news$'\n\n'}[Play in the browser](${site}play/) · [Download](${site}#download) · [Full notes]($release)"
message=$(jq -n --arg title "Everfold $version is out" --arg url "$site" --arg text "$text" \
    '{embeds: [{title: $title, url: $url, description: $text, color: 5793266}], allowed_mentions: {parse: []}}')
jq . <<< "$message"

# Typed or pasted by hand: spaces, line ends and quotes around it are dropped. What is left must look
# like a webhook; if not, only what is wrong with it is said.
webhook=$(printf '%s' "$webhook" | tr -d '[:space:][:cntrl:]"'"'"'')
if [[ -n "$webhook" && ! "$webhook" =~ ^https://(canary\.|ptb\.)?discord(app)?\.com/api/(v[0-9]+/)?webhooks/[0-9]+/[A-Za-z0-9_-]+$ ]]; then
    starts=no; [[ "$webhook" == https://* ]] && starts=yes
    hooks=no; [[ "$webhook" == */api/webhooks/* ]] && hooks=yes
    echo "::error::DISCORD_WEBHOOK_URL is not a webhook address (${#webhook} characters, https at the start: $starts, /api/webhooks/ inside: $hooks)"
    exit 1
fi
if [[ -z "$webhook" ]]; then
    echo "::warning::no DISCORD_WEBHOOK_URL secret: nothing is announced"
    exit 0
fi
if [[ "$mode" != send ]]; then
    answer=$(code "$webhook")
    [[ "$answer" == 200 ]] || { echo "::error::the webhook answers $answer"; exit 1; }
    echo "the webhook answers; nothing sent"
    exit 0
fi
# Not tried again on a doubt: a message missing is better than the same one twice.
answer=$(curl -s -m 30 -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d "$message" "$webhook?wait=true" || true)
[[ "$answer" == 200 ]] || { echo "::error::Discord answers $answer"; exit 1; }
echo "announced"
