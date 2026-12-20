use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config, Term};

struct WindowSize;

impl Dimensions for WindowSize {
    fn total_lines(&self) -> usize {
        24
    }

    fn screen_lines(&self) -> usize {
        24
    }

    fn columns(&self) -> usize {
        80
    }
}

#[test]
fn term_constructs_with_default_config_and_void_listener() {
    let term = Term::new(Config::default(), &WindowSize, VoidListener);
    assert_eq!(term.columns(), 80);
    assert_eq!(term.screen_lines(), 24);
}
