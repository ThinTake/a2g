use std::collections::HashMap;

use a2g_protocol::*;
#[allow(unused_imports)]
use dashmap::DashMap;

#[derive(Debug, Clone)]
pub struct ConnectedApp {
    pub manifest: AppInstanceManifest,
    pub tools: HashMap<String, GuiToolSchema>,
    pub states_meta: HashMap<String, StateMountSchema>,
    pub events_meta: HashMap<String, EventTopicSchema>,
    pub conn_id: String,
    pub verified_pid: u32,
    pub trust_tier: String,
    pub canonical: String,
}

impl ConnectedApp {
    pub fn new(
        manifest: AppInstanceManifest,
        conn_id: String,
        verified_pid: u32,
        trust_tier: String,
    ) -> Self {
        let canonical = A2gUri::canonical_instance_of(&manifest.app_id, &manifest.instance_id);
        let tools = manifest
            .capabilities
            .tools
            .iter()
            .map(|t| (t.name.clone(), t.clone()))
            .collect();
        let states_meta = manifest
            .capabilities
            .states
            .iter()
            .map(|s| (s.name.clone(), s.clone()))
            .collect();
        let events_meta = manifest
            .capabilities
            .events
            .iter()
            .map(|e| (e.topic.clone(), e.clone()))
            .collect();
        Self {
            manifest,
            tools,
            states_meta,
            events_meta,
            conn_id,
            verified_pid,
            trust_tier,
            canonical,
        }
    }
}
