#[derive(Clone, Debug)]
pub struct LayoutState {
    pub show_left_navigation: bool,
    pub show_inspector: bool,
    pub show_context_strip: bool,
    pub show_status_bar: bool,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            show_left_navigation: true,
            show_inspector: true,
            show_context_strip: true,
            show_status_bar: true,
        }
    }
}
