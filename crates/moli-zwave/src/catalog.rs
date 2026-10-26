//! Pure translation between zwave-js-server's model and Moli's. No IO.
//!
//! One Z-Wave node becomes one Moli device (unless it is the controller or has
//! not finished its interview), and each of its readable, recognized values
//! becomes a read-only point. Nothing here talks to the network: a driver feeds
//! the `start_listening` state to [`devices_from_state`] (and
//! [`values_from_state`] for the values already read) and the `value updated`
//! events to [`apply_event`].
//!
//! Points are read-only by construction. A driver that was told to write asks
//! [`write_targets`] which switches and dimmers accept a new value and calls
//! [`enable_writes`]; nothing else ever becomes writable.

use moli_core::{Access, Device, DeviceId, InstanceId, Kind, PointSpec, Semantic, Unit, Value};
use serde_json::Value as Json;

use crate::protocol::{Event, Metadata, Node, State, ValueEntry, ValueUpdate};

/// Native device key of one node (`n<nodeId>`), as in [`DeviceSpec::id`].
pub type DeviceKey = String;
/// Point key inside a device, as in [`PointSpec::key`].
pub type PointKey = String;
/// A value to record: which device, which point, and the value.
pub type Update = (DeviceKey, PointKey, Value);

/// One Z-Wave node, described without a driver instance yet.
///
/// The Z-Wave network is identified by `nodeId` and nothing else — never by
/// the `homeId` (that names the network, and a house is a person's business).
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceSpec {
    /// Stable native identifier: `n<nodeId>` (the controller keeps `n1` but is
    /// never published).
    pub id: String,
    /// `deviceConfig.label`, else the node's label, else « Nœud <id> ».
    pub name: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub description: Option<String>,
    /// `status` alive, awake or asleep. Moli cannot tell a sleeping node from
    /// an unreachable one, so both count as online.
    pub online: bool,
    pub points: Vec<PointSpec>,
}

impl DeviceSpec {
    /// The device as the runtime publishes it, for one driver instance.
    #[must_use]
    pub fn to_device(&self, instance: &InstanceId) -> Device {
        Device {
            id: DeviceId::new(instance, &self.id),
            instance: instance.clone(),
            native_name: self.name.as_str().into(),
            manufacturer: self.manufacturer.as_deref().map(Into::into),
            model: self.model.as_deref().map(Into::into),
            description: self.description.as_deref().map(Into::into),
            native_room: None,
            members: Vec::new(),
            points: self.points.clone(),
        }
    }
}

/// Every ready node that is not the controller, as devices. The controller
/// (its `nodeId` is 1 in every network) and a node that has not finished its
/// interview carry nothing useful and are left out.
#[must_use]
pub fn devices_from_state(state: &State) -> Vec<DeviceSpec> {
    state
        .nodes
        .iter()
        .filter(|node| node.ready && !node.is_controller_node)
        .map(device_from_node)
        .collect()
}

/// The values the state already carries, in the same shape as [`apply_event`].
///
/// Without this a driver would show nothing until a sleeping node wakes up and
/// reports; the server read these during the interview. Only mapped points
/// whose value the server has actually read are returned.
#[must_use]
pub fn values_from_state(state: &State) -> Vec<Update> {
    let mut updates = Vec::new();
    for node in &state.nodes {
        if !node.ready || node.is_controller_node {
            continue;
        }
        let device = format!("n{}", node.node_id);
        for entry in &node.values {
            let (Some(point), Some(value)) = (point_of(entry), entry.value.as_ref()) else {
                continue;
            };
            updates.push((
                device.clone(),
                point.key.to_string(),
                Value::from_json(value),
            ));
        }
    }
    updates
}

/// The `value updated` event as `(device key, point key, value)`.
///
/// `None` when the event is not a value update, when the value is not one Moli
/// maps, or when the server did not give a new value. The point key is built
/// from the same value id as [`devices_from_state`], so it names the point the
/// device already published.
#[must_use]
pub fn apply_event(event: &Event) -> Option<Update> {
    let update = event.value_update()?;
    let id = ValueId::from_update(&update)?;
    let point = id.key()?;
    let value = Value::from_json(update.new_value.as_ref()?);
    Some((format!("n{}", event.node_id?), point, value))
}

/// A node going to sleep, waking up, dying or coming back, as
/// `(device key, online)`. `None` for any other event.
///
/// Same rule as [`DeviceSpec::online`]: asleep counts as online.
#[must_use]
pub fn availability_from_event(event: &Event) -> Option<(DeviceKey, bool)> {
    if event.source != "node" {
        return None;
    }
    let online = match event.event.as_str() {
        "alive" | "wake up" | "sleep" => true,
        "dead" => false,
        _ => return None,
    };
    Some((format!("n{}", event.node_id?), online))
}

/// Where a command for a switch or a dimmer goes: the node, and the
/// `targetValue` of its command class at one endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteTarget {
    pub node_id: u16,
    pub command_class: u16,
    pub endpoint: u32,
}

/// Binary Switch and Multilevel Switch points whose node also exposes a
/// writeable `targetValue` at the same endpoint, as `(device, point, target)`.
/// Everything else (Meter, sensors, Notification, Battery) stays read-only, and
/// Configuration or Basic values are never targets.
#[must_use]
pub fn write_targets(state: &State) -> Vec<(DeviceKey, PointKey, WriteTarget)> {
    let mut targets = Vec::new();
    for node in &state.nodes {
        if !node.ready || node.is_controller_node {
            continue;
        }
        for entry in &node.values {
            let (Some(command_class), Some(point)) = (entry.command_class, point_of(entry)) else {
                continue;
            };
            let name = entry.command_class_name.as_deref();
            if !matches!(name, Some("Binary Switch" | "Multilevel Switch"))
                || entry.property.as_ref().map(text_of).as_deref() != Some("currentValue")
            {
                continue;
            }
            let writeable_target = node.values.iter().any(|other| {
                other.command_class == Some(command_class)
                    && other.endpoint == entry.endpoint
                    && other.property.as_ref().map(text_of).as_deref() == Some("targetValue")
                    && other.metadata.as_ref().is_some_and(|m| m.writeable)
            });
            if writeable_target {
                targets.push((
                    format!("n{}", node.node_id),
                    point.key.to_string(),
                    WriteTarget {
                        node_id: node.node_id,
                        command_class,
                        endpoint: entry.endpoint,
                    },
                ));
            }
        }
    }
    targets
}

/// Marks the points of `targets` as writable on the matching devices.
pub fn enable_writes(devices: &mut [DeviceSpec], targets: &[(DeviceKey, PointKey, WriteTarget)]) {
    for (device, point, _) in targets {
        if let Some(spec) = devices.iter_mut().find(|d| &d.id == device)
            && let Some(p) = spec.points.iter_mut().find(|p| &*p.key == point.as_str())
        {
            p.access.write = true;
        }
    }
}

/// The `node.set_value` request for a command, or `None` when the value is not
/// a boolean or a number (a switch takes nothing else).
#[must_use]
pub fn set_value_command(message_id: &str, target: &WriteTarget, value: &Value) -> Option<Json> {
    let value = match value {
        Value::Bool(b) => Json::from(*b),
        Value::Int(i) => Json::from(*i),
        // A dimmer level is a whole number, 0 to 99.
        #[allow(clippy::cast_possible_truncation)]
        Value::Float(f) if f.is_finite() => Json::from(f.round() as i64),
        _ => return None,
    };
    Some(serde_json::json!({
        "messageId": message_id,
        "command": "node.set_value",
        "nodeId": target.node_id,
        "valueId": {
            "commandClass": target.command_class,
            "endpoint": target.endpoint,
            "property": "targetValue",
        },
        "value": value,
    }))
}

fn device_from_node(node: &Node) -> DeviceSpec {
    let node_id = node.node_id;
    let config = node.device_config.as_ref();
    let label = config
        .and_then(|c| c.label.as_deref())
        .or(node.label.as_deref());
    DeviceSpec {
        id: format!("n{node_id}"),
        name: label.map_or_else(
            || moli_i18n::tr!("pilotes.zwave.noeud", id = node_id),
            str::to_owned,
        ),
        manufacturer: config
            .and_then(|c| c.manufacturer.as_deref())
            .or(node.manufacturer.as_deref())
            .map(str::to_owned),
        // `deviceConfig.label` is the model designation the device database
        // gives (`FGD-212`), the same string that names the node.
        model: label.map(str::to_owned),
        description: config
            .and_then(|c| c.description.as_deref())
            .map(str::to_owned),
        online: is_online(node.status),
        points: node.values.iter().filter_map(point_of).collect(),
    }
}

/// `status`: 0 unknown, 1 asleep, 2 awake, 3 dead, 4 alive. A sleeping node
/// still answers when it wakes, so it stays online; only a dead or unknown
/// node is offline.
fn is_online(status: Option<u8>) -> bool {
    matches!(status, Some(1 | 2 | 4))
}

/// The parts of a value id that make up a point key, from either a state entry
/// or an event: `(commandClass, endpoint, property, propertyKey?)`.
struct ValueId<'a> {
    endpoint: u32,
    command_class: &'a str,
    property: String,
    property_key: Option<String>,
}

impl<'a> ValueId<'a> {
    fn from_entry(entry: &'a ValueEntry) -> Option<Self> {
        Some(Self {
            endpoint: entry.endpoint,
            command_class: entry.command_class_name.as_deref()?,
            property: text_of(entry.property.as_ref()?),
            property_key: property_key_of(
                entry.property_key_name.as_deref(),
                entry.property_key.as_ref(),
            ),
        })
    }

    fn from_update(update: &'a ValueUpdate) -> Option<Self> {
        Some(Self {
            endpoint: update.endpoint,
            command_class: update.command_class_name.as_deref()?,
            property: text_of(update.property.as_ref()?),
            property_key: property_key_of(
                update.property_key_name.as_deref(),
                update.property_key.as_ref(),
            ),
        })
    }

    /// The point key, or `None` when Moli does not map this value.
    fn key(&self) -> Option<String> {
        if !is_recognized(self.command_class, &self.property) {
            return None;
        }
        let mut parts = Vec::with_capacity(4);
        if self.endpoint > 0 {
            parts.push(format!("endpoint_{}", self.endpoint));
        }
        parts.push(slug(self.command_class));
        parts.push(slug(&self.property));
        if let Some(property_key) = &self.property_key {
            let part = slug(property_key);
            if !part.is_empty() {
                parts.push(part);
            }
        }
        Some(parts.join("."))
    }
}

/// Command classes Moli understands in this version.
///
/// Binary Switch and Multilevel Switch expose many properties (`targetValue`,
/// `Up`, `duration`…); only `currentValue` is the reported state. The other
/// classes carry one meaningful value per property (Meter, Multilevel Sensor,
/// Battery, Notification); `readable` and `metadata.type` filter them further.
fn is_recognized(command_class: &str, property: &str) -> bool {
    matches!(
        (command_class, property),
        ("Binary Switch" | "Multilevel Switch", "currentValue")
            | (
                "Meter" | "Multilevel Sensor" | "Battery" | "Notification",
                _
            )
    )
}

/// A stable, readable slice of a Z-Wave name: lowercase and underscore-separated.
///
/// A name that already uses underscores (`Electric_kWh_Consumed`, the server's
/// own machine names) is kept as is; a name without them (`currentValue`,
/// `Over-load status`) has its camelCase humps separated and every run of
/// other characters folded into one `_`.
fn slug(text: &str) -> String {
    let split_humps = !text.contains('_');
    let mut out = String::with_capacity(text.len());
    let mut pending = false;
    let mut previous_lower = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            if (pending || (split_humps && ch.is_ascii_uppercase() && previous_lower))
                && !out.is_empty()
            {
                out.push('_');
            }
            pending = false;
            out.push(ch.to_ascii_lowercase());
            previous_lower = !ch.is_ascii_uppercase();
        } else {
            pending = true;
            previous_lower = false;
        }
    }
    out
}

/// The text of a value-id part: a string as is, a number stringified (the
/// Configuration command class uses numbers as properties).
fn text_of(json: &Json) -> String {
    match json {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The property key as text: the server's name when it gives one (it is
/// readable), else the raw key (a number for a Meter).
fn property_key_of(name: Option<&str>, key: Option<&Json>) -> Option<String> {
    name.map(str::to_owned).or_else(|| key.map(text_of))
}

/// A readable, recognized value as a read-only point.
fn point_of(entry: &ValueEntry) -> Option<PointSpec> {
    let metadata = entry.metadata.as_ref()?;
    if !metadata.readable {
        return None;
    }
    let id = ValueId::from_entry(entry)?;
    let key = id.key()?;
    let kind = kind_of(metadata)?;
    let unit = unit_of(metadata);
    let semantic = semantic_of(
        id.command_class,
        &id.property,
        id.property_key.as_deref(),
        &key,
        unit.as_ref(),
    );
    Some(PointSpec {
        key: key.into(),
        label: label_of(semantic, metadata.label.as_deref()).into(),
        kind,
        access: Access {
            read: true,
            write: false,
        },
        unit,
        semantic,
    })
}

/// The point's shape, from the value's `metadata.type`. An unknown type is an
/// unrecognized value: no point at all rather than a guessed one.
fn kind_of(metadata: &Metadata) -> Option<Kind> {
    match metadata.kind.as_deref()? {
        "boolean" => Some(Kind::Binary),
        "string" => Some(Kind::Text),
        "number" => Some(Kind::Numeric {
            min: metadata.min,
            max: metadata.max,
            step: None,
        }),
        _ => None,
    }
}

/// The unit, when the server gives one. zwave-js spells Lux the long way (both
/// `Lux` and `lux` appear in a real state); the rest of the symbols already
/// match [`Unit`]'s table.
fn unit_of(metadata: &Metadata) -> Option<Unit> {
    let raw = metadata.unit.as_deref()?.trim();
    let symbol = if raw.eq_ignore_ascii_case("lux") {
        "lx"
    } else {
        raw
    };
    Unit::parse(symbol)
}

/// What a recognized value means for Moli.
fn semantic_of(
    command_class: &str,
    property: &str,
    property_key: Option<&str>,
    key: &str,
    unit: Option<&Unit>,
) -> Semantic {
    match command_class {
        "Binary Switch" => Semantic::OnOff,
        "Multilevel Switch" => Semantic::Brightness,
        "Battery" => Semantic::Battery,
        "Notification" => notification_semantic(property, property_key),
        // Meter and Multilevel Sensor: the unit says it best, the name helps.
        _ => Semantic::infer(key, unit),
    }
}

/// Security and alarm values carry their meaning in the property key
/// (`Motion sensor status`, `Cover status`…), not in the command class.
fn notification_semantic(property: &str, property_key: Option<&str>) -> Semantic {
    let named = format!("{} {property}", property_key.unwrap_or_default());
    let haystack = named.to_ascii_lowercase();
    if haystack.contains("motion") || haystack.contains("presence") {
        Semantic::Occupancy
    } else if haystack.contains("cover") || haystack.contains("tamper") {
        Semantic::Tamper
    } else if haystack.contains("smoke") {
        Semantic::Smoke
    } else if haystack.contains("water") || haystack.contains("leak") {
        Semantic::WaterLeak
    } else if haystack.contains("contact")
        || haystack.contains("door")
        || haystack.contains("window")
    {
        Semantic::Contact
    } else {
        Semantic::Other
    }
}

/// The label shown for a point: Moli's word for a known semantic, else the
/// device's own label (the server gives it in English), else a generic word.
fn label_of(semantic: Semantic, fallback: Option<&str>) -> String {
    let key = match semantic {
        Semantic::OnOff => "pilotes.zwave.marche_arret",
        Semantic::Brightness => "pilotes.zwave.luminosite",
        Semantic::Power => "pilotes.zwave.puissance",
        Semantic::Energy => "pilotes.zwave.energie",
        Semantic::Temperature => "pilotes.zwave.temperature",
        Semantic::Humidity => "pilotes.zwave.humidite",
        Semantic::Illuminance => "pilotes.zwave.eclairement",
        Semantic::Battery => "pilotes.zwave.pile",
        Semantic::Occupancy => "pilotes.zwave.mouvement",
        Semantic::Smoke => "pilotes.zwave.fumee",
        Semantic::WaterLeak => "pilotes.zwave.fuite_eau",
        Semantic::Contact => "pilotes.zwave.contact",
        Semantic::Tamper => "pilotes.zwave.sabotage",
        _ => return fallback.map_or_else(|| moli_i18n::tr!("pilotes.zwave.mesure"), str::to_owned),
    };
    moli_i18n::tr!(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Message;
    use serde_json::json;

    const FIXTURE: &[u8] = include_bytes!("../../../integrations/zwave/fixtures/server-state.json");

    fn state() -> State {
        let messages: Vec<Message> = serde_json::from_slice(FIXTURE).unwrap();
        messages
            .iter()
            .find_map(|message| match message {
                Message::Result(result) => result.state(),
                _ => None,
            })
            .unwrap()
    }

    fn devices() -> Vec<DeviceSpec> {
        devices_from_state(&state())
    }

    fn device<'a>(devices: &'a [DeviceSpec], id: &str) -> &'a DeviceSpec {
        devices.iter().find(|d| d.id == id).unwrap()
    }

    fn point<'a>(device: &'a DeviceSpec, key: &str) -> &'a PointSpec {
        device
            .points
            .iter()
            .find(|p| &*p.key == key)
            .unwrap_or_else(|| panic!("no point {key} in {}", device.id))
    }

    fn event(payload: &Json) -> Event {
        let message: Message =
            serde_json::from_value(json!({"type": "event", "event": payload})).unwrap();
        let Message::Event(envelope) = message else {
            panic!("the fixture payload is an event");
        };
        envelope.event
    }

    #[test]
    fn only_switches_and_dimmers_become_writable() {
        let state = state();
        let targets = write_targets(&state);
        let keys: Vec<(&str, &str)> = targets
            .iter()
            .map(|(d, p, _)| (d.as_str(), p.as_str()))
            .collect();
        assert!(
            keys.contains(&("n10", "multilevel_switch.current_value")),
            "{keys:?}"
        );
        assert!(
            targets
                .iter()
                .all(|(d, _, _)| d != "n1" && d != "n16" && d != "n21")
        );
        let mut devices = devices_from_state(&state);
        assert!(
            devices
                .iter()
                .flat_map(|d| &d.points)
                .all(|p| !p.access.write)
        );
        enable_writes(&mut devices, &targets);
        let writable = devices
            .iter()
            .flat_map(|d| &d.points)
            .filter(|p| p.access.write);
        assert_eq!(writable.count(), targets.len());
        for p in devices
            .iter()
            .flat_map(|d| &d.points)
            .filter(|p| p.access.write)
        {
            assert!(matches!(p.semantic, Semantic::OnOff | Semantic::Brightness));
        }
    }

    #[test]
    fn a_command_targets_the_target_value() {
        let target = WriteTarget {
            node_id: 10,
            command_class: 38,
            endpoint: 0,
        };
        let command = set_value_command("100", &target, &Value::Float(49.6)).unwrap();
        assert_eq!(command["command"], "node.set_value");
        assert_eq!(command["nodeId"], 10);
        assert_eq!(command["valueId"]["commandClass"], 38);
        assert_eq!(command["valueId"]["property"], "targetValue");
        assert_eq!(command["value"], 50);
        let on = set_value_command("101", &target, &Value::Bool(true)).unwrap();
        assert_eq!(on["value"], true);
        assert!(set_value_command("102", &target, &Value::Text("on".into())).is_none());
    }

    #[test]
    fn node_events_drive_availability() {
        let event = |name: &str| Event {
            source: "node".into(),
            event: name.into(),
            node_id: Some(10),
            args: None,
        };
        assert_eq!(
            availability_from_event(&event("dead")),
            Some(("n10".into(), false))
        );
        assert_eq!(
            availability_from_event(&event("alive")),
            Some(("n10".into(), true))
        );
        assert_eq!(
            availability_from_event(&event("sleep")),
            Some(("n10".into(), true))
        );
        assert_eq!(availability_from_event(&event("value updated")), None);
    }

    #[test]
    fn three_devices_controller_and_unready_excluded() {
        let devices = devices();
        let ids: Vec<&str> = devices.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["n10", "n15", "n21"]);
        assert!(
            devices.iter().all(|d| !d.points.is_empty()),
            "every published device has points"
        );
        assert_eq!(devices[0].points.len(), 8, "node 10");
        assert_eq!(devices[1].points.len(), 12, "node 15");
        assert_eq!(devices[2].points.len(), 11, "node 21");
    }

    #[test]
    fn a_dimmer_maps_to_typed_points() {
        let devices = devices();
        let dimmer = device(&devices, "n10");
        assert_eq!(dimmer.name, "ZMNHSD");
        assert_eq!(dimmer.manufacturer.as_deref(), Some("Qubino"));
        assert_eq!(dimmer.model.as_deref(), Some("ZMNHSD"));
        assert_eq!(dimmer.description.as_deref(), Some("DIN Rail Dimmer"));
        assert!(dimmer.online);

        let on = point(dimmer, "binary_switch.current_value");
        assert_eq!(on.kind, Kind::Binary);
        assert_eq!(on.semantic, Semantic::OnOff);
        assert!(
            on.access.read && !on.access.write,
            "read-only in this version"
        );

        let brightness = point(dimmer, "multilevel_switch.current_value");
        let level = Kind::Numeric {
            min: Some(0.0),
            max: Some(99.0),
            step: None,
        };
        assert_eq!(brightness.kind, level, "bounds come from metadata");
        assert_eq!(brightness.semantic, Semantic::Brightness);
        assert_eq!(brightness.unit, None);

        let energy = point(dimmer, "meter.value.electric_kwh_consumed");
        assert_eq!(energy.unit, Some(Unit::KiloWattHour));
        assert_eq!(energy.semantic, Semantic::Energy);

        let power = point(dimmer, "meter.value.electric_w_consumed");
        assert_eq!(power.unit, Some(Unit::Watt));
        assert_eq!(power.semantic, Semantic::Power);

        assert!(
            dimmer
                .points
                .iter()
                .all(|p| !p.key.starts_with("configuration")),
            "configuration values are not published"
        );
    }

    #[test]
    fn a_multi_endpoint_device_keeps_one_point_per_endpoint() {
        let devices = devices();
        let dimmer = device(&devices, "n15");
        assert_eq!(dimmer.name, "FGD-212");

        let one = point(dimmer, "endpoint_1.multilevel_switch.current_value");
        let level = Kind::Numeric {
            min: Some(0.0),
            max: Some(99.0),
            step: None,
        };
        assert_eq!(one.kind, level);
        let two = point(dimmer, "endpoint_2.multilevel_switch.current_value");
        assert_eq!(two.semantic, Semantic::Brightness);

        let sensor = point(dimmer, "endpoint_1.multilevel_sensor.power");
        assert_eq!(sensor.unit, Some(Unit::Watt));
        assert_eq!(sensor.semantic, Semantic::Power);
    }

    #[test]
    fn a_sensor_uses_its_unit_and_stays_online_while_asleep() {
        let devices = devices();
        let sensor = device(&devices, "n21");
        assert_eq!(sensor.name, "FGMS-001");
        assert!(sensor.online, "status asleep (1) counts as online");

        let temperature = point(sensor, "multilevel_sensor.air_temperature");
        assert_eq!(temperature.unit, Some(Unit::Celsius));
        assert_eq!(temperature.semantic, Semantic::Temperature);
        assert_eq!(
            &*temperature.label,
            moli_i18n::tr!("pilotes.zwave.temperature"),
            "a known semantic is labelled in the house's language"
        );

        let lux = point(sensor, "multilevel_sensor.illuminance");
        assert_eq!(lux.unit, Some(Unit::Lux), "zwave-js says Lux, Unit says lx");
        assert_eq!(lux.semantic, Semantic::Illuminance);

        let motion = point(sensor, "notification.home_security.motion_sensor_status");
        assert_eq!(motion.semantic, Semantic::Occupancy);
        let cover = point(sensor, "notification.home_security.cover_status");
        assert_eq!(cover.semantic, Semantic::Tamper);

        let battery = point(sensor, "battery.level");
        assert_eq!(battery.unit, Some(Unit::Percent));
        assert_eq!(battery.semantic, Semantic::Battery);
    }

    #[test]
    fn lux_is_a_unit_whichever_way_zwave_js_spells_it() {
        // zwave-js writes `Lux` for a Multilevel Sensor and `lux` for a
        // Configuration value; both mean the same unit to Moli.
        let capital = Metadata {
            unit: Some("Lux".to_owned()),
            ..Metadata::default()
        };
        let lower = Metadata {
            unit: Some("lux".to_owned()),
            ..Metadata::default()
        };
        assert_eq!(unit_of(&capital), Some(Unit::Lux));
        assert_eq!(unit_of(&lower), Some(Unit::Lux));
    }

    #[test]
    fn availability_follows_the_node_status() {
        assert!(is_online(Some(4)), "alive");
        assert!(is_online(Some(2)), "awake");
        assert!(is_online(Some(1)), "asleep");
        assert!(!is_online(Some(3)), "dead");
        assert!(!is_online(Some(0)), "unknown");
        assert!(!is_online(None));
    }

    #[test]
    fn missing_metadata_and_unknown_classes_are_tolerated() {
        let state: State = serde_json::from_value(json!({
            "nodes": [
                {"nodeId": 7, "ready": true, "values": [
                    // No metadata: nothing to type the point with.
                    {"commandClassName": "Meter", "property": "value"},
                    // A command class Moli does not map.
                    {"commandClassName": "Mystery", "property": "x",
                     "metadata": {"type": "number", "readable": true}},
                    // No read value yet, but a real, readable point.
                    {"commandClassName": "Binary Switch", "property": "currentValue",
                     "metadata": {"type": "boolean", "readable": true}},
                ]},
            ],
        }))
        .unwrap();
        let devices = devices_from_state(&state);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "n7");
        assert_eq!(devices[0].name, "Nœud 7", "the fallback name is translated");
        assert_eq!(devices[0].points.len(), 1);
        assert_eq!(&*devices[0].points[0].key, "binary_switch.current_value");
        assert!(!devices[0].online, "no status at all is offline");
        assert!(
            values_from_state(&state).is_empty(),
            "no read value means no update"
        );
    }

    #[test]
    fn the_state_carries_the_values_already_read() {
        let updates = values_from_state(&state());
        assert!(
            updates.contains(&(
                "n15".to_owned(),
                "endpoint_1.multilevel_switch.current_value".to_owned(),
                Value::Int(50),
            )),
            "the dimmer's level is published from the state"
        );
        assert!(
            !updates.iter().any(|(_, key, _)| key == "battery.level"),
            "node 21's battery has no value yet"
        );
    }

    #[test]
    fn a_value_update_becomes_a_native_update() {
        let dimmer = event(&json!({
            "source": "node", "event": "value updated", "nodeId": 10,
            "args": {"commandClassName": "Multilevel Switch", "commandClass": 38,
                     "endpoint": 0, "property": "currentValue", "newValue": 42},
        }));
        assert_eq!(
            apply_event(&dimmer),
            Some((
                "n10".to_owned(),
                "multilevel_switch.current_value".to_owned(),
                Value::Int(42),
            ))
        );

        let on = event(&json!({
            "source": "node", "event": "value updated", "nodeId": 10,
            "args": {"commandClassName": "Binary Switch", "property": "currentValue",
                     "newValue": true},
        }));
        assert_eq!(apply_event(&on).unwrap().2, Value::Bool(true));

        // A trait whose property key tells kWh from W.
        let kwh = event(&json!({
            "source": "node", "event": "value updated", "nodeId": 10,
            "args": {"commandClassName": "Meter", "property": "value",
                     "propertyKey": 65537, "propertyKeyName": "Electric_kWh_Consumed",
                     "newValue": 12.5},
        }));
        assert_eq!(
            apply_event(&kwh),
            Some((
                "n10".to_owned(),
                "meter.value.electric_kwh_consumed".to_owned(),
                Value::Float(12.5),
            ))
        );
    }

    #[test]
    fn events_moli_does_not_map_are_dropped() {
        // `targetValue` is a command, not the reported state.
        let command = event(&json!({
            "source": "node", "event": "value updated", "nodeId": 10,
            "args": {"commandClassName": "Multilevel Switch", "property": "targetValue",
                     "newValue": 60},
        }));
        assert!(apply_event(&command).is_none());

        let status = event(&json!({
            "source": "node", "event": "status changed", "nodeId": 10, "args": {"status": 4},
        }));
        assert!(apply_event(&status).is_none(), "not a value update");

        let nowhere = event(&json!({
            "source": "node", "event": "value updated",
            "args": {"commandClassName": "Binary Switch", "property": "currentValue",
                     "newValue": true},
        }));
        assert!(apply_event(&nowhere).is_none(), "no node id");
    }

    #[test]
    fn point_key_parts_are_slugged() {
        assert_eq!(slug("Binary Switch"), "binary_switch");
        assert_eq!(slug("currentValue"), "current_value");
        assert_eq!(slug("Acceleration X-axis"), "acceleration_x_axis");
        assert_eq!(slug("Over-load status"), "over_load_status");
        assert_eq!(
            slug("Electric_kWh_Consumed"),
            "electric_kwh_consumed",
            "the server's own field names are kept"
        );
        assert_eq!(slug("  . "), "");
    }

    #[test]
    fn to_device_adopts_the_instance() {
        let devices = devices();
        let device = devices[0].to_device(&InstanceId::from("zwave"));
        assert_eq!(device.id.as_str(), "zwave:n10");
        assert_eq!(&*device.native_name, "ZMNHSD");
        assert_eq!(device.points.len(), devices[0].points.len());
    }
}
