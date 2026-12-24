//! The drawings the tests work on: copies, in a folder that goes with the test.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};

use dimension_document::Kit;
use dimension_sheet::DataFolder;

use crate::desk::Desk;
use crate::document::Sheet;

static KIT: LazyLock<Arc<Kit>> = LazyLock::new(|| Kit::load(DataFolder::find().unwrap(), None).unwrap());

pub fn kit() -> dimension_document::Result<Arc<Kit>> {
    Ok(KIT.clone())
}

pub fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().map(|p| dimension_document::paths::resolved(&p)).unwrap()
}

/// A folder of its own for one test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("dimension-window-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let folder = dimension_document::paths::resolved(&std::env::temp_dir()).join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// The plate of the examples: four views, 16 dimensions and callouts, notes.
    pub fn plate(&self) -> PathBuf {
        let project = project();
        for (from, to) in [("examples/models/plate.step", "plate.step"), ("tests/drawings/plate.dsd", "plate.dsd")] {
            std::fs::copy(project.join(from), self.join(to)).unwrap();
        }
        // Saved once: the drawing in the examples was made with an earlier writing of the same model, which would be said.
        static SAVED: OnceLock<String> = OnceLock::new();
        let file = self.join("plate.dsd");
        let text = SAVED.get_or_init(|| {
            let text = std::fs::read_to_string(&file).unwrap().replace("../../examples/models/plate.step", "plate.step");
            std::fs::write(&file, text).unwrap();
            let mut desk = Desk::new(KIT.clone());
            desk.open(&file.to_string_lossy()).unwrap();
            desk.session.doc.save(None).unwrap();
            std::fs::read_to_string(&file).unwrap()
        });
        std::fs::write(&file, text).unwrap();
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The first sheet of the plate.
pub fn plate_sheet() -> Arc<Sheet> {
    static SHEET: LazyLock<Arc<Sheet>> = LazyLock::new(|| {
        let folder = Folder::new();
        let mut desk = Desk::new(KIT.clone());
        desk.open(&folder.plate().to_string_lossy()).unwrap();
        desk.state().sheet.unwrap()
    });
    SHEET.clone()
}
