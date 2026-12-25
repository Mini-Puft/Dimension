# Developer notes

Dimension is written entirely in Rust, including its solid modelling. Run these commands in this folder to build and test it:

```powershell
cargo build --release
cargo test --release
```

The build creates two programs in `target\release`. `Dimension.exe` is the Windows app, and `Dimension-mcp.exe` is the MCP server and command-line tool.

## Crates

| Crate | Purpose |
| --- | --- |
| `solid` | Reads STEP files, and measures, cuts and joins solids |
| `iges` | Reads IGES files |
| `hidden` | Separates visible lines from hidden ones |
| `shape` | Gives the other crates access to the geometry |
| `geom` | Finds features and creates views |
| `sheet` | Handles sheets, title blocks, lettering and drawing files |
| `place` | Arranges views, dimensions and callouts |
| `document` | Holds the open drawing and edits it |
| `review` | Checks drawings against the rules |
| `library` | Searches the standards and rules |
| `output` | Writes PDF, DXF, SVG and PNG files |
| `tools` | Defines the tools shared by the app and the MCP server |
| `window` | Builds the Windows app |
| `program` | Builds the MCP server |
| `splash` | Shows the start screen, also for the installer and the uninstaller |
| `workshop` | Generates the documentation and the icon, and checks each installer build |
| `kernel` | Connects to OpenCascade for comparison tests, and is not part of a normal build |

## Tests

A few tests are skipped because they need large models that are not in the repository. The rest should all pass.

Some comments in the code mention the Python version. That was the first version of Dimension, and this one replaced it.

## Installer

Install [Inno Setup 6](https://jrsoftware.org/isinfo.php). Then run this command in the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build.ps1
```

The installer is saved in `installer-out`.

## Documentation

The user guide and the built-in manual are generated, so please edit their sources instead. Run the commands in this folder.

- **Manual:** Edit the files in `docs/manual`, and then run `cargo run -p dimension-workshop -- manual`. To print it as a PDF, run `cargo run -p dimension-workshop -- manual-pdf manual.pdf`.
- **User guide:** Edit `docs/user-guide.source.md` or the tool descriptions in `rust/crates/tools`, and then run `cargo run -p dimension-workshop -- guide`.
- **Icon:** Edit `rust/crates/workshop/src/icon.rs`, and then run `cargo run -p dimension-workshop -- icon`.
- **Start screen:** Edit `rust/crates/workshop/src/splash.rs`, and then run `cargo run -p dimension-workshop -- splash`.
- **Rules:** The source of `data/rules/rulebook.json` is not included, because it refers to licensed standards.
