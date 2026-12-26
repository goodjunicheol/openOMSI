//! The dispatcher's counter in the bus company's building (see `office`): the day's shifts to
//! take one of, or the shift taken and its signing off.

use super::{button, card, divider, el, grow_row, note, row, text, theme_color, title};
use omsi_plugin::ui::{Anchor, Element, Kind, Panel, RowAlign, Weight};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

pub(super) fn panel(app: &crate::App, pal: Palette) -> Option<Panel> {
    let o = app.session.office.as_ref()?;
    let icon = Element {
        color: Some(theme_color(pal.accent)),
        ..el(
            None,
            Kind::Icon {
                name: "badge".into(),
                size: 22.0,
            },
        )
    };
    let mut children = vec![
        row(vec![icon, title(&o.company)], RowAlign::Start),
        note(&o.day.date, pal),
        divider(),
    ];
    match o.taken.as_ref() {
        None => {
            children.push(text(
                &tr("Which shift will you drive?"),
                14.0,
                Weight::Medium,
            ));
            for (k, s) in o.day.offers.iter().enumerate() {
                children.push(button(
                    &format!("take{k}"),
                    &crate::office::offer_text(s),
                    Some("directions_bus"),
                ));
            }
        }
        Some(s) => {
            let run = app.session.career.job.as_ref();
            let (done, all) = run.map_or((0, s.trips.len()), |j| j.progress());
            children.push(text(&crate::office::offer_text(s), 15.0, Weight::Bold));
            children.push(text(
                &omsi_ui::i18n::tr_fill(
                    "{done} of {all} trips driven, {pay} earned",
                    &[
                        ("{done}", &done),
                        ("{all}", &all),
                        ("{pay}", &run.map_or(0, |j| j.earned())),
                    ],
                ),
                14.0,
                Weight::Medium,
            ));
            if o.signed_off {
                children.push(text(&tr("Signed off for today."), 14.0, Weight::Medium));
            } else if done == all {
                children.push(button("off", &tr("Sign off"), Some("logout")));
            } else {
                children.push(note(&tr("Come back after the last trip to sign off."), pal));
            }
        }
    }
    children.push(grow_row(vec![button("close", &tr("Close"), Some("close"))]));
    Some(card(Anchor::Center, 0.0, 0.0, 460.0, 240, pal, children))
}

pub(super) fn click(app: &mut crate::App, id: &str) {
    if let Some(k) = id.strip_prefix("take").and_then(|k| k.parse().ok()) {
        app.menus.game_panels.dispatch = false;
        app.take_shift(k);
    } else if id == "off" {
        app.sign_off();
    } else if id == "close" {
        app.menus.game_panels.dispatch = false;
    }
}
