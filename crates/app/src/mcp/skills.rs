//! The skills for AI agents (the `skills` folder of the repository), built
//! in: the `skill` tool reads them, the chat names them, and they can be
//! copied into an agent's skills folder.

use std::path::{Path, PathBuf};

pub struct Skill {
    pub name: &'static str,
    /// A few words for the AI Access window.
    pub short: &'static str,
    /// Its files: SKILL.md first.
    pub files: &'static [(&'static str, &'static str)],
}

macro_rules! file {
    ($skill:literal, $file:literal) => {
        ($file, include_str!(concat!("../../../../skills/", $skill, "/", $file)))
    };
}

pub const SKILLS: &[Skill] = &[
    Skill { name: "mendy-modeling", short: "Building a new part", files: &[file!("mendy-modeling", "SKILL.md"), file!("mendy-modeling", "reference.md")] },
    Skill { name: "mendy-editing", short: "Changing or fixing a part", files: &[file!("mendy-editing", "SKILL.md")] },
    Skill { name: "mendy-checking", short: "Checks with numbers, and measure", files: &[file!("mendy-checking", "SKILL.md")] },
    Skill { name: "mendy-assembly", short: "Assemblies, mates, hardware and motion", files: &[file!("mendy-assembly", "SKILL.md")] },
    Skill { name: "mendy-drawings", short: "2D drawings, PDF and DXF", files: &[file!("mendy-drawings", "SKILL.md")] },
    Skill { name: "mendy-sheetmetal", short: "Sheet metal and flat patterns", files: &[file!("mendy-sheetmetal", "SKILL.md")] },
    Skill { name: "mendy-printing", short: "design for 3D printing", files: &[file!("mendy-printing", "SKILL.md")] },
    Skill { name: "mendy-simulation", short: "Strength, vibration and heat of a part", files: &[file!("mendy-simulation", "SKILL.md")] },
    Skill { name: "mendy-cam", short: "Toolpaths and G-code for a CNC mill or lathe", files: &[file!("mendy-cam", "SKILL.md")] },
    Skill { name: "mendy-reporting", short: "When something goes wrong", files: &[file!("mendy-reporting", "SKILL.md")] },
];

/// The modeling reference: what `guide` answered before there were skills.
pub fn modeling_reference() -> &'static str {
    file_of("mendy-modeling", "reference.md").unwrap_or_default()
}

pub fn find(name: &str) -> Option<&'static Skill> {
    let name = name.trim().trim_end_matches('/').to_ascii_lowercase();
    // "modeling" is "mendy-modeling".
    SKILLS.iter().find(|s| s.name == name || s.name.strip_prefix("mendy-") == Some(name.as_str()))
}

pub fn file_of(skill: &str, file: &str) -> Option<&'static str> {
    find(skill)?.files.iter().find(|f| f.0.eq_ignore_ascii_case(file)).map(|f| f.1)
}

/// What its front matter says: when to load it.
pub fn description(s: &Skill) -> &'static str {
    let text = s.files[0].1;
    let Some(rest) = text.strip_prefix("---") else { return "" };
    let head = rest.split("\n---").next().unwrap_or_default();
    head.lines().find_map(|l| l.strip_prefix("description:")).map_or("", str::trim)
}

/// Every skill, one line each, for the instructions of an agent.
pub fn index() -> String {
    let own = SKILLS.iter().map(|s| format!("- {}: {}", s.name, description(s)));
    let brought = crate::plugins::tools::skills().into_iter().map(|(name, text)| format!("- {name}: {}", crate::plugins::tools::skill_about(&text)));
    own.chain(brought).collect::<Vec<_>>().join("\n")
}

/// The `skill` tool: without a name, the list; with one, its SKILL.md and
/// reference (or the one file asked for).
pub fn answer(name: Option<&str>, file: Option<&str>) -> Result<String, String> {
    let list = || SKILLS.iter().map(|s| s.name).collect::<Vec<_>>().join(", ");
    let Some(name) = name.filter(|n| !n.trim().is_empty()) else {
        return Ok(format!("Skills of Mendy CAD (read one with skill {{\"name\": ...}} before that kind of work):\n{}", index()));
    };
    if let Some((_, text)) = crate::plugins::tools::skills().into_iter().find(|s| s.0.eq_ignore_ascii_case(name.trim())) {
        return Ok(text);
    }
    let s = find(name).ok_or_else(|| format!("There is no skill {name}. There are: {}.", list()))?;
    match file.filter(|f| !f.trim().is_empty()) {
        Some(f) => s.files.iter().find(|x| x.0.eq_ignore_ascii_case(f.trim())).map(|x| x.1.to_string()).ok_or_else(|| format!("{} has no file {f}. It has: {}.", s.name, s.files.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))),
        None => Ok(s.files.iter().map(|x| x.1).collect::<Vec<_>>().join("\n\n---\n\n")),
    }
}

/// Where Claude Code looks for skills of the user.
pub fn claude_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".claude").join("skills"))
}

/// Copy every skill into `dir`, a folder of its own each. Gives the folders
/// written.
pub fn install(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut done = vec![];
    for s in SKILLS {
        let to = dir.join(s.name);
        std::fs::create_dir_all(&to)?;
        for (name, text) in s.files {
            std::fs::write(to.join(name), text)?;
        }
        done.push(to);
    }
    Ok(done)
}

/// `mendy-cad --skills [folder]`.
pub fn install_from_command_line(folder: Option<String>) {
    let dir = match folder.map(PathBuf::from).or_else(claude_folder) {
        Some(d) => d,
        None => {
            eprintln!("No home folder was found: give the folder, mendy-cad --skills <folder>.");
            std::process::exit(1);
        }
    };
    match install(&dir) {
        Ok(done) => {
            for d in done {
                println!("{}", d.display());
            }
        }
        Err(e) => {
            eprintln!("{}: {e}", dir.display());
            std::process::exit(1);
        }
    }
}
