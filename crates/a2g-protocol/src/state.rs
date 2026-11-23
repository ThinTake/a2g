use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// RFC 6902 patch operation (§4). Re-exported from `json-patch` semantics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct Rfc6902PatchOperation {
    pub op: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown")]
    pub value: Option<serde_json::Value>,
}
