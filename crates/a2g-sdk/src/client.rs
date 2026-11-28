//! High-level A2G Client and Connection Orchestrator (§3.3, §5.1, §5.2, §8, §13).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
use tokio_util::sync::CancellationToken;

use a2g_protocol::manifest::{
    AppInstanceManifest, Capabilities, CapabilityTier, EventTopicSchema, GuiToolSchema,
    StateMountSchema, SurfacePolicy, VisualMode, PROTOCOL_VERSION,
};
use a2g_protocol::methods::*;
use a2g_protocol::rpc::*;

use crate::error::A2gSdkError;
use crate::events::EventEmitter;
use crate::state::{A2gState, StateSync};
use crate::tools::{
    A2gToolHandler, A2gToolMeta, FnTool, RegisteredTool, ToolExecutionContext, ToolOutput,
};
use crate::transport::{connect_ipc, default_ipc_endpoint, FramedStream, TokioStreamTrait};
use crate::undo::UndoRegistry;
use crate::visual::{
    A2gVisualRenderer, ConfirmDecision, DynVisualRenderer, HeadlessVisualRenderer, StepDecision,
    VisualContext,
};

type PendingMap = Arc<Mutex<HashMap<RpcId, oneshot::Sender<Result<RpcResponse, RpcError>>>>>;

/// Window delegate hook for hosting environments like Tauri.
#[async_trait::async_trait]
pub trait WindowDispatchDelegate: Send + Sync + 'static {
    async fn handle_window_snap(
        &self,
        params: WindowSnapParams,
    ) -> Result<serde_json::Value, A2gSdkError>;
    async fn handle_window_configure(
        &self,
        params: WindowConfigureParams,
    ) -> Result<serde_json::Value, A2gSdkError>;
}

/// Optional screen-space locate delegate hook (used by Tauri plugin WebviewBridge, §11.1).
#[async_trait::async_trait]
pub trait UiLocateDelegate: Send + Sync + 'static {
    async fn locate_ui(&self, params: UiLocateParams) -> Result<UiLocateResult, A2gSdkError>;
}

/// Builder for constructing an `A2gClient`.
pub struct A2gClientBuilder {
    app_id: String,
    instance_id: String,
    app_name: Option<String>,
    app_version: Option<String>,
    window_title: Option<String>,
    pid: Option<u32>,
    focused: bool,
    endpoint: Option<String>,
    visual_renderer: Option<DynVisualRenderer>,
    max_undo_entries: usize,
}

impl A2gClientBuilder {
    pub fn new(app_id: impl Into<String>, instance_id: impl Into<String>) -> Self {
        Self {
            app_id: app_id.into(),
            instance_id: instance_id.into(),
            app_name: None,
            app_version: None,
            window_title: None,
            pid: None,
            focused: true,
            endpoint: None,
            visual_renderer: None,
            max_undo_entries: 50,
        }
    }

    pub fn app_name(mut self, name: impl Into<String>) -> Self {
        self.app_name = Some(name.into());
        self
    }

    pub fn app_version(mut self, version: impl Into<String>) -> Self {
        self.app_version = Some(version.into());
        self
    }

    pub fn window_title(mut self, title: impl Into<String>) -> Self {
        self.window_title = Some(title.into());
        self
    }

    pub fn pid(mut self, pid: u32) -> Self {
        self.pid = Some(pid);
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    pub fn visual_renderer(mut self, renderer: impl A2gVisualRenderer) -> Self {
        self.visual_renderer = Some(Arc::new(renderer));
        self
    }

    pub fn max_undo_entries(mut self, count: usize) -> Self {
        self.max_undo_entries = count;
        self
    }

    pub fn build(self) -> A2gClient {
        let app_name = self.app_name.unwrap_or_else(|| self.app_id.clone());
        let pid = self.pid.unwrap_or_else(std::process::id);
        let endpoint = self.endpoint.unwrap_or_else(default_ipc_endpoint);
        let visual_renderer = self
            .visual_renderer
            .unwrap_or_else(|| Arc::new(HeadlessVisualRenderer::new()));

        let undo = UndoRegistry::new(self.max_undo_entries);
        let state_sync = StateSync::new();

        A2gClient {
            app_id: self.app_id,
            instance_id: self.instance_id,
            app_name,
            app_version: self.app_version,
            window_title: self.window_title.unwrap_or_default(),
            pid,
            focused: self.focused,
            endpoint,
            visual_renderer,
            undo,
            state_sync,
            tools: Arc::new(RwLock::new(HashMap::new())),
            events: Arc::new(RwLock::new(HashMap::new())),
            pending_requests: Arc::new(Mutex::new(HashMap::new())),
            active_cancels: Arc::new(RwLock::new(HashMap::new())),
            human_preemption_flag: Arc::new(AtomicBool::new(false)),
            outbound_tx: Arc::new(RwLock::new(None)),
            window_delegate: Arc::new(RwLock::new(None)),
            locate_delegate: Arc::new(RwLock::new(None)),
            seq: Arc::new(AtomicU64::new(1)),
            running: Arc::new(AtomicBool::new(false)),
            has_registered: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Core A2G Client handling bidirectional IPC, capabilities, states, events, and visual sync.
#[derive(Clone)]
pub struct A2gClient {
    pub app_id: String,
    pub instance_id: String,
    pub app_name: String,
    pub app_version: Option<String>,
    pub window_title: String,
    pub pid: u32,
    pub focused: bool,
    pub endpoint: String,
    pub visual_renderer: DynVisualRenderer,
    pub undo: UndoRegistry,
    pub state_sync: StateSync,
    tools: Arc<RwLock<HashMap<String, RegisteredTool>>>,
    events: Arc<RwLock<HashMap<String, EventTopicSchema>>>,
    pending_requests: PendingMap,
    active_cancels: Arc<RwLock<HashMap<String, CancellationToken>>>,
    human_preemption_flag: Arc<AtomicBool>,
    outbound_tx: Arc<RwLock<Option<mpsc::UnboundedSender<String>>>>,
    window_delegate: Arc<RwLock<Option<Arc<dyn WindowDispatchDelegate>>>>,
    locate_delegate: Arc<RwLock<Option<Arc<dyn UiLocateDelegate>>>>,
    seq: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    has_registered: Arc<AtomicBool>,
}

impl A2gClient {
    pub fn builder(app_id: impl Into<String>, instance_id: impl Into<String>) -> A2gClientBuilder {
        A2gClientBuilder::new(app_id, instance_id)
    }

    pub fn canonical_instance_uri(&self) -> String {
        format!("a2g://{}/{}", self.app_id, self.instance_id)
    }

    /// Attaches an outbound message channel (used by transport loop and test harness).
    pub async fn set_outbound_channel(&self, tx: mpsc::UnboundedSender<String>) {
        let mut outbound = self.outbound_tx.write().await;
        *outbound = Some(tx);
    }

    /// Attaches an optional window delegate (e.g. for Tauri plugin window handling).
    pub async fn set_window_delegate(&self, delegate: Arc<dyn WindowDispatchDelegate>) {
        let mut d = self.window_delegate.write().await;
        *d = Some(delegate);
    }

    /// Attaches an optional UI locate delegate (e.g. Tauri Webview DOM locate, §11.1).
    pub async fn set_locate_delegate(&self, delegate: Arc<dyn UiLocateDelegate>) {
        let mut d = self.locate_delegate.write().await;
        *d = Some(delegate);
    }

    /// Signals human user input to preempt any in-flight visual telegraph window (§8.3).
    pub fn signal_human_takeover(&self) {
        self.human_preemption_flag.store(true, Ordering::SeqCst);
    }

    // ---------- Capability Registration ----------

    pub async fn register_tool(&self, tool: impl A2gToolHandler) {
        let schema = tool.schema();
        let target_uri = format!("{}/tools/{}", self.canonical_instance_uri(), schema.name);
        let mut tools = self.tools.write().await;
        tools.insert(target_uri, Arc::new(tool));

        if self.has_registered.load(Ordering::SeqCst) {
            let _ = self.publish_tool_added(schema).await;
        }
    }

    pub async fn register_tool_meta<M, F, Fut>(&self, func: F)
    where
        M: A2gToolMeta,
        F: Fn(serde_json::Value, ToolExecutionContext) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<ToolOutput, A2gSdkError>> + Send + 'static,
    {
        let schema = M::tool_schema();
        let tool = FnTool::new(schema, func);
        self.register_tool(tool).await;
    }

    pub async fn register_state<
        T: serde::Serialize + serde::de::DeserializeOwned + Clone + Send + Sync + 'static,
    >(
        &self,
        name: impl Into<String>,
        initial_value: T,
        description: Option<String>,
        schema: Option<serde_json::Value>,
    ) -> Result<A2gState<T>, A2gSdkError> {
        let name_str = name.into();
        let uri = format!("{}/states/{}", self.canonical_instance_uri(), name_str);
        let initial_json = serde_json::to_value(&initial_value)?;

        let mount = self
            .state_sync
            .register_state(&uri, &name_str, initial_json, description, schema)
            .await?;

        let (tx, mut rx) = mpsc::unbounded_channel::<StateDeltaParams>();
        let client_clone = self.clone();
        tokio::spawn(async move {
            while let Some(delta) = rx.recv().await {
                let _ = client_clone
                    .notify(
                        "a2g.state.delta",
                        serde_json::to_value(&delta).unwrap_or_default(),
                    )
                    .await;
            }
        });

        if self.has_registered.load(Ordering::SeqCst) {
            let _ = self.publish_state_added(mount).await;
        }

        Ok(A2gState::new(
            uri,
            self.state_sync.clone(),
            initial_value,
            Some(tx),
        ))
    }

    pub async fn register_event<T: serde::Serialize + Send + 'static>(
        &self,
        topic_suffix: impl Into<String>,
        description: Option<String>,
        payload_schema: Option<serde_json::Value>,
    ) -> EventEmitter<T> {
        let topic = format!(
            "{}/events/{}",
            self.canonical_instance_uri(),
            topic_suffix.into()
        );
        let (tx, mut rx) = mpsc::unbounded_channel::<EventsEmitParams>();

        let emitter = EventEmitter::new(topic.clone(), description, payload_schema, tx);
        {
            let mut events = self.events.write().await;
            events.insert(topic, emitter.schema());
        }

        let client_clone = self.clone();
        tokio::spawn(async move {
            while let Some(params) = rx.recv().await {
                let _ = client_clone
                    .notify(
                        "a2g.events.emit",
                        serde_json::to_value(&params).unwrap_or_default(),
                    )
                    .await;
            }
        });

        if self.has_registered.load(Ordering::SeqCst) {
            let _ = self.publish_event_added(emitter.schema()).await;
        }

        emitter
    }

    // ---------- Lifecycle & Connection ----------

    /// Connects to the local broker IPC and initiates registration.
    pub async fn connect(&self) -> Result<(), A2gSdkError> {
        self.running.store(true, Ordering::SeqCst);
        let stream = connect_ipc(&self.endpoint).await?;
        self.run_session(stream).await
    }

    /// Internal session runner managing frame multiplexing and dispatch.
    async fn run_session(
        &self,
        stream: FramedStream<Box<dyn TokioStreamTrait>>,
    ) -> Result<(), A2gSdkError> {
        let (mut sink, mut reader) = stream.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();

        {
            let mut outbound = self.outbound_tx.write().await;
            *outbound = Some(tx.clone());
        }

        // Outbound send task
        let send_task = tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                if let Err(e) = sink.send(line).await {
                    tracing::warn!("Failed sending frame over IPC: {e}");
                    break;
                }
            }
        });

        // Register application session
        self.register_session().await?;
        self.has_registered.store(true, Ordering::SeqCst);
        self.publish_snapshot().await?;

        // Inbound message loop
        let client_clone = self.clone();
        let recv_task = tokio::spawn(async move {
            while let Some(msg_result) = reader.next().await {
                match msg_result {
                    Ok(line) => {
                        let c = client_clone.clone();
                        tokio::spawn(async move {
                            c.handle_inbound_line(&line).await;
                        });
                    }
                    Err(e) => {
                        tracing::warn!("Inbound IPC stream error: {e}");
                        break;
                    }
                }
            }
            client_clone.running.store(false, Ordering::SeqCst);
        });

        tokio::select! {
            _ = send_task => {},
            _ = recv_task => {},
        }

        Ok(())
    }

    async fn register_session(&self) -> Result<(), A2gSdkError> {
        let tools = self.collect_tool_schemas().await;
        let states = self.state_sync.list_states().await;
        let events = self.collect_event_schemas().await;

        let manifest = AppInstanceManifest {
            protocol_version: PROTOCOL_VERSION.to_string(),
            app_id: self.app_id.clone(),
            app_name: self.app_name.clone(),
            app_version: self.app_version.clone(),
            instance_id: self.instance_id.clone(),
            pid: self.pid,
            window_title: self.window_title.clone(),
            focused: self.focused,
            window_geometry: None,
            capabilities: Capabilities {
                tools,
                states,
                events,
            },
        };

        let params = SessionRegisterParams { manifest };
        let _ = self
            .call("a2g.session.register", serde_json::to_value(&params)?)
            .await?;
        Ok(())
    }

    pub async fn publish_snapshot(&self) -> Result<(), A2gSdkError> {
        let tools_added = self.collect_tool_schemas().await;
        let states_added = self.state_sync.list_states().await;
        let events_added = self.collect_event_schemas().await;

        if tools_added.is_empty() && states_added.is_empty() && events_added.is_empty() {
            return Ok(());
        }

        let patch = CapabilitiesPatchParams {
            instance_uri: self.canonical_instance_uri(),
            tools_added,
            tools_removed: vec![],
            states_added,
            states_removed: vec![],
            events_added,
            events_removed: vec![],
        };

        self.notify("a2g.capabilities.patch", serde_json::to_value(&patch)?)
            .await
    }

    async fn publish_tool_added(&self, schema: GuiToolSchema) -> Result<(), A2gSdkError> {
        let patch = CapabilitiesPatchParams {
            instance_uri: self.canonical_instance_uri(),
            tools_added: vec![schema],
            tools_removed: vec![],
            states_added: vec![],
            states_removed: vec![],
            events_added: vec![],
            events_removed: vec![],
        };
        self.notify("a2g.capabilities.patch", serde_json::to_value(&patch)?)
            .await
    }

    async fn publish_state_added(&self, state: StateMountSchema) -> Result<(), A2gSdkError> {
        let patch = CapabilitiesPatchParams {
            instance_uri: self.canonical_instance_uri(),
            tools_added: vec![],
            tools_removed: vec![],
            states_added: vec![state],
            states_removed: vec![],
            events_added: vec![],
            events_removed: vec![],
        };
        self.notify("a2g.capabilities.patch", serde_json::to_value(&patch)?)
            .await
    }

    async fn publish_event_added(&self, event: EventTopicSchema) -> Result<(), A2gSdkError> {
        let patch = CapabilitiesPatchParams {
            instance_uri: self.canonical_instance_uri(),
            tools_added: vec![],
            tools_removed: vec![],
            states_added: vec![],
            states_removed: vec![],
            events_added: vec![event],
            events_removed: vec![],
        };
        self.notify("a2g.capabilities.patch", serde_json::to_value(&patch)?)
            .await
    }

    async fn collect_tool_schemas(&self) -> Vec<GuiToolSchema> {
        let tools = self.tools.read().await;
        tools.values().map(|t| t.schema()).collect()
    }

    async fn collect_event_schemas(&self) -> Vec<EventTopicSchema> {
        let events = self.events.read().await;
        events.values().cloned().collect()
    }

    // ---------- Request / Notification Dispatch ----------

    pub async fn handle_inbound_line(&self, line: &str) {
        let msg: RpcMessage = match serde_json::from_str(line) {
            Ok(m) => m,
            Err(_) => {
                let err_resp =
                    RpcResponse::err(RpcId::Number(0), RpcError::new(-32700, "Malformed NDJSON"));
                self.send_raw(&err_resp).await;
                return;
            }
        };

        match msg {
            RpcMessage::Request(req) => self.handle_request(req).await,
            RpcMessage::Notification(notif) => self.handle_notification(notif).await,
            RpcMessage::Response(resp) => self.handle_response(resp).await,
        }
    }

    async fn handle_response(&self, resp: RpcResponse) {
        let mut pending = self.pending_requests.lock().await;
        if let Some(tx) = pending.remove(&resp.id) {
            let _ = tx.send(Ok(resp));
        }
    }

    async fn handle_notification(&self, notif: RpcNotification) {
        if notif.method == "a2g.tool.cancel" {
            if let Some(params_val) = notif.params {
                let params: Result<ToolCancelParams, _> = serde_json::from_value(params_val);
                if let Ok(p) = params {
                    let cancels = self.active_cancels.read().await;
                    if let Some(token) = cancels.get(&p.request_id) {
                        token.cancel();
                    }
                }
            }
        }
    }

    async fn handle_request(&self, req: RpcRequest) {
        let params_val = req.params.unwrap_or(serde_json::Value::Null);
        match req.method.as_str() {
            "a2g.session.ping" => {
                let resp = RpcResponse::ok(
                    req.id,
                    serde_json::to_value(SessionPingResult { ok: true }).unwrap_or_default(),
                );
                self.send_raw(&resp).await;
            }
            "a2g.tool.invoke" => self.handle_tool_invoke(req.id, params_val).await,
            "a2g.tool.undo" => self.handle_tool_undo(req.id, params_val).await,
            "a2g.state.snapshot" => self.handle_state_snapshot(req.id, params_val).await,
            "a2g.ui.locate" => self.handle_ui_locate(req.id, params_val).await,
            "a2g.window.snap" => {
                let delegate = self.window_delegate.read().await.clone();
                if let Some(del) = delegate {
                    match serde_json::from_value::<WindowSnapParams>(params_val) {
                        Ok(p) => match del.handle_window_snap(p).await {
                            Ok(val) => self.send_raw(&RpcResponse::ok(req.id, val)).await,
                            Err(e) => {
                                self.send_raw(&RpcResponse::err(req.id, e.to_rpc_error()))
                                    .await
                            }
                        },
                        Err(e) => {
                            self.send_raw(&RpcResponse::err(
                                req.id,
                                RpcError::new(-32602, e.to_string()),
                            ))
                            .await
                        }
                    }
                } else {
                    self.send_raw(&RpcResponse::err(
                        req.id,
                        RpcError::new(-32601, format!("MethodNotFound: {}", req.method)),
                    ))
                    .await;
                }
            }
            "a2g.window.configure" => {
                let delegate = self.window_delegate.read().await.clone();
                if let Some(del) = delegate {
                    match serde_json::from_value::<WindowConfigureParams>(params_val) {
                        Ok(p) => match del.handle_window_configure(p).await {
                            Ok(val) => self.send_raw(&RpcResponse::ok(req.id, val)).await,
                            Err(e) => {
                                self.send_raw(&RpcResponse::err(req.id, e.to_rpc_error()))
                                    .await
                            }
                        },
                        Err(e) => {
                            self.send_raw(&RpcResponse::err(
                                req.id,
                                RpcError::new(-32602, e.to_string()),
                            ))
                            .await
                        }
                    }
                } else {
                    self.send_raw(&RpcResponse::err(
                        req.id,
                        RpcError::new(-32601, format!("MethodNotFound: {}", req.method)),
                    ))
                    .await;
                }
            }
            other => {
                let resp = RpcResponse::err(
                    req.id,
                    RpcError::new(-32601, format!("MethodNotFound: {other}")),
                );
                self.send_raw(&resp).await;
            }
        }
    }

    async fn handle_tool_invoke(&self, id: RpcId, params_val: serde_json::Value) {
        let params: ToolInvokeParams = match serde_json::from_value(params_val) {
            Ok(p) => p,
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, RpcError::new(-32602, e.to_string())))
                    .await;
                return;
            }
        };

        let tool = {
            let map = self.tools.read().await;
            map.get(&params.target).cloned()
        };

        let tool = match tool {
            Some(t) => t,
            None => {
                self.send_raw(&RpcResponse::err(
                    id,
                    RpcError::element_not_mounted(&params.target),
                ))
                .await;
                return;
            }
        };

        let schema = tool.schema();
        let mut visual_mode = params
            .execution_context
            .as_ref()
            .and_then(|c| c.visual_mode)
            .unwrap_or(schema.default_visual_mode);

        let mut surface_policy = params
            .execution_context
            .as_ref()
            .and_then(|c| c.surface_policy);
        let reason = params
            .execution_context
            .as_ref()
            .and_then(|c| c.reason.clone());

        // Mandatory tier escalation (§11.2)
        if schema.tier == CapabilityTier::Destructive {
            visual_mode = VisualMode::Confirm;
            surface_policy = Some(SurfacePolicy::FocusAndRaise);
        }

        let request_id = match &id {
            RpcId::String(s) => s.clone(),
            RpcId::Number(n) => n.to_string(),
        };

        let cancel_token = CancellationToken::new();
        {
            let mut cancels = self.active_cancels.write().await;
            cancels.insert(request_id.clone(), cancel_token.clone());
        }

        let preemption_token = CancellationToken::new();

        let vctx = VisualContext {
            request_id: request_id.clone(),
            target_uri: params.target.clone(),
            tool_name: schema.name.clone(),
            reason: reason.clone(),
            visual_mode,
            tier: schema.tier,
            surface_policy,
            preemption_token: preemption_token.clone(),
        };

        // 1. Visual telegraphing / interactive prompt
        match visual_mode {
            VisualMode::Fast => {}
            VisualMode::Telegraph => {
                // Check preemption flag before telegraph
                if self.human_preemption_flag.swap(false, Ordering::SeqCst) {
                    self.send_raw(&RpcResponse::err(id, RpcError::human_preempted()))
                        .await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
                if let Err(e) = self.visual_renderer.telegraph(&vctx).await {
                    self.send_raw(&RpcResponse::err(id, e.to_rpc_error())).await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
                if self.human_preemption_flag.swap(false, Ordering::SeqCst) {
                    self.visual_renderer.cancel_visual(&request_id);
                    self.send_raw(&RpcResponse::err(id, RpcError::human_preempted()))
                        .await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
            }
            VisualMode::Confirm => match self.visual_renderer.confirm(&vctx).await {
                Ok(ConfirmDecision::Approved) => {}
                Ok(ConfirmDecision::Rejected) => {
                    self.send_raw(&RpcResponse::err(id, RpcError::user_rejected_action()))
                        .await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
                Err(e) => {
                    self.send_raw(&RpcResponse::err(id, e.to_rpc_error())).await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
            },
            VisualMode::StepByStep => match self.visual_renderer.step_by_step(&vctx).await {
                Ok(StepDecision::Next) => {}
                Ok(StepDecision::Cancelled) => {
                    self.send_raw(&RpcResponse::err(id, RpcError::user_rejected_action()))
                        .await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
                Err(e) => {
                    self.send_raw(&RpcResponse::err(id, e.to_rpc_error())).await;
                    self.active_cancels.write().await.remove(&request_id);
                    return;
                }
            },
        }

        // 2. Setup progress streaming channel
        let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<ToolProgressParams>();
        let client_prog = self.clone();
        tokio::spawn(async move {
            while let Some(prog) = prog_rx.recv().await {
                let _ = client_prog
                    .notify(
                        "a2g.tool.progress",
                        serde_json::to_value(&prog).unwrap_or_default(),
                    )
                    .await;
            }
        });

        let exec_ctx = ToolExecutionContext {
            request_id: request_id.clone(),
            cancellation_token: cancel_token,
            visual_mode,
            reason,
            progress_tx: Some(prog_tx),
        };

        // 3. Execute tool handler
        let start = Instant::now();
        let exec_result = tool.execute(params.arguments, exec_ctx).await;
        let duration_ms = start.elapsed().as_millis() as u64;

        self.active_cancels.write().await.remove(&request_id);

        match exec_result {
            Ok(output) => {
                let mut action_id = None;
                let mut undo_available = false;

                if let Some(undo_action) = output.undo {
                    let act_id = format!("act-{}", uuid::Uuid::new_v4());
                    self.undo.push(&act_id, undo_action).await;
                    if visual_mode == VisualMode::Telegraph || visual_mode == VisualMode::Confirm {
                        self.visual_renderer
                            .show_undo_toast(&act_id, &format!("Agent updated {}", schema.name));
                    }
                    action_id = Some(act_id);
                    undo_available = true;
                }

                if let Some(job_id) = output.job_id {
                    let res = ToolInvokeResult {
                        status: ToolInvokeStatus::Accepted,
                        resolved_instance: Some(self.canonical_instance_uri()),
                        action_id,
                        undo_available: Some(undo_available),
                        duration_ms: Some(duration_ms),
                        job_id: Some(job_id),
                        completion_topic: output.completion_topic,
                        data: None,
                        state_delta: None,
                    };
                    self.send_raw(&RpcResponse::ok(
                        id,
                        serde_json::to_value(res).unwrap_or_default(),
                    ))
                    .await;
                } else {
                    let res = ToolInvokeResult {
                        status: ToolInvokeStatus::Completed,
                        resolved_instance: Some(self.canonical_instance_uri()),
                        action_id,
                        undo_available: Some(undo_available),
                        duration_ms: Some(duration_ms),
                        job_id: None,
                        completion_topic: None,
                        data: Some(output.data),
                        state_delta: None,
                    };
                    self.send_raw(&RpcResponse::ok(
                        id,
                        serde_json::to_value(res).unwrap_or_default(),
                    ))
                    .await;
                }
            }
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, e.to_rpc_error())).await;
            }
        }
    }

    async fn handle_tool_undo(&self, id: RpcId, params_val: serde_json::Value) {
        let params: ToolUndoParams = match serde_json::from_value(params_val) {
            Ok(p) => p,
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, RpcError::new(-32602, e.to_string())))
                    .await;
                return;
            }
        };

        match self.undo.pop_and_undo(&params.action_id).await {
            Ok(_) => {
                let res = ToolUndoResult {
                    reverted: true,
                    action_id: params.action_id,
                    state_delta: None,
                };
                self.send_raw(&RpcResponse::ok(
                    id,
                    serde_json::to_value(res).unwrap_or_default(),
                ))
                .await;
            }
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, e.to_rpc_error())).await;
            }
        }
    }

    async fn handle_state_snapshot(&self, id: RpcId, params_val: serde_json::Value) {
        let params: StateSnapshotParams = match serde_json::from_value(params_val) {
            Ok(p) => p,
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, RpcError::new(-32602, e.to_string())))
                    .await;
                return;
            }
        };

        match self.state_sync.snapshot_of(&params.uri).await {
            Some(res) => {
                self.send_raw(&RpcResponse::ok(
                    id,
                    serde_json::to_value(res).unwrap_or_default(),
                ))
                .await;
            }
            None => {
                self.send_raw(&RpcResponse::err(
                    id,
                    RpcError::element_not_mounted(format!("State not mounted: {}", params.uri)),
                ))
                .await;
            }
        }
    }

    async fn handle_ui_locate(&self, id: RpcId, params_val: serde_json::Value) {
        let params: UiLocateParams = match serde_json::from_value(params_val) {
            Ok(p) => p,
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, RpcError::new(-32602, e.to_string())))
                    .await;
                return;
            }
        };

        let delegate = self.locate_delegate.read().await.clone();
        let res = if let Some(del) = delegate {
            del.locate_ui(params.clone()).await
        } else {
            self.visual_renderer
                .locate(
                    &params.target,
                    params.arguments.as_ref(),
                    params.scroll_into_view,
                )
                .await
        };

        match res {
            Ok(mut locate_res) => {
                if locate_res.target_rect.is_some() && locate_res.cursor_hint.is_none() {
                    let tools = self.tools.read().await;
                    if let Some(t) = tools.get(&params.target) {
                        locate_res.cursor_hint = t.schema().default_cursor_hint;
                    }
                }
                self.send_raw(&RpcResponse::ok(
                    id,
                    serde_json::to_value(locate_res).unwrap_or_default(),
                ))
                .await;
            }
            Err(e) => {
                self.send_raw(&RpcResponse::err(id, e.to_rpc_error())).await;
            }
        }
    }

    // ---------- Transport Primitives ----------

    pub async fn call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, A2gSdkError> {
        let id_val = self.seq.fetch_add(1, Ordering::SeqCst);
        let id = RpcId::Number(id_val as i64);

        let req = RpcRequest::new(id.clone(), method, params);

        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending_requests.lock().await;
            pending.insert(id.clone(), tx);
        }

        self.send_raw(&req).await;

        match tokio::time::timeout(Duration::from_secs(30), rx).await {
            Ok(Ok(Ok(resp))) => {
                if let Some(err) = resp.error {
                    Err(A2gSdkError::from_rpc_error(&err))
                } else {
                    Ok(resp.result.unwrap_or(serde_json::Value::Null))
                }
            }
            Ok(Ok(Err(rpc_err))) => Err(A2gSdkError::from_rpc_error(&rpc_err)),
            Ok(Err(_)) => Err(A2gSdkError::ConnectionClosed(
                "Pending channel dropped".to_string(),
            )),
            Err(_) => {
                self.pending_requests.lock().await.remove(&id);
                Err(A2gSdkError::Timeout)
            }
        }
    }

    pub async fn notify(&self, method: &str, params: serde_json::Value) -> Result<(), A2gSdkError> {
        let notif = RpcNotification::new(method, params);
        self.send_raw(&notif).await;
        Ok(())
    }

    async fn send_raw<T: serde::Serialize>(&self, val: &T) {
        let line = match serde_json::to_string(val) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("Failed serializing RPC frame: {e}");
                return;
            }
        };

        let outbound = self.outbound_tx.read().await;
        if let Some(ref tx) = *outbound {
            let _ = tx.send(line);
        }
    }

    pub async fn close(&self) {
        self.running.store(false, Ordering::SeqCst);
        let mut outbound = self.outbound_tx.write().await;
        *outbound = None;
    }
}
