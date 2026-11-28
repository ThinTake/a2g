use a2g_protocol::*;
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Deserialize;

/// Mandatory tier escalation (§11.2):
/// `destructive` tools ALWAYS run as `confirm` + `focus_and_raise`.
pub fn escalate(
    tier: CapabilityTier,
    ctx: Option<ExecutionContext>,
    agent_default: &str,
) -> ExecutionContext {
    let mut ctx = ctx.unwrap_or(ExecutionContext {
        agent_id: agent_default.to_string(),
        visual_mode: None,
        cursor_gesture: None,
        surface_policy: None,
        reason: None,
    });
    if tier == CapabilityTier::Destructive {
        ctx.visual_mode = Some(VisualMode::Confirm);
        ctx.surface_policy = Some(SurfacePolicy::FocusAndRaise);
    } else {
        if ctx.visual_mode.is_none() {
            ctx.visual_mode = Some(match tier {
                CapabilityTier::Read => VisualMode::Fast,
                CapabilityTier::Mutate => VisualMode::Telegraph,
                CapabilityTier::Destructive => VisualMode::Confirm,
            });
        }
        if ctx.surface_policy.is_none() {
            ctx.surface_policy = Some(SurfacePolicy::EnsureVisible);
        }
    }
    ctx
}

// ---------------------------------------------------------------------------
// Declarative policy engine (Phase 4 M4.2): `~/.config/agentbus/policy.toml`.
// First matching rule wins; implicit default when nothing matches.
// Explicit `deny` beats `require_confirm` beats `allow` by file order — put
// narrow denies first. Policy can only escalate friction, never downgrade
// `destructive` (the `escalate()` floor above always runs after evaluation).
// ---------------------------------------------------------------------------

/// Action a rule (or the default) mandates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyAction {
    Allow,
    Deny { rule: String, reason: String },
    RequireConfirm,
}

impl PolicyAction {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny { .. } => "deny",
            Self::RequireConfirm => "require_confirm",
        }
    }
}

/// Outcome of [`Policy::evaluate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDecision {
    pub action: PolicyAction,
}

#[derive(Debug, Deserialize)]
struct PolicyFile {
    #[serde(default = "default_allow")]
    default_action: String,
    #[serde(default)]
    rules: Vec<RuleFile>,
}

fn default_allow() -> String {
    "allow".to_string()
}

#[derive(Debug, Deserialize)]
struct RuleFile {
    #[serde(default)]
    id: String,
    #[serde(default)]
    agents: Vec<String>,
    #[serde(default)]
    apps: Vec<String>,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    tiers: Vec<String>,
    #[serde(default = "default_allow")]
    action: String,
    #[serde(default)]
    reason: String,
}

struct CompiledRule {
    id: String,
    agents: GlobSet,
    apps: GlobSet,
    tools: GlobSet,
    tiers: Vec<String>,
    action: String,
    reason: String,
}

/// Evaluated policy: compiled glob sets + default action.
pub struct Policy {
    rules: Vec<CompiledRule>,
    default_action: String,
}

impl Default for Policy {
    fn default() -> Self {
        Self::default_open()
    }
}

impl Policy {
    /// Built-in default: everything allowed (Phase 3 behavior preserved).
    /// Escalation defaults (read→fast, mutate→telegraph, destructive→confirm)
    /// still apply downstream in `escalate()`.
    pub fn default_open() -> Self {
        Self {
            rules: vec![],
            default_action: "allow".into(),
        }
    }

    /// Parse TOML text (used by `load` and unit tests).
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: PolicyFile = toml::from_str(text).map_err(|e| format!("policy.toml: {e}"))?;
        let mut rules = Vec::with_capacity(file.rules.len());
        for (i, r) in file.rules.into_iter().enumerate() {
            let id = if r.id.is_empty() {
                format!("rule-{i}")
            } else {
                r.id.clone()
            };
            let action = r.action.trim().to_lowercase();
            if !matches!(action.as_str(), "allow" | "deny" | "require_confirm") {
                return Err(format!("policy.toml: rule {id}: bad action {:?}", r.action));
            }
            let def = default_action_str(&file.default_action)?;
            let _ = def;
            rules.push(CompiledRule {
                id,
                agents: build_set(&r.agents)?,
                apps: build_set(&r.apps)?,
                tools: build_set(&r.tools)?,
                tiers: r.tiers.iter().map(|t| t.trim().to_lowercase()).collect(),
                action,
                reason: r.reason.clone(),
            });
        }
        let default_action = default_action_str(&file.default_action)?.to_string();
        Ok(Self {
            rules,
            default_action,
        })
    }

    /// Load from `path`. `Ok(None)` when the file is absent (caller keeps the
    /// built-in default). `Err` on parse errors (caller keeps last-good rules).
    pub fn load(path: &std::path::Path) -> Result<Option<Self>, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Some(Self::parse(&text)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("policy.toml read: {e}")),
        }
    }

    /// First matching rule wins; falls back to `default_action`.
    pub fn evaluate(
        &self,
        agent_id: &str,
        app_id: &str,
        tool_name: &str,
        tier: CapabilityTier,
    ) -> PolicyDecision {
        let tier_s = match tier {
            CapabilityTier::Read => "read",
            CapabilityTier::Mutate => "mutate",
            CapabilityTier::Destructive => "destructive",
        };
        for r in &self.rules {
            if !r.agents.is_match(agent_id) {
                continue;
            }
            if !r.apps.is_match(app_id) {
                continue;
            }
            if !r.tools.is_match(tool_name) {
                continue;
            }
            if !r.tiers.is_empty() && !r.tiers.iter().any(|t| t == tier_s) {
                continue;
            }
            return PolicyDecision {
                action: match r.action.as_str() {
                    "deny" => PolicyAction::Deny {
                        rule: r.id.clone(),
                        reason: if r.reason.is_empty() {
                            format!("denied by policy rule {}", r.id)
                        } else {
                            r.reason.clone()
                        },
                    },
                    "require_confirm" => PolicyAction::RequireConfirm,
                    _ => PolicyAction::Allow,
                },
            };
        }
        PolicyDecision {
            action: match self.default_action.as_str() {
                "require_confirm" => PolicyAction::RequireConfirm,
                _ => PolicyAction::Allow,
            },
        }
    }
}

fn default_action_str(s: &str) -> Result<&str, String> {
    match s.trim().to_lowercase().as_str() {
        "allow" => Ok("allow"),
        "require_confirm" => Ok("require_confirm"),
        other => Err(format!(
            "policy.toml: bad default_action {other:?} (allow|require_confirm)"
        )),
    }
}

fn build_set(patterns: &[String]) -> Result<GlobSet, String> {
    let mut b = GlobSetBuilder::new();
    if patterns.is_empty() {
        // Empty list = match everything (convenient for tiers-like omission;
        // for agents/apps/tools an explicit ["*"] is equivalent).
        b.add(Glob::new("*").map_err(|e| e.to_string())?);
    } else {
        for p in patterns {
            b.add(Glob::new(p).map_err(|e| format!("bad glob {p:?}: {e}"))?);
        }
    }
    b.build().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn destructive_forces_confirm_and_raise() {
        let ctx = ExecutionContext {
            agent_id: "a".into(),
            visual_mode: Some(VisualMode::Fast),
            cursor_gesture: None,
            surface_policy: Some(SurfacePolicy::Background),
            reason: None,
        };
        let out = escalate(CapabilityTier::Destructive, Some(ctx), "a");
        assert_eq!(out.visual_mode, Some(VisualMode::Confirm));
        assert_eq!(out.surface_policy, Some(SurfacePolicy::FocusAndRaise));
    }
    #[test]
    fn mutate_defaults_to_telegraph() {
        let out = escalate(CapabilityTier::Mutate, None, "cli");
        assert_eq!(out.visual_mode, Some(VisualMode::Telegraph));
    }
    #[test]
    fn read_defaults_to_fast() {
        let out = escalate(CapabilityTier::Read, None, "cli");
        assert_eq!(out.visual_mode, Some(VisualMode::Fast));
    }

    #[test]
    fn deny_beats_confirm_beats_allow_by_order() {
        let p = Policy::parse(
            r#"
default_action = "allow"
[[rules]]
id = "confirm-all"
agents = ["*"]
apps = ["*"]
tools = ["*"]
action = "require_confirm"
[[rules]]
id = "deny-delete"
agents = ["*"]
apps = ["*"]
tools = ["timeline.delete_*"]
tiers = ["destructive"]
action = "deny"
"#,
        )
        .unwrap();
        // First match wins: delete matches confirm-all first.
        let d = p.evaluate(
            "x",
            "studio.j2v.editor",
            "timeline.delete_clip",
            CapabilityTier::Destructive,
        );
        assert_eq!(d.action, PolicyAction::RequireConfirm);
        // Reordered: narrow deny first → deny wins.
        let p2 = Policy::parse(
            r#"
default_action = "allow"
[[rules]]
id = "deny-delete"
agents = ["*"]
apps = ["*"]
tools = ["timeline.delete_*"]
tiers = ["destructive"]
action = "deny"
[[rules]]
id = "confirm-all"
agents = ["*"]
apps = ["*"]
tools = ["*"]
action = "require_confirm"
"#,
        )
        .unwrap();
        let d2 = p2.evaluate(
            "x",
            "studio.j2v.editor",
            "timeline.delete_clip",
            CapabilityTier::Destructive,
        );
        assert!(matches!(d2.action, PolicyAction::Deny { .. }));
        // Non-matching tool falls to confirm-all.
        let d3 = p2.evaluate(
            "x",
            "studio.j2v.editor",
            "timeline.seek",
            CapabilityTier::Mutate,
        );
        assert_eq!(d3.action, PolicyAction::RequireConfirm);
    }

    #[test]
    fn globs_match_agents_and_tools() {
        let p = Policy::parse(
            r#"
[[rules]]
id = "junior"
agents = ["junior-*"]
apps = ["*"]
tools = ["*"]
tiers = ["mutate", "destructive"]
action = "require_confirm"
"#,
        )
        .unwrap();
        assert_eq!(
            p.evaluate("junior-amy", "a", "t", CapabilityTier::Mutate)
                .action,
            PolicyAction::RequireConfirm
        );
        assert_eq!(
            p.evaluate("senior-amy", "a", "t", CapabilityTier::Mutate)
                .action,
            PolicyAction::Allow
        );
        // Tier filter: read not covered.
        assert_eq!(
            p.evaluate("junior-amy", "a", "t", CapabilityTier::Read)
                .action,
            PolicyAction::Allow
        );
    }

    #[test]
    fn policy_cannot_downgrade_destructive() {
        // Even with an allow-all policy, the escalation floor forces confirm.
        let p = Policy::parse("").unwrap();
        let d = p.evaluate("any", "any", "project.delete", CapabilityTier::Destructive);
        assert_eq!(d.action, PolicyAction::Allow);
        let ctx = ExecutionContext {
            agent_id: "any".into(),
            visual_mode: Some(VisualMode::Fast),
            cursor_gesture: None,
            surface_policy: Some(SurfacePolicy::Background),
            reason: None,
        };
        let out = escalate(CapabilityTier::Destructive, Some(ctx), "any");
        assert_eq!(out.visual_mode, Some(VisualMode::Confirm));
        assert_eq!(out.surface_policy, Some(SurfacePolicy::FocusAndRaise));
    }

    #[test]
    fn corrupt_toml_errors() {
        assert!(Policy::parse("[[rules]\nbroken = ").is_err());
        assert!(Policy::parse("default_action = \"deny\"\n").is_err());
    }
}
