//! A time limit for the exact hidden lines of big parts.
//!
//! OpenCascade cannot be stopped once it has begun, so it works in a helper process that can. Our own kernel looks at
//! the clock itself and needs no helper; of the helper's settings only the time counts there.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use dimension_shape::EXACT_TIMEOUT;

use super::Camera;
use super::hlr::ViewLines;
use crate::body::Body;
use crate::error::{Error, Result};

#[cfg(feature = "occt")]
pub use process::{GUARD_FACES, hlr_worker};

/// How to start the helper process for the exact method: this program with these arguments, followed by the three
/// arguments of `hlr_worker`. The program started must hand them to `hlr_worker` and end with status 0 when it is Ok.
#[derive(Debug, Clone)]
pub struct ExactHelper {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// Seconds before the helper is stopped and the view is drawn by the fast method.
    pub timeout: f64,
}

impl ExactHelper {
    pub fn new(program: impl Into<PathBuf>, args: impl IntoIterator<Item = impl Into<OsString>>) -> ExactHelper {
        ExactHelper { program: program.into(), args: args.into_iter().map(Into::into).collect(), timeout: EXACT_TIMEOUT }
    }
}

/// Seconds allowed for one view.
pub(super) fn limit(helper: Option<&ExactHelper>) -> f64 {
    helper.map_or(EXACT_TIMEOUT, |h| h.timeout)
}

/// The exact lines of a view. None when they are not found in time.
#[cfg(feature = "occt")]
pub(super) fn lines_in_time(body: &Body, camera: &Camera, deflection: f64, tangent_edges: bool, helper: Option<&ExactHelper>) -> Result<Option<ViewLines>> {
    match helper {
        // Big enough that the exact method might run long: do it in a helper with a time limit.
        Some(helper) if body.faces.len() > GUARD_FACES => process::guarded_lines(&body.shape, camera, deflection, tangent_edges, helper),
        _ => super::exact_lines(&body.shape, camera, deflection, tangent_edges).map(Some),
    }
}

/// The exact lines of a view. None when they are not found in time.
#[cfg(not(feature = "occt"))]
pub(super) fn lines_in_time(body: &Body, camera: &Camera, deflection: f64, tangent_edges: bool, helper: Option<&ExactHelper>) -> Result<Option<ViewLines>> {
    let limit = std::time::Duration::try_from_secs_f64(limit(helper).max(0.0)).ok();
    let raw = body.shape.hidden_lines_within(camera.eye, camera.right, deflection, tangent_edges, limit)?;
    Ok(raw.map(super::hlr::tidied))
}

/// There is no helper process with our own kernel; a program may still offer the command.
#[cfg(not(feature = "occt"))]
pub fn hlr_worker(_: &Path, _: &Path, _: &str) -> Result<()> {
    Err(Error::new("This version of Dimension works out its views without a helper process."))
}

#[cfg(feature = "occt")]
mod process {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use dimension_shape::{FileKind, Shape};
    use serde::{Deserialize, Serialize};

    use super::*;
    use crate::project::exact_lines;
    use crate::vec::Vec3;

    /// Below this many faces the exact method always finishes in a few seconds.
    pub const GUARD_FACES: usize = 900;

    /// What the helper has to work out, as handed over on its command line.
    #[derive(Serialize, Deserialize)]
    struct Job {
        eye: Vec3,
        right: Vec3,
        up: Vec3,
        deflection: f64,
        tangent: bool,
    }

    /// A folder of its own in the temporary directory, removed with its files when done.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new() -> std::io::Result<TempFolder> {
            static SERIAL: AtomicU32 = AtomicU32::new(0);
            loop {
                let name = format!("dimension-hlr-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed));
                let folder = std::env::temp_dir().join(name);
                match std::fs::create_dir(&folder) {
                    Ok(()) => return Ok(TempFolder(folder)),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            // Only ever holds the two files of one job; left behind in the temporary directory if it cannot be removed.
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The exact projection in a helper process. None when it does not finish in time or fails there.
    pub fn guarded_lines(shape: &Shape, camera: &Camera, deflection: f64, tangent_edges: bool, helper: &ExactHelper) -> Result<Option<ViewLines>> {
        let here = || exact_lines(shape, camera, deflection, tangent_edges).map(Some);
        let Ok(folder) = TempFolder::new() else { return here() };
        let (brep, out) = (folder.0.join("shape.brep"), folder.0.join("lines.json"));
        shape.write_native(&brep)?;
        let job = Job { eye: camera.eye, right: camera.right, up: camera.up, deflection, tangent: tangent_edges };
        let spec = serde_json::to_string(&job).map_err(|e| Error::new(e.to_string()))?;
        let mut command = Command::new(&helper.program);
        // The helper's output is only used to notice that it has ended.
        command.args(&helper.args).arg(&brep).arg(&out).arg(spec).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        // When the helper cannot be started at all the work is done here.
        let Ok(mut child) = command.spawn() else { return here() };
        let (ended, wait) = mpsc::channel();
        if let Some(mut stdout) = child.stdout.take() {
            std::thread::spawn(move || {
                let _ = stdout.read_to_end(&mut Vec::new());
                let _ = ended.send(());
            });
        }
        let in_time = wait.recv_timeout(Duration::from_secs_f64(helper.timeout.max(0.0))).is_ok();
        if !in_time {
            let _ = child.kill();
        }
        let good = child.wait().is_ok_and(|status| status.success());
        if !in_time || !good {
            return Ok(None);
        }
        let text = std::fs::read(&out).map_err(|e| Error::new(format!("The lines worked out by the helper could not be read: {e}")))?;
        serde_json::from_slice(&text).map(Some).map_err(|e| Error::new(format!("The lines worked out by the helper could not be read: {e}")))
    }

    /// Run in the helper process: read the shape, project it, write the lines.
    pub fn hlr_worker(brep: &Path, out: &Path, spec: &str) -> Result<()> {
        let job: Job = serde_json::from_str(spec).map_err(|e| Error::new(format!("Bad job: {e}")))?;
        let shape = Shape::read(brep, FileKind::Native)?;
        let lines = exact_lines(&shape, &Camera { eye: job.eye, right: job.right, up: job.up }, job.deflection, job.tangent)?;
        let text = serde_json::to_vec(&lines).map_err(|e| Error::new(e.to_string()))?;
        std::fs::write(out, text).map_err(|e| Error::new(format!("{} could not be written: {e}", out.display())))
    }
}
