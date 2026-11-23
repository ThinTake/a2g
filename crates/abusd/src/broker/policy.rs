use a2g_protocol::*;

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn destructive_forces_confirm_and_raise() {
        let ctx = ExecutionContext {
            agent_id: "a".into(),
            visual_mode: Some(VisualMode::Fast),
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
}
