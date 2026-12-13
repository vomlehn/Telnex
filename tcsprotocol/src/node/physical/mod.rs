//! The physical model: the vehicle's physical components, which the simulator's
//! simulated devices measure and act on.
//!
//! The `physical` of the simulator file's `world` section, beside the simulated
//! devices that are joined to it; the world also states its `ambient_temp`,
//! the one temperature every thermal mass's surroundings are about: see
//! [`WorldSection`]. It was once a file of its own, named by the simulator
//! file, so that one vehicle could be shared by several configurations of its
//! devices; but a model in another file is a second file to find, to keep and
//! to send with the first, and a simulated device's `connects` names a
//! terminal that only the other file says is there. One file says the whole of
//! what tcs-sim simulates. A simulator file that still names a model, and a
//! model written as a file of its own, are refused, told where it goes now: see
//! [`crate::sim_reshaped`].
//!
//! # What it holds
//!
//! Its components, grouped by type as a configuration groups its nodes, and
//! the connections between them, as a configuration holds links:
//!
//! ```yaml
//! world:
//!   ambient_temp: "283.15 K"
//!   physical:
//!     components:
//!       - type heater:
//!           - component: heater_1
//!             power: "60 W"
//!             voltage: "28 V"
//!       - type thermal_mass:
//!           - component: zone
//!             time_constant: "50 s"
//!             capacity: "20 J/K"
//!     connections:
//!       - from: heater_1.heat
//!         to: zone.heat
//! ```
//!
//! Nothing in it is in an order that means anything: not the types, not the
//! components of one, and not the connections. The components are held in
//! name order and the connections in the order of the terminals they join,
//! by name, so that the world made of a model, and every tie in it, is the
//! same however the file is written: see [`Model`].
//!
//! Each type is a simple part, simulated alone, with its own words for what
//! goes in and comes out: a heater is switched `on` and gives out `heat`; a
//! zone takes `heat` and has a `temperature`. A vehicle is made of them by
//! joining them, rather than by a type that is a whole thermostat, so that a
//! part is written once and a different vehicle is a different set of
//! connections. Each type's terminals are fixed, in its own module, each
//! with its direction and its kind -- a value in a unit, or a decision -- and
//! a connection joins an output to an input of the same kind: see
//! [`terminal`].
//!
//! A simulated device elsewhere in the simulator file is joined to a terminal
//! by naming it, `connects: zone.temperature`: a sensor reports an output, and
//! a device the vehicle drives drives an input. This section says only what
//! the world is.
//!
//! # Its figures
//!
//! Each written with its unit, which is checked: see [`setting`].
//!
//! YAML only. A model is written by hand or by a tool that writes YAML, and
//! a second spelling would be a second thing to keep the same as the first:
//! a simulator file written in XML has no `world`.
//!
//! [`Model`]: crate::node::physical::Model
//! [`WorldSection`]: crate::node::physical::WorldSection
//! [`setting`]: crate::node::physical::setting
//! [`terminal`]: crate::node::physical::terminal

pub mod battery;
pub mod bodies;
pub mod body;
pub mod bus;
pub mod coating;
pub mod engine;
pub mod grouped;
pub mod heater;
pub mod joystick_3_4;
pub mod lander;
pub mod load;
pub mod provisional;
pub mod setting;
pub mod solar_array;
pub mod structure;

/// How often a heater's or a load's supply is taken afresh, in simulated
/// seconds: what follows it is held between, as a staircase, at moments
/// the run fixes and not when the world is asked, so that a reading is the
/// same however often it is taken. See "Devices the model can stop" in
/// `docs/tcs-sim-design.rst`.
pub const SUPPLY_STEP: f64 = 1.0;
pub mod bar_graph;
pub mod constant;
pub mod indicator_light;
pub mod selector_switch;
pub mod slider;
pub mod sun;
pub mod surface;
pub mod terminal;
pub mod thermal_link;
pub mod thermal_mass;
pub mod toggle_switch;
pub mod typed;

use std::collections::BTreeMap;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::error::TcsResult;
use crate::verify::About;
pub use setting::Wander;
use terminal::{At, Direction, Terminal};

/// Every component type a physical model may hold, by the name a file writes
/// after `type` in the entry its components are grouped under. The one list
/// of them.
pub const TYPES: &[&str] = &[
    "heater",
    "thermal_mass",
    "sun",
    "solar_array",
    "load",
    "bus",
    "battery",
    "engine",
    "body",
    "lander",
    "joystick_3_4",
    "thermal_link",
    "surface",
    "structure",
    "toggle_switch",
    "selector_switch",
    "constant",
    "slider",
    "indicator_light",
    "bar_graph",
];

/// The simulator file's `world` section, as it reads -- see
/// [`crate::sim_handler::yaml`] -- the vehicle's physical, and the
/// temperature its surroundings are about.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldSection {
    /// The temperature every thermal mass's surroundings are about, in
    /// kelvin: `"288.15 K"`. One for the world, because a vehicle's zones
    /// are in one set of surroundings; each zone says how they vary about
    /// it, by its `swing` and its `wander`. Required where there is a
    /// thermal mass.
    ///
    /// Fixed, and not a figure that follows the vehicle's setpoint: a zone
    /// whose surroundings tracked the setpoint could never be driven away
    /// from it, and commanding the setpoint from the ground would then show
    /// nothing at all.
    pub ambient_temp: Option<String>,
    /// The components and their connections.
    pub physical: PhysicalSection,
}

/// A physical model, as the `physical` of the `world` section reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhysicalSection {
    /// Its components, in name order, whatever order the file writes them
    /// in: see [`grouped`].
    pub components: Vec<Component>,
    /// How its components are joined, each an output to an input.
    pub connections: Vec<Connection>,
}

/// One component of a physical model, of one of the [`TYPES`], as a file
/// names it.
///
/// Read by [`grouped`], the type being the entry's it is written under, and
/// written out with its type beside it for the simulator file's digest: see
/// [`crate::config_digest::interpretation_of_simulator`].
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type")]
pub enum Component {
    #[serde(rename = "heater")]
    Heater(heater::Heater),
    #[serde(rename = "thermal_mass")]
    ThermalMass(thermal_mass::ThermalMass),
    #[serde(rename = "sun")]
    Sun(sun::Sun),
    #[serde(rename = "solar_array")]
    SolarArray(solar_array::SolarArray),
    #[serde(rename = "load")]
    Load(load::Load),
    #[serde(rename = "bus")]
    Bus(bus::Bus),
    #[serde(rename = "battery")]
    Battery(battery::Battery),
    #[serde(rename = "engine")]
    Engine(engine::Engine),
    #[serde(rename = "body")]
    Body(body::Body),
    #[serde(rename = "lander")]
    Lander(lander::Lander),
    #[serde(rename = "joystick_3_4")]
    Joystick34(joystick_3_4::Joystick34),
    #[serde(rename = "thermal_link")]
    ThermalLink(thermal_link::ThermalLink),
    #[serde(rename = "surface")]
    Surface(surface::Surface),
    #[serde(rename = "structure")]
    Structure(structure::Structure),
    #[serde(rename = "toggle_switch")]
    ToggleSwitch(toggle_switch::ToggleSwitch),
    #[serde(rename = "selector_switch")]
    SelectorSwitch(selector_switch::SelectorSwitch),
    #[serde(rename = "constant")]
    Constant(constant::Constant),
    /// A slider: a value set by hand between a least and a most.
    #[serde(rename = "slider")]
    Slider(slider::Slider),
    /// An indicator light: lit while its input is true.
    #[serde(rename = "indicator_light")]
    IndicatorLight(indicator_light::IndicatorLight),
    /// A bar graph: a bar filled as far as its input goes.
    #[serde(rename = "bar_graph")]
    BarGraph(bar_graph::BarGraph),
    /// What a thermal mass was called before it was renamed. Read only to
    /// be refused, saying what it is now: see [`ZONE_IS_A_MASS`].
    #[serde(rename = "thermal_zone")]
    ThermalZone(Moved),
}

/// A component of a type there is no longer, read only to be refused.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Moved {
    #[serde(rename = "component")]
    pub name: String,
    #[serde(flatten, skip_serializing)]
    pub rest: BTreeMap<String, IgnoredAny>,
}

/// Where a problem with the connections is reported: the `connections` of
/// the simulator file's `world: physical:`.
pub const CONNECTIONS: &str = "world.physical.connections";

/// Where a problem with the world's `ambient_temp` is reported.
pub const AMBIENT: &str = "world.ambient_temp";

/// What a model with a `thermal_mass` is told: the type's old name.
pub const ZONE_IS_A_MASS: &str = "thermal_mass is now called thermal_mass: \
    write the entry as `- type thermal_mass:`, with the same settings and \
    the same terminals, heat and temperature";

/// A connection between two components, as a file writes it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// An output: `heater_1.heat`.
    pub from: String,
    /// An input: `zone.heat`.
    pub to: String,
}

impl Component {
    /// Its terminals, as its own settings make them: a toggle switch's, a
    /// constant's, a slider's and a bar graph's carrying the type it states,
    /// and a selector switch's outputs named by its positions, which its
    /// type alone does not know (see [`terminals_of`]).
    ///
    /// # Returns
    ///
    /// Its terminals; its type's where its settings do not read, as while
    /// it is being written, the reader saying what is wrong with them.
    pub fn terminals(&self) -> Vec<Terminal> {
        let what = match self {
            Component::ToggleSwitch(e) => {
                e.resolve().map(Resolution::ToggleSwitch)
            }
            Component::SelectorSwitch(e) => {
                e.resolve().map(Resolution::SelectorSwitch)
            }
            Component::Constant(e) => e.resolve().map(Resolution::Constant),
            Component::Slider(e) => e.resolve().map(Resolution::Slider),
            Component::BarGraph(e) => e.resolve().map(Resolution::BarGraph),
            // Every other type's terminals are its type's.
            _ => Err(String::new()),
        };
        what.map_or_else(
            |_| {
                terminals_of(self.type_name())
                    .map(<[_]>::to_vec)
                    .unwrap_or_default()
            },
            |what| what.terminals().to_vec(),
        )
    }

    /// The thermal mass its heat goes to, where it states one: see
    /// `docs/tcs-sim-design.rst`, "The spacecraft's structure".
    ///
    /// # Returns
    ///
    /// The mass's name, as the file writes it.
    pub fn at(&self) -> Option<&str> {
        match self {
            Component::Heater(e) => e.at.as_deref(),
            Component::Load(e) => e.at.as_deref(),
            Component::SolarArray(e) => e.at.as_deref(),
            Component::Battery(e) => e.at.as_deref(),
            _ => None,
        }
        .map(str::trim)
    }

    /// What it is called.
    ///
    /// # Returns
    ///
    /// Its name, as the file writes it.
    pub fn name(&self) -> &str {
        match self {
            Component::Heater(e) => &e.name,
            Component::ThermalMass(e) => &e.name,
            Component::Sun(e) => &e.name,
            Component::SolarArray(e) => &e.name,
            Component::Load(e) => &e.name,
            Component::Bus(e) => &e.name,
            Component::Battery(e) => &e.name,
            Component::Engine(e) => &e.name,
            Component::Body(e) => &e.name,
            Component::Lander(e) => &e.name,
            Component::Joystick34(e) => &e.name,
            Component::ThermalLink(e) => &e.name,
            Component::Surface(e) => &e.name,
            Component::Structure(e) => &e.name,
            Component::ToggleSwitch(e) => &e.name,
            Component::SelectorSwitch(e) => &e.name,
            Component::Constant(e) => &e.name,
            Component::Slider(e) => &e.name,
            Component::IndicatorLight(e) => &e.name,
            Component::BarGraph(e) => &e.name,
            Component::ThermalZone(e) => &e.name,
        }
    }

    /// The type a file writes it as.
    ///
    /// # Returns
    ///
    /// Its type, as a file writes it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Component::Heater(_) => "heater",
            Component::ThermalMass(_) => "thermal_mass",
            Component::Sun(_) => "sun",
            Component::SolarArray(_) => "solar_array",
            Component::Load(_) => "load",
            Component::Bus(_) => "bus",
            Component::Battery(_) => "battery",
            Component::Engine(_) => "engine",
            Component::Body(_) => "body",
            Component::Lander(_) => "lander",
            Component::Joystick34(_) => "joystick_3_4",
            Component::ThermalLink(_) => "thermal_link",
            Component::Surface(_) => "surface",
            Component::Structure(_) => "structure",
            Component::ToggleSwitch(_) => "toggle_switch",
            Component::SelectorSwitch(_) => "selector_switch",
            Component::Constant(_) => "constant",
            Component::Slider(_) => "slider",
            Component::IndicatorLight(_) => "indicator_light",
            Component::BarGraph(_) => "bar_graph",
            Component::ThermalZone(_) => "thermal_zone",
        }
    }

    /// What it uses of the experimental and provisional parts of the
    /// model, each in words: see [`provisional`].
    ///
    /// # Returns
    ///
    /// Them, empty for a component that uses none.
    pub fn provisional(&self) -> Vec<String> {
        let mut used = Vec::new();
        if self.at().is_some() {
            used.push(format!("{}'s at", self.type_name()));
        }
        used.extend(match self {
            Component::Sun(sun) => sun.provisional(),
            Component::Load(load) if load.follows_supply() => {
                vec!["a load's law".to_string()]
            }
            Component::ThermalMass(mass) if mass.time_constant.is_none() => {
                vec!["a thermal_mass with no time_constant".to_string()]
            }
            Component::ThermalLink(_) => vec!["a thermal_link".to_string()],
            Component::Surface(_) => vec!["a surface".to_string()],
            Component::Structure(_) => vec!["a structure".to_string()],
            _ => Vec::new(),
        });
        used
    }
}

/// The settings a component of a type states, the `component` naming it
/// apart: the one list for each, from which an editor builds a component's
/// form.
///
/// # Arguments
///
/// * `type_name` - The type, as a file writes it.
///
/// # Returns
///
/// Its settings, or `None` for a type that is not one of the [`TYPES`].
pub fn settings_of(type_name: &str) -> Option<&'static [&'static str]> {
    match type_name {
        "heater" => Some(heater::SETTINGS),
        "thermal_mass" => Some(thermal_mass::SETTINGS),
        "sun" => Some(sun::SETTINGS),
        "solar_array" => Some(solar_array::SETTINGS),
        "load" => Some(load::SETTINGS),
        "bus" => Some(bus::SETTINGS),
        "battery" => Some(battery::SETTINGS),
        "engine" => Some(engine::SETTINGS),
        "body" => Some(body::SETTINGS),
        "lander" => Some(lander::SETTINGS),
        "joystick_3_4" => Some(joystick_3_4::SETTINGS),
        "thermal_link" => Some(thermal_link::SETTINGS),
        "surface" => Some(surface::SETTINGS),
        "structure" => Some(structure::SETTINGS),
        "toggle_switch" => Some(toggle_switch::SETTINGS),
        "selector_switch" => Some(selector_switch::SETTINGS),
        "constant" => Some(constant::SETTINGS),
        "slider" => Some(slider::SETTINGS),
        "indicator_light" => Some(indicator_light::SETTINGS),
        "bar_graph" => Some(bar_graph::SETTINGS),
        _ => None,
    }
}

/// The terminals of a component of a type.
///
/// # Arguments
///
/// * `type_name` - The type, as a file writes it.
///
/// # Returns
///
/// Its terminals, or `None` for a type that is not one of the [`TYPES`].
pub fn terminals_of(type_name: &str) -> Option<&'static [Terminal]> {
    match type_name {
        "heater" => Some(heater::TERMINALS),
        "thermal_mass" => Some(thermal_mass::TERMINALS),
        "sun" => Some(sun::TERMINALS),
        "solar_array" => Some(solar_array::TERMINALS),
        "load" => Some(load::TERMINALS),
        "bus" => Some(bus::TERMINALS),
        "battery" => Some(battery::TERMINALS),
        "engine" => Some(engine::TERMINALS),
        "body" => Some(body::TERMINALS),
        "lander" => Some(lander::TERMINALS),
        "joystick_3_4" => Some(joystick_3_4::TERMINALS),
        "thermal_link" => Some(thermal_link::TERMINALS),
        "surface" => Some(surface::TERMINALS),
        "structure" => Some(structure::TERMINALS),
        "toggle_switch" => Some(toggle_switch::TERMINALS),
        "selector_switch" => Some(selector_switch::TERMINALS),
        "constant" => Some(constant::TERMINALS),
        "slider" => Some(slider::TERMINALS),
        "indicator_light" => Some(indicator_light::TERMINALS),
        "bar_graph" => Some(bar_graph::TERMINALS),
        _ => None,
    }
}

/// Something wrong with a physical model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalProblem {
    /// The component it is about, or `None` for one about the connections
    /// or the world's `ambient_temp`.
    pub component: Option<String>,
    /// Whether it is about the world's `ambient_temp`.
    pub ambient: bool,
    /// What is wrong.
    pub why: String,
}

impl PhysicalProblem {
    /// Makes a problem with a component.
    ///
    /// # Arguments
    ///
    /// * `component` - The component's name.
    /// * `why`       - What is wrong.
    ///
    /// # Returns
    ///
    /// The problem.
    pub fn of(component: &str, why: impl Into<String>) -> PhysicalProblem {
        PhysicalProblem {
            component: Some(component.to_string()),
            ambient: false,
            why: why.into(),
        }
    }

    /// Makes a problem with the world's `ambient_temp`.
    ///
    /// # Arguments
    ///
    /// * `why` - What is wrong.
    ///
    /// # Returns
    ///
    /// The problem.
    fn of_ambient(why: impl Into<String>) -> PhysicalProblem {
        PhysicalProblem {
            component: None,
            ambient: true,
            why: why.into(),
        }
    }

    /// Makes a problem with the connections.
    ///
    /// # Arguments
    ///
    /// * `why` - What is wrong.
    ///
    /// # Returns
    ///
    /// The problem.
    fn joining(why: impl Into<String>) -> PhysicalProblem {
        PhysicalProblem {
            component: None,
            ambient: false,
            why: why.into(),
        }
    }

    /// What it is about, which is how the line it belongs to is found in
    /// the simulator file.
    ///
    /// # Returns
    ///
    /// Its component, the connections or the world's `ambient_temp`.
    pub fn about(&self) -> About {
        match &self.component {
            Some(name) => About::PhysicalComponent(name.clone()),
            None if self.ambient => About::Section(AMBIENT),
            None => About::Section(CONNECTIONS),
        }
    }
}

impl std::fmt::Display for PhysicalProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.component {
            Some(name) => {
                write!(f, "physical component \"{name}\": {}", self.why)
            }
            None if self.ambient => {
                write!(f, "world ambient_temp: {}", self.why)
            }
            None => write!(f, "physical connections: {}", self.why),
        }
    }
}

/// A physical model with every figure read and every connection found.
///
/// In one order, whatever order its file is written in: the components by
/// name, so that a component's place -- by which the world holds it, and by
/// which two of its events due at one moment are taken -- is its place among
/// the names; and the connections by the names of the terminals they join,
/// from and then to, so that what is summed at an input is summed in one
/// order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// Its components, in name order.
    pub components: Vec<Resolved>,
    /// Its connections, each from an output to an input, in the order of
    /// the names of the terminals they join.
    pub connections: Vec<Joined>,
}

/// One component with its figures read.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub name: String,
    pub what: Resolution,
}

/// What a component is, with its figures read.
#[derive(Debug, Clone, PartialEq)]
pub enum Resolution {
    Heater(heater::Resolved),
    ThermalMass(thermal_mass::Resolved),
    Sun(sun::Resolved),
    SolarArray(solar_array::Resolved),
    Load(load::Resolved),
    /// A bus has no figures: it is its connections.
    Bus,
    Battery(battery::Resolved),
    Engine(engine::Resolved),
    Body(body::Resolved),
    Lander(lander::Resolved),
    /// A joystick has no figures: it is set by hand.
    Joystick34,
    ThermalLink(thermal_link::Resolved),
    Surface(surface::Resolved),
    /// A toggle switch: its type, its off value and where it starts.
    ToggleSwitch(toggle_switch::Resolved),
    /// A selector switch: its type, its positions and where it starts.
    SelectorSwitch(selector_switch::Resolved),
    /// A constant: its type and its value.
    Constant(constant::Resolved),
    /// A slider: its type, its range, its steps and where it starts.
    Slider(slider::Resolved),
    /// An indicator light: its colour.
    IndicatorLight(indicator_light::Resolved),
    /// A bar graph: its type and its range.
    BarGraph(bar_graph::Resolved),
}

impl Resolution {
    /// The type a file writes it as.
    ///
    /// # Returns
    ///
    /// Its type, as a file writes it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Resolution::Heater(_) => "heater",
            Resolution::ThermalMass(_) => "thermal_mass",
            Resolution::Sun(_) => "sun",
            Resolution::SolarArray(_) => "solar_array",
            Resolution::Load(_) => "load",
            Resolution::Bus => "bus",
            Resolution::Battery(_) => "battery",
            Resolution::Engine(_) => "engine",
            Resolution::Body(_) => "body",
            Resolution::Lander(_) => "lander",
            Resolution::Joystick34 => "joystick_3_4",
            Resolution::ThermalLink(_) => "thermal_link",
            Resolution::Surface(_) => "surface",
            Resolution::ToggleSwitch(_) => "toggle_switch",
            Resolution::SelectorSwitch(_) => "selector_switch",
            Resolution::Constant(_) => "constant",
            Resolution::Slider(_) => "slider",
            Resolution::IndicatorLight(_) => "indicator_light",
            Resolution::BarGraph(_) => "bar_graph",
        }
    }

    /// What is wrong with joining something to one of its terminals, where
    /// its type has a rule about that: see
    /// [`thermal_mass::Resolved::unpowered`].
    ///
    /// # Arguments
    ///
    /// * `terminal` - The terminal joined, by name.
    ///
    /// # Returns
    ///
    /// What to say, or `None`.
    pub fn joined_wrongly(&self, terminal: &str) -> Option<String> {
        match self {
            Resolution::ThermalMass(zone) => zone.unpowered(terminal),
            Resolution::Sun(sun) => sun.unlevel(terminal),
            _ => None,
        }
    }

    /// Its terminals, in its type's order.
    ///
    /// # Returns
    ///
    /// Its type's terminals.
    pub fn terminals(&self) -> &[Terminal] {
        match self {
            Resolution::Heater(_) => heater::TERMINALS,
            Resolution::ThermalMass(_) => thermal_mass::TERMINALS,
            Resolution::Sun(_) => sun::TERMINALS,
            Resolution::SolarArray(_) => solar_array::TERMINALS,
            Resolution::Load(_) => load::TERMINALS,
            Resolution::Bus => bus::TERMINALS,
            Resolution::Battery(_) => battery::TERMINALS,
            Resolution::Engine(_) => engine::TERMINALS,
            Resolution::Body(_) => body::TERMINALS,
            Resolution::Lander(_) => lander::TERMINALS,
            Resolution::Joystick34 => joystick_3_4::TERMINALS,
            Resolution::ThermalLink(_) => thermal_link::TERMINALS,
            Resolution::Surface(_) => surface::TERMINALS,
            Resolution::ToggleSwitch(e) => {
                toggle_switch::terminals(e.value_type)
            }
            Resolution::SelectorSwitch(e) => &e.terminals,
            Resolution::Constant(e) => constant::terminals(e.value_type),
            Resolution::Slider(e) => slider::terminals(e.value_type),
            Resolution::IndicatorLight(_) => indicator_light::TERMINALS,
            Resolution::BarGraph(e) => bar_graph::terminals(e.value_type),
        }
    }

    /// The other components it names by a setting rather than joins by a
    /// connection: a link's two masses, a surface's mass and sun. Each is
    /// joined to it as much as by a connection.
    ///
    /// # Returns
    ///
    /// Their names; none for most types.
    pub fn names(&self) -> Vec<&str> {
        match self {
            Resolution::ThermalLink(link) => {
                link.between.iter().map(String::as_str).collect()
            }
            Resolution::Surface(surface) => {
                std::iter::once(surface.at.as_str())
                    .chain(surface.sun.as_deref())
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// A terminal of a model, by place: which component, and which of its type's
/// terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub component: usize,
    pub terminal: usize,
}

/// A connection of a model, from an output to an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Joined {
    pub from: Place,
    pub to: Place,
}

impl Model {
    /// Finds a terminal a file names.
    ///
    /// # Arguments
    ///
    /// * `at` - The component and terminal, as named.
    ///
    /// # Returns
    ///
    /// Where it is, and what it is.
    ///
    /// # Errors
    ///
    /// A message naming what there is, for a component the model has not or
    /// a terminal its type has not.
    pub fn find(&self, at: &At) -> Result<(Place, Terminal), String> {
        let Some(component) =
            self.components.iter().position(|e| e.name == at.component)
        else {
            let every: Vec<&str> =
                self.components.iter().map(|e| e.name.as_str()).collect();
            return Err(format!(
                "{at}: the physical model has no component \"{}\"; it has {}",
                at.component,
                if every.is_empty() {
                    "none".to_string()
                } else {
                    every.join(", ")
                }
            ));
        };
        let what = &self.components[component].what;
        let terminals = what.terminals();
        let Some(terminal) =
            terminals.iter().position(|t| t.name == at.terminal)
        else {
            let every: Vec<&str> = terminals.iter().map(|t| t.name).collect();
            return Err(format!(
                "{at}: a {} has no terminal \"{}\"; it has {}",
                what.type_name(),
                at.terminal,
                every.join(", ")
            ));
        };
        Ok((
            Place {
                component,
                terminal,
            },
            terminals[terminal],
        ))
    }

    /// Says what a terminal is.
    ///
    /// # Arguments
    ///
    /// * `place` - A terminal of this model.
    ///
    /// # Returns
    ///
    /// Its component's name and its own, joined as a file writes them.
    pub fn name_of(&self, place: Place) -> String {
        let component = &self.components[place.component];
        format!(
            "{}.{}",
            component.name,
            component.what.terminals()[place.terminal].name
        )
    }
}

impl WorldSection {
    /// Reads a world section from its text, as it would stand alone:
    /// `ambient_temp:` and `physical:` at the left margin. For a test, or a
    /// document's example; a program reads the section with the rest of its
    /// simulator file.
    ///
    /// # Arguments
    ///
    /// * `text` - The section's value, as YAML.
    ///
    /// # Returns
    ///
    /// The world.
    ///
    /// # Errors
    ///
    /// What the YAML reader says, at the section's own line and column.
    pub fn parse(text: &str) -> TcsResult<WorldSection> {
        // Read by the reader a simulator file's world is read with, so that
        // the two refuse alike.
        let world = crate::sim_handler::yaml::parse_world(
            text,
            &mut crate::sim_handler::yaml::Tree,
        )?;
        Ok(world.unwrap_or_default())
    }

    /// Reads every figure and finds every connection.
    ///
    /// # Returns
    ///
    /// The model.
    ///
    /// # Errors
    ///
    /// The first of [`WorldSection::problems`].
    pub fn resolve(&self) -> Result<Model, PhysicalProblem> {
        let (model, mut problems) = self.built();
        if problems.is_empty() {
            Ok(model)
        } else {
            Err(problems.remove(0))
        }
    }

    /// Everything wrong with the world as it stands alone: an
    /// `ambient_temp` that does not read, or is not stated where a thermal
    /// zone needs it; a component whose figures do not read, two of one
    /// name; a connection that names no terminal, joins two outputs or two
    /// inputs, joins a value in one unit to an input in another, or is a
    /// second output on an input that takes one.
    ///
    /// What the simulated devices are joined to is the rest of the simulator
    /// file's, and checked there: see
    /// `crate::sim_config::SimConfigFile::physical`.
    ///
    /// # Returns
    ///
    /// Each problem: the ambient temperature's, then the components', in
    /// name order, then the connections'.
    pub fn problems(&self) -> Vec<PhysicalProblem> {
        self.built().1
    }

    /// What the world uses of the experimental and provisional parts of the
    /// model, by component, in name order: what a program allowed them by
    /// its `--provisional-physical` says it uses. See [`provisional`].
    ///
    /// # Returns
    ///
    /// Each component that uses one, by name, with what it uses, in words.
    pub fn provisional(&self) -> Vec<(String, Vec<String>)> {
        let mut used: Vec<(String, Vec<String>)> = self
            .physical
            .components
            .iter()
            .map(|c| {
                let mut what = c.provisional();
                // A heater's supply is a connection, not a setting of its
                // own: one joined to it.
                if matches!(c, Component::Heater(_))
                    && self.physical.connections.iter().any(|joined| {
                        joined.to == format!("{}.supply", c.name())
                    })
                {
                    what.push("a heater's supply".to_string());
                }
                (c.name().to_string(), what)
            })
            .filter(|(_, what)| !what.is_empty())
            .collect();
        used.sort();
        used
    }

    /// The world's ambient temperature, in kelvin: what tcs-moc draws its
    /// zones' readings against, the vehicle sending nothing of it.
    ///
    /// # Returns
    ///
    /// The temperature, or `None` where it is not stated or does not read;
    /// [`WorldSection::problems`] says which.
    pub fn ambient(&self) -> Option<f64> {
        self.ambient_said().and_then(Result::ok)
    }

    /// The world's ambient temperature as it reads: the one place
    /// `ambient_temp` is read.
    ///
    /// # Returns
    ///
    /// The temperature in kelvin, or why it does not read; `None` where it
    /// is not stated.
    fn ambient_said(&self) -> Option<Result<f64, String>> {
        self.ambient_temp
            .as_deref()
            .map(|said| setting::quantity("ambient_temp", said, Some("K")))
    }

    /// The model as far as it reads, and what is wrong with it.
    ///
    /// # Returns
    ///
    /// Every component that read and every connection found, and each
    /// problem.
    fn built(&self) -> (Model, Vec<PhysicalProblem>) {
        let mut problems = Vec::new();
        let mut model = Model::default();
        // Only a mass that loses heat to surroundings of its own needs them
        // to be about something.
        let zones = self.physical.components.iter().any(|c| {
            matches!(c, Component::ThermalMass(m) if m.time_constant.is_some())
        });
        let ambient = match self.ambient_said() {
            Some(Ok(kelvin)) => Some(kelvin),
            Some(Err(why)) => {
                problems.push(PhysicalProblem::of_ambient(why));
                None
            }
            None if zones => {
                problems.push(PhysicalProblem::of_ambient(
                    "it is not stated, and a thermal_mass's surroundings are \
                     about it: state it under world:, as ambient_temp: \
                     \"288.15 K\"",
                ));
                None
            }
            None => None,
        };
        // By name, as [`grouped`] holds them already: a model made some
        // other way is in one order too.
        let mut components: Vec<&Component> =
            self.physical.components.iter().collect();
        components.sort_by(|a, b| a.name().cmp(b.name()));
        for component in components {
            let name = component.name();
            if name.trim().is_empty() || name.contains('.') {
                problems.push(PhysicalProblem::of(
                    name,
                    "a name is not empty and has no dot in it: a terminal is \
                     written as the name, a dot and the terminal's",
                ));
                continue;
            }
            if model.components.iter().any(|e| e.name == name) {
                problems.push(PhysicalProblem::of(
                    name,
                    "two components have this name, and a connection or a \
                     simulated device names one",
                ));
                continue;
            }
            // Refused first where the program was not given the flag: a
            // reading of the rest would be a check of something the user
            // has not said they will rely on.
            if !provisional::allowed() {
                let used = component.provisional();
                if !used.is_empty() {
                    for what in used {
                        problems.push(PhysicalProblem::of(
                            name,
                            provisional::refused(&what),
                        ));
                    }
                    continue;
                }
            }
            let what = match component {
                Component::Heater(e) => e.resolve().map(Resolution::Heater),
                // A zone with no ambient temperature to be about has been
                // refused for that already, once, at the world.
                Component::ThermalMass(e) => match ambient {
                    None if e.time_constant.is_some() => continue,
                    ambient => e.resolve(ambient).map(Resolution::ThermalMass),
                },
                Component::Sun(e) => e.resolve().map(Resolution::Sun),
                Component::SolarArray(e) => {
                    e.resolve().map(Resolution::SolarArray)
                }
                Component::Load(e) => e.resolve().map(Resolution::Load),
                Component::Bus(_) => Ok(Resolution::Bus),
                Component::Battery(e) => e.resolve().map(Resolution::Battery),
                Component::Engine(e) => e.resolve().map(Resolution::Engine),
                Component::Body(e) => e.resolve().map(Resolution::Body),
                Component::Lander(e) => e.resolve().map(Resolution::Lander),
                Component::Joystick34(_) => Ok(Resolution::Joystick34),
                Component::ThermalLink(e) => {
                    e.resolve().map(Resolution::ThermalLink)
                }
                Component::Surface(e) => e.resolve().map(Resolution::Surface),
                Component::ToggleSwitch(e) => {
                    e.resolve().map(Resolution::ToggleSwitch)
                }
                Component::SelectorSwitch(e) => {
                    e.resolve().map(Resolution::SelectorSwitch)
                }
                Component::Constant(e) => e.resolve().map(Resolution::Constant),
                Component::Slider(e) => e.resolve().map(Resolution::Slider),
                Component::IndicatorLight(e) => {
                    e.resolve().map(Resolution::IndicatorLight)
                }
                Component::BarGraph(e) => e.resolve().map(Resolution::BarGraph),
                // Not a component of the world itself but the masses,
                // surfaces and links it is made of, each named apart.
                Component::Structure(e) => {
                    match e.resolve().and_then(|figures| {
                        structure::parts(name, &figures, ambient)
                    }) {
                        Ok(parts) => {
                            model.components.extend(
                                parts.into_iter().map(|(name, what)| {
                                    Resolved { name, what }
                                }),
                            );
                        }
                        Err(why) => {
                            problems.push(PhysicalProblem::of(name, why));
                        }
                    }
                    continue;
                }
                Component::ThermalZone(_) => Err(ZONE_IS_A_MASS.to_string()),
            };
            match what {
                Ok(what) => model.components.push(Resolved {
                    name: name.to_string(),
                    what,
                }),
                Err(why) => problems.push(PhysicalProblem::of(name, why)),
            }
        }

        // A structure's parts are named after it, so they sort among the
        // rest by name as every component does.
        model.components.sort_by(|a, b| a.name.cmp(&b.name));

        // The connections only where every component read: one naming a
        // component that did not would be reported as naming nothing, which
        // is the wrong fault.
        if !problems.is_empty() {
            return (model, problems);
        }
        problems.extend(misnamed(&model));
        for connection in &self.physical.connections {
            match joined(&model, connection) {
                Ok(joined) => model.connections.push(joined),
                Err(why) => problems.push(PhysicalProblem::joining(why)),
            }
        }
        problems.extend(placed(&self.physical.components, &mut model));
        problems.extend(supplied(&model));
        problems
            .extend(crowded(&model).into_iter().map(PhysicalProblem::joining));
        // In the order of what they join, by name, and not as the file lists
        // them: an input that sums is given its outputs in this order.
        let mut connections = std::mem::take(&mut model.connections);
        connections.sort_by_cached_key(|c| {
            (model.name_of(c.from), model.name_of(c.to))
        });
        model.connections = connections;
        (model, problems)
    }
}

/// Joins each component stating `at` to the mass it names: its `heat` to
/// the mass's, as a connection written by hand would. What is wrong is
/// said at the component: a mass that is not a thermal mass, a `heat`
/// joined by hand as well, and a load or solar array whose `supply` is not
/// joined, whose heat, its current times that voltage, would be nought.
///
/// # Arguments
///
/// * `components` - The components as the file states them.
/// * `model`      - The model, its components read and its connections
///                  made, to which the joins are added.
///
/// # Returns
///
/// What is wrong.
fn placed(components: &[Component], model: &mut Model) -> Vec<PhysicalProblem> {
    let mut problems = Vec::new();
    for component in components {
        let Some(mass) = component.at() else { continue };
        let name = component.name();
        let is_mass = model.components.iter().find(|c| c.name == mass);
        match is_mass.map(|c| &c.what) {
            Some(Resolution::ThermalMass(_)) => {}
            Some(other) => {
                problems.push(PhysicalProblem::of(
                    name,
                    format!(
                        "at: {mass} is a {}, and at names the thermal_mass \
                         this one's heat goes to",
                        other.type_name()
                    ),
                ));
                continue;
            }
            None => {
                problems.push(PhysicalProblem::of(
                    name,
                    format!(
                        "at: the physical model has no component \"{mass}\""
                    ),
                ));
                continue;
            }
        }
        let connection = Connection {
            from: format!("{name}.heat"),
            to: format!("{mass}.heat"),
        };
        match joined(model, &connection) {
            Ok(joined) => model.connections.push(joined),
            Err(why) => problems.push(PhysicalProblem::of(
                name,
                format!(
                    "at: {why}: at joins its heat to {mass}'s, so leave out \
                     the connection written by hand"
                ),
            )),
        }
        if matches!(component, Component::Load(_) | Component::SolarArray(_)) {
            let supply = At {
                component: name.to_string(),
                terminal: "supply".to_string(),
            };
            let place = model.find(&supply).map(|(place, _)| place);
            let fed = place.is_ok_and(|place| {
                model.connections.iter().any(|c| c.to == place)
            });
            if !fed {
                problems.push(PhysicalProblem::of(
                    name,
                    format!(
                        "at: its heat on {mass} is its current times the \
                         voltage at its supply, and supply is not joined: \
                         join the battery's voltage to {name}.supply"
                    ),
                ));
            }
        }
    }
    problems
}

/// What is wrong with what is joined to a heater's or a load's supply: a
/// load whose current follows a supply with none joined, which would draw
/// nothing; and a heater stating a ripple with its supply joined, the two
/// each saying how its supply varies.
///
/// # Arguments
///
/// * `model` - The model, its connections made.
///
/// # Returns
///
/// What is wrong.
fn supplied(model: &Model) -> Vec<PhysicalProblem> {
    let joined = |n: usize| {
        let terminal = model.components[n]
            .what
            .terminals()
            .iter()
            .position(|t| t.name == "supply");
        terminal.is_some_and(|t| {
            model.connections.iter().any(|c| {
                c.to == Place {
                    component: n,
                    terminal: t,
                }
            })
        })
    };
    let mut problems = Vec::new();
    for (n, component) in model.components.iter().enumerate() {
        let why = match &component.what {
            Resolution::Load(load)
                if load.law != load::Law::Steady && !joined(n) =>
            {
                "law: its current follows the voltage at its supply, and \
                 supply is not joined: join the battery's voltage to it"
            }
            Resolution::Heater(_) if joined(n) && !provisional::allowed() => {
                problems.push(PhysicalProblem::of(
                    &component.name,
                    provisional::refused("a heater's supply"),
                ));
                continue;
            }
            Resolution::Heater(heater)
                if heater.supply.size > 0.0 && joined(n) =>
            {
                "ripple says how its supply varies, and so does the voltage \
                 joined to its supply: leave ripple out"
            }
            _ => continue,
        };
        problems.push(PhysicalProblem::of(&component.name, why));
    }
    problems
}

/// What is wrong with a structure's attitude, given the sun it names: the
/// attitudes that turn with an orbit need a sun in one, cruising is between
/// bodies, and landed is on a body's surface.
///
/// # Arguments
///
/// * `attitude` - The structure's attitude.
/// * `sun`      - The sun's name.
/// * `lit`      - The sun's figures.
///
/// # Returns
///
/// What is wrong, or `None`.
fn attitude_problem(
    attitude: surface::Attitude,
    sun: &str,
    lit: &sun::Resolved,
) -> Option<String> {
    use surface::Attitude;
    match attitude {
        Attitude::NadirPointing | Attitude::Inertial if lit.orbit.is_none() => {
            Some(format!(
                "this attitude turns with an orbit, and {sun} states no \
                 orbit round a body: state its body, altitude and beta"
            ))
        }
        Attitude::SunPointing if lit.surface.is_some() => Some(format!(
            "sun_pointing is in orbit or between bodies, and {sun} is on a \
             body's surface: use landed"
        )),
        Attitude::Cruise(_) if lit.orbit.is_some() || lit.surface.is_some() => {
            Some(format!(
                "cruise is between bodies, and {sun} is in an orbit or on a \
                 surface: state its distance alone"
            ))
        }
        Attitude::Landed if lit.surface.is_none() => Some(format!(
            "landed is on a body's surface, and {sun} states no latitude: \
             state its latitude"
        )),
        _ => None,
    }
}

/// What is wrong with what the links and the surfaces name: a link's ends
/// and a surface's mass not thermal masses, a surface's sun not a sun, and
/// a surface facing a way its sun has nothing to light: `level` with a sun
/// not on a body's surface, `nadir` with one not in an orbit it states.
///
/// # Arguments
///
/// * `model` - The model, with its components read.
///
/// # Returns
///
/// A problem for each, at the link or surface.
fn misnamed(model: &Model) -> Vec<PhysicalProblem> {
    let find = |name: &str| model.components.iter().find(|c| c.name == name);
    let mut problems = Vec::new();
    for component in &model.components {
        let masses: Vec<&str> = match &component.what {
            Resolution::ThermalLink(link) => {
                link.between.iter().map(String::as_str).collect()
            }
            Resolution::Surface(surface) => vec![surface.at.as_str()],
            _ => continue,
        };
        for mass in masses {
            match find(mass) {
                Some(Resolved {
                    what: Resolution::ThermalMass(_),
                    ..
                }) => {}
                Some(other) => problems.push(PhysicalProblem::of(
                    &component.name,
                    format!(
                        "{mass} is a {}, and heat is carried to and from a \
                         thermal_mass",
                        other.what.type_name()
                    ),
                )),
                None => problems.push(PhysicalProblem::of(
                    &component.name,
                    format!("the physical model has no component \"{mass}\""),
                )),
            }
        }
        let Resolution::Surface(surface) = &component.what else {
            continue;
        };
        let Some(sun) = &surface.sun else { continue };
        // A structure's six faces share its sun and its attitude, so what is
        // wrong with them is said once, at the structure.
        let at = match surface.facing {
            surface::Facing::Face(_, surface::Axis::PlusX) => component
                .name
                .split_once('.')
                .map_or(component.name.as_str(), |(structure, _)| structure),
            surface::Facing::Face(..) => continue,
            _ => component.name.as_str(),
        };
        let lit = match find(sun) {
            Some(Resolved {
                what: Resolution::Sun(lit),
                ..
            }) => lit,
            Some(other) => {
                problems.push(PhysicalProblem::of(
                    at,
                    format!(
                        "sun: {sun} is a {}, not a sun",
                        other.what.type_name()
                    ),
                ));
                continue;
            }
            None => {
                problems.push(PhysicalProblem::of(
                    at,
                    format!(
                        "sun: the physical model has no component \"{sun}\""
                    ),
                ));
                continue;
            }
        };
        let why = match surface.facing {
            surface::Facing::Level if lit.surface.is_none() => Some(format!(
                "facing level is a face lying on a body's surface, and {sun} \
                 states no latitude: state latitude, or face sun"
            )),
            surface::Facing::Nadir if lit.orbit.is_none() => Some(format!(
                "facing nadir is a face looking down at the body {sun} \
                 orbits, and {sun} states no orbit round one: state its \
                 body, altitude and beta, or face sun or space"
            )),
            surface::Facing::Face(attitude, _) => {
                attitude_problem(attitude, sun, lit)
            }
            _ => None,
        };
        if let Some(why) = why {
            problems.push(PhysicalProblem::of(at, why));
        }
    }
    problems
}

/// Finds a connection's two ends, and checks they can be joined.
///
/// # Arguments
///
/// * `model`      - The model, with its components read.
/// * `connection` - The connection.
///
/// # Returns
///
/// The connection, by place.
///
/// # Errors
///
/// A message for an end that names nothing, a `from` that is not an
/// output, a `to` that is not an input, ends of different kinds, or a
/// connection made twice.
fn joined(model: &Model, connection: &Connection) -> Result<Joined, String> {
    let from = At::parse("from", &connection.from)?;
    let to = At::parse("to", &connection.to)?;
    let (from_place, from_terminal) = model.find(&from)?;
    let (to_place, to_terminal) = model.find(&to)?;
    if let Some(why) = why_not(&from, &from_terminal, &to, &to_terminal) {
        return Err(why);
    }
    let joined = Joined {
        from: from_place,
        to: to_place,
    };
    if model.connections.contains(&joined) {
        return Err(format!(
            "from {from} to {to} is made twice, and would count twice"
        ));
    }
    Ok(joined)
}

/// Why two terminals cannot be connected, if they cannot.
///
/// The rule for a connection, stated once: from an output, to an input, of
/// one kind, and, where both are on a side of the graph, of one side. A
/// file's connections are checked by it, and the editor asks it
/// which terminals a line drawn between two components can mean: see
/// [`connectable`].
///
/// # Arguments
///
/// * `from`          - The `from` end, as written, for the message.
/// * `from_terminal` - Its terminal.
/// * `to`            - The `to` end, as written.
/// * `to_terminal`   - Its terminal.
///
/// # Returns
///
/// What is wrong, in the words a file's author is told it in, or `None`.
fn why_not(
    from: &dyn std::fmt::Display,
    from_terminal: &Terminal,
    to: &dyn std::fmt::Display,
    to_terminal: &Terminal,
) -> Option<String> {
    if from_terminal.direction != Direction::Out {
        return Some(format!(
            "from {from}, which is an input: a connection goes from an output \
             to an input"
        ));
    }
    if to_terminal.direction != Direction::In {
        return Some(format!(
            "to {to}, which is an output: a connection goes from an output to \
             an input"
        ));
    }
    if !from_terminal.kind.joins(to_terminal.kind) {
        return Some(format!(
            "{from} gives {} and {to} takes {}: a connection joins two \
             terminals of one kind",
            from_terminal.kind.describe(),
            to_terminal.kind.describe()
        ));
    }
    if let (Some(given), Some(taken)) = (from_terminal.side, to_terminal.side) {
        if given != taken {
            return Some(format!(
                "{from} is on {} and {to} on {}: a connection joins a \
                 world-side output to a world-side input, and a moc-side \
                 output to a moc-side input",
                given.describe(),
                taken.describe()
            ));
        }
    }
    None
}

/// The terminals of one component, as its own settings make them: a
/// toggle switch's, a constant's, a slider's and a bar graph's carrying the
/// type it states, and a selector switch's outputs named by its positions,
/// which its type alone does not know (see [`terminals_of`]). For an editor,
/// which holds what a file says of a component as text.
///
/// # Arguments
///
/// * `kind`     - Its type, as a file writes it.
/// * `name`     - Its name.
/// * `settings` - What it states, each setting's name and its value as a
///                file writes it.
///
/// # Returns
///
/// Its terminals; its type's, from [`terminals_of`], where its settings do
/// not yet read, as while it is being written, and none for a type there is
/// no such component of.
pub fn terminals_stated<'a>(
    kind: &str,
    name: &str,
    settings: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<Terminal> {
    let of_type = || terminals_of(kind).map(<[_]>::to_vec).unwrap_or_default();
    let mut said = vec![("component".to_string(), crate::Scalar::of(name))];
    said.extend(settings.into_iter().map(|(setting, value)| {
        (setting.to_string(), crate::Scalar::of(value))
    }));
    grouped::component_of(kind, said)
        .map_or_else(|_| of_type(), |component| component.terminals())
}

/// What a line drawn from one component to another can mean, given each
/// one's terminals, as [`terminals_stated`] gives them: see
/// [`connectable`].
///
/// # Arguments
///
/// * `outputs` - The terminals of the component the line is drawn from.
/// * `inputs`  - The terminals of the one it is drawn to.
///
/// # Returns
///
/// Each output's name and input's name that may be joined, in the order the
/// terminals are listed.
pub fn connectable_terminals(
    outputs: &[Terminal],
    inputs: &[Terminal],
) -> Vec<(&'static str, &'static str)> {
    let mut found = Vec::new();
    for output in outputs {
        for input in inputs {
            if why_not(&output.name, output, &input.name, input).is_none() {
                found.push((output.name, input.name));
            }
        }
    }
    found
}

/// Every way a component of one type can be connected to one of another:
/// each output of the first and input of the second that `why_not` lets
/// be joined.
///
/// What a line drawn from one component to another can mean. The editor
/// draws a component with one output and one input whatever its type has,
/// so a line between two says only which two components: this says which
/// terminals, and where it says more than one the person drawing it is
/// asked which.
///
/// # Arguments
///
/// * `from` - The type the line is drawn from.
/// * `to`   - The type it is drawn to.
///
/// # Returns
///
/// Each output's name and input's name, in the order the types list their
/// terminals; nothing for a type there is no such component of.
pub fn connectable(from: &str, to: &str) -> Vec<(&'static str, &'static str)> {
    let (Some(outputs), Some(inputs)) = (terminals_of(from), terminals_of(to))
    else {
        return Vec::new();
    };
    connectable_terminals(outputs, inputs)
}

/// Finds every input that takes one output and was given more.
///
/// # Arguments
///
/// * `model` - The model, with its connections found.
///
/// # Returns
///
/// A message for each.
fn crowded(model: &Model) -> Vec<String> {
    let mut counted: BTreeMap<Place, Vec<Place>> = BTreeMap::new();
    for joined in &model.connections {
        counted.entry(joined.to).or_default().push(joined.from);
    }
    counted
        .iter()
        .filter(|(to, from)| {
            from.len() > 1
                && !model.components[to.component].what.terminals()[to.terminal]
                    .sums
        })
        .map(|(to, from)| {
            let named: Vec<String> =
                from.iter().map(|f| model.name_of(*f)).collect();
            format!(
                "{} takes one output, and is given {}",
                model.name_of(*to),
                named.join(" and ")
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unit::Unit;

    /// Reads a model's components and connections, written as they would be
    /// at the left margin, as the physical model of a world whose ambient
    /// temperature is 283.15 K.
    ///
    /// # Arguments
    ///
    /// * `text` - The physical section's value.
    ///
    /// # Returns
    ///
    /// The world.
    ///
    /// # Errors
    ///
    /// What the reader says of it.
    fn parse(text: &str) -> TcsResult<WorldSection> {
        let physical: String =
            text.lines().map(|line| format!("  {line}\n")).collect();
        WorldSection::parse(&format!(
            "ambient_temp: \"283.15 K\"\nphysical:\n{physical}"
        ))
    }

    /// The thermostat's model: two heaters warming one zone.
    const ZONE: &str = "\
components:
  - type thermal_mass:
      - component: zone
        time_constant: 50 s
        capacity: \"20 J/K\"
  - type heater:
      - component: heater_2
        power: \"60 W\"
        voltage: \"28 V\"
        ripple: \"0.02\"
        ripple_time: 20 s
      - component: heater_1
        power: \"60 W\"
        voltage: \"28 V\"
connections:
  - from: heater_2.heat
    to: zone.heat
  - from: heater_1.heat
    to: zone.heat
";

    /// A model's components are typed, their figures read in their units, and
    /// its connections are found; and each is held in name order, however
    /// the file wrote them.
    #[test]
    fn a_model_holds_typed_components_and_their_connections() {
        let model = parse(ZONE)
            .expect("it parses")
            .resolve()
            .expect("it resolves");
        assert_eq!(model.components.len(), 3);
        let names: Vec<&str> =
            model.components.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["heater_1", "heater_2", "zone"]);
        assert_eq!(model.name_of(model.connections[0].from), "heater_1.heat");
        let Resolution::Heater(heater) = &model.components[1].what else {
            panic!("a heater: {:?}", model.components[1]);
        };
        assert_eq!((heater.power, heater.voltage), (60.0, 28.0));
        assert_eq!(heater.supply.size, 0.02);
        let Resolution::ThermalMass(zone) = &model.components[2].what else {
            panic!("a zone: {:?}", model.components[2]);
        };
        assert_eq!((zone.environment, zone.capacity), (283.15, 20.0));
        assert_eq!(model.connections.len(), 2);
        assert_eq!(model.name_of(model.connections[1].from), "heater_2.heat");
        assert_eq!(model.name_of(model.connections[1].to), "zone.heat");

        let (_, terminal) = model
            .find(&At::parse("t", "zone.temperature").expect("a terminal"))
            .expect("it is there");
        assert_eq!(terminal.kind, terminal::Kind::Value(Unit::Kelvin));
    }

    /// A model written in another order is the same model: its components,
    /// and so their places, by name, and its connections by what they
    /// join, so that the world made of it sums and breaks ties alike.
    #[test]
    fn a_model_in_another_order_is_the_same_model() {
        let other = "\
connections:
  - from: heater_1.heat
    to: zone.heat
  - from: heater_2.heat
    to: zone.heat
components:
  - type heater:
      - component: heater_1
        voltage: \"28 V\"
        power: \"60 W\"
      - component: heater_2
        ripple_time: 20 s
        ripple: \"0.02\"
        voltage: \"28 V\"
        power: \"60 W\"
  - type thermal_mass:
      - component: zone
        capacity: \"20 J/K\"
        time_constant: 50 s
";
        let one = parse(ZONE).expect("parses");
        let two = parse(other).expect("parses");
        assert_eq!(one.physical.components, two.physical.components);
        assert_eq!(
            one.resolve().expect("resolves"),
            two.resolve().expect("resolves")
        );
    }

    /// A component of no type, or of one there is none of, or with a
    /// setting its type has not, is refused, naming what is wrong.
    #[test]
    fn an_component_of_no_known_type_is_refused() {
        for (text, said) in [
            ("components:\n  - component: zone\n", "is not a type"),
            (
                "components:\n  - type boiler:\n      - component: zone\n",
                "boiler",
            ),
            ("components:\n  - type heater:\n", "no components"),
            (
                "components:\n  - type heater:\n      - component: h\n        \
                 power: \"1 W\"\n        voltage: \"1 V\"\n        \
                 colour: red\n",
                "colour",
            ),
            (
                "components:\n  - type bus:\n      - component: a\n  \
                 - type bus:\n      - component: b\n",
                "written twice",
            ),
            (
                "components:\n  - type bus:\n      - component: a\n        \
                 type: bus\n",
                "type",
            ),
        ] {
            let why = parse(text).expect_err(text).to_string();
            assert!(why.contains(said), "{text}: {why}");
        }
    }

    /// A line drawn from a heater to a zone can mean its heat into the
    /// zone's, or whether it is heating into one of the zone's own heaters'
    /// switches; one drawn the other way, or from a type there is none of,
    /// means nothing; and every pair it offers is one a file may write.
    #[test]
    fn a_line_between_two_components_means_the_terminals_of_one_kind() {
        assert_eq!(
            connectable("heater", "thermal_mass"),
            [
                ("heat", "heat"),
                ("heating", "heater_1"),
                ("heating", "heater_2")
            ]
        );
        assert!(connectable("thermal_mass", "heater").is_empty());
        assert!(connectable("nonesuch", "thermal_mass").is_empty());
        for from in TYPES {
            for to in TYPES {
                for (output, input) in connectable(from, to) {
                    let find = |kind: &str, name: &str| {
                        *terminals_of(kind)
                            .unwrap()
                            .iter()
                            .find(|t| t.name == name)
                            .unwrap()
                    };
                    assert!(why_not(
                        &output,
                        &find(from, output),
                        &input,
                        &find(to, input)
                    )
                    .is_none());
                }
            }
        }
    }

    /// A thermal zone, which a thermal mass was called before, is refused
    /// at its component, told the name it has now.
    #[test]
    fn a_thermal_mass_is_told_its_new_name() {
        let file = parse(
            "components:\n  - type thermal_zone:\n      \
             - component: zone\n        capacity: \"20 J/K\"\n",
        )
        .expect("it parses, to be refused");
        let problem = file.resolve().expect_err("refused");
        assert_eq!(problem.about(), About::PhysicalComponent("zone".into()));
        assert!(problem.why.contains("type thermal_mass"), "{problem}");
    }

    /// Every type listed reads, with the settings its list names, and has
    /// terminals.
    #[test]
    fn every_type_listed_reads_with_its_settings() {
        for name in TYPES {
            let settings = settings_of(name).expect("its settings");
            // Links, surfaces and structures have none: they name what they
            // join, their work is the network's, and a structure's masses
            // are joined by their own names.
            let passive =
                ["thermal_link", "surface", "structure"].contains(name);
            assert!(
                terminals_of(name).is_some_and(|t| passive || !t.is_empty())
            );
            let mut text = format!(
                "components:\n  - type {name}:\n      - component: x\n"
            );
            for setting in settings {
                // A selector's positions are a mapping, and nothing else.
                if *setting == "positions" {
                    text.push_str("        positions: { a: 1, b: 1 }\n");
                } else if *setting == "show_labels" {
                    // True or false, and nothing else.
                    text.push_str("        show_labels: true\n");
                } else {
                    text.push_str(&format!("        {setting}: \"1\"\n"));
                }
            }
            assert!(parse(&text).is_ok(), "{text}");
        }
    }

    /// A figure without its unit is refused, at its component.
    #[test]
    fn a_figure_without_its_unit_is_refused() {
        let text = ZONE.replace("\"60 W\"", "\"60\"");
        let problems = parse(&text).expect("parses").problems();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert_eq!(problems[0].component.as_deref(), Some("heater_1"));
        assert!(problems[0].why.contains("\"60 W\""), "{problems:?}");
    }

    /// Each way a connection can be wrong is refused, saying which.
    #[test]
    fn a_wrong_connection_is_refused() {
        for (from, to, says) in [
            (
                "heater_1.heat",
                "zone.nowhere",
                "has no terminal \"nowhere\"",
            ),
            ("heater_9.heat", "zone.heat", "no component \"heater_9\""),
            ("zone.heat", "heater_1.on", "which is an input"),
            ("heater_1.heat", "zone.temperature", "which is an output"),
            (
                "heater_1.current",
                "zone.heat",
                "amperes and zone.heat takes",
            ),
            ("heater_1.heat", "zone.heat", "made twice"),
            ("heater_1", "zone.heat", "joined by a dot"),
        ] {
            let text = format!("{ZONE}  - from: {from}\n    to: {to}\n");
            let problems = parse(&text).expect("parses").problems();
            assert!(
                problems
                    .iter()
                    .any(|p| p.component.is_none() && p.why.contains(says)),
                "{from} -> {to}: {problems:?}"
            );
        }
    }

    /// A component's own settings give its terminals: a selector switch's
    /// outputs, named by its positions, and a control's stated type, which
    /// decides what may be joined to it; settings that do not yet read give
    /// its type's terminals.
    #[test]
    fn a_components_settings_give_its_terminals() {
        let selector = terminals_stated(
            "selector_switch",
            "s",
            [("value_type", "u8"), ("positions", "low=0,high=0")],
        );
        let names: Vec<&str> = selector.iter().map(|t| t.name).collect();
        assert_eq!(names, ["moc-in", "low", "high"]);
        assert!(selector[1..].iter().all(|t| {
            t.direction == Direction::Out
                && t.kind == terminal::Kind::Typed(crate::link_type::Basic::U8)
        }));

        let constant = |basic: &str| {
            terminals_stated(
                "constant",
                "c",
                [("value_type", basic), ("value", "7")],
            )
        };
        let toggle = terminals_stated(
            "toggle_switch",
            "t",
            [("value_type", "u16"), ("off_value", "0")],
        );
        assert_eq!(
            connectable_terminals(&constant("u16"), &toggle),
            [("moc-out", "moc-in")]
        );
        assert!(connectable_terminals(&constant("i32"), &toggle).is_empty());

        let unread = terminals_stated("selector_switch", "s", []);
        assert_eq!(unread, terminals_of("selector_switch").unwrap());
        assert_eq!(
            terminals_stated("heater", "h", []),
            terminals_of("heater").unwrap()
        );
    }

    /// An indicator light's words are written beside it unless
    /// `show_labels` is `false`; anything but `true` or `false` is refused
    /// as the file is read.
    #[test]
    fn a_lights_words_are_shown_unless_hidden() {
        let light = |show: &str| {
            format!(
                "components:\n  - type indicator_light:\n      \
                 - component: l\n{show}"
            )
        };
        let shows = |text: &str| {
            let model = parse(text).expect("it parses").resolve().expect("ok");
            match &model.components[0].what {
                Resolution::IndicatorLight(read) => read.show_labels,
                _ => panic!("not a light"),
            }
        };
        assert!(shows(&light("")));
        assert!(!shows(&light("        show_labels: false\n")));
        assert!(shows(&light("        show_labels: true\n")));
        let why = parse(&light("        show_labels: yes\n"))
            .expect_err("yes is not true or false")
            .to_string();
        assert!(why.contains("\"yes\" cannot be read here"), "{why}");
    }

    /// A constant's moc-out joined to a switch's moc-in of one type is
    /// made, carrying that type; two types are refused, naming both, as a
    /// link between two types is; and a world-side output joined to a
    /// moc-side input is refused, naming both sides.
    #[test]
    fn a_controls_terminals_are_of_its_stated_type_and_side() {
        let joined = |second: &str, from: &str| {
            format!(
                "components:\n  - type constant:\n      \
                 - component: a\n        value_type: u16\n        \
                 value: 7\n  - type toggle_switch:\n      \
                 - component: b\n        value_type: {second}\n        \
                 off_value: 0\n\
                 connections:\n  - from: a.{from}\n    to: b.moc-in\n"
            )
        };
        let model = parse(&joined("u16", "moc-out"))
            .expect("it parses")
            .resolve()
            .expect("a constant and a switch of one type are joined");
        let (_, out) = model
            .find(&At::parse("t", "a.moc-out").expect("a terminal"))
            .expect("it is there");
        assert_eq!(
            out.kind,
            terminal::Kind::Typed(crate::link_type::Basic::U16)
        );

        let problems =
            parse(&joined("i32", "moc-out")).expect("parses").problems();
        assert!(
            problems
                .iter()
                .any(|p| p.why.contains("gives u16")
                    && p.why.contains("takes i32")),
            "{problems:?}"
        );
        let problems = parse(&joined("u16", "world-out"))
            .expect("parses")
            .problems();
        assert!(
            problems.iter().any(|p| p.why.contains("the world side")
                && p.why.contains("the moc side")),
            "{problems:?}"
        );
    }

    /// Two components of one name, or a name with a dot, are refused.
    #[test]
    fn names_are_one_each_and_dotless() {
        let twice = ZONE.replace("component: heater_2", "component: heater_1");
        let problems = parse(&twice).expect("parses").problems();
        assert!(problems[0].why.contains("two components"), "{problems:?}");
        let dotted = ZONE.replace("component: zone", "component: the.zone");
        let problems = parse(&dotted).expect("parses").problems();
        assert!(problems[0].why.contains("no dot"), "{problems:?}");
    }

    /// A zone takes its surroundings from the world's ambient temperature:
    /// one stating its own environment is told where it is now, and a
    /// world with a zone and no ambient temperature is refused at it, once.
    #[test]
    fn a_zone_is_in_the_worlds_ambient_temperature() {
        let model = parse(ZONE).expect("parses").resolve().expect("resolves");
        let Resolution::ThermalMass(zone) = &model.components[2].what else {
            panic!("a zone: {:?}", model.components[2]);
        };
        assert_eq!(zone.environment, 283.15);

        let own = ZONE.replace(
            "capacity: \"20 J/K\"",
            "capacity: \"20 J/K\"\n        environment: \"283.15 K\"",
        );
        let problem = parse(&own).expect("parses").resolve().unwrap_err();
        assert_eq!(problem.about(), About::PhysicalComponent("zone".into()));
        assert!(problem.why.contains("ambient_temp"), "{problem}");

        let physical: String =
            ZONE.lines().map(|line| format!("  {line}\n")).collect();
        let none = WorldSection::parse(&format!("physical:\n{physical}"))
            .expect("parses");
        let problems = none.problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].about(), About::Section(AMBIENT));
        let wrong = WorldSection::parse(&format!(
            "ambient_temp: \"20 C\"\nphysical:\n{physical}"
        ))
        .expect("parses");
        assert_eq!(wrong.problems()[0].about(), About::Section(AMBIENT));
    }

    /// A sun orbiting Mars, which lights a solar array: its body is
    /// experimental and provisional.
    const AT_MARS: &str = "\
components:
  - type sun:
      - component: sun
        body: mars
        altitude: 400 km
        beta: 0 deg
  - type solar_array:
      - component: array
        current: \"2 A\"
connections:
  - from: sun.light
    to: array.light
";

    /// Without the flag a provisional setting is refused at its component,
    /// naming it, the flag and where to read; with it the model reads, and
    /// says what it uses. Each half fails without the gate.
    #[test]
    fn provisional_parts_need_the_flag() {
        let world = parse(AT_MARS).expect("parses");
        let problems = world.problems();
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert_eq!(problems[0].about(), About::PhysicalComponent("sun".into()));
        assert!(problems[0].why.contains("a sun's body"), "{}", problems[0]);
        assert!(problems[0].why.contains(provisional::FLAG));

        provisional::allow_on_this_thread();
        let model = world.resolve().expect("resolves with the flag");
        let Resolution::Sun(sun) = &model.components[1].what else {
            panic!("a sun: {:?}", model.components[1]);
        };
        assert!((sun.light - 0.43).abs() < 0.01, "{}", sun.light);
        assert_eq!(
            world.provisional(),
            [(
                "sun".to_string(),
                vec![
                    "a sun's body".to_string(),
                    "a sun's altitude".to_string(),
                    "a sun's beta".to_string()
                ]
            )]
        );
    }

    /// A model that uses nothing provisional reads without the flag, as it
    /// did before there was one.
    #[test]
    fn a_model_of_old_needs_no_flag() {
        let world = parse(ZONE).expect("parses");
        assert!(world.provisional().is_empty());
        world.resolve().expect("resolves");
    }

    /// A mass with no time constant needs no ambient temperature, but
    /// must say where it starts.
    #[test]
    fn a_mass_with_no_time_constant_states_its_start() {
        provisional::allow_on_this_thread();
        let alone =
            "physical:\n  components:\n    - type thermal_mass:\n      \
            - component: box\n        capacity: \"20 J/K\"\n";
        let problems = WorldSection::parse(alone).expect("parses").problems();
        assert!(problems[0].why.contains("state start"), "{problems:?}");
        let started =
            alone.replace("capacity", "start: \"290 K\"\n        capacity");
        WorldSection::parse(&started)
            .expect("parses")
            .resolve()
            .expect("resolves");
    }

    /// The world's ambient temperature is read in kelvin for the ground to
    /// draw readings against, and is nothing where it is not stated or
    /// does not read.
    #[test]
    fn the_worlds_ambient_temperature_is_read_in_kelvin() {
        let world =
            |said: &str| WorldSection::parse(said).expect("parses").ambient();
        assert_eq!(world("ambient_temp: \"288.15 K\"\n"), Some(288.15));
        assert_eq!(world("ambient_temp: \"20 C\"\n"), None);
        assert_eq!(world("physical: {}\n"), None);
    }

    /// A world read alone is refused at its own line and column, as the
    /// editor shows them, and not at those of a file wrapped round it.
    #[test]
    fn a_world_read_alone_is_refused_at_its_own_line() {
        let why = WorldSection::parse(
            "ambient_temp: \"288.15 K\"\nphysical:\n  components: 3\n",
        )
        .expect_err("refused")
        .to_string();
        assert!(why.contains("at line 3 column 15"), "{why}");
    }

    /// A load's law and a heater's supply: a law needs the voltage it
    /// draws at and a supply joined, a steady load states no voltage, a
    /// heater with its supply joined states no ripple, and neither is read
    /// without the flag.
    #[test]
    fn loads_and_heaters_follow_a_joined_supply() {
        let model = |load: &str, heater: &str, joined: &str| {
            format!(
                "components:
  - type battery:
      - component: battery
        capacity: \"1 Ah\"
        charge: \"0.5\"
        empty: \"24 V\"
        full: \"32 V\"
        resistance: \"0.1 ohm\"
  - type bus:
      - component: bus
  - type load:
      - component: lamp
        current: \"2 A\"
{load}
  - type heater:
      - component: warmer
        power: \"10 W\"
        voltage: \"28 V\"
{heater}
      - component: other
        power: \"10 W\"
        voltage: \"28 V\"
connections:
  - from: lamp.current
    to: bus.demand
  - from: bus.current
    to: battery.offered
  - from: warmer.heating
    to: other.on
  - from: other.heating
    to: warmer.on
{joined}"
            )
        };
        let law = "        voltage: \"28 V\"\n        law: resistive";
        let both = "  - from: battery.voltage\n    to: lamp.supply\n  \
                    - from: battery.voltage\n    to: warmer.supply\n";
        let problems = |load: &str, heater: &str, joined: &str| {
            parse(&model(load, heater, joined))
                .expect("parses")
                .problems()
                .into_iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        };
        // Each alone: a component refused stops the model before its
        // connections, which a heater's supply is.
        let heater = "  - from: battery.voltage\n    to: warmer.supply\n";
        for (load, joined, what) in [
            (law, both, "a load's law"),
            ("", heater, "a heater's supply"),
        ] {
            let without = problems(load, "", joined);
            assert!(
                without
                    .iter()
                    .any(|p| p.contains(what) && p.contains(provisional::FLAG)),
                "{what}: {without:?}"
            );
        }

        provisional::allow_on_this_thread();
        assert!(problems(law, "", both).is_empty());
        let ripple = "        ripple: \"0.01\"\n        ripple_time: 1 s";
        for (load, heater, joined, says) in [
            (law, "", "", "supply is not joined"),
            ("        law: regulated", "", both, "states the voltage"),
            ("        voltage: \"28 V\"", "", both, "law is steady"),
            ("        law: ohmic", "", both, "is not a law"),
            (law, ripple, both, "leave ripple out"),
        ] {
            let said = problems(load, heater, joined);
            assert!(said.iter().any(|p| p.contains(says)), "{says}: {said:?}");
        }
    }

    /// `at` joins a heater's, a load's, a solar array's or a battery's heat
    /// to the mass it names, as a connection would; and refuses a mass that
    /// is not a thermal mass, a heat joined by hand as well, and a load
    /// whose supply is not joined.
    #[test]
    fn at_puts_heat_on_a_mass() {
        let model = |at: &str, more: &str| {
            format!(
                "components:
  - type battery:
      - component: battery
        capacity: \"1 Ah\"
        charge: \"0.5\"
        empty: \"24 V\"
        full: \"32 V\"
        resistance: \"0.1 ohm\"
        at: box
  - type bus:
      - component: bus
  - type load:
      - component: avionics
        current: \"2 A\"
        at: {at}
  - type thermal_mass:
      - component: box
        capacity: \"200 J/K\"
        start: \"290 K\"
connections:
  - from: avionics.current
    to: bus.demand
  - from: bus.current
    to: battery.offered
{more}"
            )
        };
        let supplied = "  - from: battery.voltage\n    to: avionics.supply\n";
        let problems = |at: &str, more: &str| {
            parse(&model(at, more))
                .expect("parses")
                .problems()
                .into_iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        };
        let without = problems("box", supplied);
        assert!(
            without
                .iter()
                .any(|p| p.contains("load's at")
                    && p.contains(provisional::FLAG)),
            "{without:?}"
        );

        provisional::allow_on_this_thread();
        let resolved = parse(&model("box", supplied))
            .expect("parses")
            .resolve()
            .expect("it reads");
        let heats = resolved
            .connections
            .iter()
            .filter(|c| {
                resolved.components[c.to.component].name == "box"
                    && resolved.components[c.to.component].what.terminals()
                        [c.to.terminal]
                        .name
                        == "heat"
            })
            .count();
        assert_eq!(heats, 2, "the load's and the battery's");

        for (at, more, says) in [
            ("bus", supplied, "bus is a bus"),
            ("tank", supplied, "no component \"tank\""),
            ("box", "", "supply is not joined"),
            (
                "box",
                "  - from: battery.voltage\n    to: avionics.supply\n  \
                 - from: avionics.heat\n    to: box.heat\n",
                "made twice",
            ),
        ] {
            let said = problems(at, more);
            assert!(
                said.iter()
                    .any(|p| p.contains("avionics") && p.contains(says)),
                "{at}: {said:?}"
            );
        }
    }

    /// A structure is seven masses, six faces and eighteen links, each named
    /// as the structure and its place, which a connection names as it would
    /// a mass written by hand; and its attitude must suit its sun.
    #[test]
    fn a_structure_is_its_masses_faces_and_links() {
        let model = |attitude: &str, sun: &str| {
            format!(
                "components:
  - type sun:
      - component: sun
{sun}
  - type structure:
      - component: bus
        size: \"1 m, 2 m, 3 m\"
        attitude: {attitude}
        sun: sun
        start: \"290 K\"
  - type heater:
      - component: warmer
        power: \"10 W\"
        voltage: \"28 V\"
      - component: other
        power: \"10 W\"
        voltage: \"28 V\"
connections:
  - from: warmer.heat
    to: bus.interior.heat
  - from: warmer.heating
    to: other.on
  - from: other.heating
    to: warmer.on
"
            )
        };
        let orbit =
            "        body: earth\n        altitude: \"400 km\"\n        \
                     beta: \"0 deg\"";
        let problems = |attitude: &str, sun: &str| {
            parse(&model(attitude, sun))
                .expect("parses")
                .problems()
                .into_iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        };
        let without = problems("nadir_pointing", orbit);
        assert!(
            without
                .iter()
                .any(|p| p.contains("a structure")
                    && p.contains(provisional::FLAG)),
            "{without:?}"
        );

        provisional::allow_on_this_thread();
        assert!(problems("nadir_pointing", orbit).is_empty());
        let model = parse(&model("inertial", orbit))
            .expect("parses")
            .resolve()
            .expect("it reads");
        let count = |kind: &str| {
            model
                .components
                .iter()
                .filter(|c| {
                    c.name.starts_with("bus.") && c.what.type_name() == kind
                })
                .count()
        };
        assert_eq!(count("thermal_mass"), 7);
        assert_eq!(count("surface"), 6);
        // Six from the panels to the interior and twelve along the edges.
        assert_eq!(count("thermal_link"), 18);
        assert!(model.components.iter().any(|c| c.name == "bus.-z.surface"));

        // Each attitude where its sun cannot be, said once, at the
        // structure.
        let between = "        distance: \"1 AU\"";
        let landed = "        body: moon\n        latitude: \"10 deg\"";
        for (attitude, sun, says) in [
            ("nadir_pointing", between, "turns with an orbit"),
            ("inertial", landed, "turns with an orbit"),
            ("sun_pointing", landed, "use landed"),
            ("cruise", orbit, "between bodies"),
            ("landed", orbit, "states no latitude"),
        ] {
            let said = problems(attitude, sun);
            assert_eq!(said.len(), 1, "{attitude}: {said:?}");
            assert!(
                said[0].contains("bus") && said[0].contains(says),
                "{attitude}: {said:?}"
            );
        }
    }

    /// What links and surfaces name is checked against the model: a link's
    /// ends and a surface's mass must be thermal masses, a surface's sun a
    /// sun, and a face must face a way its sun lights; and none of it is
    /// read without the flag.
    #[test]
    fn links_and_surfaces_name_what_they_join() {
        let model = |link: &str, face: &str| {
            format!(
                "components:
  - type sun:
      - component: sun
        distance: \"1 AU\"
  - type thermal_mass:
      - component: box
        capacity: \"20 J/K\"
        start: \"290 K\"
      - component: lid
        capacity: \"20 J/K\"
        start: \"290 K\"
  - type thermal_link:
      - component: strap
        between: {link}
        conductance: \"1 W/K\"
  - type surface:
      - component: top
        at: lid
        sun: sun
        facing: {face}
        area: \"1 m^2\"
        coating: white_paint
connections: []
"
            )
        };
        let problems = |link: &str, face: &str| {
            parse(&model(link, face))
                .expect("parses")
                .problems()
                .into_iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        };

        let without = problems("box, lid", "sun");
        assert!(
            without.iter().any(|p| p.contains("a thermal_link")
                && p.contains(provisional::FLAG)),
            "{without:?}"
        );

        provisional::allow_on_this_thread();
        assert!(problems("box, lid", "sun").is_empty());
        let sun = problems("box, sun", "sun");
        assert!(
            sun.iter()
                .any(|p| p.contains("sun is a sun")
                    && p.contains("thermal_mass")),
            "{sun:?}"
        );
        let missing = problems("box, tank", "sun");
        assert!(
            missing.iter().any(|p| p.contains("no component \"tank\"")),
            "{missing:?}"
        );
        // A face lying level needs a sun on a surface, and one looking down
        // a sun in orbit round a body; this one is between bodies.
        let level = problems("box, lid", "level");
        assert!(
            level.iter().any(|p| p.contains("states no latitude")),
            "{level:?}"
        );
        let nadir = problems("box, lid", "nadir");
        assert!(
            nadir.iter().any(|p| p.contains("states no orbit")),
            "{nadir:?}"
        );
    }
}
