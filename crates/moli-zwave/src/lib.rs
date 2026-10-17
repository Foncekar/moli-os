//! Z-Wave : la traduction du serveur zwave-js en appareils Moli.
//!
//! Cette couche ne parle à personne. Elle lit les messages d'un serveur
//! zwave-js-server ([`protocol`]) et les traduit en appareils et en valeurs
//! Moli ([`catalog`]) : un nœud de la maison devient un appareil, chacune de
//! ses valeurs lisibles un point, en lecture seule dans cette version. Le
//! pilote qui tiendra la connexion WebSocket viendra s'y brancher plus tard :
//! il poussera l'état de `start_listening` à [`devices_from_state`] (et
//! [`values_from_state`] pour les valeurs déjà lues) et les évènements
//! `value updated` à [`apply_event`].
//!
//! Rien ici ne touche au réseau, n'écrit sur la Z-Wave ni ne parle à un tiers :
//! ces fonctions sont pures, et c'est la condition pour les éprouver sans
//! matériel.

mod catalog;
mod protocol;

pub use catalog::{
    DeviceKey, DeviceSpec, PointKey, Update, apply_event, devices_from_state, values_from_state,
};
pub use protocol::{
    DeviceConfig, Event, EventEnvelope, Message, Metadata, Node, ResultMessage, State, ValueEntry,
    ValueUpdate, VersionInfo,
};
