//! Portable MCP definitions and their native representations.
use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::{fs, path::Path};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Stdio,
    Http,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OAuth {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_port: Option<u16>,
}

impl std::fmt::Debug for OAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuth")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "[redacted]"),
            )
            .field("scopes", &self.scopes)
            .field("callback_port", &self.callback_port)
            .finish()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ToolPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_approval: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub approval_by_tool: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Permissions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deny: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_approval: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ClaudeOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CodexOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_readiness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<ToolPolicy>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    deny_unknown_fields,
    rename_all = "camelCase",
    try_from = "ServerInput"
)]
pub struct Server {
    pub id: String,
    #[serde(rename = "type")]
    pub transport: Transport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers_helper: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<OAuth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<ClaudeOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<CodexOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

// Accept the previous portable format without silently broadening agent access.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ServerInput {
    id: String,
    #[serde(rename = "type")]
    transport: Transport,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    env_vars: Vec<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    header_env: BTreeMap<String, String>,
    #[serde(default)]
    headers_helper: Option<String>,
    #[serde(default)]
    oauth: Option<OAuth>,
    #[serde(default)]
    tool_timeout_ms: Option<u64>,
    #[serde(default)]
    permissions: Option<Permissions>,
    #[serde(default)]
    claude: Option<ClaudeOptions>,
    #[serde(default)]
    codex: Option<CodexOptions>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    agents: Vec<String>,
}

impl TryFrom<ServerInput> for Server {
    type Error = String;

    fn try_from(mut input: ServerInput) -> std::result::Result<Self, Self::Error> {
        if !input.agents.is_empty()
            && !(input.agents.len() == 2
                && input.agents.iter().any(|a| a == "codex")
                && input.agents.iter().any(|a| a == "claude-code"))
        {
            return Err(format!("MCP {} has a legacy agents filter. Review the scope, then remove agents to apply it to both agents", input.id));
        }
        for name in input.env_vars {
            let reference = format!("${{{name}}}");
            if input.env.get(&name).is_some_and(|v| v != &reference) {
                return Err(format!("Conflicting environment value for {name}"));
            }
            input.env.insert(name, reference);
        }
        for (header, name) in input.header_env {
            let reference = format!("${{{name}}}");
            if input
                .headers
                .keys()
                .any(|key| key.eq_ignore_ascii_case(&header))
            {
                return Err(format!("Conflicting header {header}"));
            }
            input.headers.insert(header, reference);
        }
        Ok(Self {
            id: input.id,
            transport: input.transport,
            command: input.command,
            args: input.args,
            cwd: input.cwd,
            env: input.env,
            url: input.url,
            headers: input.headers,
            headers_helper: input.headers_helper,
            oauth: input.oauth,
            tool_timeout_ms: input.tool_timeout_ms,
            permissions: input.permissions,
            claude: input.claude,
            codex: input.codex,
            enabled: input.enabled,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginServer {
    pub plugin: String,
    pub server: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
}

fn env_name(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

pub(crate) fn reference(value: &str) -> Option<&str> {
    value
        .strip_prefix("${")
        .and_then(|v| v.strip_suffix('}'))
        .filter(|v| env_name(v))
}

fn has_template(value: &str) -> bool {
    value.contains("${")
}

/// Split arguments without invoking a shell or expanding variables.
pub fn parse_args_line(line: &str) -> std::result::Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some('"'), '\\') if chars.peek().is_some_and(|c| matches!(c, '"' | '\\')) => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            (Some(q), c) if q == c => quote = None,
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => {
                quote = Some(ch);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (None, c) => {
                current.push(c);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return Err("Unclosed quote in arguments".into());
    }
    if started {
        args.push(current);
    }
    Ok(args)
}

pub fn format_args_line(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty()
                || arg
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\''))
            {
                format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Server {
    pub fn details(&self) -> Vec<(String, String)> {
        let mut fields = vec![
            ("ID".into(), self.id.clone()),
            (
                "Type".into(),
                format!("{:?}", self.transport).to_lowercase(),
            ),
        ];
        match self.transport {
            Transport::Stdio => {
                fields.push(("Command".into(), self.command.clone().unwrap_or_default()));
                fields.push(("Arguments".into(), format_args_line(&self.args)));
                if let Some(cwd) = &self.cwd {
                    fields.push(("Working directory".into(), cwd.clone()));
                }
                if !self.env.is_empty() {
                    fields.push((
                        "Environment".into(),
                        self.env.keys().cloned().collect::<Vec<_>>().join(", "),
                    ));
                }
            }
            Transport::Http => {
                fields.push(("URL".into(), self.url.clone().unwrap_or_default()));
                if !self.headers.is_empty() {
                    fields.push((
                        "Header names".into(),
                        self.headers.keys().cloned().collect::<Vec<_>>().join(", "),
                    ));
                }
                if let Some(helper) = &self.headers_helper {
                    fields.push(("Headers helper".into(), helper.clone()));
                }
                if let Some(oauth) = &self.oauth {
                    if let Some(id) = &oauth.client_id {
                        fields.push(("OAuth client ID".into(), id.clone()));
                    }
                    if oauth.client_secret.is_some() {
                        fields.push(("OAuth secret".into(), "Configured".into()));
                    }
                    if let Some(port) = oauth.callback_port {
                        fields.push(("OAuth callback port".into(), port.to_string()));
                    }
                    if !oauth.scopes.is_empty() {
                        fields.push(("OAuth scopes".into(), oauth.scopes.join(" ")));
                    }
                }
            }
        }
        if let Some(ms) = self.tool_timeout_ms {
            fields.push(("Tool timeout (ms)".into(), ms.to_string()));
        }
        if let Some(permissions) = &self.permissions {
            if !permissions.allow.is_empty() {
                fields.push(("Allowed tools".into(), permissions.allow.join(" ")));
            }
            if !permissions.deny.is_empty() {
                fields.push(("Denied tools".into(), permissions.deny.join(" ")));
            }
            if let Some(mode) = &permissions.default_approval {
                fields.push(("Default approval".into(), mode.clone()));
            }
        }
        if let Some(load) = self.claude.as_ref().and_then(|options| options.always_load) {
            fields.push(("Claude always load".into(), load.to_string()));
        }
        if let Some(options) = &self.codex {
            if let Some(auth) = &options.auth {
                fields.push(("Codex auth".into(), auth.clone()));
            }
            if let Some(required) = options.required {
                fields.push(("Codex required".into(), required.to_string()));
            }
            if let Some(ms) = options.startup_timeout_ms {
                fields.push(("Codex startup (ms)".into(), ms.to_string()));
            }
            if let Some(readiness) = &options.startup_readiness {
                fields.push(("Codex readiness".into(), readiness.clone()));
            }
            if let Some(tools) = &options.tools {
                fields.push(("Codex tool policy".into(), "Configured".into()));
                if let Some(mode) = &tools.default_approval {
                    fields.push(("Default approval".into(), mode.clone()));
                }
            }
        }
        fields
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("MCP id must contain only letters, digits, hyphens or underscores".into());
        }
        if self.tool_timeout_ms.is_some_and(|ms| ms < 1000) {
            return Err("Tool timeout must be at least 1000 ms".into());
        }
        if let Some(options) = &self.codex {
            if options
                .auth
                .as_deref()
                .is_some_and(|v| !matches!(v, "oauth" | "chatgpt"))
            {
                return Err("Codex auth must be oauth or chatgpt".into());
            }
            if options.startup_timeout_ms == Some(0) {
                return Err("Startup timeout must be positive".into());
            }
            if options
                .startup_readiness
                .as_deref()
                .is_some_and(|v| !matches!(v, "connection" | "catalog"))
            {
                return Err("Startup readiness must be connection or catalog".into());
            }
            if let Some(tools) = &options.tools {
                let valid = |v: &str| matches!(v, "auto" | "prompt" | "writes" | "approve");
                if tools.default_approval.as_deref().is_some_and(|v| !valid(v))
                    || tools.approval_by_tool.values().any(|v| !valid(v))
                {
                    return Err("Tool approval must be auto, prompt, writes or approve".into());
                }
            }
        }
        if let Some(permissions) = &self.permissions {
            let valid = |value: &str| matches!(value, "auto" | "prompt" | "writes" | "approve");
            if permissions
                .default_approval
                .as_deref()
                .is_some_and(|value| !valid(value))
            {
                return Err("Default tool approval must be auto, prompt, writes or approve".into());
            }
            if permissions
                .allow
                .iter()
                .chain(&permissions.deny)
                .any(|value| value.trim().is_empty() || value.chars().any(char::is_whitespace))
            {
                return Err(
                    "Permission tool names must be nonempty and contain no whitespace".into(),
                );
            }
        }
        if let Some(oauth) = &self.oauth {
            if oauth.client_secret.is_some()
                && oauth
                    .client_id
                    .as_deref()
                    .is_none_or(|v| v.trim().is_empty())
            {
                return Err("OAuth clientSecret requires clientId".into());
            }
            if oauth.callback_port == Some(0) {
                return Err("OAuth callback port must be positive".into());
            }
        }
        match self.transport {
            Transport::Stdio => {
                if self.command.as_deref().is_none_or(|s| s.trim().is_empty()) {
                    return Err("stdio requires a command".into());
                }
                if self.url.is_some()
                    || !self.headers.is_empty()
                    || self.headers_helper.is_some()
                    || self.oauth.is_some()
                    || self.codex.as_ref().is_some_and(|v| v.auth.is_some())
                {
                    return Err("stdio does not accept HTTP fields".into());
                }
                if self.env.keys().any(|s| !env_name(s)) {
                    return Err("Invalid environment variable name".into());
                }
            }
            Transport::Http => {
                if !self.url.as_deref().is_some_and(|s| {
                    s.strip_prefix("https://")
                        .or_else(|| s.strip_prefix("http://"))
                        .is_some_and(|r| {
                            let authority = r.split(['/', '?', '#']).next().unwrap_or_default();
                            !authority.is_empty()
                                && !authority.contains('@')
                                && !authority.starts_with(':')
                                && !r.chars().any(char::is_whitespace)
                        })
                }) {
                    return Err("http requires an absolute HTTP or HTTPS URL".into());
                }
                if self.command.is_some()
                    || !self.args.is_empty()
                    || self.cwd.is_some()
                    || !self.env.is_empty()
                {
                    return Err("http does not accept stdio fields".into());
                }
                let mut names = BTreeSet::new();
                if self
                    .headers
                    .keys()
                    .any(|k| k.trim().is_empty() || !names.insert(k.to_ascii_lowercase()))
                {
                    return Err("Header names must be nonempty and unique".into());
                }
                if names.contains("authorization")
                    && (self.oauth.is_some()
                        || self
                            .codex
                            .as_ref()
                            .is_some_and(|options| options.auth.is_some()))
                {
                    return Err(
                        "Authorization headers and OAuth settings cannot be combined".into(),
                    );
                }
            }
        }
        Ok(())
    }

    pub fn claude(&self) -> Value {
        let mut result = Map::new();
        match self.transport {
            Transport::Stdio => {
                result.insert("type".into(), json!("stdio"));
                result.insert("command".into(), json!(self.command));
                result.insert("args".into(), json!(self.args));
                if !self.env.is_empty() {
                    result.insert("env".into(), json!(self.env));
                }
                if let Some(cwd) = &self.cwd {
                    result.insert("cwd".into(), json!(cwd));
                }
            }
            Transport::Http => {
                result.insert("type".into(), json!("http"));
                result.insert("url".into(), json!(self.url));
                if !self.headers.is_empty() {
                    result.insert("headers".into(), json!(self.headers));
                }
                if let Some(helper) = &self.headers_helper {
                    result.insert("headersHelper".into(), json!(helper));
                }
                if let Some(oauth) = &self.oauth {
                    let mut value = Map::new();
                    if let Some(id) = &oauth.client_id {
                        value.insert("clientId".into(), json!(id));
                    }
                    if !oauth.scopes.is_empty() {
                        value.insert("scopes".into(), json!(oauth.scopes.join(" ")));
                    }
                    if let Some(port) = oauth.callback_port {
                        value.insert("callbackPort".into(), json!(port));
                    }
                    result.insert("oauth".into(), Value::Object(value));
                }
            }
        }
        if let Some(ms) = self.tool_timeout_ms {
            result.insert("timeout".into(), json!(ms));
        }
        if let Some(load) = self.claude.as_ref().and_then(|c| c.always_load) {
            result.insert("alwaysLoad".into(), json!(load));
        }
        Value::Object(result)
    }

    pub fn codex(&self) -> std::result::Result<Value, String> {
        let fields = self
            .command
            .iter()
            .chain(&self.args)
            .chain(&self.cwd)
            .chain(&self.url)
            .chain(&self.headers_helper);
        if fields.into_iter().any(|value| has_template(value)) {
            return Err(
                "Codex does not expand environment templates in command, arguments, paths or URL"
                    .into(),
            );
        }
        let mut result = Map::new();
        match self.transport {
            Transport::Stdio => {
                result.insert("command".into(), json!(self.command));
                if !self.args.is_empty() {
                    result.insert("args".into(), json!(self.args));
                }
                if let Some(cwd) = &self.cwd {
                    result.insert("cwd".into(), json!(cwd));
                }
                let mut env = BTreeMap::new();
                let mut env_vars = Vec::new();
                for (key, value) in &self.env {
                    if reference(value) == Some(key.as_str()) {
                        if !env_vars.contains(key) {
                            env_vars.push(key.clone());
                        }
                    } else if let Some(name) = reference(value) {
                        if !env_vars.contains(&name.to_owned()) {
                            env_vars.push(name.to_owned());
                        }
                    } else if has_template(value) {
                        return Err(format!("Codex cannot forward environment template for {key}; use a complete variable reference or a literal"));
                    } else {
                        env.insert(key, value);
                    }
                }
                if !env.is_empty() {
                    result.insert("env".into(), json!(env));
                }
                if !env_vars.is_empty() {
                    result.insert("env_vars".into(), json!(env_vars));
                }
            }
            Transport::Http => {
                result.insert("url".into(), json!(self.url));
                let mut headers = BTreeMap::new();
                let mut env_headers = BTreeMap::new();
                for (key, value) in &self.headers {
                    if key.eq_ignore_ascii_case("authorization") {
                        if let Some(token) = value.strip_prefix("Bearer ").and_then(reference) {
                            result.insert("bearer_token_env_var".into(), json!(token));
                            continue;
                        }
                    }
                    if let Some(name) = reference(value) {
                        env_headers.insert(key, name);
                    } else if has_template(value) {
                        return Err(format!("Codex cannot represent the header template {key}; use a complete ${{VAR}} value or a header helper"));
                    } else {
                        headers.insert(key, value);
                    }
                }
                if !headers.is_empty() {
                    result.insert("http_headers".into(), json!(headers));
                }
                if !env_headers.is_empty() {
                    result.insert("env_http_headers".into(), json!(env_headers));
                }
                if let Some(helper) = &self.headers_helper {
                    result.insert("http_headers_helper".into(), json!(helper));
                }
                if let Some(oauth) = &self.oauth {
                    let mut value = Map::new();
                    if let Some(id) = &oauth.client_id {
                        value.insert("client_id".into(), json!(id));
                    }
                    if let Some(secret) = &oauth.client_secret {
                        value.insert("client_secret".into(), json!(secret));
                    }
                    if let Some(port) = oauth.callback_port {
                        value.insert("callback_port".into(), json!(port));
                    }
                    if !value.is_empty() {
                        result.insert("oauth".into(), Value::Object(value));
                    }
                    if !oauth.scopes.is_empty() {
                        result.insert("scopes".into(), json!(oauth.scopes));
                    }
                }
            }
        }
        if let Some(enabled) = self.enabled {
            result.insert("enabled".into(), json!(enabled));
        }
        if let Some(ms) = self.tool_timeout_ms {
            if ms % 1000 != 0 {
                return Err("Codex tool timeout requires whole seconds".into());
            }
            result.insert("tool_timeout_sec".into(), json!(ms / 1000));
        }
        if let Some(options) = &self.codex {
            if let Some(auth) = &options.auth {
                result.insert("auth".into(), json!(auth));
            }
            if let Some(required) = options.required {
                result.insert("required".into(), json!(required));
            }
            if let Some(ms) = options.startup_timeout_ms {
                result.insert("startup_timeout_ms".into(), json!(ms));
            }
            if let Some(readiness) = &options.startup_readiness {
                result.insert("startup_readiness".into(), json!(readiness));
            }
            if let Some(tools) = &options.tools {
                if let Some(enabled) = &tools.enabled {
                    result.insert("enabled_tools".into(), json!(enabled));
                }
                if let Some(disabled) = &tools.disabled {
                    result.insert("disabled_tools".into(), json!(disabled));
                }
                if let Some(mode) = &tools.default_approval {
                    result.insert("default_tools_approval_mode".into(), json!(mode));
                }
                if !tools.approval_by_tool.is_empty() {
                    result.insert(
                        "tools".into(),
                        json!(tools
                            .approval_by_tool
                            .iter()
                            .map(|(name, mode)| (name.clone(), json!({"approval_mode": mode})))
                            .collect::<BTreeMap<_, _>>()),
                    );
                }
            }
        }
        if let Some(permissions) = &self.permissions {
            let mut allow = permissions.allow.clone();
            let mut deny = permissions.deny.clone();
            let mut default_approval = permissions.default_approval.clone();
            if let Some(tools) = self
                .codex
                .as_ref()
                .and_then(|options| options.tools.as_ref())
            {
                allow.extend(tools.enabled.iter().flatten().cloned());
                deny.extend(tools.disabled.iter().flatten().cloned());
                if default_approval.is_none() {
                    default_approval.clone_from(&tools.default_approval);
                }
            }
            for (field, values) in [("enabled_tools", allow), ("disabled_tools", deny)] {
                if !values.is_empty() {
                    let mut unique = Vec::new();
                    for value in values {
                        if !unique.contains(&value) {
                            unique.push(value);
                        }
                    }
                    result.insert(field.into(), json!(unique));
                }
            }
            if let Some(mode) = default_approval {
                result.insert("default_tools_approval_mode".into(), json!(mode));
            }
        }
        Ok(Value::Object(result))
    }
}
pub fn validate_servers(servers: &[Server], project: bool) -> std::result::Result<(), String> {
    let mut ids = BTreeSet::new();
    for server in servers {
        server
            .validate()
            .map_err(|message| format!("{}: {message}", server.id))?;
        server
            .codex()
            .map_err(|message| format!("{}: {message}", server.id))?;
        if !ids.insert(&server.id) {
            return Err(format!("Duplicate MCP id {}", server.id));
        }
        if !project && server.enabled.is_some() {
            return Err(format!(
                "{}: enabled is only available in project definitions",
                server.id
            ));
        }
    }
    Ok(())
}

pub fn validate_plugin_servers(
    servers: &[PluginServer],
    plugins: &[crate::config::Plugin],
) -> std::result::Result<(), String> {
    let mut selected = BTreeSet::new();
    for server in servers {
        if !plugins.iter().any(|plugin| plugin.id == server.plugin)
            || server.server.trim().is_empty()
        {
            return Err(format!(
                "{} / {} must refer to a configured plugin and server",
                server.plugin, server.server
            ));
        }
        let agents: Vec<&str> = if server.agents.is_empty() {
            vec!["codex", "claude-code"]
        } else {
            server.agents.iter().map(String::as_str).collect()
        };
        for agent in agents {
            if !matches!(agent, "codex" | "claude-code")
                || !selected.insert((server.plugin.as_str(), server.server.as_str(), agent))
            {
                return Err(format!(
                    "Invalid or overlapping MCP selection for {} / {}",
                    server.plugin, server.server
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn toml_item(value: &Value) -> Result<toml_edit::Item> {
    use toml_edit::{Array, Item, Table, Value as TomlValue};
    fn convert(value: &Value) -> Result<TomlValue> {
        Ok(match value {
            Value::String(s) => TomlValue::from(s.as_str()),
            Value::Bool(b) => TomlValue::from(*b),
            Value::Number(n) => TomlValue::from(
                n.as_i64()
                    .ok_or_else(|| err(11, "Unsupported TOML number"))?,
            ),
            Value::Array(values) => {
                let mut array = Array::new();
                for value in values {
                    array.push(convert(value)?);
                }
                TomlValue::Array(array)
            }
            _ => return Err(err(11, "Unsupported MCP TOML value")),
        })
    }
    if let Value::Object(map) = value {
        let mut table = Table::new();
        for (key, value) in map {
            table.insert(key, toml_item(value)?);
        }
        Ok(Item::Table(table))
    } else {
        Ok(Item::Value(convert(value)?))
    }
}

fn plugin_file(root: &Path, relative: &str) -> Result<Value> {
    let relative =
        crate::config::safe_relative(relative.trim_start_matches("./"), "plugin MCP file")?;
    let path = root.join(relative);
    let canonical = crate::config::canonical(&path)?;
    if !canonical.starts_with(crate::config::canonical(root)?) || !canonical.is_file() {
        return Err(err(
            11,
            format!("Plugin MCP file {} is outside its plugin", path.display()),
        ));
    }
    let bytes = fs::read(&canonical)
        .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
    serde_json::from_slice(&bytes).map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))
}

pub(crate) fn plugin_definitions(root: &Path, agent: &str) -> Result<BTreeMap<String, Value>> {
    let mut manifest = root.join(if agent == "claude" {
        ".claude-plugin/plugin.json"
    } else {
        ".codex-plugin/plugin.json"
    });
    if agent == "codex" && !manifest.is_file() && root.join("plugin.json").is_file() {
        manifest = root.join("plugin.json");
    }
    let mut declarations = Vec::new();
    if manifest.is_file() {
        let canonical = crate::config::canonical(&manifest)?;
        if !canonical.starts_with(crate::config::canonical(root)?) {
            return Err(err(
                11,
                format!(
                    "Plugin manifest {} is outside its plugin",
                    manifest.display()
                ),
            ));
        }
        let bytes = fs::read(&canonical).map_err(|e| err(11, e.to_string()))?;
        let data: Value = serde_json::from_slice(&bytes)
            .map_err(|e| err(11, format!("Invalid {}: {e}", manifest.display())))?;
        if let Some(value) = data.get("mcpServers") {
            declarations.push(value.clone());
        }
    }
    if declarations.is_empty() && root.join(".mcp.json").is_file() {
        declarations.push(json!("./.mcp.json"));
    }
    if declarations.is_empty() && agent == "codex" && root.join("mcp.json").is_file() {
        declarations.push(json!("./mcp.json"));
    }
    fn collect(
        root: &Path,
        value: &Value,
        out: &mut BTreeMap<String, Value>,
        depth: usize,
    ) -> Result<()> {
        if depth > 8 {
            return Err(err(11, "Plugin MCP file references are nested too deeply"));
        }
        match value {
            Value::String(path) => collect(root, &plugin_file(root, path)?, out, depth + 1)?,
            Value::Array(values) => {
                for value in values {
                    collect(root, value, out, depth + 1)?;
                }
            }
            Value::Object(map) => {
                let servers = map
                    .get("mcpServers")
                    .unwrap_or(value)
                    .as_object()
                    .ok_or_else(|| err(11, "Plugin mcpServers must be an object"))?;
                for (id, server) in servers {
                    if out.insert(id.clone(), server.clone()).is_some() {
                        return Err(err(11, format!("Duplicate plugin MCP server {id}")));
                    }
                }
            }
            _ => return Err(err(11, "Plugin mcpServers must be an object or file path")),
        }
        Ok(())
    }
    let mut servers = BTreeMap::new();
    for declaration in declarations {
        collect(root, &declaration, &mut servers, 0)?;
    }
    Ok(servers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(value: Value) -> Server {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn http_maps_headers_oauth_and_tool_policy() {
        let server = server(json!({
            "id": "remote", "type": "http", "url": "https://example.com/mcp",
            "headers": {"X-Static": "value", "X-Key": "${API_KEY}"},
            "headersHelper": "./headers", "toolTimeoutMs": 30000,
            "oauth": {"clientId": "client", "clientSecret": "test-secret", "callbackPort": 8080, "scopes": ["read", "write"]},
            "claude": {"alwaysLoad": true},
            "codex": {"auth": "oauth", "required": true, "startupTimeoutMs": 1500,
                "startupReadiness": "catalog",
                "tools": {"enabled": ["read"], "disabled": ["delete"], "defaultApproval": "writes", "approvalByTool": {"delete": "prompt"}}}
        }));
        server.validate().unwrap();
        let claude = server.claude();
        assert_eq!(claude["headers"]["X-Key"], "${API_KEY}");
        assert_eq!(claude["oauth"]["scopes"], "read write");
        assert!(claude["oauth"].get("clientSecret").is_none());
        assert_eq!(claude["timeout"], 30000);
        let codex = server.codex().unwrap();
        assert_eq!(codex["http_headers"]["X-Static"], "value");
        assert_eq!(codex["env_http_headers"]["X-Key"], "API_KEY");
        assert_eq!(codex["oauth"]["client_secret"], "test-secret");
        assert_eq!(codex["scopes"], json!(["read", "write"]));
        assert_eq!(codex["startup_timeout_ms"], 1500);
        assert_eq!(codex["tools"]["delete"]["approval_mode"], "prompt");
    }

    #[test]
    fn stdio_forwards_variables_and_bearer_is_special() {
        let local = server(json!({"id": "local", "type": "stdio", "command": "node",
            "args": ["server.js", "two words"], "cwd": "backend",
            "env": {"TOKEN": "${TOKEN}", "KEY": "${OTHER}", "MODE": "production"},
            "enabled": false}));
        local.validate().unwrap();
        let codex = local.codex().unwrap();
        let vars = codex["env_vars"].as_array().unwrap();
        assert!(vars.contains(&json!("TOKEN")) && vars.contains(&json!("OTHER")));
        assert_eq!(codex["env"]["MODE"], "production");
        assert_eq!(codex["enabled"], false);
        assert_eq!(local.claude()["env"]["KEY"], "${OTHER}");
        let remote = server(
            json!({"id": "remote", "type": "http", "url": "https://example.com",
            "headers": {"Authorization": "Bearer ${TOKEN}"}}),
        );
        assert_eq!(remote.codex().unwrap()["bearer_token_env_var"], "TOKEN");
    }

    #[test]
    fn invalid_or_unrepresentable_definitions_are_rejected() {
        let mixed = server(
            json!({"id": "x", "type": "http", "url": "https://example.com",
            "headers": {"X-Key": "prefix-${KEY}"}}),
        );
        assert!(mixed.codex().is_err());
        let conflict = server(
            json!({"id": "x", "type": "http", "url": "https://example.com",
            "headers": {"Authorization": "Bearer ${KEY}"}, "oauth": {"clientId": "client"}}),
        );
        assert!(conflict.validate().is_err());
        let invalid = server(
            json!({"id": "x", "type": "stdio", "command": "node", "url": "https://example.com"}),
        );
        assert!(invalid.validate().is_err());
        let secret = server(
            json!({"id": "x", "type": "http", "url": "https://example.com",
            "oauth": {"clientSecret": "secret"}}),
        );
        assert!(secret.validate().is_err());
        let timeout =
            server(json!({"id": "x", "type": "stdio", "command": "node", "toolTimeoutMs": 1500}));
        assert!(timeout.codex().is_err());
    }

    #[test]
    fn old_references_migrate_without_broadening_agent_scope() {
        let old = server(json!({"id": "x", "type": "stdio", "command": "node",
            "envVars": ["TOKEN"], "agents": ["codex", "claude-code"]}));
        assert_eq!(old.env["TOKEN"], "${TOKEN}");
        assert!(
            serde_json::from_value::<Server>(json!({"id": "x", "type": "stdio",
            "command": "node", "agents": ["codex"]}))
            .is_err()
        );
        let old = server(
            json!({"id": "x", "type": "http", "url": "https://example.com",
            "headerEnv": {"X-Key": "KEY"}}),
        );
        assert_eq!(old.headers["X-Key"], "${KEY}");
    }

    #[test]
    fn argument_format_round_trips_without_shell_expansion() {
        let args = [
            "",
            "a b",
            r#"a"b"#,
            r"C:\work\dir",
            "'quoted'",
            "${VAR}",
            "--flag",
        ]
        .map(str::to_owned);
        assert_eq!(parse_args_line(&format_args_line(&args)).unwrap(), args);
        assert!(parse_args_line("'unterminated").is_err());
        assert_eq!(
            parse_args_line(r#"one  "two words" ''"#).unwrap(),
            ["one", "two words", ""]
        );
    }
}
