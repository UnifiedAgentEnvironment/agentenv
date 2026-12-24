#!/bin/sh
set -eu
case "${1:-}" in --no-daemon|--strict-mcp-config) exit 0 ;; esac
agent=$(basename "$0")
if [ "$agent" = claude ]; then
    home=$CLAUDE_CONFIG_DIR
else
    home=$CODEX_HOME
    # Codex mutations use a temporary home with shared runtime caches.
    if [ -L "$CODEX_HOME/plugins" ]; then
        home=$(dirname "$(readlink "$CODEX_HOME/plugins")")
    fi
fi
state=$home/.fake-native
while [ "${1:-}" = -c ]; do shift 2; done
remove_section() {
    file=$CODEX_HOME/config.toml
    [ -f "$file" ] || return 0
    awk -v header="$1" '
        /^\[/ { skipping = ($0 == header) }
        !skipping { print }
    ' "$file" > "$file.tmp"
    mv "$file.tmp" "$file"
}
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
            scope=user
            [ "$agent" != claude ] || scope=project
            printf '%s{"id":"%s","version":"%s","scope":"%s","installPath":"%s"}' "$comma" "$id" "$version" "$scope" "$state"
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
        if [ "$agent" = codex ]; then
            remove_section "[plugins.\"$3\"]"
            printf '\n[plugins."%s"]\nenabled = true\n' "$3" >> "$CODEX_HOME/config.toml"
        fi
        if [ -f "$state/fail-state-write" ]; then
            record=$(dirname "$(dirname "$(dirname "$home")")")/.agentenv/.states/$agent/plugins.json
            mv "$record" "$state/saved-state"
            mkdir "$record"
        fi
        printf '{"version":"%s"}\n' "$version"
        ;;
    "plugin uninstall"|"plugin remove")
        if [ "$3" = --help ]; then printf '%s\n' --keep-data; exit 0; fi
        printf '%s\n' "$*" >> "$state/actions"
        rm -f "$state/plugins/$3"
        if [ "$agent" = codex ]; then remove_section "[plugins.\"$3\"]"; fi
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
                if [ "$agent" = codex ]; then
                    remove_section "[marketplaces.\"$name\"]"
                    printf '\n[marketplaces."%s"]\nsource = "%s"\n' "$name" "$4" >> "$CODEX_HOME/config.toml"
                fi
                printf '{"name":"%s"}\n' "$name"
                ;;
            remove)
                printf '%s\n' "$*" >> "$state/actions"; rm -f "$state/markets/$4"
                if [ "$agent" = codex ]; then remove_section "[marketplaces.\"$4\"]"; fi
                ;;
            update|upgrade) : ;;
            *) exit 1 ;;
        esac
        ;;
    *) exit 1 ;;
esac
