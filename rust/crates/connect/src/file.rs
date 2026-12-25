//! Changing a file that belongs to another program.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

/// Claude Code writes its settings only while it holds the folder `NAME.lock`; so does this, and it harms nobody else.
pub struct Lock(PathBuf);

impl Lock {
    pub fn take(file: &Path) -> io::Result<Lock> {
        let mut name = file.as_os_str().to_owned();
        name.push(".lock");
        let lock = PathBuf::from(name);
        for _ in 0..30 {
            match fs::create_dir(&lock) {
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => sleep(Duration::from_millis(100)),
                made => return made.map(|()| Lock(lock)),
            }
        }
        Err(io::Error::other("another program is writing to its settings"))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        fs::remove_dir(&self.0).ok();
    }
}

/// Writes the file again as `new` makes it; None leaves it alone. A file that does not exist is empty before.
pub fn change(file: &Path, new: impl FnOnce(&str) -> io::Result<Option<String>>) -> io::Result<()> {
    let known = file.is_file();
    if let Some(folder) = file.parent().filter(|_| !known) {
        fs::create_dir_all(folder)?;
    }
    let file = &if known { fs::canonicalize(file)? } else { file.to_path_buf() };
    let _lock = Lock::take(file)?;
    let read = || if file.is_file() { fs::read_to_string(file) } else { Ok(String::new()) };
    let text = read()?;
    let Some(new) = new(&text)? else { return Ok(()) };
    let mut beside = file.as_os_str().to_owned();
    beside.push(".dimension");
    let beside = PathBuf::from(beside);
    let written = fs::write(&beside, new).and_then(|()| {
        if read()? != text {
            return Err(io::Error::other("its settings have just been changed by another program"));
        }
        fs::rename(&beside, file)
    });
    if written.is_err() {
        fs::remove_file(&beside).ok();
    }
    written
}
