//! Configurations, as in SolidWorks' ConfigurationManager: versions of one
//! part that differ in some of their dimensions, in which features are
//! suppressed, in global variables or in material. The table of them is the
//! Design Table: a row for each configuration, a column for each thing that
//! is configured. What is not configured is the same in all of them.
//!
//! Custom properties (File > Properties) live here as well: they fill the
//! Bill of Materials and `$PRP:"..."` notes.

use serde::{Deserialize, Serialize};

use crate::equation::{DimKey, DimLink};
use crate::{Document, FeatureId};

/// What a column of the table configures.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Item {
    /// A dimension, by its number in its feature (`D1@Boss-Extrude1`).
    Dim(DimKey),
    /// Whether a feature is suppressed.
    Suppress(FeatureId),
    /// The value (an expression) of a global variable.
    Var(String),
    Material,
}

/// One configuration: a row of the table.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// In the Bill of Materials; empty: the name of the part.
    #[serde(default)]
    pub part_number: String,
    /// A value for each column: a number or expression, `S`/`U` for
    /// suppressed or not, a material name.
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Configs {
    pub items: Vec<Item>,
    pub list: Vec<Config>,
    pub active: usize,
}

impl Configs {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

/// A custom property.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Prop {
    pub name: String,
    pub value: String,
}

/// The usual custom properties of a part, as SolidWorks offers them.
pub const PROPS: [&str; 8] = ["Description", "PartNo", "Material", "Weight", "Finish", "Vendor", "Revision", "DrawnBy"];

/// Read a cell of a suppression column.
pub fn suppressed_cell(s: &str) -> Option<bool> {
    match s.trim().to_lowercase().as_str() {
        "s" | "suppressed" | "suppress" | "yes" | "y" | "1" | "true" => Some(true),
        "u" | "unsuppressed" | "unsuppress" | "no" | "n" | "0" | "false" | "" => Some(false),
        _ => None,
    }
}

fn number_cell(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

impl Document {
    /// The name of the active configuration.
    pub fn config_name(&self) -> &str {
        self.configs.list.get(self.configs.active).map_or("Default", |c| c.name.as_str())
    }

    /// A custom property, or of the active configuration where it has one
    /// (description and part number).
    pub fn prop(&self, name: &str) -> Option<String> {
        let c = self.configs.list.get(self.configs.active);
        let n = name.trim().to_lowercase();
        let own = |v: &str| (!v.trim().is_empty()).then(|| v.trim().to_string());
        match n.as_str() {
            "description" => c.and_then(|c| own(&c.description)),
            "partno" | "part number" | "partnumber" => c.and_then(|c| own(&c.part_number)),
            _ => None,
        }
        .or_else(|| self.props.iter().find(|p| p.name.trim().to_lowercase() == n).and_then(|p| own(&p.value)))
        .or_else(|| match n.as_str() {
            "material" => self.material.clone(),
            "sw-configuration name" | "configuration" => Some(self.config_name().to_string()),
            _ => None,
        })
    }

    /// Set a custom property; an empty value removes it.
    pub fn set_prop(&mut self, name: &str, value: &str) {
        let n = name.trim().to_lowercase();
        self.props.retain(|p| p.name.trim().to_lowercase() != n);
        if !value.trim().is_empty() && !name.trim().is_empty() {
            self.props.push(Prop { name: name.trim().into(), value: value.trim().into() });
        }
    }

    /// The part number in a Bill of Materials.
    pub fn part_number(&self) -> String {
        self.prop("PartNo").unwrap_or_else(|| self.name.clone())
    }

    /// What a column is called: like the header of a design table.
    pub fn item_label(&self, item: &Item) -> String {
        let feature = |id: FeatureId| self.get(id).map_or("?".to_string(), |f| f.name.clone());
        match item {
            Item::Dim(k) => format!("D{}@{}", k.index, feature(k.feature)),
            Item::Suppress(id) => format!("$STATE@{}", feature(*id)),
            Item::Var(n) => n.clone(),
            Item::Material => "$MATERIAL".into(),
        }
    }

    /// The present value of what a column configures.
    pub fn item_value(&self, item: &Item) -> Option<String> {
        match item {
            Item::Dim(k) => self.dims().into_iter().find(|d| d.key == *k).map(|d| number_cell(d.value)),
            Item::Suppress(id) => self.get(*id).map(|f| if f.suppressed { "S" } else { "U" }.to_string()),
            Item::Var(n) => self.globals.iter().find(|g| g.name.trim().eq_ignore_ascii_case(n.trim())).map(|g| g.source.clone()),
            Item::Material => Some(self.material.clone().unwrap_or_default()),
        }
    }

    fn item_alive(&self, item: &Item) -> bool {
        match item {
            Item::Dim(k) => self.get(k.feature).is_some(),
            Item::Suppress(id) => self.get(*id).is_some(),
            Item::Var(n) => self.globals.iter().any(|g| g.name.trim().eq_ignore_ascii_case(n.trim())),
            Item::Material => true,
        }
    }

    /// Write what the part is now into the row of the active configuration,
    /// and drop columns of what was deleted.
    pub fn capture_config(&mut self) {
        if self.configs.is_empty() {
            return;
        }
        let keep: Vec<bool> = self.configs.items.iter().map(|i| self.item_alive(i)).collect();
        if keep.iter().any(|k| !k) {
            let mut n = 0;
            self.configs.items.retain(|_| {
                n += 1;
                keep[n - 1]
            });
            for c in &mut self.configs.list {
                let mut n = 0;
                c.cells.retain(|_| {
                    n += 1;
                    keep.get(n - 1).copied().unwrap_or(false)
                });
            }
        }
        let a = self.configs.active.min(self.configs.list.len() - 1);
        let row = self.configs.list[a].cells.clone();
        let values: Vec<Option<String>> = self
            .configs
            .items
            .iter()
            .enumerate()
            .map(|(c, i)| {
                let v = self.item_value(i)?;
                let cell = row.get(c).map_or("", |s| s.as_str());
                // An expression giving the same number stays as typed.
                let same = match i {
                    Item::Dim(_) => self.eval_number(cell).ok().zip(v.parse::<f64>().ok()).is_some_and(|(a, b)| (a - b).abs() < 1e-7),
                    Item::Suppress(_) => suppressed_cell(cell) == suppressed_cell(&v),
                    _ => cell.trim() == v.trim(),
                };
                (!same).then_some(v)
            })
            .collect();
        let row = &mut self.configs.list[a];
        row.cells.resize(values.len(), String::new());
        for (cell, v) in row.cells.iter_mut().zip(values) {
            if let Some(v) = v {
                *cell = v;
            }
        }
    }

    /// Make the part what the row of the active configuration says.
    /// Returns the problems found.
    pub fn apply_config(&mut self) -> Vec<String> {
        let Some(row) = self.configs.list.get(self.configs.active).cloned() else { return vec![] };
        let mut errors = vec![];
        let mut dims: Vec<(DimKey, f64)> = vec![];
        for (item, cell) in self.configs.items.clone().iter().zip(&row.cells) {
            let label = self.item_label(item);
            match item {
                Item::Dim(k) => match self.eval_number(cell) {
                    Ok(v) => dims.push((*k, v)),
                    Err(e) => errors.push(format!("{} in {}: {e}", label, row.name)),
                },
                Item::Suppress(id) => match suppressed_cell(cell) {
                    Some(s) => {
                        if let Some(f) = self.get_mut(*id) {
                            f.suppressed = s;
                        }
                    }
                    None => errors.push(format!("{label} in {}: \"{cell}\" is neither S nor U.", row.name)),
                },
                Item::Var(n) => {
                    if let Some(g) = self.globals.iter_mut().find(|g| g.name.trim().eq_ignore_ascii_case(n.trim())) {
                        g.source = cell.clone();
                    }
                }
                Item::Material => self.material = (!cell.trim().is_empty()).then(|| cell.trim().to_string()),
            }
        }
        // Dimensions driven by equations follow those; the others take the
        // values of the row, for one evaluation.
        let real = self.links.clone();
        for (k, v) in dims {
            if !real.iter().any(|l| l.key == k) {
                self.links.push(DimLink { key: k, expr: format!("{v:.9}"), comment: String::new() });
            }
        }
        errors.extend(self.apply_equations());
        self.links = real;
        errors.extend(self.apply_equations());
        // Suppression equations decide over the table, as the last word.
        errors
    }

    /// Make a configuration active, keeping what was changed in the one before.
    pub fn activate_config(&mut self, index: usize) -> Vec<String> {
        if index >= self.configs.list.len() {
            return vec![format!("There is no configuration {}.", index + 1)];
        }
        self.capture_config();
        self.configs.active = index;
        self.apply_config()
    }

    pub fn activate_config_named(&mut self, name: &str) -> Result<Vec<String>, String> {
        let i = self.configs.list.iter().position(|c| c.name.trim().eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("{} has no configuration \"{name}\". It has: {}.", self.name, self.config_names().join(", ")))?;
        Ok(self.activate_config(i))
    }

    pub fn config_names(&self) -> Vec<String> {
        if self.configs.is_empty() {
            return vec!["Default".into()];
        }
        self.configs.list.iter().map(|c| c.name.clone()).collect()
    }

    /// Start the table with the part as it is, as "Default".
    fn ensure_configs(&mut self) {
        if self.configs.is_empty() {
            let cells = self.configs.items.iter().map(|i| self.item_value(i).unwrap_or_default()).collect();
            self.configs.list.push(Config { name: "Default".into(), cells, ..Default::default() });
            self.configs.active = 0;
        }
    }

    /// Add a configuration, a copy of the active one, and make it active.
    pub fn add_config(&mut self, name: &str) -> Result<usize, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A configuration needs a name.".into());
        }
        self.ensure_configs();
        if self.configs.list.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is a configuration \"{name}\" already."));
        }
        self.capture_config();
        let copy = Config { name: name.into(), description: String::new(), part_number: String::new(), ..self.configs.list[self.configs.active].clone() };
        self.configs.list.push(copy);
        self.configs.active = self.configs.list.len() - 1;
        Ok(self.configs.active)
    }

    /// Delete a configuration; the active one and the last one cannot be.
    pub fn delete_config(&mut self, index: usize) -> Result<(), String> {
        if index == self.configs.active {
            return Err("The active configuration cannot be deleted. Activate another one first.".into());
        }
        if index >= self.configs.list.len() {
            return Err("There is no such configuration.".into());
        }
        self.configs.list.remove(index);
        if index < self.configs.active {
            self.configs.active -= 1;
        }
        Ok(())
    }

    pub fn rename_config(&mut self, index: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A configuration needs a name.".into());
        }
        if self.configs.list.iter().enumerate().any(|(i, c)| i != index && c.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is a configuration \"{name}\" already."));
        }
        let c = self.configs.list.get_mut(index).ok_or("There is no such configuration.")?;
        c.name = name.into();
        Ok(())
    }

    /// Make something differ between configurations: a column, with what it
    /// is now in every row. Returns its column.
    pub fn configure(&mut self, item: Item) -> Result<usize, String> {
        if let Item::Dim(k) = &item {
            if let Some(e) = self.link(*k) {
                return Err(format!("{} is driven by the equation \"{e}\". Configure the global variable it uses instead.", self.item_label(&item)));
            }
        }
        let value = self.item_value(&item).ok_or_else(|| format!("{} is not in the part.", self.item_label(&item)))?;
        self.ensure_configs();
        if let Some(i) = self.configs.items.iter().position(|x| *x == item) {
            return Ok(i);
        }
        self.configs.items.push(item);
        for c in &mut self.configs.list {
            c.cells.push(value.clone());
        }
        Ok(self.configs.items.len() - 1)
    }

    /// Make a column the same in every configuration again: what it is in
    /// the active one.
    pub fn unconfigure(&mut self, column: usize) {
        if column < self.configs.items.len() {
            self.configs.items.remove(column);
            for c in &mut self.configs.list {
                if column < c.cells.len() {
                    c.cells.remove(column);
                }
            }
        }
    }

    /// Is this configured, and in which column?
    pub fn configured(&self, item: &Item) -> Option<usize> {
        self.configs.items.iter().position(|x| x == item)
    }

    /// A copy of the part in one of its configurations.
    pub fn in_config(&self, name: &str) -> Result<Document, String> {
        let mut d = self.clone();
        if !d.configs.is_empty() && !d.config_name().eq_ignore_ascii_case(name.trim()) {
            let errors = d.activate_config_named(name)?;
            if let Some(e) = errors.first() {
                return Err(e.clone());
            }
        }
        Ok(d)
    }

    /// Set a cell of the table, and the part if it is in the active row.
    pub fn set_config_cell(&mut self, row: usize, column: usize, value: &str) -> Vec<String> {
        let active = row == self.configs.active;
        if active {
            self.capture_config();
        }
        let Some(c) = self.configs.list.get_mut(row) else { return vec!["There is no such configuration.".into()] };
        if c.cells.len() <= column {
            c.cells.resize(column + 1, String::new());
        }
        c.cells[column] = value.trim().to_string();
        if active { self.apply_config() } else { vec![] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equation::{GlobalVar, VarKind};

    fn part() -> Document {
        let mut d = Document::new("Plate");
        let sk = d.add_feature(crate::FeatureKind::Sketch { plane: crate::PlaneRef::Std(crate::StdPlane::Front), sketch: Default::default() });
        d.add_feature(crate::FeatureKind::Extrude { sketch: sk, cut: false, params: crate::ExtrudeParams { depth: 10.0, ..Default::default() } });
        d
    }

    #[test]
    fn rows_keep_their_values() {
        let mut d = part();
        let boss = d.features[1].id;
        let key = DimKey { feature: boss, index: 1 };
        let col = d.configure(Item::Dim(key)).unwrap();
        assert_eq!(col, 0);
        assert_eq!(d.config_names(), vec!["Default"]);
        d.add_config("Long").unwrap();
        d.set_dim(key, 25.0);
        d.activate_config(0);
        assert!((d.dims().iter().find(|x| x.key == key).unwrap().value - 10.0).abs() < 1e-9);
        d.activate_config_named("long").unwrap();
        assert!((d.dims().iter().find(|x| x.key == key).unwrap().value - 25.0).abs() < 1e-9);
        assert_eq!(d.configs.list[1].cells[0], "25");
        // Not configured: the same in all.
        assert!(d.delete_config(1).is_err());
        let c = d.in_config("Default").unwrap();
        assert!((c.dims().iter().find(|x| x.key == key).unwrap().value - 10.0).abs() < 1e-9);
    }

    #[test]
    fn suppression_variables_and_properties() {
        let mut d = part();
        d.globals.push(GlobalVar { name: "W".into(), kind: VarKind::Number, source: "40".into(), comment: String::new() });
        let boss = d.features[1].id;
        d.configure(Item::Suppress(boss)).unwrap();
        d.configure(Item::Var("W".into())).unwrap();
        d.add_config("Bare").unwrap();
        let n = d.configs.items.len();
        assert_eq!(n, 2);
        d.set_config_cell(1, 0, "S");
        d.set_config_cell(1, 1, "2 * 30");
        assert!(d.features[1].suppressed);
        assert_eq!(d.globals[0].source, "2 * 30");
        d.activate_config(0);
        assert!(!d.features[1].suppressed);
        assert_eq!(d.globals[0].source, "40");
        d.set_prop("Description", "Base plate");
        d.configs.list[1].description = "Plate without boss".into();
        assert_eq!(d.prop("description").as_deref(), Some("Base plate"));
        d.activate_config(1);
        assert_eq!(d.prop("Description").as_deref(), Some("Plate without boss"));
        assert_eq!(d.part_number(), "Plate");
        d.configs.list[1].part_number = "PL-100-B".into();
        assert_eq!(d.part_number(), "PL-100-B");
        let back = Document::from_json(&d.to_json()).unwrap();
        assert_eq!(back.configs, d.configs);
        assert_eq!(back.props, d.props);
    }
}
