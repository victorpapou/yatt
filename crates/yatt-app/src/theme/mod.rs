pub mod tokens;

#[cfg(test)]
mod tests {
    use super::tokens::size;

    /// The default window is the Sketch frame: the 400 pt detail pane leaves
    /// 1040 pt, which is less than four 300 pt columns, so the board scrolls
    /// horizontally at the default size. Growing the window reveals all four.
    #[test]
    fn default_main_area_scrolls_four_minimum_columns() {
        let main_width = size::WINDOW_WIDTH - size::PANE_W;
        assert_eq!(main_width, 1040.0);
        assert!(main_width < size::COLUMN_MIN_W * size::COLUMN_COUNT as f32);
    }

    #[test]
    fn traffic_light_container_centres_a_14pt_light_at_y26() {
        assert_eq!(size::TRAFFIC_LIGHT_TOP + 14.0 / 2.0, 26.0);
    }
}
