//! Wire types of zwave-js-server. No IO: only the shapes.
//!
//! A driver reads three kinds of message from the server: one `version` right
//! after the connection opens, `result` answers to its requests (only
//! `start_listening` carries the network state) and `event` messages. The
//! shapes here are deliberately tolerant: unknown fields are ignored, a field
//! the server may not send is an `Option`, and an unknown `type` is
//! [`Message::Other`] rather than a parse error — a server that adds a message
//! kind must not break an existing driver.

use serde::Deserialize;
use serde_json::Value as Json;

/// One message from the server, tagged by its `type`.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    /// Sent once, right after the connection opens.
    Version(VersionInfo),
    /// An answer to a request.
    Result(ResultMessage),
    /// Something happened on the network.
    Event(EventEnvelope),
    /// A message kind this version does not model yet.
    #[serde(other)]
    Other,
}

/// The `version` message: what the server is.
///
/// `homeId` is deliberately not modelled: it identifies one Z-Wave network
/// (a house) and is never needed to translate a device.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    #[serde(default)]
    pub driver_version: Option<String>,
    #[serde(default)]
    pub server_version: Option<String>,
    #[serde(default)]
    pub min_schema_version: Option<u32>,
    #[serde(default)]
    pub max_schema_version: Option<u32>,
}

/// A `result` answer. Most answer a write (`set_api_schema`) and carry nothing;
/// only `start_listening` carries the state.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultMessage {
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub message_id: Option<String>,
    /// The payload, kept as JSON: its shape depends on the request.
    #[serde(default)]
    pub result: Option<Json>,
}

impl ResultMessage {
    /// The network state of a `start_listening` answer, if this is one.
    #[must_use]
    pub fn state(&self) -> Option<State> {
        let result = self.result.as_ref()?.as_object()?;
        serde_json::from_value(result.get("state")?.clone()).ok()
    }
}

/// The `{ driver, controller, nodes }` object of `start_listening`.
///
/// Only the nodes matter here; `driver` and `controller` are ignored.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct State {
    #[serde(default)]
    pub nodes: Vec<Node>,
}

/// One Z-Wave node.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    #[serde(default)]
    pub node_id: u16,
    /// The node finished its interview: its values can be read.
    #[serde(default)]
    pub ready: bool,
    /// 0 unknown, 1 asleep, 2 awake, 3 dead, 4 alive.
    #[serde(default)]
    pub status: Option<u8>,
    /// The controller itself, never a device of the house.
    #[serde(default)]
    pub is_controller_node: bool,
    /// The node's name in the network (may be absent).
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub manufacturer: Option<String>,
    #[serde(default)]
    pub device_config: Option<DeviceConfig>,
    #[serde(default)]
    pub values: Vec<ValueEntry>,
}

/// What the device database knows about the product behind a node.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct DeviceConfig {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub manufacturer: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// One entry of a node's `values`: a value id, its metadata and its value.
///
/// A value id is `(commandClass, endpoint, property, propertyKey?)`; the
/// server also gives the command class and the property key a readable name.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueEntry {
    /// The command class number (37 Binary Switch, 38 Multilevel Switch…).
    #[serde(default)]
    pub command_class: Option<u16>,
    #[serde(default)]
    pub endpoint: u32,
    #[serde(default)]
    pub command_class_name: Option<String>,
    /// A name (`currentValue`) or a number (`1`, Configuration parameters).
    #[serde(default)]
    pub property: Option<Json>,
    /// Present when a command class exposes several values under one property
    /// (Meter: kWh and W share `value`).
    #[serde(default)]
    pub property_key: Option<Json>,
    #[serde(default)]
    pub property_key_name: Option<String>,
    #[serde(default)]
    pub metadata: Option<Metadata>,
    /// The value, absent until the server has read it.
    #[serde(default)]
    pub value: Option<Json>,
}

/// What a value is: its type, its access, its unit and its bounds.
///
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    /// `boolean`, `number`, `string`, `duration`, `string[]`, `any`…
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub readable: bool,
    /// The server accepts a new value for it.
    #[serde(default)]
    pub writeable: bool,
    /// The label the server gives the value, in English.
    #[serde(default)]
    pub label: Option<String>,
    /// The unit symbol (`W`, `kWh`, `°C`, `Lux`, `%`…).
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
}

/// The `event` message: a thin wrapper around the event itself.
#[derive(Clone, Debug, Deserialize)]
pub struct EventEnvelope {
    pub event: Event,
}

/// One event.
///
/// `source` says who produced it (`node`, `controller`, `driver`), `event`
/// what happened (`value updated`, `value added`, `status changed`…). `args`
/// is kept as JSON: its shape depends on `event`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub node_id: Option<u16>,
    #[serde(default)]
    pub args: Option<Json>,
}

impl Event {
    /// The payload of a `value updated` event, if this event is one.
    #[must_use]
    pub fn value_update(&self) -> Option<ValueUpdate> {
        if self.source != "node" || self.event != "value updated" {
            return None;
        }
        serde_json::from_value(self.args.clone()?).ok()
    }
}

/// The `args` of a `value updated` event: the value id of what changed and its
/// new value. `value added` carries the same shape.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueUpdate {
    #[serde(default)]
    pub endpoint: u32,
    #[serde(default)]
    pub command_class_name: Option<String>,
    #[serde(default)]
    pub property: Option<Json>,
    #[serde(default)]
    pub property_key: Option<Json>,
    #[serde(default)]
    pub property_key_name: Option<String>,
    #[serde(default)]
    pub new_value: Option<Json>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIXTURE: &[u8] = include_bytes!("../../../integrations/zwave/fixtures/server-state.json");

    fn messages() -> Vec<Message> {
        // The fixture is the three messages of one real session, kept as they
        // arrived: version, set_api_schema, start_listening.
        serde_json::from_slice(FIXTURE).unwrap()
    }

    #[test]
    fn the_fixture_parses_into_three_messages() {
        let messages = messages();
        assert_eq!(messages.len(), 3);

        let Message::Version(version) = &messages[0] else {
            panic!("the first message is a version");
        };
        assert_eq!(version.driver_version.as_deref(), Some("15.31.1"));
        assert_eq!(version.server_version.as_deref(), Some("3.11.0"));
        assert_eq!(version.max_schema_version, Some(51));

        let Message::Result(schema) = &messages[1] else {
            panic!("the second message is a result");
        };
        assert!(schema.success);
        assert_eq!(schema.message_id.as_deref(), Some("1"));
        assert!(schema.state().is_none(), "set_api_schema carries no state");
    }

    #[test]
    fn the_start_listening_state_lists_five_nodes() {
        let messages = messages();
        let state = messages
            .iter()
            .find_map(|message| match message {
                Message::Result(result) => result.state(),
                _ => None,
            })
            .expect("one result carries the state");
        let ids: Vec<u16> = state.nodes.iter().map(|node| node.node_id).collect();
        assert_eq!(ids, [1, 10, 15, 16, 21]);
        assert!(state.nodes[0].is_controller_node);
        assert!(!state.nodes[3].ready, "node 16 is not ready");
        assert_eq!(state.nodes[4].status, Some(1), "node 21 is asleep");

        let config = state.nodes[1].device_config.as_ref().unwrap();
        assert_eq!(config.label.as_deref(), Some("ZMNHSD"));
        assert_eq!(config.manufacturer.as_deref(), Some("Qubino"));
        assert_eq!(config.description.as_deref(), Some("DIN Rail Dimmer"));
    }

    #[test]
    fn an_unknown_message_kind_is_not_an_error() {
        let message: Message = serde_json::from_value(json!({
            "type": "something-new",
            "whatever": [1, 2, 3],
        }))
        .unwrap();
        assert!(matches!(message, Message::Other));
    }

    #[test]
    fn a_value_updated_event_parses() {
        let message: Message = serde_json::from_value(json!({
            "type": "event",
            "event": {
                "source": "node",
                "event": "value updated",
                "nodeId": 10,
                "args": {
                    "commandClassName": "Meter",
                    "commandClass": 50,
                    "endpoint": 0,
                    "property": "value",
                    "propertyKey": 65537,
                    "propertyKeyName": "Electric_kWh_Consumed",
                    "newValue": 12.5,
                    "prevValue": 12.4,
                },
            },
        }))
        .unwrap();
        let Message::Event(envelope) = message else {
            panic!("the message is an event");
        };
        assert_eq!(envelope.event.source, "node");
        assert_eq!(envelope.event.event, "value updated");
        assert_eq!(envelope.event.node_id, Some(10));

        let update = envelope.event.value_update().unwrap();
        assert_eq!(update.property, Some(json!("value")));
        assert_eq!(update.property_key, Some(json!(65537)));
        assert_eq!(
            update.property_key_name.as_deref(),
            Some("Electric_kWh_Consumed")
        );
        assert_eq!(update.new_value, Some(json!(12.5)));
    }

    #[test]
    fn other_events_carry_no_value_update() {
        let message: Message = serde_json::from_value(json!({
            "type": "event",
            "event": {"source": "node", "event": "status changed", "nodeId": 10,
                      "args": {"status": 4}},
        }))
        .unwrap();
        let Message::Event(envelope) = message else {
            panic!("the message is an event");
        };
        assert!(envelope.event.value_update().is_none());
    }
}
