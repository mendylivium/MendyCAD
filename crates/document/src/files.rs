//! The names of our files. New ones end in the first of each list; the others
//! are those of versions before 0.17.9, which open and are saved to as before.

use std::path::{Path, PathBuf};

pub const PART: &str = "mcpart";
pub const ASSEMBLY: &str = "mcasm";
pub const DRAWING: &str = "mcdrw";

pub const PARTS: &[&str] = &[PART, "mendy"];
pub const ASSEMBLIES: &[&str] = &[ASSEMBLY, "mendyasm"];
pub const DRAWINGS: &[&str] = &[DRAWING, "mendydrw"];
/// What may go into an assembly.
pub const COMPONENTS: &[&str] = &[PART, ASSEMBLY, "mendy", "mendyasm", "dxf"];
pub const ALL: &[&str] = &[PART, ASSEMBLY, DRAWING, "mendy", "mendyasm", "mendydrw"];
/// Sheet formats of drawings.
pub const FORMATS: &[&str] = &["mcfmt", "mendyfmt"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Part,
    Assembly,
    Drawing,
}

impl Kind {
    pub fn exts(self) -> &'static [&'static str] {
        match self {
            Kind::Part => PARTS,
            Kind::Assembly => ASSEMBLIES,
            Kind::Drawing => DRAWINGS,
        }
    }
}

/// What a file is, by its name.
pub fn kind(name: impl AsRef<Path>) -> Option<Kind> {
    let e = name.as_ref().extension()?.to_str()?;
    [Kind::Part, Kind::Assembly, Kind::Drawing].into_iter().find(|k| k.exts().iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The name without the end that makes it a file of ours.
pub fn stem(name: &str) -> &str {
    match (kind(name), name.rsplit_once('.')) {
        (Some(_), Some((s, _))) => s,
        _ => name,
    }
}

/// The same file as a version before named it, or as this one does.
pub fn twin(name: &str) -> Option<String> {
    let exts = kind(name)?.exts();
    let (s, e) = name.rsplit_once('.')?;
    exts.iter().find(|x| !e.eq_ignore_ascii_case(x)).map(|x| format!("{s}.{x}"))
}

/// The document of this name in a folder, under any of its ends; the new one
/// if there is none yet.
pub fn in_folder(dir: &Path, stem: &str, kind: Kind) -> PathBuf {
    let at = |e: &&str| dir.join(format!("{stem}.{e}"));
    let new = at(&kind.exts()[0]);
    kind.exts().iter().map(at).find(|p| p.exists()).unwrap_or(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_names_and_new_ones() {
        for (name, k, s, other) in [
            ("Plate.mcpart", Kind::Part, "Plate", "Plate.mendy"),
            ("Plate.mendy", Kind::Part, "Plate", "Plate.mcpart"),
            ("a.b.MCASM", Kind::Assembly, "a.b", "a.b.mendyasm"),
            ("Cart.mendyasm", Kind::Assembly, "Cart", "Cart.mcasm"),
            ("Sheet.mendydrw", Kind::Drawing, "Sheet", "Sheet.mcdrw"),
        ] {
            assert_eq!((kind(name), stem(name), twin(name).as_deref()), (Some(k), s, Some(other)), "{name}");
        }
        assert_eq!((kind("a.step"), stem("a.step"), kind("mcpart"), stem("v1.5")), (None, "a.step", None, "v1.5"));
        assert!(ALL.iter().all(|e| kind(format!("x.{e}")).is_some() && !crate::import::foreign(&format!("x.{e}"))));
    }

    #[test]
    fn a_file_of_a_version_before_is_found() {
        let dir = std::env::temp_dir().join(format!("mendy-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(in_folder(&dir, "P", Kind::Part), dir.join("P.mcpart"));
        std::fs::write(dir.join("P.mendy"), "{}").unwrap();
        assert_eq!(in_folder(&dir, "P", Kind::Part), dir.join("P.mendy"));
        std::fs::write(dir.join("P.mcpart"), "{}").unwrap();
        assert_eq!(in_folder(&dir, "P", Kind::Part), dir.join("P.mcpart"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
