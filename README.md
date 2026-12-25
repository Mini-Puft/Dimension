# <img src="data/icon.png" width="56" align="absmiddle" alt=""> Dimension

Dimension turns Fusion 360 parts, and any other STEP or IGES file, into dimensioned drawings that follow ASME or ISO practice. An AI assistant can make the drawing for you, or you can make it yourself in the Windows app.

![The Dimension window with a drawing of a bearing pedestal](docs/images/window.png)

## Download

Download `Dimension-Setup.exe` from the [latest release](https://github.com/Mini-Puft/Dimension/releases/latest) and run it. You need a 64-bit version of Windows 10 or 11.

The installer is not digitally signed, so Windows may warn you about an unknown publisher. To continue, choose **More info** and then **Run anyway**.

To remove Dimension, use **Installed apps** in the Windows settings or **Uninstall Dimension** in the Start menu. Your own files are kept unless you choose otherwise.

## Features

- Dimension imports single parts and assemblies from STEP and IGES files.
- It draws standard, isometric, section, detail and auxiliary views.
- It finds holes, patterns, diameters, fillets, chamfers, slots and bends, and attaches dimensions to them.
- It supports tolerances, fits, GD&T, threads, surface finishes, welds, balloons and parts lists.
- It arranges the dimensions around the part and keeps them, the notes and the leaders at a readable distance.
- It checks the drawing against 77 drafting rules and corrects most mistakes by itself.
- When the part changes, it updates the drawing and keeps the dimensions in place.
- It exports PDF, DXF, SVG and PNG files.

## Example drawings

These drawings were made with Dimension from the [sample models](examples/README.md). Click a picture to see it at full size.

| Bearing pedestal | Stepped spindle | Gearbox cover assembly |
| --- | --- | --- |
| [![Drawing of a bearing pedestal](examples/drawings/bearing-pedestal.png)](examples/drawings/bearing-pedestal.png) | [![Drawing of a stepped spindle](examples/drawings/stepped-spindle.png)](examples/drawings/stepped-spindle.png) | [![Drawing of a gearbox cover assembly](examples/drawings/gearbox-cover-assembly.png)](examples/drawings/gearbox-cover-assembly.png) |

## Use it with an AI assistant

Dimension connects to AI assistants through the Model Context Protocol (MCP). It finds Claude Code, Claude Desktop, Codex, Gemini CLI, GitHub Copilot, Grok Build (formerly Cursor) and Grok Bot on your computer. Choose one during installation, or later under **Help > Connect an AI assistant**. Then restart the assistant. Only one is connected at a time. Grok Bot is connected in its own window; Dimension shows you what to enter.

Claude Code has been tested. The others are set up from their makers' documentation, so please [report a problem](https://github.com/Mini-Puft/Dimension/issues) if one does not connect.

Any other assistant that can start a local MCP server works too, such as Hermes Agent with an open model. Choose **Local Open Agent** to copy the settings. Most assistants take this form:

```json
{
  "mcpServers": {
    "dimension": {
      "command": "C:\\Program Files\\Dimension\\Dimension-mcp.exe",
      "args": ["mcp", "--allow", "C:\\Parts"]
    }
  }
}
```

Replace `C:\Parts` with a folder the assistant may save drawings in. Hermes Agent uses YAML, which you can copy in the same place. Without `--allow`, it can save only beside the part or drawing it has open.

Then describe the drawing you want:

> Make a drawing of `C:\Parts\pump_shaft.step` on an A3 sheet, using ASME and millimetres. The bearing seats are k6. Export it as a PDF.

When the drawing is ready, it opens on your screen for review. Mark anything you want changed and add a note, and the assistant will correct it.

## Use it by hand

1. Export your part from Fusion 360 as a STEP file.
2. Open Dimension and import the file. The standard views are placed for you.
3. Choose a tool from the toolbar and click the feature you want to dimension.
4. Check the drawing, and then export it.

The [user guide](docs/USER_GUIDE.md) explains every tool. If you need a part to practise on, try one of the [sample models](examples/README.md).

## Standards

Dimension includes its own [dimensioning manual](docs/manual), a set of drawing rules and two free US government references. It does not include ASME, ISO or AWS standards, because their publishers sell them. If you own copies, you can add them to your library, and Dimension will search them first. They stay on your computer.

## Limitations

- Always check a drawing before you make a part from it.
- STEP files do not contain threads, materials or tolerances, so you need to provide them. The [Fusion 360 script](integrations/fusion/dimension_export.py) can export threads and materials along with the part.
- Dimension cannot open DWG, Parasolid or mesh files.
- It does not change your models or unfold sheet metal.

## Build from source

Install [Rust](https://rustup.rs) 1.100 or later and the Visual C++ build tools. Then run:

```powershell
cd rust
cargo run --release -p dimension-window
```

The [developer notes](rust/README.md) describe the code, the tests and the installer.

## Help

If something goes wrong, please [open an issue](https://github.com/Mini-Puft/Dimension/issues). Attach the STEP file and the drawing if you are able to share them.

## Licence

Dimension is free to use, change and share under the [Apache License 2.0](LICENSE). Its manual is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The fonts, libraries and government documents have their own terms, which are listed in the [notice](NOTICE).

Dimension is an independent project and is not affiliated with Autodesk, Anthropic, ASME, ISO or AWS.
