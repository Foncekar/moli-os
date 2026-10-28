//! The driver: keeps one WebSocket open to zwave-js-server and feeds what it
//! says to [`catalog`](crate::catalog). Read-only: no command is ever sent.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use moli_core::DeviceId;
use moli_net::ws::WebSocket;
use moli_runtime::{BoxFuture, CommandRequest, Driver, DriverCtx};
use serde::Deserialize;
use serde_json::json;

use crate::catalog::{
    WriteTarget, apply_event, availability_from_event, devices_from_state, enable_writes,
    set_value_command, values_from_state, write_targets,
};
use crate::protocol::{Message, State};

/// The schema this crate's model was written against (zwave-js-server 3.11).
const SCHEMA: u32 = 51;
/// How often the loop looks at pings and at commands the server left unanswered.
const TICK: Duration = Duration::from_secs(5);
/// A quiet network says nothing for a long time: ping to keep the link up.
const KEEPALIVE: Duration = Duration::from_secs(25);
/// A command the server has not answered by then is reported as failed.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// The server answers the two requests right away.
const ANSWER: Duration = Duration::from_secs(20);
/// Answer to a command: this version only reads.
const READ_ONLY: &str = "Z-Wave en lecture seule";

/// Driver configuration (`[driver.options]` in `moli.toml`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Lets Moli switch and dim. Off by default: another system may be the
    /// one in charge of the Z-Wave network.
    #[serde(default)]
    pub write: bool,
}

fn default_host() -> String {
    "127.0.0.1".into()
}
fn default_port() -> u16 {
    3000
}

#[derive(Debug)]
pub struct Zwave {
    config: Config,
}

impl Zwave {
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self { config }
    }
}

impl Driver for Zwave {
    fn kind(&self) -> &'static str {
        "zwave"
    }

    fn run<'a>(&'a self, ctx: &'a mut DriverCtx) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(run(&self.config, ctx))
    }
}

async fn run(config: &Config, ctx: &mut DriverCtx) -> anyhow::Result<()> {
    // The server is on the local network, without a certificate.
    let mut ws = WebSocket::connect_plain(&config.host, config.port, "/", &[]).await?;

    let Message::Version(version) = next_message(&mut ws).await? else {
        bail!("zwave-js-server did not start with its version");
    };
    let schema = version
        .max_schema_version
        .map_or(SCHEMA, |max| max.min(SCHEMA));
    ws.send_text(
        &json!({"messageId": "1", "command": "set_api_schema", "schemaVersion": schema})
            .to_string(),
    )
    .await?;
    ws.send_text(&json!({"messageId": "2", "command": "start_listening"}).to_string())
        .await?;

    let state = loop {
        if let Message::Result(result) = next_message(&mut ws).await?
            && result.message_id.as_deref() == Some("2")
        {
            break result.state().context("start_listening gave no state")?;
        }
    };
    let targets = publish(ctx, &state, config.write);
    tracing::info!(instance = %ctx.instance(), "connected to zwave-js-server");
    ctx.ready();

    // Commands sent and not yet answered, by message id.
    let mut pending: HashMap<String, (CommandRequest, Instant)> = HashMap::new();
    let mut next_id: u64 = 100;
    let mut last_sent = Instant::now();
    loop {
        tokio::select! {
            command = ctx.next_command() => match command {
                Some(command) => {
                    next_id += 1;
                    let id = next_id.to_string();
                    match request(&targets, &id, &command) {
                        Ok(text) => {
                            ws.send_text(&text).await?;
                            last_sent = Instant::now();
                            pending.insert(id, (command, Instant::now()));
                        }
                        Err(why) => command.reply(Err(why.into())),
                    }
                }
                None => return Ok(()),
            },
            received = tokio::time::timeout(TICK, ws.recv_text(Duration::from_secs(3600))) => {
                match received {
                    Err(_) => {
                        if last_sent.elapsed() >= KEEPALIVE {
                            ws.ping().await?;
                            last_sent = Instant::now();
                        }
                    }
                    Ok(text) => on_message(ctx, &mut pending, &text?),
                }
            }
        }
        let now = Instant::now();
        let late: Vec<String> = pending
            .iter()
            .filter(|(_, (_, sent))| now.duration_since(*sent) >= COMMAND_TIMEOUT)
            .map(|(id, _)| id.clone())
            .collect();
        for id in late {
            if let Some((command, _)) = pending.remove(&id) {
                command.reply(Err("zwave-js-server n'a pas répondu".into()));
            }
        }
    }
}

type Targets = HashMap<(DeviceId, String), WriteTarget>;

/// The `node.set_value` text for a command, or why it cannot be sent.
fn request(targets: &Targets, id: &str, command: &CommandRequest) -> Result<String, &'static str> {
    if targets.is_empty() {
        return Err(READ_ONLY);
    }
    let target = targets
        .get(&(command.device.id.clone(), command.key.to_string()))
        .ok_or("ce point n'est pas commandable")?;
    set_value_command(id, target, &command.value)
        .map(|json| json.to_string())
        .ok_or("valeur non acceptée")
}

async fn next_message(ws: &mut WebSocket) -> anyhow::Result<Message> {
    let text = ws.recv_text(ANSWER).await?;
    serde_json::from_str(&text).context("unreadable message from zwave-js-server")
}

/// The devices of the state, their values, and the devices that went away.
/// Returns what can be commanded: nothing unless `write` is on.
fn publish(ctx: &DriverCtx, state: &State, write: bool) -> Targets {
    let mut specs = devices_from_state(state);
    let found = if write {
        write_targets(state)
    } else {
        Vec::new()
    };
    enable_writes(&mut specs, &found);
    for id in ctx.devices() {
        if !specs.iter().any(|s| ctx.device_id(&s.id) == id) {
            ctx.remove_device(&id);
        }
    }
    for spec in &specs {
        ctx.upsert_device(spec.to_device(ctx.instance()));
        ctx.set_availability(&ctx.device_id(&spec.id), spec.online);
    }
    for (device, point, value) in values_from_state(state) {
        ctx.set_state(&ctx.device_id(&device), &point, value);
    }
    tracing::info!(
        devices = specs.len(),
        writable = found.len(),
        "zwave catalog loaded"
    );
    found
        .into_iter()
        .map(|(device, point, target)| ((ctx.device_id(&device), point), target))
        .collect()
}

fn on_message(
    ctx: &DriverCtx,
    pending: &mut HashMap<String, (CommandRequest, Instant)>,
    text: &str,
) {
    let envelope = match serde_json::from_str(text) {
        Ok(Message::Event(envelope)) => envelope,
        Ok(Message::Result(result)) => {
            if let Some((command, _)) = result.message_id.and_then(|id| pending.remove(&id)) {
                command.reply(if result.success {
                    Ok(())
                } else {
                    Err("zwave-js-server a refusé la commande".into())
                });
            }
            return;
        }
        _ => return,
    };
    let event = &envelope.event;
    if let Some((device, point, value)) = apply_event(event) {
        ctx.set_state(&ctx.device_id(&device), &point, value);
    } else if let Some((device, online)) = availability_from_event(event) {
        ctx.set_availability(&ctx.device_id(&device), online);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 3000);
        assert!(!config.write, "writing is opt-in");
    }

    #[test]
    fn unknown_options_are_refused() {
        assert!(serde_json::from_str::<Config>(r#"{"hots":"x"}"#).is_err());
    }
}
