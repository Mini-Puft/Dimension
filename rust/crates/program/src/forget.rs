//! What the uninstaller asks for before the program goes: everything Dimension left outside its own folder.
//!
//! That is every entry in the settings of an AI assistant that starts this very program, which would point at nothing
//! afterwards, and the folders of views that were being worked out. The person's own files go only when they said so, and then to the
//! Recycle Bin.

use std::fs;
use std::path::{Path, PathBuf};

use dimension_connect::{ALL, Place};

/// What could not be done, as the exit code: the sum of these.
const LINK_STAYS: u8 = 1;
const FILES_STAY: u8 = 2;

/// `standards` and `projects`: these go too.
pub fn run(standards: bool, projects: bool) -> u8 {
    let mut stays = 0;
    let Some(home) = std::env::home_dir() else { return LINK_STAYS | if standards || projects { FILES_STAY } else { 0 } };
    if let (Ok(program), Some(place)) = (std::env::current_exe(), Place::own()) {
        for assistant in ALL {
            if let Err(why) = assistant.disconnect(&place, &program) {
                eprintln!("The entry for Dimension in the settings of {} stays: {why}.", assistant.name());
                stays |= LINK_STAYS;
            }
        }
    }
    clear_views(&std::env::temp_dir());
    let folder = home.join("Documents").join("Dimension");
    let going = own_files(&folder, standards, projects);
    if !going.is_empty() && (recycle(&going).is_err() || going.iter().any(|path| path.exists())) {
        eprintln!("Not all files in {} could be moved to the Recycle Bin.", folder.display());
        stays |= FILES_STAY;
    }
    clear_folders(&folder);
    stays
}

/// What the person keeps in their folder: the standards, or everything else, or both.
fn own_files(folder: &Path, standards: bool, projects: bool) -> Vec<PathBuf> {
    if standards && projects {
        return Some(folder.to_path_buf()).filter(|folder| folder.is_dir()).into_iter().collect();
    }
    let inside = fs::read_dir(folder).into_iter().flatten().flatten();
    let is_standards = |name: &std::ffi::OsStr| name.eq_ignore_ascii_case("Standards");
    inside.filter(|entry| if is_standards(&entry.file_name()) { standards } else { projects }).map(|entry| entry.path()).collect()
}

/// The folders Dimension made, when there is nothing in them but its own page on adding standards.
fn clear_folders(folder: &Path) {
    let standards = folder.join("Standards");
    let page = standards.join("How to add your standards.txt");
    if fs::read_dir(&standards).is_ok_and(|inside| inside.flatten().all(|entry| entry.path() == page)) {
        fs::remove_file(&page).ok();
    }
    for empty in [&standards, &folder.join("Templates"), folder] {
        fs::remove_dir(empty).ok(); // (fails when there is something in it)
    }
}

/// A view that was stopped halfway can leave its folder, `dimension-hlr-` with numbers, among the temporary files.
fn clear_views(temporary: &Path) {
    for entry in fs::read_dir(temporary).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().and_then(|n| n.strip_prefix("dimension-hlr-")).is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
        if ours && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            fs::remove_dir_all(entry.path()).ok();
        }
    }
}

#[cfg(windows)]
fn recycle(paths: &[PathBuf]) -> Result<(), String> {
    use winsafe::{SHFILEOPSTRUCT, SHFileOperation, WString, co};

    let mut from = WString::from_str_vec(&paths.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>());
    let mut job = SHFILEOPSTRUCT::default();
    job.wFunc = co::FO::DELETE;
    // Where there is no Recycle Bin Windows asks before it deletes for good.
    job.fFlags = co::FOF::ALLOWUNDO | co::FOF::NOCONFIRMATION | co::FOF::SILENT | co::FOF::WANTNUKEWARNING;
    job.set_pFrom(Some(&mut from));
    SHFileOperation(&mut job).map_err(|why| why.to_string())
}

#[cfg(not(windows))]
fn recycle(_: &[PathBuf]) -> Result<(), String> {
    Err("There is no Recycle Bin.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("dimension-forget-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn standards_and_project_files_go_apart_from_each_other() {
        let folder = Folder::new("own");
        for file in ["Standards/iso-1101/doc.md", "Templates/a.dsdt", "Title block.yaml"] {
            fs::create_dir_all(folder.0.join(file).parent().unwrap()).unwrap();
            fs::write(folder.0.join(file), "x").unwrap();
        }
        let names = |standards, projects| {
            let mut names: Vec<String> = own_files(&folder.0, standards, projects).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        assert!(names(false, false).is_empty());
        assert_eq!(names(true, false), ["Standards"]);
        assert_eq!(names(false, true), ["Templates", "Title block.yaml"]);
        assert_eq!(own_files(&folder.0, true, true), std::slice::from_ref(&folder.0));
        assert!(own_files(&folder.0.join("nothing"), true, true).is_empty());
    }

    #[test]
    fn only_empty_folders_are_cleared() {
        let folder = Folder::new("empty");
        let own = folder.0.join("Dimension");
        fs::create_dir_all(own.join("Standards/iso-1101")).unwrap();
        fs::create_dir_all(own.join("Templates")).unwrap();
        fs::write(own.join("Standards/How to add your standards.txt"), "x").unwrap();
        clear_folders(&own);
        assert!(own.join("Standards/How to add your standards.txt").exists() && !own.join("Templates").exists());
        fs::remove_dir(own.join("Standards/iso-1101")).unwrap();
        clear_folders(&own);
        assert!(!own.exists());
    }

    #[test]
    fn only_folders_of_views_leave_the_temporary_files() {
        let folder = Folder::new("views");
        for name in ["dimension-hlr-12-3", "dimension-hlr-mine", "dimension-other"] {
            fs::create_dir_all(folder.0.join(name).join("inside")).unwrap();
        }
        clear_views(&folder.0);
        let mut left: Vec<String> = fs::read_dir(&folder.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["dimension-hlr-mine", "dimension-other"]);
    }
}
