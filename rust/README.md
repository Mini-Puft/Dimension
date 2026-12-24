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
| `kernel` | Connects to OpenCascade for comparison tests, and is not part of a normal build |

## Tests

A few tests are skipped because they need large models that are not in the repository. The rest should all pass.

Some comments in the code mention the Python version. That was the first version of Dimension, and this one replaced it.

## Installer

Install Python 3 and [Inno Setup 6](https://jrsoftware.org/isinfo.php). Then run this command in the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build.ps1
```

The installer is saved in `installer-out`.

## Documentation

The user guide and the built-in manual are generated, so please edit their sources instead.

- **Manual:** Edit the files in `docs/manual`, and then run `python scripts/build_manual.py`.
- **User guide:** Edit the tool descriptions in `rust/crates/tools`. In this folder, run `cargo run -q -p dimension-tools --example describe > tools.json`. Then run `python scripts/make_guide.py rust/tools.json` in the project folder.
- **Rules:** The source of `data/rules/rulebook.json` is not included, because it refers to licensed standards.
