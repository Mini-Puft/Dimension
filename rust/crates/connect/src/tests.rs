use std::fs;

use serde_json::{Value, json};

use super::*;

const PROGRAM: &str = r"C:\Program Files\Dimension\Dimension-mcp.exe";

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let path = std::env::temp_dir().join(format!("dimension-connect-{name}-{}", std::process::id()));
        fs::remove_dir_all(&path).ok();
        fs::create_dir_all(&path).unwrap();
        Home(path)
    }

    fn write(&self, file: &str, text: &str) -> PathBuf {
        let file = self.0.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }

    fn json(&self, file: &str) -> Value {
        serde_json::from_str(&fs::read_to_string(self.0.join(file)).unwrap()).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn only_what_is_on_the_computer_is_offered() {
    let home = Home::new("here");
    let place = Place::in_home(&home.0);
    assert!(here(&place).is_empty());
    assert!(ALL.iter().all(|one| one.connect(&place, Path::new(PROGRAM)).is_err() && one.disconnect(&place, Path::new(PROGRAM)).is_ok()));
    assert_eq!(fs::read_dir(&home.0).unwrap().count(), 0, "nothing is made for a program that is not there");
    for folder in [".claude", "AppData/Roaming/Claude", ".codex", ".gemini", "AppData/Roaming/Code/User", ".grok"] {
        fs::create_dir_all(home.0.join(folder)).unwrap();
    }
    assert_eq!(here(&place), ALL);
    assert!(ALL.iter().all(|one| Assistant::by_id(one.id()) == Some(*one)));
    assert_eq!(of_bits(bits([Assistant::Copilot, Assistant::ClaudeCode])).collect::<Vec<_>>(), [Assistant::ClaudeCode, Assistant::Copilot]);
    assert_eq!(of_bits(bits(ALL)).collect::<Vec<_>>(), ALL);
}

#[test]
fn each_is_connected_and_disconnected_in_its_own_form() {
    let home = Home::new("each");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    for folder in [".claude", "AppData/Roaming/Claude", ".codex", ".gemini", ".copilot", ".grok"] {
        fs::create_dir_all(home.0.join(folder)).unwrap();
    }
    for one in ALL {
        assert!(!one.is_connected(&place, program));
        one.connect(&place, program).unwrap();
        assert!(one.is_connected(&place, program), "{one:?}");
        let before = fs::read_to_string(one.file(&place).unwrap()).unwrap();
        one.connect(&place, program).unwrap();
        assert_eq!(fs::read_to_string(one.file(&place).unwrap()).unwrap(), before, "{one:?} has one entry, not two");
    }
    assert_eq!(home.json(".claude.json"), json!({"mcpServers": {"dimension": {"type": "stdio", "command": PROGRAM, "args": ["mcp"]}}}));
    assert_eq!(home.json(".copilot/mcp-config.json"), json!({"mcpServers": {"dimension": {"type": "stdio", "command": PROGRAM, "args": ["mcp"], "tools": ["*"]}}}));
    for file in ["AppData/Roaming/Claude/claude_desktop_config.json", ".gemini/settings.json"] {
        assert_eq!(home.json(file), json!({"mcpServers": {"dimension": {"command": PROGRAM, "args": ["mcp"]}}}));
    }
    assert_eq!(home.json(".cursor/mcp.json"), json!({"mcpServers": {"dimension": {"type": "stdio", "command": PROGRAM, "args": ["mcp"]}}}));
    let codex = fs::read_to_string(home.0.join(".codex/config.toml")).unwrap();
    assert!(codex.starts_with("[mcp_servers.dimension]\n"), "{codex}");
    for one in ALL {
        one.disconnect(&place, program).unwrap();
        assert!(!one.is_connected(&place, program), "{one:?}");
    }
}

#[test]
fn all_other_settings_stay_as_they_are() {
    let home = Home::new("others");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    let before = "{\n  \"cost\": 0.1234567890123,\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"C:\\\\Other\\\\server.exe\"\n    }\n  },\n  \"last\": 1e21,\n  \"name\": \"é \\\" 1.0\"\n}\n";
    let file = home.write(".claude.json", before);
    Assistant::ClaudeCode.connect(&place, program).unwrap();
    let mut wanted: Value = serde_json::from_str(before).unwrap();
    wanted["mcpServers"]["dimension"] = json!({"type": "stdio", "command": PROGRAM, "args": ["mcp"]});
    assert_eq!(home.json(".claude.json"), wanted);
    Assistant::ClaudeCode.disconnect(&place, program).unwrap();
    assert_eq!(serde_json::from_str::<Value>(before).unwrap(), home.json(".claude.json"));
    let after = fs::read_to_string(&file).unwrap();
    assert!(after.find("\"cost\"") < after.find("\"last\"") && after.find("\"last\"") < after.find("\"name\"") && after.ends_with("}\n"));
    assert_eq!(fs::read_dir(&home.0).unwrap().count(), 1, "nothing is left beside the settings");
}

#[test]
fn entries_of_a_project_and_of_every_desktop_app_go_too() {
    let home = Home::new("all");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    let entry = json!({"command": "c:/program files/dimension/dimension-mcp.exe"});
    let elsewhere = json!({"command": r"C:\Other\Dimension-mcp.exe"});
    home.write(".claude.json", &json!({"mcpServers": {"a": entry, "b": elsewhere}, "projects": {"C:/Parts": {"mcpServers": {"c": entry}}}}).to_string());
    let desktops = ["AppData/Local/Claude-Data/claude_x/claude_desktop_config.json", "AppData/Roaming/Claude/claude_desktop_config.json", "AppData/Local/Packages/Claude_x/LocalCache/Roaming/Claude/claude_desktop_config.json"];
    for file in desktops {
        home.write(file, &json!({"mcpServers": {"dimension": entry}, "theme": "dark"}).to_string());
    }
    Assistant::ClaudeCode.disconnect(&place, program).unwrap();
    Assistant::ClaudeDesktop.disconnect(&place, program).unwrap();
    assert_eq!(home.json(".claude.json"), json!({"mcpServers": {"b": elsewhere}, "projects": {"C:/Parts": {"mcpServers": {}}}}));
    for file in desktops {
        assert_eq!(home.json(file), json!({"mcpServers": {}, "theme": "dark"}));
    }
    // The newest place is the one it is added to.
    Assistant::ClaudeDesktop.connect(&place, program).unwrap();
    assert!(home.json(desktops[0])["mcpServers"]["dimension"].is_object() && home.json(desktops[1])["mcpServers"] == json!({}));
}

#[test]
fn settings_that_are_not_understood_are_not_written() {
    let home = Home::new("untouched");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    for text in ["{ // a remark\n}", "[]", "{\"mcpServers\": 3}", "nonsense"] {
        let file = home.write(".gemini/settings.json", text);
        assert!(Assistant::Gemini.connect(&place, program).is_err());
        Assistant::Gemini.disconnect(&place, program).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    for text in ["a = ", "mcp_servers = { other = { command = \"x\" } }\n", "mcp_servers = 3\n"] {
        let file = home.write(".codex/config.toml", text);
        assert!(Assistant::Codex.connect(&place, program).is_err(), "{text}");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    let text = format!("mcp_servers = {{ dimension = {{ command = '{PROGRAM}' }} }}\n");
    let file = home.write(".codex/config.toml", &text);
    assert!(Assistant::Codex.disconnect(&place, program).is_err(), "an entry that stays is not passed over in silence");
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn a_file_another_program_is_writing_is_left_alone() {
    let home = Home::new("locked");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    let file = home.write(".claude.json", "{}");
    let lock = file::Lock::take(&fs::canonicalize(&file).unwrap()).unwrap();
    assert!(Assistant::ClaudeCode.connect(&place, program).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
    drop(lock);
    Assistant::ClaudeCode.connect(&place, program).unwrap();
}

#[test]
fn a_moved_dimension_keeps_what_the_person_added_and_other_programs_keep_the_name() {
    let home = Home::new("moved");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    home.write(".claude.json", &json!({"mcpServers": {"dimension": {"command": r"D:\Old\Dimension-mcp.exe", "args": ["mcp", "--allow", r"C:\Parts"]}}}).to_string());
    Assistant::ClaudeCode.connect(&place, program).unwrap();
    assert_eq!(home.json(".claude.json"), json!({"mcpServers": {"dimension": {"command": PROGRAM, "args": ["mcp", "--allow", r"C:\Parts"]}}}));
    home.write(".gemini/settings.json", &json!({"mcpServers": {"dimension": {"command": "python"}}}).to_string());
    Assistant::Gemini.connect(&place, program).unwrap();
    assert_eq!(home.json(".gemini/settings.json"), json!({"mcpServers": {"dimension": {"command": "python"}, "dimension-drawings": {"command": PROGRAM, "args": ["mcp"]}}}));
}

#[test]
fn remarks_and_other_tables_of_codex_stay() {
    let home = Home::new("codex");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    let before = "# mine\nmodel = \"x\" # the one I like\n\n[mcp_servers.other]\ncommand = \"npx\"\nargs = [\n  \"-y\",\n  \"[a]\",\n]\n\n[mcp_servers.other.env]\nKEY = \"1\"\n\n[[rules]]\nname = \"a\"\n";
    let file = home.write(".codex/config.toml", before);
    Assistant::Codex.connect(&place, program).unwrap();
    let with = fs::read_to_string(&file).unwrap();
    assert!(with.starts_with(before) && with.contains("\n\n[mcp_servers.dimension]\n"), "{with}");
    Assistant::Codex.disconnect(&place, program).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    // Written by Codex itself, in another way and in the middle.
    let own = "[mcp_servers.\"dimension\"]\ncommand = 'c:\\program files\\dimension\\dimension-mcp.exe'\nargs = [\n  \"mcp\",\n]\n\n[mcp_servers.dimension.env]\nA = \"b\"\n\n[tui]\ntheme = \"dark\"\n";
    fs::write(&file, own).unwrap();
    Assistant::Codex.disconnect(&place, program).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "[tui]\ntheme = \"dark\"\n");
}

#[test]
fn only_one_is_connected_at_a_time() {
    let home = Home::new("one");
    let (place, program) = (Place::in_home(&home.0), Path::new(PROGRAM));
    for folder in [".claude", ".codex", ".gemini"] {
        fs::create_dir_all(home.0.join(folder)).unwrap();
    }
    let connected = || of_bits(super::connected(&place, program)).collect::<Vec<_>>();
    assert_eq!(told(super::connected(&place, program)), None);
    for one in [Assistant::ClaudeCode, Assistant::Codex, Assistant::Codex] {
        assert!(choose(&place, program, Some(one)).is_empty());
        assert_eq!(connected(), [one]);
        assert_eq!(told(one.bit()), Some(format!("{} is connected", one.name())));
    }
    assert_eq!(told(bits(ALL)).as_deref(), Some("6 assistants are connected"));
    // One that cannot be connected does not take the place of the one before.
    home.write(".gemini/settings.json", "{ // a remark\n}");
    assert_eq!(choose(&place, program, Some(Assistant::Gemini))[0].0, Assistant::Gemini);
    assert_eq!(connected(), [Assistant::Codex]);
    assert!(choose(&place, program, None).is_empty() && connected().is_empty());
}

#[test]
fn what_is_copied_by_hand_names_the_program() {
    let [json, yaml] = by_hand(Path::new(PROGRAM));
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap()["mcpServers"]["dimension"], json!({"command": PROGRAM, "args": ["mcp"]}));
    assert_eq!(yaml, format!("mcp_servers:\n  dimension:\n    command: '{PROGRAM}'\n    args: ['mcp']\n"));
}

#[test]
fn what_is_connected_by_hand_can_be_chosen_too() {
    let home = Home::new("hand");
    let place = Place::in_home(&home.0);
    assert_eq!(choices(offered(&place), false), [(LOCAL_AGENT, "Local Open Agent")]);
    for folder in [".cursor", "AppData/Local/Programs/Grok Bot"] {
        fs::create_dir_all(home.0.join(folder)).unwrap();
    }
    let names = |short| choices(offered(&place), short).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
    assert_eq!(names(false), ["Grok Build (Cursor)", "Grok Bot", "Local Open Agent"]);
    assert_eq!(names(true)[0], "Grok Build");
    // The installer hears of them in an exit code.
    assert!(u8::try_from(bits(ALL) | BY_HAND).is_ok());
}
