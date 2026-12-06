//! Mirrors a running Gabbie onto the swarm by following its JSON-lines event
//! bus (gabbie/eventbus.py). Gabbie keeps the mic, speaker and conversation;
//! nothing on Gabbie's side needs to change.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;

use crate::hub::Hub;

pub async fn run(addr: String, hub: Hub) {
    let mut warned = false;
    loop {
        match TcpStream::connect(&addr).await {
            Ok(sock) => {
                tracing::info!("following gabbie at {addr}");
                warned = false;
                let mut lines = BufReader::new(sock).lines();
                let mut awake = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(ev) = serde_json::from_str::<Value>(&line) {
                        translate(&ev, &mut awake, &hub);
                    }
                }
                tracing::info!("gabbie disconnected");
                hub.state("ambient");
            }
            Err(e) if !warned => {
                tracing::info!("gabbie not reachable at {addr} ({e}); retrying");
                warned = true;
            }
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn translate(ev: &Value, awake: &mut bool, hub: &Hub) {
    let rest = if *awake { "listen" } else { "ambient" };
    match ev["event"].as_str().unwrap_or_default() {
        "awake" => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            *awake = ev["until"].as_f64().is_some_and(|until| until > now);
            hub.state(if *awake { "listen" } else { "ambient" });
        }
        "transcribing" if *awake => hub.state("think"),
        "heard" => {
            *awake = true;
            hub.send(json!({"t": "heard", "text": ev["text"]}));
            hub.state("think");
        }
        "thinking" | "confirming" => hub.state("think"),
        "speaking" | "first_audio" => {
            hub.state("speak");
            if let Some(text) = ev["text"].as_str() {
                hub.send(json!({"t": "say", "text": text}));
            }
        }
        "done_speaking" | "listening" => hub.state(rest),
        "sleeping" | "bye" | "new_conversation" => {
            *awake = false;
            hub.state("ambient");
        }
        "mood" => hub.send(json!({"t": "mood", "value": ev["value"]})),
        "tool_call" => hub.send(json!({"t": "tool", "name": ev["name"]})),
        _ => {}
    }
}
