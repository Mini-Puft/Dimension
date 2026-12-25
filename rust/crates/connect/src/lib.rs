//! The AI assistants on this computer that can start Dimension, and the entry for it in their settings.
//!
//! Each of them reads a file in the person's own folder that names the programs it may start (MCP servers). Dimension is
//! added there only when the person asks for it, and the uninstaller takes out every entry that starts this very program.

mod file;
mod json;
mod toml;

use std::io;
use std::path::{Path, PathBuf};

/// An assistant Dimension knows how to connect to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assistant {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Gemini,
    Copilot,
    /// The desktop app that was called Cursor, and the one for the terminal, which reads the same file.
    GrokBuild,
}

pub const ALL: [Assistant; 6] = [Assistant::ClaudeCode, Assistant::ClaudeDesktop, Assistant::Codex, Assistant::Gemini, Assistant::Copilot, Assistant::GrokBuild];

/// The folders of a person: a test has its own.
#[derive(Debug, Clone)]
pub struct Place {
    home: PathBuf,
    /// Where Claude Code keeps everything, when the person moved it.
    claude: Option<PathBuf>,
    roaming: PathBuf,
    local: PathBuf,
    codex: PathBuf,
    copilot: PathBuf,
}

impl Place {
    /// Those of the person this program runs for.
    pub fn own() -> Option<Place> {
        let given = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let mut place = Place::in_home(&std::env::home_dir()?);
        place.roaming = given("APPDATA").unwrap_or(place.roaming);
        place.local = given("LOCALAPPDATA").unwrap_or(place.local);
        place.claude = given("CLAUDE_CONFIG_DIR");
        place.codex = given("CODEX_HOME").unwrap_or(place.codex);
        place.copilot = given("COPILOT_HOME").unwrap_or(place.copilot);
        Some(place)
    }

    pub fn in_home(home: &Path) -> Place {
        let data = home.join("AppData");
        Place { home: home.into(), claude: None, roaming: data.join("Roaming"), local: data.join("Local"), codex: home.join(".codex"), copilot: home.join(".copilot") }
    }

    /// Where the desktop app of Claude may keep its settings: it depends on its age and on where it was installed from.
    fn claude_desktop(&self) -> Vec<PathBuf> {
        let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let mut folders: Vec<PathBuf> = inside(self.local.join("Claude-Data")).filter(|path| path.is_dir()).collect();
        folders.push(self.roaming.join("Claude"));
        let of_claude = |path: &PathBuf| path.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().contains("claude"));
        folders.extend(inside(self.local.join("Packages")).filter(of_claude).map(|path| path.join("LocalCache").join("Roaming").join("Claude")));
        folders.into_iter().map(|folder| folder.join("claude_desktop_config.json")).collect()
    }
}

/// How the entry is written.
#[derive(Debug, Clone, Copy)]
enum Form {
    /// JSON, with `"type": "stdio"` or without it, and with the list of tools Copilot wants.
    Json { kind: bool, tools: bool },
    Toml,
}

impl Assistant {
    /// Its short name for commands and messages.
    pub fn id(self) -> &'static str {
        match self {
            Assistant::ClaudeCode => "claude-code",
            Assistant::ClaudeDesktop => "claude-desktop",
            Assistant::Codex => "codex",
            Assistant::Gemini => "gemini",
            Assistant::Copilot => "copilot",
            Assistant::GrokBuild => "grok-build",
        }
    }

    pub fn by_id(id: &str) -> Option<Assistant> {
        ALL.into_iter().find(|one| one.id() == id)
    }

    /// Its place in a number that stands for several of them, as the installer passes them on.
    pub fn bit(self) -> u32 {
        1 << ALL.iter().position(|one| *one == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Assistant::ClaudeCode => "Claude Code",
            Assistant::ClaudeDesktop => "Claude Desktop",
            Assistant::Codex => "Codex",
            Assistant::Gemini => "Gemini CLI",
            Assistant::Copilot => "GitHub Copilot",
            Assistant::GrokBuild => "Grok Build",
        }
    }

    fn form(self) -> Form {
        match self {
            Assistant::ClaudeCode | Assistant::GrokBuild => Form::Json { kind: true, tools: false },
            Assistant::Copilot => Form::Json { kind: true, tools: true },
            Assistant::ClaudeDesktop | Assistant::Gemini => Form::Json { kind: false, tools: false },
            Assistant::Codex => Form::Toml,
        }
    }

    /// Every file that can hold its settings, the one it reads first.
    fn files(self, place: &Place) -> Vec<PathBuf> {
        match self {
            Assistant::ClaudeCode => vec![place.claude.as_ref().unwrap_or(&place.home).join(".claude.json")],
            Assistant::ClaudeDesktop => place.claude_desktop(),
            Assistant::Codex => vec![place.codex.join("config.toml")],
            Assistant::Gemini => vec![place.home.join(".gemini").join("settings.json")],
            Assistant::Copilot => vec![place.copilot.join("mcp-config.json")],
            Assistant::GrokBuild => vec![place.home.join(".cursor").join("mcp.json")],
        }
    }

    /// The file its entry goes into; None when the assistant is not on this computer.
    fn file(self, place: &Place) -> Option<PathBuf> {
        let files = self.files(place);
        if let Some(there) = files.iter().find(|file| file.is_file()) {
            return Some(there.clone());
        }
        let here = match self {
            Assistant::ClaudeCode => place.claude.clone().unwrap_or_else(|| place.home.join(".claude")).is_dir(),
            // VS Code reads the settings of Copilot, and may never have made the folder.
            Assistant::Copilot => place.copilot.is_dir() || place.roaming.join("Code").join("User").is_dir(),
            Assistant::GrokBuild => [".cursor", ".grok"].iter().any(|folder| place.home.join(folder).is_dir()),
            _ => return files.into_iter().find(|file| file.parent().is_some_and(Path::is_dir)),
        };
        files.into_iter().next().filter(|_| here)
    }

    pub fn is_here(self, place: &Place) -> bool {
        self.file(place).is_some()
    }

    /// Whether one of its entries starts this program.
    pub fn is_connected(self, place: &Place, program: &Path) -> bool {
        self.files(place).iter().filter_map(|file| std::fs::read_to_string(file).ok()).any(|text| match self.form() {
            Form::Json { .. } => json::has(&text, program),
            Form::Toml => toml::has(&text, program),
        })
    }

    /// Adds an entry that starts `program`. One that is there already stays as it is.
    pub fn connect(self, place: &Place, program: &Path) -> io::Result<()> {
        let file = self.file(place).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{} is not on this computer", self.name())))?;
        file::change(&file, |text| match self.form() {
            Form::Json { kind, tools } => json::with(text, program, kind, tools),
            Form::Toml => toml::with(text, program),
        })
    }

    /// Takes every entry that starts `program` out of its settings.
    pub fn disconnect(self, place: &Place, program: &Path) -> io::Result<()> {
        let mut done = Ok(());
        for file in self.files(place).iter().filter(|file| file.is_file()) {
            let one = file::change(file, |text| match self.form() {
                Form::Json { .. } => Ok(json::without(text, program)),
                Form::Toml => Ok(toml::without(text, program)),
            });
            done = done.and(one);
        }
        if done.is_ok() && self.is_connected(place, program) {
            return Err(io::Error::other("the entry is written in a way that is not understood"));
        }
        done
    }
}

/// Lets this assistant start `program`, and none of the others: two of them at work in one drawing would get in each
/// other's way. None takes `program` out of all of them. Gives those that could not be changed; when the chosen one is
/// among them the others are left as they were.
pub fn choose(place: &Place, program: &Path, chosen: Option<Assistant>) -> Vec<(Assistant, io::Error)> {
    if let Some(chosen) = chosen
        && let Err(why) = chosen.connect(place, program)
    {
        return vec![(chosen, why)];
    }
    let others = ALL.into_iter().filter(|one| Some(*one) != chosen);
    others.filter_map(|one| one.disconnect(place, program).err().map(|why| (one, why))).collect()
}

/// In a number for several assistants, two that the person connects by hand. Grok Bot keeps its connections with its maker
/// and not in a file:
pub const GROK_BOT: u32 = 1 << ALL.len();
/// and this is one that is not known here, such as Hermes Agent or another that runs an open model.
pub const LOCAL_AGENT: u32 = GROK_BOT << 1;
pub const BY_HAND: u32 = GROK_BOT | LOCAL_AGENT;

/// All that can be chosen on this computer, as bits.
pub fn offered(place: &Place) -> u32 {
    let grok_bot = place.local.join("Programs").join("Grok Bot").is_dir() || place.home.join(".grokbot").is_dir();
    bits(here(place)) | LOCAL_AGENT | if grok_bot { GROK_BOT } else { 0 }
}

/// Those that start `program` now, as bits. There can be several from before.
pub fn connected(place: &Place, program: &Path) -> u32 {
    bits(here(place).into_iter().filter(|one| one.is_connected(place, program)))
}

/// What is connected, in words; nothing for none.
pub fn told(connected: u32) -> Option<String> {
    let mut all = of_bits(connected);
    let first = all.next()?;
    Some(match all.count() {
        0 => format!("{} is connected", first.name()),
        more => format!("{} assistants are connected", more + 1),
    })
}

/// The bits one by one, each with the name to show; `short` where there is little room.
pub fn choices(bits: u32, short: bool) -> Vec<(u32, &'static str)> {
    let name = |one: Assistant| if one == Assistant::GrokBuild && !short { "Grok Build (Cursor)" } else { one.name() };
    let mut all: Vec<_> = of_bits(bits).map(|one| (one.bit(), name(one))).collect();
    all.extend([(GROK_BOT, "Grok Bot"), (LOCAL_AGENT, "Local Open Agent")].into_iter().filter(|(bit, _)| bits & bit != 0));
    all
}

/// What to add to the settings of an assistant that is not among [`ALL`]: as JSON, and as YAML, which Hermes Agent has.
pub fn by_hand(program: &Path) -> [String; 2] {
    let path = program.to_string_lossy();
    let entry = serde_json::json!({"mcpServers": {"dimension": {"command": path, "args": ["mcp"]}}});
    let yaml = format!("mcp_servers:\n  dimension:\n    command: '{}'\n    args: ['mcp']\n", path.replace('\'', "''"));
    [format!("{entry:#}\n"), yaml]
}

/// The assistants on this computer.
pub fn here(place: &Place) -> Vec<Assistant> {
    ALL.into_iter().filter(|one| one.is_here(place)).collect()
}

/// The assistants a number stands for.
pub fn of_bits(bits: u32) -> impl Iterator<Item = Assistant> + Clone {
    ALL.into_iter().filter(move |one| bits & one.bit() != 0)
}

/// The number that stands for these.
pub fn bits(these: impl IntoIterator<Item = Assistant>) -> u32 {
    these.into_iter().map(Assistant::bit).sum()
}

fn same_file(written: &str, program: &Path) -> bool {
    let plain = |path: &str| path.trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase();
    plain(written) == plain(&program.to_string_lossy())
}

/// Whether this is Dimension in another folder, where it was before.
fn moved(written: &str) -> bool {
    written.rsplit(['/', '\\']).next().is_some_and(|name| name.eq_ignore_ascii_case("Dimension-mcp.exe"))
}

fn not_understood() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "its settings could not be read")
}

/// The name of the entry; the second when something else has the first.
const NAMES: [&str; 2] = ["dimension", "dimension-drawings"];

#[cfg(test)]
mod tests;
