//! Maps made from tables (`omsi-mapmaker`): the folders of tables in the content folder's
//! `MapMaker`, a new one with the example town in it, and a map made from one.

use super::*;
use crate::i18n::{tr, trf};
use anyhow::bail;

/// The content folder's folder of table folders.
pub const FOLDER: &str = "MapMaker";

#[derive(Serialize, Debug, PartialEq)]
pub struct MapProject {
    pub name: String,
    /// As the system's file manager opens it.
    pub path: PathBuf,
}

fn folder() -> Result<PathBuf> {
    let content = content_dir().context(tr("there is no content folder to write to"))?;
    Ok(content.join(FOLDER))
}

/// A project's folder, never one outside `MapMaker`.
fn project(base: &Path, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    let bad = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
    if name.is_empty() || name.contains(bad) || name.ends_with('.') || name.starts_with('.') {
        bail!(trf(
            "{name} cannot be the name of a folder",
            &[("name", &name)]
        ));
    }
    Ok(base.join(name))
}

pub fn list() -> Result<Vec<MapProject>> {
    let Ok(entries) = std::fs::read_dir(folder()?) else {
        return Ok(Vec::new());
    };
    let mut out: Vec<MapProject> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| MapProject {
            name: e.file_name().to_string_lossy().into_owned(),
            path: e.path(),
        })
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    Ok(out)
}

/// A new folder with the example's tables in it.
pub fn create(name: &str) -> Result<MapProject> {
    let path = project(&folder()?, name)?;
    omsi_mapmaker::example::write(&path, name.trim())
        .with_context(|| path.display().to_string())?;
    Ok(MapProject {
        name: name.trim().to_string(),
        path,
    })
}

/// Make the map of a folder's tables, into the content folder.
pub fn make(name: &str) -> Result<omsi_mapmaker::Report> {
    // (without the OMSI 2 folder every stock object would seem to be missing)
    root()?;
    let base = folder()?;
    let dir = project(&base, name)?;
    let content = base.parent().context("content folder")?;
    let installed = |file: &str| omsi_cfg::find_in_roots(file).is_some();
    let report = omsi_mapmaker::make(&dir, content, &installed)?;
    omsi_cfg::content_changed();
    log_line(&format!(
        "map maker: {name}: {:.1} km, {} junctions, {} stops, {} notes",
        report.road_km,
        report.junctions,
        report.stops,
        report.issues.len()
    ));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_stays_in_its_folder() {
        let base = Path::new("content/MapMaker");
        assert_eq!(project(base, " 강변시 ").unwrap(), base.join("강변시"));
        for bad in ["", "..", "../maps", r"a\b", "a/b", "C:x", "a.", ".git"] {
            assert!(project(base, bad).is_err(), "{bad}");
        }
    }
}
