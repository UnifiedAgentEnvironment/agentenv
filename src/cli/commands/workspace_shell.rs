use super::super::*;
use agentenv::config::{self, Config};
use std::collections::BTreeMap;
use std::path::Path;

const NAME: &str = "AGENTENV_WORKSPACE_NAME";
const ID: &str = "AGENTENV_WORKSPACE_ID";
const CONFIG: &str = "AGENTENV_WORKSPACE_CONFIG";
const CONFIG_PATH: &str = "AGENTENV_WORKSPACE_CONFIG_PATH";
const CODE_PATH: &str = "AGENTENV_WORKSPACE_CODE_PATH";
const KEYS: &str = "AGENTENV_WORKSPACE_ENV_KEYS";
const RESERVED: [&str; 6] = [NAME, ID, CONFIG, CONFIG_PATH, CODE_PATH, KEYS];

#[derive(Clone, Copy)]
pub(super) enum Shell {
    Bash,
    Zsh,
    Power,
}

impl Shell {
    pub(super) fn parse(value: &str) -> Result<Self> {
        match value {
            "bash" => Ok(Self::Bash),
            "zsh" => Ok(Self::Zsh),
            "powershell" | "pwsh" => Ok(Self::Power),
            _ => Err(err(2, "Supported shells: bash, zsh, powershell")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Power => "powershell",
        }
    }
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub(super) fn append_report(shell: Shell, code: &mut String, report: &str) {
    match shell {
        Shell::Bash | Shell::Zsh => {
            code.push_str(&format!("printf '%s' {} >&2\n", sh_quote(report)))
        }
        Shell::Power => code.push_str(&format!("[Console]::Error.Write({})\n", ps_quote(report))),
    }
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(super) fn init(shell: Shell) -> String {
    match shell {
        Shell::Bash | Shell::Zsh => format!(
            r#"agentenv() {{
  local __agentenv_command= __agentenv_action= __agentenv_arg
  for __agentenv_arg in "$@"; do
    case "$__agentenv_arg" in
      --gui|--console|--quiet|--json) continue ;;
    esac
    if [ -z "$__agentenv_command" ]; then
      __agentenv_command=$__agentenv_arg
    else
      __agentenv_action=$__agentenv_arg
      break
    fi
  done
  if [ "$__agentenv_command" = workspace ] && {{ [ -z "$__agentenv_action" ] || [ "$__agentenv_action" = load ] || [ "$__agentenv_action" = unload ]; }}; then
    local __agentenv_code
    __agentenv_code="$(command agentenv "$@" --shell {})" || return $?
    eval "$__agentenv_code"
  else
    if [ "${{1-}}" = start ] && [ -n "${{2-}}" ] && [ -z "${{AGENTENV_WORKSPACE_ID-}}" ]; then
      agentenv workspace || return $?
    fi
    command agentenv "$@"
  fi
}}
"#,
            shell.name()
        ),
        Shell::Power => r#"$global:AgentEnvBinary = (Get-Command agentenv -CommandType Application).Source
function global:agentenv {
  $items = @($args)
  $routing = @($items | Where-Object { $_ -notin @('--gui', '--console', '--quiet', '--json') })
  if ($routing.Count -ge 1 -and $routing[0] -eq 'workspace' -and ($routing.Count -eq 1 -or $routing[1] -in @('load', 'unload'))) {
    $code = & $global:AgentEnvBinary @items --shell powershell
    if ($LASTEXITCODE -ne 0) { return }
    Invoke-Expression ($code -join [Environment]::NewLine)
  } else {
    if ($items.Count -ge 2 -and $items[0] -eq 'start' -and -not $env:AGENTENV_WORKSPACE_ID) {
      agentenv workspace
      if ($LASTEXITCODE -ne 0) { return }
    }
    & $global:AgentEnvBinary @items
  }
}
"#.to_owned(),
    }
}

pub(super) fn instructions() -> &'static str {
    "Workspace shell integration\n\nAn external command cannot change its parent shell. Run the matching initializer in your terminal, or add it to your shell profile:\n\n  bash (~/.bashrc):\n    eval \"$(agentenv workspace shell-init bash)\"\n\n  zsh (~/.zshrc):\n    eval \"$(agentenv workspace shell-init zsh)\"\n\n  PowerShell ($PROFILE):\n    Invoke-Expression (agentenv workspace shell-init powershell | Out-String)\n\nUse 'agentenv workspace' or 'agentenv workspace load [DIRECTORY]' to open the workspace selector. A directory or project ID preselects a workspace. Press Enter to load it or F10 or Esc to cancel. In scripts, provide a directory or project ID to load directly. Use 'agentenv workspace unload' to unload the current workspace.\n"
}

fn saved_keys() -> Result<Vec<String>> {
    let value = std::env::var(KEYS).unwrap_or_default();
    value
        .split_whitespace()
        .map(|key| {
            if valid_key(key) {
                Ok(key.to_owned())
            } else {
                Err(err(2, "Invalid saved workspace environment key"))
            }
        })
        .collect()
}

pub(super) fn unload_reporting(
    shell: Shell,
    on_resolved: impl FnOnce() -> Result<()>,
) -> Result<String> {
    if std::env::var_os(ID).is_none() {
        return Err(err(10, "No workspace is loaded in this shell."));
    }
    on_resolved()?;
    let mut code = String::new();
    match shell {
        Shell::Bash | Shell::Zsh => {
            for key in saved_keys()? {
                code.push_str(&format!(
                    "if [ \"${{__agentenv_saved_{key}_set-}}\" = x ]; then export {key}=\"${{__agentenv_saved_{key}_value}}\"; else unset {key}; fi\nunset __agentenv_saved_{key}_set __agentenv_saved_{key}_value\n"
                ));
            }
            code.push_str("if [ -n \"${__agentenv_previous_dir-}\" ]; then builtin cd -- \"$__agentenv_previous_dir\"; fi\nunset __agentenv_previous_dir\n");
        }
        Shell::Power => {
            code.push_str("if ($null -eq $global:__AgentEnvSavedEnv) { throw 'Workspace shell state is missing.' }\nforeach ($entry in $global:__AgentEnvSavedEnv.GetEnumerator()) { $value = if ($entry.Value.Exists) { $entry.Value.Value } else { $null }; [Environment]::SetEnvironmentVariable($entry.Key, $value, 'Process') }\nif ($global:__AgentEnvPreviousLocation) { Set-Location -LiteralPath $global:__AgentEnvPreviousLocation }\nRemove-Variable __AgentEnvSavedEnv, __AgentEnvPreviousLocation -Scope Global -ErrorAction SilentlyContinue\n");
        }
    }
    Ok(code)
}

pub(super) fn load(
    shell: Shell,
    workspace: &workspace::Workspace,
    config: &Config,
    checkout: &Path,
) -> Result<String> {
    let checkout = config::canonical(checkout)?;
    let checkout = checkout
        .to_str()
        .ok_or_else(|| err(10, "Workspace code path is not UTF-8"))?;
    let config_root = config
        .root
        .to_str()
        .ok_or_else(|| err(10, "Workspace config path is not UTF-8"))?;
    let mut values = BTreeMap::new();
    for var in &config.manifest.project.environment_variables {
        if RESERVED
            .iter()
            .any(|key| *key == var.key || (cfg!(windows) && key.eq_ignore_ascii_case(&var.key)))
        {
            return Err(err(
                11,
                format!(
                    "Environment variable {} is reserved for workspace load.",
                    var.key
                ),
            ));
        }
        values.insert(var.key.clone(), var.string_value()?);
    }
    values.insert(NAME.to_owned(), config.manifest.name.clone());
    values.insert(ID.to_owned(), workspace.id.clone());
    values.insert(CONFIG.to_owned(), config.manifest.id.clone());
    values.insert(CONFIG_PATH.to_owned(), config_root.to_owned());
    values.insert(CODE_PATH.to_owned(), checkout.to_owned());
    let key_list = values
        .keys()
        .cloned()
        .chain(std::iter::once(KEYS.to_owned()))
        .collect::<Vec<_>>();
    values.insert(KEYS.to_owned(), key_list.join(" "));

    let mut code = if std::env::var_os(ID).is_some() {
        unload_reporting(shell, || Ok(()))?
    } else {
        String::new()
    };
    match shell {
        Shell::Bash | Shell::Zsh => {
            code.push_str(&format!(
                "__agentenv_previous_dir=$PWD\nbuiltin cd -- {} || return 1\n",
                sh_quote(checkout)
            ));
            for (key, value) in values {
                code.push_str(&format!("if [ \"${{{key}+x}}\" = x ]; then __agentenv_saved_{key}_set=x; __agentenv_saved_{key}_value=\"${key}\"; else __agentenv_saved_{key}_set=; __agentenv_saved_{key}_value=; fi\nexport {key}={}\n", sh_quote(&value)));
            }
        }
        Shell::Power => {
            code.push_str(&format!("$global:__AgentEnvPreviousLocation = $PWD.Path\nSet-Location -LiteralPath {} -ErrorAction Stop\n$global:__AgentEnvSavedEnv = @{{}}\n", ps_quote(checkout)));
            for (key, value) in values {
                code.push_str(&format!("$item = Get-Item -Path 'Env:{key}' -ErrorAction SilentlyContinue\n$global:__AgentEnvSavedEnv['{key}'] = @{{ Exists = ($null -ne $item); Value = $(if ($null -ne $item) {{ $item.Value }} else {{ $null }}) }}\n[Environment]::SetEnvironmentVariable('{key}', {}, 'Process')\n", ps_quote(&value)));
            }
        }
    }
    Ok(code)
}
