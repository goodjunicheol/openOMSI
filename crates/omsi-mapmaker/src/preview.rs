//! The map from above, as a picture for the launcher.

use crate::network::Network;
use crate::project::Project;
use crate::service::{Halt, Service};
use glam::DVec2;
use std::fmt::Write;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn svg(
    project: &Project,
    net: &Network,
    service: &Service,
    place: impl Fn(&Halt) -> DVec2,
) -> String {
    let lines: Vec<(f64, String)> = net
        .edges
        .iter()
        .map(|e| {
            let kind = project.roads[e.road].kind;
            let mut d = String::new();
            let ends = (net.nodes[e.from].p, net.nodes[e.to].p);
            let mut points = vec![ends.0];
            points.extend(crate::geom::sample(&e.pieces, 6.0).into_iter().map(|q| q.0));
            points.push(ends.1);
            for (i, p) in points.iter().enumerate() {
                let c = if i == 0 { 'M' } else { 'L' };
                let _ = write!(d, "{c}{:.1} {:.1}", p.x, -p.y);
            }
            (kind.half() * 2.0, d)
        })
        .collect();
    let (mut lo, mut hi) = (DVec2::MAX, DVec2::MIN);
    for e in &net.edges {
        for (p, _) in crate::geom::sample(&e.pieces, 20.0) {
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    if lo.x > hi.x {
        return String::new();
    }
    let size = hi - lo;
    let edge = (size.max_element() * 0.06).max(40.0);
    // (one step of the drawing: marks and names keep their size whatever the map's)
    let u = (size.max_element() + 2.0 * edge) / 500.0;
    let mut o = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.0} {:.0} {:.0} {:.0}\" font-family=\"sans-serif\">",
        lo.x - edge,
        -hi.y - edge,
        size.x + 2.0 * edge,
        size.y + 2.0 * edge
    );
    for (extra, colour) in [(2.0 * u, "#5b636b"), (0.0, "#c9ced3")] {
        for (w, d) in &lines {
            let w = w.max(2.5 * u) + extra;
            let _ = write!(
                o,
                "<path d=\"{d}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"{w:.1}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
            );
        }
    }
    for n in net.nodes.iter().filter(|n| n.signals) {
        let _ = write!(
            o,
            "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\" fill=\"#c0392b\"/>",
            n.p.x,
            -n.p.y,
            3.5 * u
        );
    }
    let mut named: Vec<&str> = Vec::new();
    for h in &service.halts {
        let p = place(h);
        let _ = write!(
            o,
            "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\" fill=\"#2766b0\"/>",
            p.x,
            -p.y,
            3.0 * u
        );
        if !named.contains(&h.name.as_str()) {
            named.push(&h.name);
            let _ = write!(
                o,
                "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{:.1}\" fill=\"currentColor\">{}</text>",
                p.x + 5.0 * u,
                -p.y - 5.0 * u,
                11.0 * u,
                escape(&h.name)
            );
        }
    }
    o + "</svg>"
}
