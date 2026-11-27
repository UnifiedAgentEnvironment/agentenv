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

fail() {
    printf 'agentenv installer: %s\n' "$*" >&2
    exit 1
}

tag=latest
tag_given=no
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
if [ "$tag" = latest ]; then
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

# Authenticated private releases use the GitHub asset API. Public releases use
# stable download URLs, so jq or Python is not needed for a normal install.
if [ -n "${GH_TOKEN:-${GITHUB_TOKEN:-}}" ] && [ -z "${AGENTENV_RELEASE_BASE_URL:-}" ]; then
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
mkdir -p "$install_dir" || fail "cannot create $install_dir"
install_dir=$(cd "$install_dir" && pwd -P) || fail 'cannot resolve installation directory'
staged=$(mktemp "$install_dir/.agentenv-install.XXXXXX") || fail "cannot stage binary in $install_dir"
cp "$temporary/$asset" "$staged" || fail 'cannot stage downloaded binary'
chmod 755 "$staged" || fail 'cannot make staged binary executable'
destination=$install_dir/agentenv$extension
mv -f "$staged" "$destination" || fail "cannot replace $destination"
staged=
printf 'Installed AgentEnv %s at %s\n' "$version" "$destination"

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
            printf 'Shell integration is available for bash and zsh. Current shell %s was not changed.\n' "$shell_name"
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
            printf 'Shell integration already exists in %s.\n' "$existing_profile"
        else
            mkdir -p "$(dirname "$profile")" || fail "cannot create shell profile directory"
            {
                printf '\n# >>> agentenv workspace shell integration >>>\n'
                printf 'export PATH=%s:"$PATH"\n' "$(shell_quote "$install_dir")"
                printf 'eval "$(agentenv workspace shell-init %s)"\n' "$shell_name"
                printf '# <<< agentenv workspace shell integration <<<\n'
            } >> "$profile" || fail "cannot write shell integration to $profile"
            printf 'Added shell integration to %s. Open a new terminal or source the profile.\n' "$profile"
        fi
    fi
fi

case :$PATH: in
    *:"$install_dir":*) ;;
    *) printf 'Current terminal: add %s to PATH or open a new terminal.\n' "$install_dir" ;;
esac
