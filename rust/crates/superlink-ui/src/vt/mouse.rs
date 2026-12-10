use super::Screen;

#[derive(Clone, Default)]
pub(super) struct MouseModes {
    tracking: Option<u16>,
    sgr: bool,
}

impl MouseModes {
    pub(super) fn set(&mut self, mode: u16, enabled: bool) {
        if mode == 1006 {
            self.sgr = enabled;
        } else if enabled {
            self.tracking = Some(mode);
        } else if self.tracking == Some(mode) {
            self.tracking = None;
        }
    }
}

impl Screen {
    pub fn mouse_tracking(&self) -> bool {
        self.mouse.tracking.is_some()
    }

    /// Wheel presses use buttons 64/65, with one-based cell coordinates.
    /// SGR encoding alone does not enable mouse reporting.
    pub fn mouse_wheel(&self, up: bool, col: usize, row: usize, modifiers: u8) -> Vec<u8> {
        if !self.mouse_tracking() {
            return Vec::new();
        }
        let button = (if up { 64 } else { 65 }) + (modifiers & 28);
        let x = col.min(self.cols - 1) + 1;
        let y = row.min(self.rows - 1) + 1;
        if self.mouse.sgr {
            format!("\x1b[<{button};{x};{y}M").into_bytes()
        } else {
            vec![
                27,
                b'[',
                b'M',
                button + 32,
                x.min(223) as u8 + 32,
                y.min(223) as u8 + 32,
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_wheel_tracks_application_modes_and_cell_coordinates() {
        let mut screen = Screen::new(300, 40);
        let mut parser = vte::Parser::new();
        screen.feed(&mut parser, b"\x1b[?1049h\x1b[?1000h\x1b[?1006h");
        assert_eq!(screen.mouse_wheel(true, 270, 4, 0), b"\x1b[<64;271;5M");
        assert_eq!(screen.mouse_wheel(false, 999, 999, 16), b"\x1b[<81;300;40M");
        screen.feed(&mut parser, b"\x1b[?1000l");
        assert!(!screen.mouse_tracking());
        assert!(screen.mouse_wheel(true, 0, 0, 0).is_empty());
    }

    #[test]
    fn legacy_wheel_and_reset_do_not_leak_reporting_into_shell() {
        let mut screen = Screen::new(300, 40);
        let mut parser = vte::Parser::new();
        for mode in [1000, 1002, 1003] {
            screen.feed(&mut parser, format!("\x1b[?{mode}h").as_bytes());
            assert_eq!(
                screen.mouse_wheel(false, 999, 0, 0),
                [27, 91, 77, 97, 255, 33]
            );
            screen.feed(&mut parser, format!("\x1b[?{mode}l").as_bytes());
            assert!(!screen.mouse_tracking());
        }
        screen.feed(&mut parser, b"\x1b[?1006h");
        assert!(!screen.mouse_tracking());
        screen.feed(&mut parser, b"\x1b[?1003h\x1bc");
        assert!(!screen.mouse_tracking());
    }
}
