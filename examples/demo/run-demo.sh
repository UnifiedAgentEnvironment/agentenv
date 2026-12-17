#!/bin/sh
set -eu
script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../.." && pwd)
demo_root=$(mktemp -d "${TMPDIR:-/tmp}/agentenv-demo.XXXXXX")
demo_root=$(CDPATH= cd -- "$demo_root" && pwd -P)
cp -R "$script_dir/config-repo" "$demo_root/config-repo"
cp -R "$script_dir/code-repo" "$demo_root/code-repo"
mkdir -p "$demo_root/home"
git -C "$demo_root/config-repo" init -q
git -C "$demo_root/code-repo" init -q
git -C "$demo_root/code-repo" remote add origin https://github.com/UnifiedAgentEnvironment/dummy-project-repo.git
AGENTENV_USER_HOME="$demo_root/home" "$repo_root/target/debug/agentenv" apply "$demo_root/config-repo" --target "$demo_root/code-repo"
(cd "$demo_root/code-repo" && AGENTENV_USER_HOME="$demo_root/home" "$repo_root/target/debug/agentenv" doctor)
printf '\nDemo workspace: %s\n' "$demo_root"
printf 'Config repository: %s\n' "$demo_root/config-repo"
printf 'Code checkout: %s\n' "$demo_root/code-repo"
printf 'Managed agent homes: %s\n' "$demo_root/config-repo/.agents"
printf '\nTry: cd "%s/frontend" && AGENTENV_USER_HOME="%s/home" "%s/target/debug/agentenv" start codex resume\n' "$demo_root/code-repo" "$demo_root" "$repo_root"
