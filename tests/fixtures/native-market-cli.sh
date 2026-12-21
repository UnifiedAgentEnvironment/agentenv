#!/bin/sh
home=${CODEX_HOME:-$CLAUDE_CONFIG_DIR}
case "$* " in
  *"marketplace add "*) : > "$home/.fake-market"; echo '{"name":"native-market"}' ;;
  *"marketplace list "*)
    if [ -f "$home/.fake-market" ]; then
      case "${0##*/}" in
        codex) echo '{"marketplaces":[{"name":"native-market"}]}' ;;
        *) echo '[{"name":"native-market"}]' ;;
      esac
    else
      case "${0##*/}" in codex) echo '{"marketplaces":[]}' ;; *) echo '[]' ;; esac
    fi ;;
  *) exit 0 ;;
esac
