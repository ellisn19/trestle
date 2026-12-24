use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use trestle_core::{DEFAULT_PALETTE, Palette};

pub struct SavedPalette {
    path: PathBuf,
}

impl SavedPalette {
    pub fn beside(socket: &Path) -> Self {
        Self {
            path: socket.with_file_name("palette"),
        }
    }

    pub fn read(&self) -> &'static Palette {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|name| Palette::named(name.trim_end()))
            .unwrap_or(DEFAULT_PALETTE)
    }

    pub fn save(&self, palette: &Palette) -> io::Result<()> {
        if fs::symlink_metadata(&self.path).is_ok_and(|existing| !existing.is_file()) {
            let path = self.path.display();
            return Err(io::Error::other(format!("{path} is not an ordinary file")));
        }
        let unfinished = self.path.with_extension("new");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&unfinished)?;
        writeln!(file, "{}", palette.name)?;
        file.sync_all()?;
        fs::rename(&unfinished, &self.path)
    }
}
