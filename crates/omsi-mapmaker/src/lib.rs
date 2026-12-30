//! A map from tables. A folder of CSV files (roads as lists of points, stops and lines by
//! name, what stands along the roads) becomes a whole OMSI 2 map: splines, junctions with
//! their lights, terrain, stops, timetable, depot file. See `docs/MAP_MAKER.md`.

mod csv;
mod emit;
pub mod example;
mod geom;
mod junction;
mod mesh;
mod models;
mod network;
mod preview;
mod project;
mod service;
mod terrain;
mod texture;

use std::path::{Path, PathBuf};

/// Something to tell the map's author about a table.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Issue {
    /// The map lacks something the tables ask for (else it is only worth a look).
    pub error: bool,
    pub file: String,
    /// The row's line in the file, 0 for the whole file.
    pub line: usize,
    pub text: String,
}

impl Issue {
    fn error(file: &str, line: usize, text: String) -> Issue {
        Issue {
            error: true,
            file: file.to_string(),
            line,
            text,
        }
    }

    fn warn(file: &str, line: usize, text: String) -> Issue {
        Issue {
            error: false,
            ..Issue::error(file, line, text)
        }
    }
}

/// What came of the tables.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Report {
    pub name: String,
    /// `maps/<folder>/global.cfg`, none where nothing could be made.
    pub map: Option<String>,
    pub issues: Vec<Issue>,
    /// A picture of the map from above (SVG).
    pub preview: String,
    pub road_km: f64,
    pub junctions: usize,
    pub signals: usize,
    pub stops: usize,
    pub lines: usize,
    pub trips: usize,
    pub buses: usize,
    pub objects: usize,
    pub tiles: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("같은 이름의 다른 맵이 이미 있습니다: {0}. 맵설정.csv에서 이름을 바꿔 주세요")]
    Taken(PathBuf),
    #[error("폴더가 없습니다: {0}")]
    NoFolder(PathBuf),
}

/// Make the map of the tables in `dir`. It goes into the content folder `out` (`maps`,
/// `Splines`, `Sceneryobjects`, `HOFs`); a map made earlier from the same name is replaced,
/// any other is left alone. `installed` says whether the content has a file, by its path as
/// OMSI writes it.
pub fn make(dir: &Path, out: &Path, installed: &dyn Fn(&str) -> bool) -> Result<Report, Error> {
    if !dir.is_dir() {
        return Err(Error::NoFolder(dir.to_path_buf()));
    }
    let mut issues = Vec::new();
    let project = project::Project::load(dir, &mut issues);
    let mut report = Report {
        name: project.settings.name.clone(),
        ..Default::default()
    };
    if !project.roads.is_empty() {
        let ground = terrain::Ground::new(&project.terrain);
        let net = network::Network::build(&project, &ground, &mut issues);
        let made = emit::Emit::new(&project, &net, &ground, installed, &mut issues);
        made.write(out)?;
        made.describe(&mut report);
    }
    // (what is missing first, then in the order of the tables)
    issues.sort_by_key(|i| !i.error);
    report.issues = issues;
    Ok(report)
}

/// A name as Windows takes it for a file or folder.
pub(crate) fn file_name(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let t = t.trim().trim_end_matches(['.', ' ']).to_string();
    if t.is_empty() { "map".into() } else { t }
}
