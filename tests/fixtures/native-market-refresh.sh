home=${CODEX_HOME:-$CLAUDE_CONFIG_DIR}
if [ "${0##*/}" = codex ] && [ -L "$CODEX_HOME/plugins" ]; then
  home=$(dirname "$(readlink "$CODEX_HOME/plugins")")
fi
printf '%s\n' "$*" >> "$log"
case "$* " in
  *"marketplace list "*)
    rows=
    if [ -f "$home/.market-live" ]; then rows='{"name":"live"}'; fi
    if [ -f "$home/.market-pinned" ]; then
      [ -z "$rows" ] || rows="$rows,"
      rows="$rows"'{"name":"pinned"}'
    fi
    case "${0##*/}" in
      codex) printf '{"marketplaces":[%s]}\n' "$rows" ;;
      *) printf '[%s]\n' "$rows" ;;
    esac ;;
  *"marketplace add "*'/live'*)
    : > "$home/.market-live"
    if [ "${0##*/}" = codex ]; then printf '\n[marketplaces.live]\nsource = "fixture"\n' >> "$CODEX_HOME/config.toml"; fi
    echo '{"name":"live"}' ;;
  *"marketplace add "*'/pinned'*)
    : > "$home/.market-pinned"
    if [ "${0##*/}" = codex ]; then printf '\n[marketplaces.pinned]\nsource = "fixture"\n' >> "$CODEX_HOME/config.toml"; fi
    echo '{"name":"pinned"}' ;;
  *"marketplace upgrade live"*|*"marketplace update live"*) [ ! -f "$fail" ] ;;
  *) exit 0 ;;
esac
