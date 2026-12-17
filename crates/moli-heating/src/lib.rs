//! Heating advice: for each heating circuit, how to move its curve (slope,
//! shift) so its rooms sit at the family's target, read from the rooms'
//! sensors and the outside temperature over the last weeks of heating.
//! Moli runs it by itself as instance [`INSTANCE`] when `[heating]` exists:
//! each circuit is a device `chauffage:<id>` whose points say the advice.
//! Advice only: the curve is changed by a human (in the heat pump's own
//! application), and the days after a change wait for its effect.

pub mod advice;

use std::time::Duration;

use moli_core::{
    Access, Device, DeviceId, InstanceId, Kind, PointId, PointSpec, Semantic, Unit, Value, now_ms,
};
use moli_history::History;
use moli_runtime::{BoxFuture, Driver, DriverCtx, Hub};
use serde::Deserialize;

use advice::{Advice, Day, Verdict};

/// The instance (and the devices' prefix: `chauffage:<id>`).
pub const INSTANCE: &str = "chauffage";
/// A curve's effect shows over days: every hour is plenty.
const EVERY: Duration = Duration::from_secs(3600);
/// A curve not known yet (its driver has not read it since the start):
/// soon again.
const RETRY: Duration = Duration::from_secs(120);
const DAY_MS: u64 = 24 * 3_600_000;
/// The days looked at (Moli keeps 30 days of history).
const WINDOW_DAYS: u64 = 21;
/// A day heats when the circuit heated most of it.
const HEATING_SHARE: f64 = 0.8;
/// The circuit's modes that heat (the others: hot water only, standby).
const HEATING_MODES: [&str; 4] = ["heating", "dhwAndHeating", "forcedNormal", "forcedReduced"];
/// Enough changes for three weeks of a sensor that reports every minute.
const MAX_POINTS: usize = 50_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The outside temperature (for example the heat pump's own sensor).
    pub outside: String,
    /// Above this daily mean outside (°C), a day is not a day of heating.
    #[serde(default = "default_limit")]
    pub heating_limit: f64,
    #[serde(rename = "circuit")]
    pub circuits: Vec<Circuit>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circuit {
    /// The device's id: never rename it.
    pub id: String,
    pub name: String,
    /// The circuit's device, whose points `curve_slope`, `curve_shift` and
    /// `mode` are read (for example `vicare:circuit0`).
    pub device: String,
    /// The rooms' temperature wanted (°C).
    pub target: f64,
    /// The temperature points of the rooms this circuit heats.
    pub rooms: Vec<String>,
    /// The days a change of curve takes to show (a floor: about a week).
    #[serde(default = "default_settle")]
    pub settle_days: u32,
}

fn default_limit() -> f64 {
    15.0
}

fn default_settle() -> u32 {
    5
}

fn is_point(point: &str) -> bool {
    matches!(point.split_once('/'), Some((device, key)) if device.contains(':') && !key.is_empty())
}

impl Config {
    /// # Errors
    /// What is wrong, for the operator.
    pub fn check(&self) -> Result<(), String> {
        if !is_point(&self.outside) {
            return Err(format!("outside {:?} is not a point id", self.outside));
        }
        if !(5.0..=25.0).contains(&self.heating_limit) {
            return Err("heating_limit: between 5 and 25 °C".to_owned());
        }
        if self.circuits.is_empty() {
            return Err("at least one [[heating.circuit]]".to_owned());
        }
        let mut ids = std::collections::HashSet::new();
        for c in &self.circuits {
            if c.id.is_empty()
                || !c
                    .id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            {
                return Err(format!(
                    "circuit id {:?}: letters, digits, '_' or '-' only",
                    c.id
                ));
            }
            if !ids.insert(&c.id) {
                return Err(format!("duplicate circuit id {:?}", c.id));
            }
            if !c.device.contains(':') || c.device.contains('/') {
                return Err(format!(
                    "circuit {:?}: device {:?} is not a device id",
                    c.id, c.device
                ));
            }
            if !(10.0..=28.0).contains(&c.target) {
                return Err(format!("circuit {:?}: target between 10 and 28 °C", c.id));
            }
            if c.rooms.is_empty() {
                return Err(format!("circuit {:?}: no room", c.id));
            }
            if let Some(room) = c.rooms.iter().find(|r| !is_point(r)) {
                return Err(format!("circuit {:?}: {room:?} is not a point id", c.id));
            }
            if !(1..=30).contains(&c.settle_days) {
                return Err(format!("circuit {:?}: settle_days between 1 and 30", c.id));
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Advisor {
    hub: Hub,
    history: History,
    config: Config,
}

impl Advisor {
    #[must_use]
    pub fn new(hub: Hub, history: History, config: Config) -> Self {
        Self {
            hub,
            history,
            config,
        }
    }

    fn number(&self, point: &str) -> Option<f64> {
        self.hub
            .state(&PointId::from(point.to_owned()))
            .and_then(|s| s.value.as_f64())
    }

    /// A point's value before `from`, and its changes since (in order).
    async fn changes(&self, point: &str, from: u64, to: u64) -> (Option<Value>, Vec<(u64, Value)>) {
        match self.history.series(point, from, to, MAX_POINTS).await {
            Ok(series) => {
                if !series.raw.is_empty() || series.total == 0 {
                    (series.before.map(|(_, v)| v), series.raw)
                } else {
                    // Too many changes to read one by one: hourly means.
                    let raw = series
                        .buckets
                        .iter()
                        .map(|b| (b.ts, Value::Float(b.avg)))
                        .collect();
                    (series.before.map(|(_, v)| v), raw)
                }
            }
            Err(e) => {
                tracing::warn!(point, error = %e, "heating advice: history unreadable");
                (None, Vec::new())
            }
        }
    }

    /// When the circuit's curve last moved (a real change, not a restart).
    async fn curve_moved(&self, circuit: &Circuit, from: u64, to: u64) -> Option<u64> {
        let mut moved = None;
        for key in ["curve_slope", "curve_shift"] {
            let (before, changes) = self
                .changes(&format!("{}/{key}", circuit.device), from, to)
                .await;
            let mut last = before.and_then(|v| v.as_f64());
            for (ts, v) in changes {
                let v = v.as_f64();
                if last.is_some() && v.is_some() && last != v {
                    moved = moved.max(Some(ts));
                }
                last = v.or(last);
            }
        }
        moved
    }

    /// The days of heating since `from`: outside and rooms' means.
    async fn days(&self, circuit: &Circuit, from: u64, to: u64) -> Vec<Day> {
        let numbers = |(before, changes): (Option<Value>, Vec<(u64, Value)>)| {
            let changes: Vec<(u64, f64)> = changes
                .into_iter()
                .filter_map(|(ts, v)| Some((ts, v.as_f64()?)))
                .collect();
            (before.and_then(|v| v.as_f64()), changes)
        };
        let outside = numbers(self.changes(&self.config.outside, from, to).await);
        let mut rooms = Vec::new();
        for room in &circuit.rooms {
            rooms.push(numbers(self.changes(room, from, to).await));
        }
        // The mode as 1 (heating) or 0, so its mean is the share heated.
        let (before, changes) = self
            .changes(&format!("{}/mode", circuit.device), from, to)
            .await;
        let heats = |v: &Value| match v {
            Value::Text(mode) => f64::from(u8::from(HEATING_MODES.contains(&&**mode))),
            _ => 0.0,
        };
        let mode = (
            before.as_ref().map(heats),
            changes
                .iter()
                .map(|(ts, v)| (*ts, heats(v)))
                .collect::<Vec<_>>(),
        );
        let mut days = Vec::new();
        let mut end = to;
        while end >= from + DAY_MS {
            let start = end - DAY_MS;
            let mean = |(before, changes): &(Option<f64>, Vec<(u64, f64)>)| {
                let before = changes
                    .iter()
                    .rev()
                    .find(|(ts, _)| *ts < start)
                    .map(|(_, v)| *v)
                    .or(*before);
                advice::held_mean(before, changes, start, end)
            };
            let heated = mean(&mode).is_some_and(|share| share >= HEATING_SHARE);
            if let Some(out) = mean(&outside).filter(|o| *o < self.config.heating_limit)
                && heated
                && let Some(room) = advice::median(rooms.iter().filter_map(&mean).collect())
            {
                days.push(Day { outside: out, room });
            }
            end = start;
        }
        days
    }

    /// False when the circuit's curve is not known yet.
    async fn refresh(&self, ctx: &DriverCtx, id: &DeviceId, circuit: &Circuit) -> bool {
        let slope_point = format!("{}/curve_slope", circuit.device);
        let shift_point = format!("{}/curve_shift", circuit.device);
        let (Some(slope), Some(shift)) = (self.number(&slope_point), self.number(&shift_point))
        else {
            ctx.set_availability(id, false);
            return false;
        };
        let now = now_ms();
        let window = now.saturating_sub(WINDOW_DAYS * DAY_MS);
        let settled = self
            .curve_moved(circuit, window, now)
            .await
            .map_or(window, |at| at + u64::from(circuit.settle_days) * DAY_MS);
        let from = window.max(settled);
        let days = if from < now {
            self.days(circuit, from, now).await
        } else {
            Vec::new()
        };
        let advice = advice::advise(&days, circuit.target, slope, shift);
        for (key, value) in readings(&advice, circuit, slope, shift) {
            ctx.set_state(id, key, value);
        }
        ctx.set_availability(id, true);
        true
    }
}

/// The points of a circuit's advice.
fn readings(a: &Advice, c: &Circuit, slope: f64, shift: f64) -> Vec<(&'static str, Value)> {
    let one = |v: f64| Value::Float((v * 10.0).round() / 10.0);
    #[allow(clippy::cast_possible_wrap)]
    let mut out = vec![
        ("verdict", Value::from(verdict_key(a.verdict))),
        ("days", Value::Int(a.days as i64)),
        ("suggested_slope", one(a.slope)),
        ("suggested_shift", one(a.shift)),
    ];
    if let Some(cold) = a.cold {
        out.push(("room_cold", one(cold)));
    }
    if let Some(mild) = a.mild {
        out.push(("room_mild", one(mild)));
    }
    if let Some(pct) = a.saving_pct {
        out.push(("saving_pct", Value::Float(pct.round())));
    }
    out.push(("message", Value::from(message(a, c, slope, shift).as_str())));
    out
}

fn verdict_key(v: Verdict) -> &'static str {
    match v {
        Verdict::NotEnough => "pas_assez",
        Verdict::Right => "bon",
        Verdict::Change => "changer",
    }
}

fn message(a: &Advice, c: &Circuit, slope: f64, shift: f64) -> String {
    let t = |v: Option<f64>| v.map_or_else(|| "?".to_owned(), |v| format!("{v:.1}"));
    match a.verdict {
        Verdict::NotEnough => moli_i18n::tr!(
            "serveur.chauffage.message.pas_assez",
            days = a.days,
            needed = advice::MIN_DAYS
        ),
        Verdict::Right => moli_i18n::tr!(
            "serveur.chauffage.message.bon",
            cold = t(a.cold),
            mild = t(a.mild),
            target = format!("{:.1}", c.target)
        ),
        Verdict::Change => {
            let mut changes = Vec::new();
            if format!("{slope:.1}") != format!("{:.1}", a.slope) {
                changes.push(moli_i18n::tr!(
                    "serveur.chauffage.message.pente",
                    from = format!("{slope:.1}"),
                    to = format!("{:.1}", a.slope)
                ));
            }
            if format!("{shift:.0}") != format!("{:.0}", a.shift) {
                changes.push(moli_i18n::tr!(
                    "serveur.chauffage.message.decalage",
                    from = format!("{shift:.0}"),
                    to = format!("{:.0}", a.shift)
                ));
            }
            moli_i18n::tr!(
                "serveur.chauffage.message.changer",
                changes = changes.join(&moli_i18n::tr!("serveur.chauffage.message.et")),
                cold = t(a.cold),
                mild = t(a.mild),
                target = format!("{:.1}", c.target),
                // What the heating draws more (+) or less (−) than now.
                heating = a
                    .saving_pct
                    .map_or_else(|| "?".to_owned(), |p| format!("{:+.0}", -p)),
                days = c.settle_days
            )
        }
    }
}

fn device(id: DeviceId, instance: &InstanceId, circuit: &Circuit) -> Device {
    let spec = |key: &'static str, label: String, kind: Kind, unit: Option<Unit>| PointSpec {
        key: key.into(),
        label: label.into(),
        kind,
        access: Access {
            read: true,
            write: false,
        },
        unit,
        semantic: Semantic::Other,
    };
    let number = || Kind::Numeric {
        min: None,
        max: None,
        step: None,
    };
    Device {
        id,
        instance: instance.clone(),
        native_name: circuit.name.as_str().into(),
        manufacturer: Some("Moli".into()),
        model: Some(moli_i18n::tr!("serveur.chauffage.modele").into()),
        description: None,
        native_room: None,
        members: Vec::new(),
        points: vec![
            spec(
                "verdict",
                moli_i18n::tr!("serveur.chauffage.verdict"),
                Kind::Enum {
                    values: ["pas_assez", "bon", "changer"]
                        .into_iter()
                        .map(std::sync::Arc::from)
                        .collect(),
                },
                None,
            ),
            spec(
                "message",
                moli_i18n::tr!("serveur.chauffage.message"),
                Kind::Text,
                None,
            ),
            spec(
                "suggested_slope",
                moli_i18n::tr!("serveur.chauffage.pente_conseillee"),
                number(),
                None,
            ),
            spec(
                "suggested_shift",
                moli_i18n::tr!("serveur.chauffage.decalage_conseille"),
                number(),
                None,
            ),
            spec(
                "room_cold",
                moli_i18n::tr!("serveur.chauffage.pieces_froid"),
                number(),
                Some(Unit::Celsius),
            ),
            spec(
                "room_mild",
                moli_i18n::tr!("serveur.chauffage.pieces_doux"),
                number(),
                Some(Unit::Celsius),
            ),
            spec(
                "saving_pct",
                moli_i18n::tr!("serveur.chauffage.economie"),
                number(),
                Some(Unit::Percent),
            ),
            spec(
                "days",
                moli_i18n::tr!("serveur.chauffage.jours"),
                number(),
                None,
            ),
        ],
    }
}

impl Driver for Advisor {
    fn kind(&self) -> &'static str {
        "heating"
    }

    fn run<'a>(&'a self, ctx: &'a mut DriverCtx) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let ids: Vec<DeviceId> = self
                .config
                .circuits
                .iter()
                .map(|c| ctx.device_id(&c.id))
                .collect();
            for (id, circuit) in ids.iter().zip(&self.config.circuits) {
                ctx.upsert_device(device(id.clone(), ctx.instance(), circuit));
            }
            ctx.ready();
            let mut next = tokio::time::Instant::now();
            loop {
                tokio::select! {
                    command = ctx.next_command() => {
                        let Some(command) = command else { return Ok(()) };
                        command.reply(Err(moli_i18n::tr!("serveur.chauffage.lecture_seule")));
                    }
                    () = tokio::time::sleep_until(next) => {
                        let mut known = true;
                        for (id, circuit) in ids.iter().zip(&self.config.circuits) {
                            known &= self.refresh(ctx, id, circuit).await;
                        }
                        next = tokio::time::Instant::now() + if known { EVERY } else { RETRY };
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = r#"
outside = "vicare:pac/outside_temperature"

[[circuit]]
id = "etage"
name = "Étage"
device = "vicare:circuit0"
target = 20.0
rooms = ["z2m:a/temperature", "z2m:b/temperature"]
settle_days = 3
"#;

    fn parse(text: &str) -> Result<Config, String> {
        let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        config.check()?;
        Ok(config)
    }

    #[test]
    fn a_circuit_is_checked() {
        let config = parse(OK).unwrap();
        assert_eq!(config.heating_limit, 15.0);
        assert!(parse(&OK.replace("vicare:circuit0", "circuit0")).is_err());
        assert!(parse(&OK.replace("z2m:b/temperature", "b")).is_err());
        assert!(parse(&OK.replace("20.0", "35.0")).is_err());
        assert!(parse(&OK.replace("\"etage\"", "\"é tage\"")).is_err());
        assert!(parse(&OK.replace("settle_days = 3", "settle_days = 0")).is_err());
        let twice = format!("{OK}{}", &OK[OK.find("[[circuit]]").unwrap()..]);
        assert!(parse(&twice).is_err(), "duplicate id");
    }

    #[test]
    fn the_advice_reads_as_points() {
        let config = parse(OK).unwrap();
        let days: Vec<Day> = (0..6)
            .map(|i| Day {
                outside: f64::from(i) * 2.0,
                room: 21.0,
            })
            .collect();
        let a = advice::advise(&days, 20.0, 0.5, 0.0);
        let points = readings(&a, &config.circuits[0], 0.5, 0.0);
        let get = |k: &str| {
            points
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get("verdict"), Some(Value::from("changer")));
        assert_eq!(get("suggested_shift"), Some(Value::Float(-1.0)));
        assert_eq!(get("days"), Some(Value::Int(6)));
        // The shift alone moves, and more heating reads as « + ».
        let Some(Value::Text(message)) = get("message") else {
            panic!("no message")
        };
        assert!(!message.contains("serveur.chauffage"), "{message}");
        assert!(
            message.contains("-1") && !message.contains("0.5"),
            "{message}"
        );
        // Every point said is a point of the device.
        let instance = InstanceId::from(INSTANCE);
        let dev = device(
            DeviceId::new(&instance, "etage"),
            &instance,
            &config.circuits[0],
        );
        for (key, _) in &points {
            assert!(dev.point(key).is_some(), "{key}");
        }
    }
}
