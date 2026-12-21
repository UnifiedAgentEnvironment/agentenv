home=${CODEX_HOME:-$CLAUDE_CONFIG_DIR}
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
  *"marketplace add "*'/live'*) : > "$home/.market-live"; echo '{"name":"live"}' ;;
  *"marketplace add "*'/pinned'*) : > "$home/.market-pinned"; echo '{"name":"pinned"}' ;;
  *"marketplace upgrade live"*|*"marketplace update live"*) [ ! -f "$fail" ] ;;
  *) exit 0 ;;
esac
