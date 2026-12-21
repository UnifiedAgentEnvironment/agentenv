#!/bin/sh
set -eu
case "${1:-}" in --no-daemon|--strict-mcp-config) exit 0 ;; esac
agent=$(basename "$0")
if [ "$agent" = claude ]; then
    home=$CLAUDE_CONFIG_DIR
else
    home=$CODEX_HOME
fi
state=$home/.fake-native
if [ -n "${AGENTENV_FAKE_LOG:-}" ]; then
    printf '%s\n' "$*" >> "$AGENTENV_FAKE_LOG"
fi
case "$1 $2" in
    "plugin list")
        if [ -f "$state/invalid-list" ]; then echo 'invalid'; exit 0; fi
        if [ "$agent" = codex ]; then printf '{"installed":['; else printf '['; fi
        comma=
        for file in "$state"/plugins/*; do
            [ -f "$file" ] || continue
            id=$(basename "$file")
            version=$(cat "$file")
            printf '%s{"id":"%s","version":"%s","scope":"user"}' "$comma" "$id" "$version"
            comma=,
        done
        if [ "$agent" = codex ]; then printf ']}\n'; else printf ']\n'; fi
        ;;
    "plugin add"|"plugin install")
        mkdir -p "$state/plugins"
        printf '%s\n' "$*" >> "$state/actions"
        version=1.4.2
        [ ! -f "$state/version" ] || version=$(cat "$state/version")
        printf '%s' "$3" | grep -q '@'
        printf '%s' "$version" > "$state/plugins/$3"
        if [ -f "$state/fail-state-write" ]; then
            mv "$home/.agentenv/plugins.json" "$state/saved-state"
            mkdir "$home/.agentenv/plugins.json"
        fi
        printf '{"version":"%s"}\n' "$version"
        ;;
    "plugin uninstall"|"plugin remove")
        if [ "$3" = --help ]; then printf '%s\n' --keep-data; exit 0; fi
        printf '%s\n' "$*" >> "$state/actions"
        rm -f "$state/plugins/$3"
        ;;
    "plugin marketplace")
        case "$3" in
            list)
                if [ "$agent" = codex ]; then printf '{"marketplaces":['; else printf '['; fi
                comma=
                for file in "$state"/markets/*; do
                    [ -f "$file" ] || continue
                    if [ -f "$state/market-source" ]; then
                        source=$(cat "$state/market-source")
                        printf '%s{"name":"%s","path":"%s"}' "$comma" "$(basename "$file")" "$source"
                    else
                        printf '%s{"name":"%s"}' "$comma" "$(basename "$file")"
                    fi
                    comma=,
                done
                if [ "$agent" = codex ]; then printf ']}\n'; else printf ']\n'; fi
                ;;
            add)
                mkdir -p "$state/markets"
                printf '%s\n' "$*" >> "$state/actions"
                name=$(basename "$4")
                case "$name" in market|market-next) name=native-market ;; esac
                : > "$state/markets/$name"
                printf '{"name":"%s"}\n' "$name"
                ;;
            remove) printf '%s\n' "$*" >> "$state/actions"; rm -f "$state/markets/$4" ;;
            update|upgrade) : ;;
            *) exit 1 ;;
        esac
        ;;
    *) exit 1 ;;
esac
