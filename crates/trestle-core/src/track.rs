#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub text: String,
    pub playing: bool,
}

impl Track {
    pub fn new(state: &str, name: &str, artist: &str) -> Option<Self> {
        let playing = match state {
            "Playing" => true,
            "Paused" => false,
            _ => return None,
        };
        let name = on_one_line(name);
        let artist = on_one_line(artist);
        if name.is_empty() {
            return None;
        }
        let text = if artist.is_empty() {
            name
        } else {
            format!("{name} / {artist}")
        };
        Some(Self { text, playing })
    }
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(text: &str, playing: bool) -> Option<Track> {
        Some(Track {
            text: text.to_owned(),
            playing,
        })
    }

    #[test]
    fn a_playing_or_paused_track_shows_its_name_and_artist_in_capitals() {
        assert_eq!(
            Track::new("Playing", "Night Train", "The Örebro Trio"),
            track("NIGHT TRAIN / THE ÖREBRO TRIO", true)
        );
        assert_eq!(
            Track::new("Paused", "Night Train", "The Örebro Trio"),
            track("NIGHT TRAIN / THE ÖREBRO TRIO", false)
        );
    }

    #[test]
    fn a_track_with_no_artist_shows_its_name_alone() {
        assert_eq!(
            Track::new("Playing", "Episode 12", ""),
            track("EPISODE 12", true)
        );
    }

    #[test]
    fn nothing_shows_when_stopped_or_when_the_message_is_not_understood() {
        assert_eq!(Track::new("Stopped", "Night Train", "Trio"), None);
        assert_eq!(Track::new("", "Night Train", "Trio"), None);
        assert_eq!(Track::new("Playing", "", "Trio"), None);
    }

    #[test]
    fn line_breaks_and_spaces_around_the_text_are_removed() {
        assert_eq!(
            Track::new("Playing", " Night\nTrain ", "Trio\t"),
            track("NIGHT TRAIN / TRIO", true)
        );
        assert_eq!(Track::new("Playing", " \n ", "Trio"), None);
    }
}
