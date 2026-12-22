use super::*;

/// A host-side auxiliary send between two logical playback buses.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaybackAuxSend {
    pub source_bus: String,
    pub destination_bus: String,
    /// Gain applied before the destination effect chain, in dB.
    pub gain_db: f64,
}

/// Identifies a host effect attached to a logical bus without carrying provider-specific settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaybackEffectRoute {
    pub bus_id: String,
    pub effect_id: String,
    #[serde(default = "default_effect_enabled")]
    pub enabled: bool,
}

pub(super) fn default_effect_enabled() -> bool {
    true
}

/// Host-neutral routing choices resolved after score playback events are generated.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PlaybackRoutingConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    #[serde(default = "default_master_bus")]
    pub master_bus: String,
    #[serde(default = "default_metronome_bus")]
    pub metronome_bus: String,
    /// Part-index routes, overridden by a matching stable instrument ID.
    #[serde(default)]
    pub part_buses: BTreeMap<usize, String>,
    #[serde(default)]
    pub instrument_buses: BTreeMap<String, String>,
    #[serde(default)]
    pub aux_sends: Vec<PlaybackAuxSend>,
    #[serde(default)]
    pub effect_routes: Vec<PlaybackEffectRoute>,
}

pub(super) fn default_master_bus() -> String {
    "master".into()
}

pub(super) fn default_metronome_bus() -> String {
    "metronome".into()
}

impl Default for PlaybackRoutingConfig {
    fn default() -> Self {
        Self {
            provider_identity: None,
            master_bus: default_master_bus(),
            metronome_bus: default_metronome_bus(),
            part_buses: BTreeMap::new(),
            instrument_buses: BTreeMap::new(),
            aux_sends: Vec::new(),
            effect_routes: Vec::new(),
        }
    }
}

/// One unique event source route in a [`PlaybackRoutingManifest`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct PlaybackBusRoute {
    pub part_index: usize,
    pub channel: u8,
    pub program: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument_id: Option<String>,
    pub is_metronome: bool,
    pub bus_id: String,
}

/// Deterministic logical routing graph for score playback events.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PlaybackRoutingManifest {
    pub contract_version: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    pub master_bus: String,
    pub metronome_bus: String,
    pub routes: Vec<PlaybackBusRoute>,
    pub aux_sends: Vec<PlaybackAuxSend>,
    pub effect_routes: Vec<PlaybackEffectRoute>,
}

/// Version of the host-neutral routing manifest contract.
pub const PLAYBACK_ROUTING_CONTRACT_VERSION: u16 = 1;

pub(super) fn valid_routing_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub(super) fn validate_playback_routing(
    config: &PlaybackRoutingConfig,
) -> Result<(), crate::Error> {
    if !valid_routing_id(&config.master_bus)
        || !valid_routing_id(&config.metronome_bus)
        || config.part_buses.values().any(|bus| !valid_routing_id(bus))
        || config
            .instrument_buses
            .values()
            .any(|bus| !valid_routing_id(bus))
        || config.aux_sends.len() > 64
        || config.effect_routes.len() > 128
    {
        return Err(crate::Error::InvalidPlaybackRouting);
    }
    for send in &config.aux_sends {
        if !valid_routing_id(&send.source_bus)
            || !valid_routing_id(&send.destination_bus)
            || !send.gain_db.is_finite()
            || !(-120.0..=24.0).contains(&send.gain_db)
        {
            return Err(crate::Error::InvalidPlaybackRouting);
        }
    }
    if config
        .effect_routes
        .iter()
        .any(|effect| !valid_routing_id(&effect.bus_id) || !valid_routing_id(&effect.effect_id))
    {
        return Err(crate::Error::InvalidPlaybackRouting);
    }
    Ok(())
}

/// Resolve a bounded, deterministic logical routing graph for a score schedule.
pub fn build_playback_routing_manifest(
    score: &Score,
    playback_options: &PlaybackOptions,
    config: &PlaybackRoutingConfig,
) -> Result<PlaybackRoutingManifest, crate::Error> {
    validate_playback_routing(config)?;
    let events = to_playback_events_bounded(score, playback_options)?;
    let mut routes = BTreeMap::new();
    for event in events {
        let bus_id = if event.is_metronome {
            config.metronome_bus.clone()
        } else if let Some(bus) = event
            .instrument_id
            .as_ref()
            .and_then(|instrument_id| config.instrument_buses.get(instrument_id))
        {
            bus.clone()
        } else if let Some(bus) = config.part_buses.get(&event.part_index) {
            bus.clone()
        } else {
            config.master_bus.clone()
        };
        let route = PlaybackBusRoute {
            part_index: event.part_index,
            channel: event.channel,
            program: event.program,
            instrument_id: event.instrument_id,
            is_metronome: event.is_metronome,
            bus_id,
        };
        routes.insert(route.clone(), route);
    }
    Ok(PlaybackRoutingManifest {
        contract_version: PLAYBACK_ROUTING_CONTRACT_VERSION,
        provider_identity: config.provider_identity.clone(),
        master_bus: config.master_bus.clone(),
        metronome_bus: config.metronome_bus.clone(),
        routes: routes.into_values().collect(),
        aux_sends: config.aux_sends.clone(),
        effect_routes: config.effect_routes.clone(),
    })
}
