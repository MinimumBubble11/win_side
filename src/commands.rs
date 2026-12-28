use crate::config::DockEdge;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AppCommand {
    /// Open the sidebar on the given side.
    Expand(DockEdge),
    TrayToggle,
    TrayExpand,
    TrayCollapse,
    OpenConfigDir,
    HandleMoved {
        side: DockEdge,
        y_ratio: f32,
    },
    TimerToggle,
    AnnotateStart,
    Quit,
    Activate,
}
