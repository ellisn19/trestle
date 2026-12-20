use alacritty_terminal::vte::ansi::Color;

#[derive(Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub color: Color,
}

pub fn runs(cells: impl IntoIterator<Item = (char, Color)>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (character, color) in cells {
        match runs.last_mut() {
            Some(run) if run.color == color => run.text.push(character),
            _ => runs.push(Run {
                text: character.to_string(),
                color,
            }),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::NamedColor;

    #[test]
    fn adjacent_cells_with_the_same_colour_form_one_run() {
        let red = Color::Named(NamedColor::Red);
        let plain = Color::Named(NamedColor::Foreground);
        let styled = runs([
            ('a', red),
            ('b', red),
            ('c', plain),
            ('d', plain),
            ('e', red),
        ]);
        assert_eq!(
            styled,
            vec![
                Run {
                    text: "ab".to_owned(),
                    color: red,
                },
                Run {
                    text: "cd".to_owned(),
                    color: plain,
                },
                Run {
                    text: "e".to_owned(),
                    color: red,
                },
            ]
        );
    }
}
