use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

use trestle_term::{PALETTES, SavedPalette};

struct TestDir(PathBuf);

impl TestDir {
    fn new(label: &str) -> Self {
        let name = format!("trestle-palette-{}-{label}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).expect("create the test folder");
        Self(dir)
    }

    fn saved_palette(&self) -> SavedPalette {
        SavedPalette::beside(&self.0.join("trestle.sock"))
    }

    fn file(&self) -> PathBuf {
        self.0.join("palette")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn every_saved_palette_is_read_back_in_place_of_the_last() {
    let dir = TestDir::new("read-back");
    for palette in &PALETTES {
        dir.saved_palette().save(palette).expect("save the palette");
        assert_eq!(dir.saved_palette().read().name, palette.name);
    }
}

#[test]
fn the_file_holds_one_line_that_only_the_user_can_read() {
    let dir = TestDir::new("file");
    dir.saved_palette()
        .save(&PALETTES[4])
        .expect("save the palette");

    let text = fs::read_to_string(dir.file()).expect("read the file");
    let mode = fs::metadata(dir.file())
        .expect("read the file's mode")
        .permissions()
        .mode();
    let files = fs::read_dir(&dir.0).expect("list the folder").count();

    assert_eq!(text, "nord\n");
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(files, 1);
}

#[test]
fn a_missing_or_damaged_file_gives_violet() {
    let dir = TestDir::new("damaged");
    assert_eq!(dir.saved_palette().read().name, "violet");
    for contents in [b"".as_slice(), b"pink\n", b"nord\ngreen\n", b"\xff\xfe"] {
        fs::write(dir.file(), contents).expect("write the file");
        assert_eq!(dir.saved_palette().read().name, "violet", "{contents:?}");
    }
}

#[test]
fn a_file_written_by_hand_without_a_line_ending_is_read() {
    let dir = TestDir::new("by-hand");
    fs::write(dir.file(), "nord").expect("write the file");
    assert_eq!(dir.saved_palette().read().name, "nord");
}

#[test]
fn saving_in_a_missing_folder_is_an_error() {
    let dir = TestDir::new("missing-folder");
    let saved = SavedPalette::beside(&dir.0.join("missing").join("trestle.sock"));
    assert!(saved.save(&PALETTES[4]).is_err());
}

#[test]
fn saving_does_not_replace_a_control_socket_with_the_same_name() {
    for name in ["palette", "palette.new"] {
        let dir = TestDir::new(name);
        let socket = dir.0.join(name);
        let _listener = UnixListener::bind(&socket).expect("bind the socket");

        let saved = SavedPalette::beside(&socket).save(&PALETTES[4]);

        assert!(saved.is_err(), "{name}");
        UnixStream::connect(&socket).expect("the socket still answers");
    }
}
