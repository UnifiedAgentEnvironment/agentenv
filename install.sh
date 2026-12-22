#!/bin/sh
# Install or update AgentEnv from a GitHub Release. Works from any POSIX shell.
set -eu

usage() {
    cat <<'EOF'
Usage: sh install.sh [TAG] [--install-dir DIR]
       sh install.sh --tag TAG [--install-dir DIR]

Without TAG, install the latest published release. Run the script again to update.
The default installation directory is ~/.local/bin.
Use --no-shell-integration to leave the shell profile unchanged.
EOF
}

operation=${AGENTENV_INSTALL_OPERATION:-INSTALL}
[ "$operation" = UPGRADE ] || operation=INSTALL
header_printed=no
green= cyan= muted= bold= reset=
if [ -z "${NO_COLOR+x}" ] && { [ -t 1 ] || [ "${CLICOLOR_FORCE:-0}" != 0 ]; } && [ "${TERM:-}" != dumb ]; then
    green=$(printf '\033[1;38;2;163;230;53m')
    cyan=$(printf '\033[1;38;2;45;168;179m')
    muted=$(printf '\033[2m')
    bold=$(printf '\033[1m')
    reset=$(printf '\033[0m')
fi

report_width() {
    columns=$(tput cols 2>/dev/null || true)
    case $columns in ''|*[!0-9]*|0) columns=${COLUMNS:-80} ;; esac
    case $columns in ''|*[!0-9]*|0) columns=80 ;; esac
    printf '%s' "$columns"
}

report_rule() {
    awk -v width="$(report_width)" 'BEGIN { for (i = 0; i < width; i++) printf "─" }'
}

report_header() {
    [ "${AGENTENV_INSTALL_QUIET:-0}" = 1 ] && return
    [ "$header_printed" = no ] || return
    header_printed=yes
    version_label=${AGENTENV_PREVIOUS_VERSION:-${tag:-latest}}
    left=">_ │  agentenv  ·  version: $version_label"
    gap=$(($(report_width) - ${#left} - ${#operation}))
    [ "$gap" -ge 0 ] || gap=0
    printf '%s>_%s │  %sagentenv%s%s  ·  version: %s%s%*s%s%s%s\n' "$green" "$reset" "$bold" "$reset" "$muted" "$version_label" "$reset" "$gap" '' "$cyan" "$operation" "$reset"
    printf '%s%s%s\n\n' "$green" "$(report_rule)" "$reset"
}

report_step() {
    [ "${AGENTENV_INSTALL_QUIET:-0}" = 1 ] && return
    printf '  %s✓%s  %s\n' "$green" "$reset" "$1"
}

wait_for_close() {
    [ "$operation" = UPGRADE ] && [ "${AGENTENV_INSTALL_QUIET:-0}" != 1 ] &&
        [ -t 0 ] && [ -t 1 ] && [ -t 2 ] || return 1
    printf '\n  Finished. Press Enter to close.\n' >&2
    IFS= read -r answer || true
}

fail() {
    if [ "$header_printed" = no ]; then report_header >&2; fi
    printf '\n  ✗  %s failed\n\n  Reason      %s\n' "$operation" "$*" >&2
    wait_for_close || true
    exit 1
}

tag=latest
tag_given=no
build_run=
build_given=no
shell_integration=yes
install_dir=${AGENTENV_INSTALL_DIR:-"$HOME/.local/bin"}
while [ "$#" -gt 0 ]; do
    case $1 in
        --tag)
            [ "$#" -ge 2 ] || fail '--tag needs a release tag'
            tag=$2
            tag_given=yes
            shift 2
            ;;
        --build)
            [ "$#" -ge 2 ] || fail '--build needs a GitHub Actions run ID'
            [ "$build_given" = no ] || fail 'provide only one build run ID'
            build_run=$2
            build_given=yes
            shift 2
            ;;
        --install-dir)
            [ "$#" -ge 2 ] || fail '--install-dir needs a directory'
            install_dir=$2
            shift 2
            ;;
        --no-shell-integration)
            shell_integration=no
            shift
            ;;
        --help|-h)
            usage
            exit 0
            ;;
        -*) fail "unknown option: $1" ;;
        *)
            [ "$tag_given" = no ] || fail 'provide only one release tag'
            tag=$1
            tag_given=yes
            shift
            ;;
    esac
done

report_header
if [ "$build_given" = yes ]; then
    case $build_run in *[!0-9]*|'') fail "invalid GitHub Actions run ID: $build_run" ;; esac
    [ "$tag_given" = no ] || fail 'provide either --tag or --build, not both'
fi

case $tag in
    ''|.|..|*[!A-Za-z0-9._-]*) fail "invalid release tag: $tag" ;;
esac
command -v curl >/dev/null 2>&1 || fail 'curl is required'
command -v mktemp >/dev/null 2>&1 || fail 'mktemp is required'

case $(uname -s) in
    Darwin) platform=apple-darwin ;;
    Linux) platform=unknown-linux-gnu ;;
    MINGW*|MSYS*|CYGWIN*) platform=pc-windows-msvc ;;
    *) fail "unsupported operating system: $(uname -s)" ;;
esac
case $(uname -m) in
    x86_64|amd64|AMD64) architecture=x86_64 ;;
    arm64|aarch64|ARM64) architecture=aarch64 ;;
    *) fail "unsupported architecture: $(uname -m)" ;;
esac
target=$architecture-$platform
extension=
[ "$platform" = pc-windows-msvc ] && extension=.exe
asset=agentenv-$target$extension

release_root=${AGENTENV_RELEASE_BASE_URL:-https://github.com/UnifiedAgentEnvironment/agentenv/releases}
release_root=${release_root%/}
if [ "$build_run" ]; then
    release_url=
elif [ "$tag" = latest ]; then
    release_url=$release_root/latest/download
else
    release_url=$release_root/download/$tag
fi

temporary=$(mktemp -d "${TMPDIR:-/tmp}/agentenv-install.XXXXXX") || fail 'cannot create temporary directory'
staged=
cleanup() {
    [ -z "$staged" ] || rm -f "$staged"
    rm -rf "$temporary"
}
trap cleanup EXIT HUP INT TERM

download() {
    if [ -n "${GH_TOKEN:-${GITHUB_TOKEN:-}}" ] && [ -z "${AGENTENV_RELEASE_BASE_URL:-}" ]; then
        token=${GH_TOKEN:-$GITHUB_TOKEN}
        curl --fail --location --silent --show-error --retry 3 \
            --header "Authorization: Bearer $token" --output "$2" "$1"
    else
        curl --fail --location --silent --show-error --retry 3 --output "$2" "$1"
    fi
}

# Download a platform artifact from a specific Actions run.
if [ "$build_given" = yes ]; then
    [ -z "${AGENTENV_RELEASE_BASE_URL:-}" ] || fail '--build cannot be combined with AGENTENV_RELEASE_BASE_URL'
    token=${GH_TOKEN:-${GITHUB_TOKEN:-}}
    if [ -z "$token" ] && command -v gh >/dev/null 2>&1; then
        token=$(gh auth token --hostname github.com 2>/dev/null || true)
    fi
    if [ -z "$token" ]; then
        if [ "${AGENTENV_INSTALL_QUIET:-0}" != 1 ]; then
            printf '  !  Build upgrade skipped: GitHub authentication is unavailable.\n'
            wait_for_close || printf '\n'
        fi
        exit 0
    fi
    command -v unzip >/dev/null 2>&1 || fail 'unzip is required to install an Actions build'
    if command -v jq >/dev/null 2>&1; then
        artifact_parser=jq
    elif command -v python3 >/dev/null 2>&1; then
        artifact_parser=python3
    else
        fail 'Actions build downloads require jq or python3'
    fi
    api=https://api.github.com/repos/UnifiedAgentEnvironment/agentenv/actions/runs/$build_run/artifacts?per_page=100
    curl --fail --location --silent --show-error --retry 3 \
        --header "Authorization: Bearer $token" --header 'Accept: application/vnd.github+json' \
        --output "$temporary/artifacts.json" "$api" || fail "cannot read artifacts for build $build_run"
    artifact_name=agentenv-$target
    if [ "$artifact_parser" = jq ]; then
        archive_url=$(jq -r --arg name "$artifact_name" '.artifacts[] | select(.name == $name and .expired == false) | .archive_download_url' "$temporary/artifacts.json")
    else
        archive_url=$(python3 -c 'import json,sys; print(next((a["archive_download_url"] for a in json.load(open(sys.argv[1]))["artifacts"] if a["name"] == sys.argv[2] and not a["expired"]), ""))' "$temporary/artifacts.json" "$artifact_name")
    fi
    [ -n "$archive_url" ] || fail "build $build_run has no unexpired $artifact_name artifact"
    curl --fail --location --silent --show-error --retry 3 \
        --header "Authorization: Bearer $token" --header 'Accept: application/vnd.github+json' \
        --output "$temporary/artifact.zip" "$archive_url" || fail "cannot download $artifact_name from build $build_run"
    unzip -p "$temporary/artifact.zip" "$asset" > "$temporary/$asset" || fail "build artifact does not contain $asset"
    unzip -p "$temporary/artifact.zip" "$asset.sha256" > "$temporary/$asset.sha256" || fail "build artifact does not contain $asset.sha256"
# Authenticated private releases use the GitHub asset API. Public releases use
# stable download URLs, so jq or Python is not needed for a normal install.
elif [ -n "${GH_TOKEN:-${GITHUB_TOKEN:-}}" ] && [ -z "${AGENTENV_RELEASE_BASE_URL:-}" ]; then
    api=https://api.github.com/repos/UnifiedAgentEnvironment/agentenv/releases
    if [ "$tag" = latest ]; then api=$api/latest; else api=$api/tags/$tag; fi
    curl --fail --location --silent --show-error --retry 3 \
        --header "Authorization: Bearer ${GH_TOKEN:-$GITHUB_TOKEN}" \
        --header 'Accept: application/vnd.github+json' \
        --output "$temporary/release.json" "$api" || fail "cannot read release metadata for $tag"
    if command -v jq >/dev/null 2>&1; then
        asset_url=$(jq -r --arg name "$asset" '.assets[] | select(.name == $name) | .url' "$temporary/release.json")
        checksum_url=$(jq -r --arg name "$asset.sha256" '.assets[] | select(.name == $name) | .url' "$temporary/release.json")
    elif command -v python3 >/dev/null 2>&1; then
        asset_url=$(python3 -c 'import json,sys; print(next((a["url"] for a in json.load(open(sys.argv[1]))["assets"] if a["name"] == sys.argv[2]), ""))' "$temporary/release.json" "$asset")
        checksum_url=$(python3 -c 'import json,sys; print(next((a["url"] for a in json.load(open(sys.argv[1]))["assets"] if a["name"] == sys.argv[2]), ""))' "$temporary/release.json" "$asset.sha256")
    else
        fail 'private releases require jq or python3 to locate assets'
    fi
    [ -n "$asset_url" ] && [ -n "$checksum_url" ] || fail "release $tag has no $asset and checksum assets"
    curl --fail --location --silent --show-error --retry 3 \
        --header "Authorization: Bearer ${GH_TOKEN:-$GITHUB_TOKEN}" \
        --header 'Accept: application/octet-stream' \
        --output "$temporary/$asset" "$asset_url" || fail "cannot download $asset"
    curl --fail --location --silent --show-error --retry 3 \
        --header "Authorization: Bearer ${GH_TOKEN:-$GITHUB_TOKEN}" \
        --header 'Accept: application/octet-stream' \
        --output "$temporary/$asset.sha256" "$checksum_url" || fail "cannot download $asset.sha256"
else
    download "$release_url/$asset" "$temporary/$asset" || fail "cannot download $asset from $release_url"
    download "$release_url/$asset.sha256" "$temporary/$asset.sha256" || fail "cannot download $asset.sha256 from $release_url"
fi

report_step 'Downloaded release and checksum'
expected=$(awk 'NR == 1 { print $1 }' "$temporary/$asset.sha256" | tr '[:upper:]' '[:lower:]')
case $expected in
    *[!0-9a-f]*|'') fail 'release checksum is invalid' ;;
esac
[ "${#expected}" -eq 64 ] || fail 'release checksum is invalid'
if command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 "$temporary/$asset" | awk '{ print $1 }')
elif command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "$temporary/$asset" | awk '{ print $1 }')
elif command -v openssl >/dev/null 2>&1; then
    actual=$(openssl dgst -sha256 "$temporary/$asset" | awk '{ print $NF }')
else
    fail 'shasum, sha256sum, or openssl is required to verify the release'
fi
[ "$actual" = "$expected" ] || fail "checksum mismatch for $asset"

chmod 755 "$temporary/$asset" || fail 'cannot make downloaded binary executable'
version=$("$temporary/$asset" --version) || fail 'downloaded binary did not pass its version check'
report_step 'Verified checksum and version'
mkdir -p "$install_dir" || fail "cannot create $install_dir"
install_dir=$(cd "$install_dir" && pwd -P) || fail 'cannot resolve installation directory'
staged=$(mktemp "$install_dir/.agentenv-install.XXXXXX") || fail "cannot stage binary in $install_dir"
cp "$temporary/$asset" "$staged" || fail 'cannot stage downloaded binary'
chmod 755 "$staged" || fail 'cannot make staged binary executable'
destination=$install_dir/agentenv$extension
mv -f "$staged" "$destination" || fail "cannot replace $destination"
staged=
report_step 'Installed binary'
shell_note=

shell_quote() {
    printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
}

if [ "$shell_integration" = yes ]; then
    shell_name=${AGENTENV_SHELL:-${SHELL##*/}}
    case $shell_name in
        zsh) profile=${ZDOTDIR:-$HOME}/.zshrc ;;
        bash)
            if [ "$platform" = apple-darwin ]; then
                profile=$HOME/.bash_profile
            else
                profile=$HOME/.bashrc
            fi
            ;;
        *)
            profile=
            shell_note="Configure shell integration manually for $shell_name"
            ;;
    esac
    if [ -n "$profile" ]; then
        if [ -e "$profile" ] && [ ! -f "$profile" ]; then
            fail "shell profile $profile is not a regular file"
        fi
        existing_profile=
        if [ -f "$profile" ] && grep -Fq 'agentenv workspace shell-init' "$profile"; then
            existing_profile=$profile
        elif [ "$shell_name" = bash ]; then
            if [ "$profile" = "$HOME/.bashrc" ]; then
                alternate=$HOME/.bash_profile
            else
                alternate=$HOME/.bashrc
            fi
            if [ -f "$alternate" ] && grep -Fq 'agentenv workspace shell-init' "$alternate"; then
                existing_profile=$alternate
            fi
        fi
        if [ -n "$existing_profile" ]; then
            shell_note="Already configured in $existing_profile"
        else
            mkdir -p "$(dirname "$profile")" || fail "cannot create shell profile directory"
            {
                printf '\n# >>> agentenv workspace shell integration >>>\n'
                printf 'export PATH=%s:"$PATH"\n' "$(shell_quote "$install_dir")"
                printf 'eval "$(agentenv workspace shell-init %s)"\n' "$shell_name"
                printf '# <<< agentenv workspace shell integration <<<\n'
            } >> "$profile" || fail "cannot write shell integration to $profile"
            shell_note="Added to $profile; open a new terminal"
        fi
    fi
fi

case :$PATH: in
    *:"$install_dir":*) ;;
    *) shell_note="${shell_note:+$shell_note. }Add $install_dir to PATH or open a new terminal" ;;
esac

if [ "$operation" = UPGRADE ] && [ "${AGENTENV_INSTALL_QUIET:-0}" != 1 ]; then
    # The installed release owns migration logic. A failed migration must not
    # undo an otherwise successful binary installation.
    "$destination" workspace migrate ||
        printf '\n  Workspace migration needs attention. Run agentenv workspace migrate.\n' >&2
fi

if [ "${AGENTENV_INSTALL_QUIET:-0}" != 1 ]; then
    case $version in
        *' - hash: '*) release_version=${version%% - hash: *}; commit=${version#* - hash: } ;;
        *) release_version=$version; commit=unavailable ;;
    esac
    printf '\n%s%s%s\n\n' "$green" "$(report_rule)" "$reset"
    if [ "$operation" = UPGRADE ]; then
        printf '  Upgrade complete\n\n  Previous    %s\n' "${AGENTENV_PREVIOUS_VERSION:-unknown}"
    else
        printf '  Installation complete\n\n  Platform    %s\n' "$target"
    fi
    printf '  Version     %s\n  Commit      %s\n  Binary      %s\n' "$release_version" "$commit" "$destination"
    [ -z "$shell_note" ] || printf '  Shell       %s\n' "$shell_note"
    wait_for_close || printf '\n'
fi
