//! A página "Espaçamentos".

use super::*;

pub(super) fn page_gaps(app: &Rc<Tweaker>) -> gtk4::Box {
    let page = page();
    number(app, &page, Key::GapsInner, &tr("Gaps between windows"), 0.0, 100.0);
    number(app, &page, Key::GapsOuter, &tr("Gaps at the screen edges"), -100.0, 100.0);
    choice(app, &page, Key::SmartGaps, &tr("Gaps with a single window"), vec![
        ("off", tr("Keep the gaps")),
        ("on", tr("No gaps")),
        ("inverse_outer", tr("Only the outer gaps")),
    ]);
    page
}
