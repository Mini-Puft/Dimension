//! What the uninstaller asks for before the program goes: everything Dimension left outside its own folder.
//!
//! That is the entry in the settings of Claude that starts this very program, which would point at nothing afterwards, and
//! the folders of views that were being worked out. The person's own files go only when they said so, and then to the
//! Recycle Bin.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use serde_json::Value;

/// What could not be done, as the exit code: the sum of these.
const LINK_STAYS: u8 = 1;
const FILES_STAY: u8 = 2;

/// `standards` and `projects`: these go too.
pub fn run(standards: bool, projects: bool) -> u8 {
    let mut stays = 0;
    let Some(home) = std::env::home_dir() else { return LINK_STAYS | if standards || projects { FILES_STAY } else { 0 } };
    if let Ok(program) = std::env::current_exe() {
        for settings in settings_of_claude(&home) {
            if let Err(why) = unlink(&settings, &program) {
                eprintln!("The entry in {} stays: {why}", settings.display());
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

/// Where Claude Code and Claude Desktop, also the one of the Microsoft Store, keep the programs they start.
fn settings_of_claude(home: &Path) -> Vec<PathBuf> {
    let desktop = Path::new("Claude").join("claude_desktop_config.json");
    let folder = |name: &str, usual: &str| std::env::var_os(name).map_or_else(|| home.join("AppData").join(usual), PathBuf::from);
    let mut found = vec![home.join(".claude.json"), folder("APPDATA", "Roaming").join(&desktop)];
    let packages = fs::read_dir(folder("LOCALAPPDATA", "Local").join("Packages")).into_iter().flatten().flatten();
    let of_claude = packages.filter(|p| p.file_name().to_string_lossy().to_lowercase().contains("claude"));
    found.extend(of_claude.map(|p| p.path().join("LocalCache").join("Roaming").join(&desktop)));
    found.retain(|path| path.is_file());
    found
}

fn same_file(written: &str, program: &Path) -> bool {
    let plain = |path: &str| path.trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase();
    plain(written) == plain(&program.to_string_lossy())
}

/// Takes the entries that start `program` out of the settings; whether there were any.
fn without(settings: &mut Value, program: &Path) -> bool {
    fn take(within: &mut Value, program: &Path) -> bool {
        let Some(servers) = within.get_mut("mcpServers").and_then(Value::as_object_mut) else { return false };
        let before = servers.len();
        servers.retain(|_, entry| !entry.get("command").and_then(Value::as_str).is_some_and(|command| same_file(command, program)));
        servers.len() < before
    }
    let mut found = take(settings, program);
    // Claude Code keeps those of a single project with the project.
    for project in settings.get_mut("projects").and_then(Value::as_object_mut).into_iter().flat_map(|p| p.values_mut()) {
        found |= take(project, program);
    }
    found
}

/// Claude Code writes its settings only while it holds the folder `NAME.lock`; so does this.
struct Lock(PathBuf);

impl Lock {
    fn take(file: &Path) -> io::Result<Lock> {
        let mut name = file.as_os_str().to_owned();
        name.push(".lock");
        let lock = PathBuf::from(name);
        for _ in 0..30 {
            match fs::create_dir(&lock) {
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => sleep(Duration::from_millis(100)),
                made => return made.map(|()| Lock(lock)),
            }
        }
        Err(io::Error::other("Claude is writing to it"))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        fs::remove_dir(&self.0).ok();
    }
}

/// Writes the settings again without the entries for this program. A file that has none is not touched, and neither is
/// one that is not understood.
fn unlink(file: &Path, program: &Path) -> io::Result<()> {
    let file = &fs::canonicalize(file)?;
    let _lock = Lock::take(file)?;
    let text = fs::read_to_string(file)?;
    let Ok(mut settings) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { return Ok(()) };
    if !without(&mut settings, program) {
        return Ok(());
    }
    let mut new = serde_json::to_string_pretty(&settings)?;
    if text.ends_with('\n') {
        new.push('\n');
    }
    let beside = file.with_extension("json.dimension");
    let written = fs::write(&beside, new).and_then(|()| {
        if fs::read_to_string(file)? != text {
            return Err(io::Error::other("it has just been changed"));
        }
        fs::rename(&beside, file)
    });
    if written.is_err() {
        fs::remove_file(&beside).ok();
    }
    written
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

    const PROGRAM: &str = r"C:\Program Files\Dimension\Dimension-mcp.exe";

    #[test]
    fn only_the_entries_of_this_program_leave_the_settings() {
        let folder = Folder::new("settings");
        let file = folder.0.join(".claude.json");
        let before = r#"{
  "cost": 0.1234567890123,
  "mcpServers": {
    "other": {
      "command": "C:\\Other\\Dimension-mcp.exe"
    },
    "mine": {
      "command": "c:/program files/dimension/dimension-mcp.exe",
      "args": [
        "mcp"
      ]
    }
  },
  "projects": {
    "C:/Parts": {
      "mcpServers": {
        "dimension": {
          "command": "C:\\Program Files\\Dimension\\Dimension-mcp.exe"
        }
      },
      "last": 1e21
    }
  },
  "name": "é \" 1.0"
}
"#;
        fs::write(&file, before).unwrap();
        unlink(&file, Path::new(PROGRAM)).unwrap();
        let after = fs::read_to_string(&file).unwrap();
        let mut wanted: Value = serde_json::from_str(before).unwrap();
        wanted["mcpServers"].as_object_mut().unwrap().remove("mine");
        wanted["projects"]["C:/Parts"]["mcpServers"] = serde_json::json!({});
        assert_eq!(serde_json::from_str::<Value>(&after).unwrap(), wanted);
        assert!(after.find("\"cost\"") < after.find("\"projects\"") && after.find("\"projects\"") < after.find("\"name\"") && after.ends_with("}\n"));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1, "nothing is left beside the settings");
    }

    #[test]
    fn settings_without_the_program_or_not_understood_are_not_written() {
        let folder = Folder::new("untouched");
        for text in ["{ \"mcpServers\":{\"a\":{\"command\":\"b\"}} }", "{ // a remark\n}", ""] {
            let file = folder.0.join("settings.json");
            fs::write(&file, text).unwrap();
            unlink(&file, Path::new(PROGRAM)).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
    }

    #[test]
    fn settings_claude_is_writing_are_left_alone() {
        let folder = Folder::new("locked");
        let file = folder.0.join("settings.json");
        let text = format!("{{\"mcpServers\":{{\"a\":{{\"command\":{}}}}}}}", serde_json::json!(PROGRAM));
        fs::write(&file, &text).unwrap();
        let lock = Lock::take(&fs::canonicalize(&file).unwrap()).unwrap();
        assert!(unlink(&file, Path::new(PROGRAM)).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        drop(lock);
        unlink(&file, Path::new(PROGRAM)).unwrap();
        assert_ne!(fs::read_to_string(&file).unwrap(), text);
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
