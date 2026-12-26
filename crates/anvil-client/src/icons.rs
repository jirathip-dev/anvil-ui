#[must_use]
pub const fn named(key: Icon) -> &'static str {
    match key {
        Icon::Pull => {
            "M6 8v9m12 0v-6q0-6-6-6m2-3-3 3 3 3M9 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M9 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        Icon::Branch => {
            "M6 3v13m0 0q0-5 6-5t6-4M9 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        Icon::Alert => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v6m0 3v.1",
        Icon::Check => "m4 12 5 5L20 6",
        Icon::Refresh => "M20 12a8 8 0 1 1-8-8h4m-3-3 3 3-3 3",
        Icon::Settings => {
            "M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2M19 12a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        Icon::Copy => "M9 9h11v12H9zM4 15V4h11",
        Icon::Repo => "M5 19q0-3 3-3h11V3H8Q5 3 5 6v13q0 2 3 2h11v-5M9 7h5",
        Icon::Search => "M20 20l-5-5M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0",
        Icon::Activity => "M2 12h5l3-8 4 16 3-8h5",
        Icon::Preferences => "M3 6h18M3 12h18M3 18h18M8 4v4m8 2v4m-9 2v4",
        Icon::Code => "M8 6l-6 6 6 6m8-12 6 6-6 6m-3-15-2 18",
        Icon::Issue => {
            "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M13.5 12a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0"
        }
        Icon::Commit => "M2 12h5m10 0h5m-5 0a5 5 0 1 1-10 0 5 5 0 1 1 10 0",
        Icon::Stats => "M4 3v17h17M9 15V9m5 6V4m5 11v-4",
        Icon::Help => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M9 9a3 3 0 1 1 4 3q-1 .4-1 1.5M12 17v.1",
        Icon::File => "M5 3h9l5 5v13H5zM14 3v6h5",
        Icon::Folder => "M2 5h8l2 3h10v11H2z",
        Icon::Diff => "M5 3h14v18H5zM9 9h6m-3-3v6m-3 4h6",
        Icon::Comment => "M4 5h16v11h-9l-5 4v-4H4z",
        Icon::Plus => "M4 12h16M12 4v16",
        Icon::Merge => {
            "M6 7v10m0-10q0 6 6 6t6 4M9 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M9 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        Icon::Edit => "M4 16L17 3l4 4L8 20l-5 1zM14 6l4 4",
        Icon::Close => "M6 6l12 12M18 6 6 18",
        Icon::Back => "M15 5l-7 7 7 7",
        Icon::Forward => "M9 5l7 7-7 7",
        Icon::Compare => "M3 8h16l-4-4m6 12H5l4 4",
        Icon::Checking => "M8 5H5v16h14V5h-3M8 3h8v4H8zM8.5 14l2.5 2.5 5-6",
        Icon::Passed => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12.2l2.8 2.8L16 9.5",
        Icon::Failed => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M9 9l6 6m0-6-6 6",
        Icon::PullClosed => {
            "M6 8v9M9 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M9 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M14 8.5l7 7m0-7-7 7"
        }
        Icon::Dot => "M14 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Pull,
    Branch,
    Alert,
    Check,
    Refresh,
    Settings,
    Copy,
    Repo,
    Search,
    Activity,
    Preferences,
    Code,
    Issue,
    Commit,
    Stats,
    Help,
    File,
    Folder,
    Diff,
    Comment,
    Plus,
    Merge,
    Edit,
    Close,
    Back,
    Forward,
    Compare,
    Checking,
    Passed,
    Failed,
    PullClosed,
    Dot,
}

#[must_use]
pub fn svg(icon: Icon) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{}" stroke="black" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
        named(icon)
    )
}

/// Name of the matching SF Symbol in the Apple app.
#[must_use]
pub const fn sf_symbol(icon: Icon) -> &'static str {
    match icon {
        Icon::Pull => "arrow.triangle.pull",
        Icon::Branch => "arrow.triangle.branch",
        Icon::Alert => "exclamationmark.circle",
        Icon::Check => "checkmark",
        Icon::Refresh => "arrow.clockwise",
        Icon::Settings => "gearshape",
        Icon::Copy => "doc.on.doc",
        Icon::Repo => "books.vertical",
        Icon::Search => "magnifyingglass",
        Icon::Activity => "waveform.path.ecg",
        Icon::Preferences => "slider.horizontal.3",
        Icon::Code => "chevron.left.forwardslash.chevron.right",
        Icon::Issue => "circle.circle",
        Icon::Commit => "point.topleft.down.to.point.bottomright.curvepath",
        Icon::Stats => "chart.bar",
        Icon::Help => "questionmark.circle",
        Icon::File => "doc",
        Icon::Folder => "folder",
        Icon::Diff => "plus.forwardslash.minus",
        Icon::Comment => "bubble.left",
        Icon::Plus => "plus",
        Icon::Merge => "arrow.triangle.merge",
        Icon::Edit => "pencil",
        Icon::Close => "xmark",
        Icon::Back => "chevron.left",
        Icon::Forward => "chevron.right",
        Icon::Compare => "arrow.left.arrow.right",
        Icon::Checking => "checkmark.rectangle.portrait",
        Icon::Passed => "checkmark.circle",
        Icon::Failed | Icon::PullClosed => "xmark.circle",
        Icon::Dot => "smallcircle.filled.circle",
    }
}
