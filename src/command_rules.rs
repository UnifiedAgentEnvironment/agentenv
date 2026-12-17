//! Portable command prefixes and per-agent resolution.
use crate::config::Config;
use crate::profiles::{Activation, ActiveProfile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRule {
    pub command: String,
    pub decision: Decision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justification: Option<String>,
}

impl CommandRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.command.chars().any(|ch| ch.is_control() && ch != '\t') {
            return Err("command must be a single line without control characters".into());
        }
        let tokens: Vec<_> = self.command.split_whitespace().collect();
        let literals = tokens.strip_suffix(&["*"]).unwrap_or(&tokens);
        if literals.is_empty() {
            return Err("command must contain a literal prefix".into());
        }
        for token in literals {
            if token.contains([
                '*', '?', '[', ']', '{', '}', '(', ')', '\'', '"', '`', '$', ';', '|', '&', '<',
                '>', '\\', '!', '%', '^', '~', '#',
            ]) {
                return Err(format!(
                    "command contains a shell metacharacter in {token:?}"
                ));
            }
            if token.split_once('=').is_some_and(|(name, _)| {
                !name.is_empty()
                    && name.bytes().enumerate().all(|(index, ch)| {
                        ch == b'_' || ch.is_ascii_alphabetic() || (index > 0 && ch.is_ascii_digit())
                    })
            }) {
                return Err(format!("environment assignment {token:?} is not allowed"));
            }
        }
        if let Some(agents) = &self.agents {
            let mut seen = BTreeSet::new();
            if agents.is_empty()
                || agents.iter().any(|agent| {
                    !matches!(agent.as_str(), "codex" | "claude-code") || !seen.insert(agent)
                })
            {
                return Err("agents must contain unique codex and/or claude-code IDs".into());
            }
        }
        Ok(())
    }

    /// Canonical form used for comparisons and approvals after validation.
    pub fn normalized(&self) -> Self {
        let mut tokens: Vec<_> = self.command.split_whitespace().collect();
        if tokens.last() == Some(&"*") {
            tokens.pop();
        }
        let mut agents = self.agents.clone();
        if let Some(agents) = &mut agents {
            agents.sort();
        }
        Self {
            command: tokens.join(" "),
            decision: self.decision,
            agents,
            justification: self.justification.clone(),
        }
    }

    fn applies_to(&self, agent: &str) -> bool {
        self.agents
            .as_ref()
            .is_none_or(|agents| agents.iter().any(|id| id == agent))
    }
}

#[derive(Debug, Default)]
pub struct Resolution {
    pub rules: Vec<CommandRule>,
    pub skipped: Vec<String>,
}

fn root_selected(config: &Config, profile: &crate::profiles::Profile) -> bool {
    config.manifest.project.profiles.iter().any(|declaration| {
        declaration.id.split_once('@').is_some_and(|(id, market)| {
            id == profile.id
                && config.manifest.marketplaces.iter().any(|entry| {
                    entry.source == profile.marketplace
                        && entry
                            .source
                            .rsplit('/')
                            .next()
                            .unwrap_or(&entry.source)
                            .trim_end_matches(".git")
                            == market
                })
        })
    })
}

/// Resolve one configured agent independently of source declaration order.
pub fn resolve(config: &Config, profiles: &[ActiveProfile], agent: &str) -> Resolution {
    let mut result = Resolution::default();
    if !config.manifest.agents.iter().any(|id| id == agent) {
        return result;
    }
    let mut rules: BTreeMap<String, CommandRule> = BTreeMap::new();
    let mut collect = |rule: &CommandRule| {
        if !rule.applies_to(agent) {
            return;
        }
        let mut normalized = rule.normalized();
        normalized.agents = None;
        let key = normalized.command.clone();
        match rules.entry(key) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(normalized);
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let current = entry.get();
                if normalized.decision > current.decision
                    || (normalized.decision == current.decision
                        && normalized.justification.is_some()
                        && (current.justification.is_none()
                            || normalized.justification < current.justification))
                {
                    entry.insert(normalized);
                }
            }
        }
    };
    for rule in &config.manifest.project.command_rules {
        collect(rule);
    }
    let global: BTreeSet<_> = profiles
        .iter()
        .filter(|p| {
            p.scope == "."
                && (p.profile.activation == Activation::Forced || root_selected(config, &p.profile))
        })
        .map(|p| (p.profile.marketplace.as_str(), p.profile.id.as_str()))
        .collect();
    for active in profiles {
        let profile = &active.profile;
        if !profile.agents.is_empty() && !profile.agents.iter().any(|id| id == agent) {
            continue;
        }
        if active.scope != "." {
            if !global.contains(&(profile.marketplace.as_str(), profile.id.as_str()))
                && !profile.command_rules.is_empty()
            {
                result.skipped.push(format!(
                    "Profile {}@{} command rules are path-only",
                    profile.id, profile.marketplace
                ));
            }
            continue;
        }
        if profile.activation == Activation::Optional && !root_selected(config, profile) {
            if !profile.command_rules.is_empty() {
                result.skipped.push(format!(
                    "Profile {}@{} is no longer selected at root",
                    profile.id, profile.marketplace
                ));
            }
            continue;
        }
        for rule in &profile.command_rules {
            if !rule.applies_to(agent) {
                continue;
            }
            if profile.activation == Activation::Optional
                && rule.decision == Decision::Allow
                && !active
                    .approved_rules
                    .iter()
                    .any(|approval| approval.normalized() == rule.normalized())
            {
                result.skipped.push(format!(
                    "Unapproved allow from {}@{}: {}",
                    profile.id, profile.marketplace, rule.command
                ));
                continue;
            }
            collect(rule);
        }
    }
    result.rules = rules.into_values().collect();
    result.skipped.sort();
    result.skipped.dedup();
    result
}
