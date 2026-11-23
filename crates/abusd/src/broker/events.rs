use a2g_protocol::*;

#[derive(Debug, Clone)]
pub struct Subscription {
    pub id: String,
    pub patterns: Vec<String>,
    pub debounce_ms: u64,
    pub owner_conn: String,
}

impl Subscription {
    pub fn matches(&self, topic: &str) -> bool {
        // Parse topic as URI; match against each pattern via A2gUri matching.
        let Ok(uri) = topic.parse::<A2gUri>() else {
            return false;
        };
        self.patterns.iter().any(|p| uri.matches_pattern(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glob_matching_examples() {
        let sub = Subscription {
            id: "s".into(),
            patterns: vec!["a2g://studio.j2v.editor/*/events/render.*".into()],
            debounce_ms: 0,
            owner_conn: "c".into(),
        };
        assert!(sub.matches("a2g://studio.j2v.editor/win-1/events/render.failed"));
        assert!(!sub.matches("a2g://studio.j2v.editor/win-1/events/timeline.seek"));
    }
}
