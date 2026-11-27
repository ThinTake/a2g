//! High-level Event emitter abstractions (§7).

use a2g_protocol::manifest::EventTopicSchema;
use a2g_protocol::methods::EventsEmitParams;

use crate::error::A2gSdkError;

/// Typed event emitter for publishing semantic app events (§7.1).
#[derive(Clone)]
pub struct EventEmitter<T> {
    topic: String,
    schema: EventTopicSchema,
    tx: tokio::sync::mpsc::UnboundedSender<EventsEmitParams>,
    _marker: std::marker::PhantomData<T>,
}

impl<T: serde::Serialize + Send + 'static> EventEmitter<T> {
    pub(crate) fn new(
        topic: String,
        description: Option<String>,
        payload_schema: Option<serde_json::Value>,
        tx: tokio::sync::mpsc::UnboundedSender<EventsEmitParams>,
    ) -> Self {
        let schema = EventTopicSchema {
            topic: topic.clone(),
            description: description.unwrap_or_else(|| topic.clone()),
            payload_schema: payload_schema
                .unwrap_or_else(|| serde_json::json!({ "type": "object" })),
            default_debounce_ms: None,
        };
        Self {
            topic,
            schema,
            tx,
            _marker: std::marker::PhantomData,
        }
    }

    pub fn schema(&self) -> EventTopicSchema {
        self.schema.clone()
    }

    pub fn topic(&self) -> &str {
        &self.topic
    }

    /// Emits an event with the current timestamp.
    pub fn emit(&self, payload: &T) -> Result<(), A2gSdkError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        let params = EventsEmitParams {
            topic: self.topic.clone(),
            timestamp: now,
            payload: serde_json::to_value(payload)?,
        };

        self.tx
            .send(params)
            .map_err(|_| A2gSdkError::ConnectionClosed("Event emitter channel closed".to_string()))
    }
}
