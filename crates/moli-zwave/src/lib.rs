//! Z-Wave : la traduction du serveur zwave-js en appareils Moli.
//!
//! Cette couche ne parle à personne. Elle lit les messages d'un serveur
//! zwave-js-server ([`protocol`]) et les traduit en appareils et en valeurs
//! Moli ([`catalog`]) : un nœud de la maison devient un appareil, chacune de
//! ses valeurs lisibles un point, en lecture seule (sauf interrupteurs et variateurs, si le pilote a reçu l'ordre d'écrire). Le
//! pilote qui tiendra la connexion WebSocket viendra s'y brancher plus tard :
//! il poussera l'état de `start_listening` à [`devices_from_state`] (et
//! [`values_from_state`] pour les valeurs déjà lues) et les évènements
//! `value updated` à [`apply_event`].
//!
//! Seul [`Zwave`] ([`driver`]) touche au réseau : il tient la connexion
//! WebSocket. Il ne commande rien tant que `write` n'est pas activé dans sa configuration. Tout le reste
//! est pur, et c'est la condition pour l'éprouver sans matériel.

mod catalog;
mod driver;
mod protocol;

pub use catalog::{
    DeviceKey, DeviceSpec, PointKey, Update, WriteTarget, apply_event, availability_from_event,
    devices_from_state, enable_writes, set_value_command, values_from_state, write_targets,
};
pub use driver::{Config, Zwave};
pub use protocol::{
    DeviceConfig, Event, EventEnvelope, Message, Metadata, Node, ResultMessage, State, ValueEntry,
    ValueUpdate, VersionInfo,
};
