//! Cuts every body of a file by many planes with our own kernel, and tells which cuts are refused, lose material or have
//! an open skin. A refused cut is tried again a hair beside, as a section view does: see geom's project/section.rs.
//! Usage: planes FILE COUNT [BODY or - [SEED [SECONDS]]]

use std::path::Path;
use std::time::Instant;

use dimension_solid::{Shape, SolidError};

/// Numbers from 0 to 1, the same ones on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn direction(&mut self) -> [f64; 3] {
        let (z, turn) = (2.0 * self.roll() - 1.0, std::f64::consts::TAU * self.roll());
        let r = (1.0 - z * z).sqrt();
        [r * turn.cos(), r * turn.sin(), z]
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, count, rest @ ..] = &args[..] else { return println!("planes FILE COUNT [BODY or - [SEED [SECONDS]]]") };
    let path = Path::new(file);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let count: usize = count.parse().expect("COUNT is a number");
    let number = |i: usize| rest.get(i).filter(|s| *s != "-").map(|s| s.parse::<usize>().expect("a number"));
    let (begin, most) = (Instant::now(), number(2).map_or(f64::INFINITY, |s| s as f64));
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15u64.wrapping_mul(number(1).unwrap_or(0) as u64 * 2 + 1));
    let read = if name.to_lowercase().contains(".ig") { dimension_iges::read_as(path, dimension_iges::LooseFaces::Joined).map(|r| r.0) } else { Shape::read_step(path) };
    let whole = match read {
        Ok(shape) => shape,
        Err(e) => return println!("{name}: {}", e.0),
    };
    let (mut tried, mut retried, mut refused, mut unbalanced, mut open, mut slowest) = (0, 0, 0, 0, 0, 0.0f64);
    let bodies = whole.solid_count();
    'all: for body in (0..bodies).filter(|b| number(0).is_none_or(|only| only == *b)) {
        let Some(solid) = whole.solid(body) else { continue };
        let (volume, b) = (solid.volume(), solid.bbox());
        let reach = (0..3).map(|k| b[k + 3] - b[k]).fold(1.0, f64::max) * 4.0 + 10.0;
        // As a section view moves its plane, in shares of the size of the part.
        let hair = reach / 4.0 * 1e-5;
        let shifts = [0.0, 0.3, -0.3, 0.9, -0.9, 3.0 + 0.005 / hair, -3.0 - 0.005 / hair];
        for k in 0..count {
            if begin.elapsed().as_secs_f64() > most {
                println!("  {name} stopped at body {body} of {bodies}, plane {k}");
                break 'all;
            }
            let normal = match k % 5 {
                0 => [1.0, 0.0, 0.0],
                1 => [0.0, 1.0, 0.0],
                2 => [0.0, 0.0, 1.0],
                3 => [0.8, 0.6, 0.0],
                _ => dice.direction(),
            };
            // Now and then through the middle, where most sections go.
            let at: [f64; 3] = std::array::from_fn(|i| b[i] + (b[i + 3] - b[i]) * if k % 10 < 3 { 0.5 } else { 0.02 + 0.96 * dice.roll() });
            let clock = Instant::now();
            let halves = |by: f64| {
                let at: [f64; 3] = std::array::from_fn(|i| at[i] + normal[i] * by * hair);
                let [p, q] = [true, false].map(|towards| solid.cut(&Shape::half_space(at, normal, reach, towards)?));
                Ok::<_, SolidError>([p?, q?])
            };
            let first = halves(0.0);
            slowest = slowest.max(clock.elapsed().as_secs_f64());
            tried += 1;
            let mut said = Vec::new();
            let made = match first {
                Ok(made) => Some(made),
                Err(e) => {
                    said.push(e.0);
                    let made = shifts[1..].iter().find_map(|&by| halves(by).ok());
                    if made.is_some() { retried += 1 } else { refused += 1 }
                    said.push(if made.is_some() { "made beside".into() } else { "refused".into() });
                    made
                }
            };
            if let Some(made) = made {
                let lost = volume - made[0].volume() - made[1].volume();
                if lost.abs() > 2e-4 * volume.abs() {
                    unbalanced += 1;
                    said.push(format!("{lost:.4} of {volume:.4} is lost"));
                }
                if !made.iter().all(|half| half.mesh(0.1, 0.4).is_closed()) {
                    open += 1;
                    said.push("an open skin".into());
                }
            }
            if said.is_empty() {
                continue;
            }
            let said = said.join("; ");
            println!("  {name} body {body} plane {k} at {at:?} square to {normal:?}: {said}");
        }
    }
    println!("{name}: {bodies} bodies, {tried} cuts, {retried} retried, {refused} refused, {unbalanced} unbalanced, {open} open, slowest {slowest:.2} s");
}
