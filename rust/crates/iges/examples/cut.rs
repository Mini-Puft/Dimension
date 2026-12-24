//! Cuts parts read from IGES files in half: `cut [--joined] FILE...`. To see whether they are sound solids.

use dimension_iges::LooseFaces;

fn main() {
    let mut loose = LooseFaces::AsWritten;
    for word in std::env::args().skip(1) {
        if word == "--joined" {
            loose = LooseFaces::Joined;
            continue;
        }
        let path = std::path::Path::new(&word);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let shape = if word.ends_with("step") { dimension_solid::Shape::read_step(path) } else { dimension_iges::read_as(path, loose).map(|r| r.0) };
        let Ok(shape) = shape else {
            println!("{name}: not read");
            continue;
        };
        let b = shape.bbox();
        let size = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
        let whole = shape.volume();
        let mut said = Vec::new();
        for axis in 0..3 {
            let half = |low: bool| {
                let (mut o, mut s) = ([b[0] - 1.0, b[1] - 1.0, b[2] - 1.0], size.map(|x| x + 2.0));
                s[axis] = size[axis] * 0.47 + 1.0;
                if !low {
                    o[axis] += s[axis];
                    s[axis] = size[axis] * 0.53 + 1.0;
                }
                let tool = dimension_solid::Shape::block(o, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], s)?;
                shape.cut(&tool).map(|s| s.volume())
            };
            said.push(match (half(true), half(false)) {
                (Ok(a), Ok(b)) => format!("{:.1e}", ((a + b) / whole - 1.0).abs()),
                (Err(e), _) | (_, Err(e)) => e.0,
            });
        }
        println!("{name}: {}", said.join(" | "));
    }
}
