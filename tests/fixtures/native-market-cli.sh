#!/bin/sh
home=${CODEX_HOME:-$CLAUDE_CONFIG_DIR}
agent=${0##*/}
market_present() {
  if [ "$agent" = claude ]; then
    [ -f "$home/.fake-market" ]
    return
  fi
  config=$PWD/.codex/config.toml
  [ -f "$config" ] || return 1
  while IFS= read -r line; do
    case "$line" in '[marketplaces."native-market"]') return 0 ;; esac
  done < "$config"
  return 1
}
case "$* " in
  *"marketplace add "*)
    if [ "$agent" = codex ]; then
      printf '\n[marketplaces."native-market"]\nsource = "fixture"\n' >> "$home/config.toml"
    else
      : > "$home/.fake-market"
    fi
    echo '{"name":"native-market"}' ;;
  *"marketplace list "*)
    if market_present; then
      case "$agent" in
        codex) echo '{"marketplaces":[{"name":"native-market"}]}' ;;
        *) echo '[{"name":"native-market"}]' ;;
      esac
    else
      case "$agent" in codex) echo '{"marketplaces":[]}' ;; *) echo '[]' ;; esac
    fi ;;
  *) exit 0 ;;
esac
