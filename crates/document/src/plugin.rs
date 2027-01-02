//! Features made by plugins: a command, what it was given, and what it made.
//! In an assembly it made components, in a part a group of features (a
//! folder of the tree). Edited, the plugin makes it again.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PluginFeature {
    pub id: u32,
    pub plugin: String,
    /// The plugin's command that makes it.
    pub command: String,
    /// Shown in the tree ("Route1").
    pub name: String,
    /// What was asked for: the values of its PropertyManager.
    pub inputs: Value,
    /// What the plugin keeps with it.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// Why it could not follow the model the last time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The mates it made, in an assembly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mates: Vec<u32>,
}

/// Where something else connects to a part: the end of a pipe stub, a
/// connector, the face of a flange. In the part's own axes.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Port {
    pub name: String,
    pub at: [f64; 3],
    /// Out of the part.
    pub direction: [f64; 3],
    /// Like "DN40": what fits, as the plugins agree on it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub size: String,
    /// Like "flanged" or "butt weld".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// How far what connects goes in, mm. Of a flange: how thick it is, 0
    /// for as thick as they are in its size.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth: f64,
    /// The plugin feature that made it, and goes with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<u32>,
    /// The Connection Point it is of, which says where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<crate::FeatureId>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// "Route1", "Route2": the first that is free.
pub fn free_name(all: &[PluginFeature], base: &str) -> String {
    (1..).map(|n| format!("{base}{n}")).find(|n| !all.iter().any(|f| f.name == *n)).unwrap_or_default()
}
