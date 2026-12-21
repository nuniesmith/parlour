//! The MCP conversation (JSON-RPC 2.0 over newline-delimited messages).
//!
//! Reads answer at once. A write first asks the person, through the
//! client's elicitation support, with a message that names the server,
//! the profile or library, how long it runs and what it changes. Only an
//! accepted answer with `confirm: true` lets the write send its first
//! request. A decline, a cancel, no answer within the time limit, or a
//! client that cannot ask the person means no request at all.
//!
//! `notifications/cancelled` stops a running write cooperatively, so a
//! playback trial still reports `stopped`. When the input ends, every
//! running call is cancelled the same way and [`Session::run`] returns
//! only after each has finished.

use crate::{result, Server, PROTOCOL_VERSIONS};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;

/// How long a confirmation waits for the person by default.
const CONFIRM_WITHIN: Duration = Duration::from_secs(120);

/// Our requests to the client still waiting for an answer, by ID.
type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Value>>>>;

pub struct Session {
    server: Arc<Server>,
    out: mpsc::UnboundedSender<Value>,
    pending: Pending,
    next: Arc<AtomicU64>,
    can_ask: bool,
    confirm_within: Duration,
    /// Running tool calls, by request ID, each with its cancel switch.
    calls: HashMap<String, watch::Sender<bool>>,
    tasks: JoinSet<String>,
}

impl Session {
    /// `out` receives every message for the client: replies and our own
    /// confirmation requests.
    pub fn new(server: Server, out: mpsc::UnboundedSender<Value>) -> Self {
        Self {
            server: Arc::new(server),
            out,
            pending: Pending::default(),
            next: Arc::new(AtomicU64::new(1)),
            can_ask: false,
            confirm_within: CONFIRM_WITHIN,
            calls: HashMap::new(),
            tasks: JoinSet::new(),
        }
    }

    /// Change how long a confirmation waits for the person.
    pub fn confirm_within(mut self, limit: Duration) -> Self {
        self.confirm_within = limit;
        self
    }

    /// Serve until `incoming` closes, then cancel what still runs and
    /// wait for it to finish.
    pub async fn run(mut self, mut incoming: mpsc::UnboundedReceiver<Value>) {
        loop {
            tokio::select! {
                msg = incoming.recv() => match msg {
                    Some(msg) => self.receive(msg),
                    None => break,
                },
                Some(done) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    if let Ok(key) = done {
                        self.calls.remove(&key);
                    }
                }
            }
        }
        // No client is left to answer, so unanswered confirmations refuse.
        self.pending.lock().unwrap().clear();
        for cancel in self.calls.values() {
            let _ = cancel.send(true);
        }
        while self.tasks.join_next().await.is_some() {}
    }

    fn receive(&mut self, msg: Value) {
        let Some(method) = msg["method"].as_str() else {
            // An answer to one of our requests.
            if let Some(waiting) = self.pending.lock().unwrap().remove(&msg["id"].to_string()) {
                let _ = waiting.send(msg);
            }
            return;
        };
        let params = &msg["params"];
        let Some(id) = msg.get("id").cloned() else {
            if method == "notifications/cancelled" {
                if let Some(cancel) = self.calls.get(&params["requestId"].to_string()) {
                    let _ = cancel.send(true);
                }
            }
            return;
        };
        let reply = match method {
            "initialize" => {
                self.can_ask = params["capabilities"]["elicitation"].is_object();
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = PROTOCOL_VERSIONS
                    .iter()
                    .find(|v| **v == asked)
                    .unwrap_or(&PROTOCOL_VERSIONS[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "parlour-mcp", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": self.server.instructions(),
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(self.server.tools()),
            "tools/call" => {
                self.start_call(id, params);
                return;
            }
            _ => Err(json!({"code": -32601, "message": "Method not found"})),
        };
        let _ = self.out.send(match reply {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
        });
    }

    fn start_call(&mut self, id: Value, params: &Value) {
        let key = id.to_string();
        let (switch, mut cancel) = watch::channel(false);
        self.calls.insert(key.clone(), switch);
        let server = self.server.clone();
        let out = self.out.clone();
        let ask = Ask {
            out: out.clone(),
            pending: self.pending.clone(),
            next: self.next.clone(),
            enabled: self.can_ask,
            within: self.confirm_within,
        };
        let name = params["name"].as_str().unwrap_or("").to_owned();
        let args = params["arguments"].clone();
        self.tasks.spawn(async move {
            let outcome = match server.plan(&name, &args) {
                None => server.call(&name, &args).await,
                Some(Err(e)) => result(Err(e)),
                Some(Ok(plan)) => {
                    match ask.confirm(server.confirmation(&plan), &mut cancel).await {
                        Ok(()) => result(server.execute(plan, &mut cancel).await),
                        Err(e) => result(Err(e)),
                    }
                }
            };
            // A cancelled request gets no reply (MCP cancellation).
            if !*cancel.borrow() {
                let _ = out.send(json!({"jsonrpc": "2.0", "id": id, "result": outcome}));
            }
            key
        });
    }
}

/// Resolves once the call is cancelled.
pub(crate) async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|c| *c).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Asks the person through the client.
struct Ask {
    out: mpsc::UnboundedSender<Value>,
    pending: Pending,
    next: Arc<AtomicU64>,
    enabled: bool,
    within: Duration,
}

impl Ask {
    async fn confirm(
        &self,
        message: String,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<(), String> {
        const NOTHING: &str = "Nothing was sent to the server.";
        if !self.enabled {
            return Err(format!(
                "This client cannot ask the person to confirm a write. {NOTHING}"
            ));
        }
        let id = format!("parlour-mcp-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let key = Value::from(id.as_str()).to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(key.clone(), tx);
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create",
            "params": {"mode": "form", "message": message, "requestedSchema": {
                "type": "object", "required": ["confirm"],
                "properties": {"confirm": {"type": "boolean", "title": "Run it", "default": false}}}}}));
        let answer = tokio::select! {
            answer = rx => answer.ok(),
            _ = tokio::time::sleep(self.within) => None,
            _ = cancelled(cancel) => None,
        };
        self.pending.lock().unwrap().remove(&key);
        let Some(answer) = answer else {
            return Err(format!("No confirmation arrived. {NOTHING}"));
        };
        let answer = &answer["result"];
        if answer["action"] == "accept" && answer["content"]["confirm"] == true {
            Ok(())
        } else {
            Err(format!("The person did not confirm. {NOTHING}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, Trials};
    use uuid::Uuid;

    /// A session whose server has no listener: any request it sent would
    /// read "Could not reach the server".
    struct Client {
        to: mpsc::UnboundedSender<Value>,
        from: mpsc::UnboundedReceiver<Value>,
        done: tokio::task::JoinHandle<()>,
        item: Uuid,
    }

    fn start(elicitation: bool) -> Client {
        let item = Uuid::new_v4();
        let server = Server::new(Context::Profile, "http://127.0.0.1:9", "t")
            .unwrap()
            .with_trials(Trials {
                profile: Some("MCP tester".into()),
                items: vec![(item, "Harbour".into())],
                libraries: vec![],
            });
        let (out, from) = mpsc::unbounded_channel();
        let (to, incoming) = mpsc::unbounded_channel();
        let session = Session::new(server, out).confirm_within(Duration::from_millis(200));
        let done = tokio::spawn(session.run(incoming));
        let caps = if elicitation {
            json!({"elicitation": {}})
        } else {
            json!({})
        };
        to.send(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": caps}}))
            .unwrap();
        Client {
            to,
            from,
            done,
            item,
        }
    }

    impl Client {
        async fn next(&mut self) -> Value {
            self.from.recv().await.unwrap()
        }

        async fn trial(&mut self) -> Value {
            assert_eq!(self.next().await["id"], 0);
            self.to
                .send(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name": "playback_trial", "arguments": {"id": self.item, "seconds": 5}}}))
                .unwrap();
            self.next().await
        }
    }

    fn refused(reply: &Value) -> String {
        assert_eq!(reply["id"], 7, "{reply}");
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        let text = reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(text.ends_with("Nothing was sent to the server."), "{text}");
        text
    }

    #[tokio::test]
    async fn the_confirmation_names_the_write_before_any_request() {
        let mut c = start(true);
        let ask = c.trial().await;
        assert_eq!(ask["method"], "elicitation/create");
        let message = ask["params"]["message"].as_str().unwrap();
        for part in [
            "http://127.0.0.1:9",
            "MCP tester",
            "Harbour",
            "5 seconds",
            "watch history",
        ] {
            assert!(message.contains(part), "{part:?} missing from {message:?}");
        }
        c.to.send(json!({"jsonrpc": "2.0", "id": ask["id"], "result": {"action": "decline"}}))
            .unwrap();
        refused(&c.next().await);
    }

    #[tokio::test]
    async fn only_an_accepted_true_confirmation_proceeds() {
        for answer in [
            json!({"action": "cancel"}),
            json!({"action": "accept", "content": {"confirm": false}}),
            json!({"action": "accept", "content": {}}),
        ] {
            let mut c = start(true);
            let ask = c.trial().await;
            c.to.send(json!({"jsonrpc": "2.0", "id": ask["id"], "result": answer}))
                .unwrap();
            refused(&c.next().await);
        }
        // Accepted, it reaches for the server: the listener-less port says so.
        let mut c = start(true);
        let ask = c.trial().await;
        c.to.send(json!({"jsonrpc": "2.0", "id": ask["id"],
            "result": {"action": "accept", "content": {"confirm": true}}}))
            .unwrap();
        let reply = c.next().await;
        assert_eq!(
            reply["result"]["content"][0]["text"],
            "Could not reach the server."
        );
    }

    #[tokio::test]
    async fn no_answer_no_ability_or_cancellation_sends_nothing() {
        let mut c = start(true);
        c.trial().await;
        assert!(refused(&c.next().await).starts_with("No confirmation arrived"));

        let mut c = start(false);
        assert!(refused(&c.trial().await).starts_with("This client cannot ask"));

        // Cancelled while asking: no reply at all, and the run ends cleanly.
        let mut c = start(true);
        c.trial().await;
        c.to.send(
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": 7}}),
        )
        .unwrap();
        drop(c.to);
        c.done.await.unwrap();
        assert!(c.from.recv().await.is_none());
    }
}
