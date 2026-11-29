use ghostty_sys::GhosttyColorRgb;

/// What the core knows about the client's screen, apart from the terminal's own size.
#[derive(Clone, Default)]
pub struct Display {
    pub foreground: Option<GhosttyColorRgb>,
    pub background: Option<GhosttyColorRgb>,
    pub cursor: Option<GhosttyColorRgb>,
    /// Empty keeps libghostty's default palette.
    pub palette: Vec<GhosttyColorRgb>,
    pub cell_px: (u32, u32),
}
