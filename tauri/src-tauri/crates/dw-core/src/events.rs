//! Pushes from Rust to the interface. `emit("quotes", payload)` reaches every `on("quotes", cb)` in the interface
//! (the Tauri app forwards them as the window event `dw-event`, the dev bridge over server-sent events).
use serde::Serialize;
use serde_json::Value;
use std::sync::OnceLock;
use tokio::sync::broadcast;

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub topic: String,
    pub payload: Value,
}

fn bus() -> &'static broadcast::Sender<Event> {
    static B: OnceLock<broadcast::Sender<Event>> = OnceLock::new();
    B.get_or_init(|| broadcast::channel(4096).0)
}

/// Sends an event to the interface. Cheap when nobody listens.
pub fn emit(topic: &str, payload: impl Serialize) {
    let payload = serde_json::to_value(payload).unwrap_or(Value::Null);
    let _ = bus().send(Event { topic: topic.to_string(), payload });
}

/// For the transports (Tauri app, dev bridge): every event from now on.
pub fn subscribe() -> broadcast::Receiver<Event> {
    bus().subscribe()
}
