//! Holds the answers "in the material or not" against `dimension-kernel`.
//!
//! points [count] file.step ...
//! For each model `count` random points in its box, and as many again within 0.02 mm of its faces, where it is hardest.
use std::path::Path;
use std::time::Instant;

use dimension_kernel as occ;
use dimension_solid as own;

const TOLERANCE: f64 = 1e-6;

/// A small random number maker (xorshift), so that every run asks the same.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let count = args.first().and_then(|a| a.parse::<usize>().ok()).inspect(|_| drop(args.remove(0))).unwrap_or(2000);
    let mut wrong = 0;
    for file in &args {
        let path = Path::new(file);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let (Ok(a), Ok(b)) = (own::Shape::read_step(path), occ::Shape::read(path, occ::FileKind::Step)) else { continue };
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let [x0, y0, z0, x1, y1, z1] = a.bbox();
        let (lo, size) = ([x0, y0, z0], [x1 - x0, y1 - y0, z1 - z0]);
        let mut points: Vec<[f64; 3]> = (0..count).map(|_| std::array::from_fn(|i| lo[i] + size[i] * (dice.roll() * 1.1 - 0.05))).collect();
        if b.mesh(0.5, 0.5).is_ok() {
            let triangles = b.triangles().unwrap_or_default();
            for _ in 0..if triangles.is_empty() { 0 } else { count } {
                let t = triangles[(dice.roll() * triangles.len() as f64) as usize];
                let (mut r, mut s) = (dice.roll(), dice.roll());
                if r + s > 1.0 {
                    (r, s) = (1.0 - r, 1.0 - s);
                }
                points.push(std::array::from_fn(|i| t[0][i] + (t[1][i] - t[0][i]) * r + (t[2][i] - t[0][i]) * s + (dice.roll() - 0.5) * 0.04));
            }
        }
        let clock = Instant::now();
        let ask = a.classifier();
        let mine: Vec<_> = points.iter().map(|&p| ask.place(p, TOLERANCE)).collect();
        let time = clock.elapsed().as_secs_f64();
        let clock = Instant::now();
        // Asked about a group whose solids touch, the yardstick errs; asked one by one it does not.
        let solids: Vec<occ::Shape> = (0..b.solid_count()).filter_map(|i| b.solid(i)).collect();
        let mut asks: Vec<_> = if solids.len() > 1 { solids.iter().map(|s| s.classifier().unwrap()).collect() } else { vec![b.classifier().unwrap()] };
        let theirs: Vec<_> = points
            .iter()
            .map(|&p| {
                let all: Vec<occ::Place> = asks.iter_mut().map(|a| a.place(p, TOLERANCE)).collect();
                [occ::Place::OnSurface, occ::Place::Unknown, occ::Place::Inside].into_iter().find(|w| all.contains(w)).unwrap_or(occ::Place::Outside)
            })
            .collect();
        let time_occ = clock.elapsed().as_secs_f64();
        let differ: Vec<usize> = (0..points.len()).filter(|&i| format!("{:?}", mine[i]) != format!("{:?}", theirs[i])).collect();
        wrong += differ.len();
        let inside = mine.iter().filter(|&&p| p == own::Place::Inside).count();
        println!("{name:26} {:5} points, {inside:5} inside, {:3} differ   {:7.1} / {:7.1} ms", points.len(), differ.len(), time * 1e3, time_occ * 1e3);
        for &i in differ.iter().take(4) {
            let near: Vec<_> = (0..6).map(|k| { let mut q = points[i]; q[k / 2] += if k % 2 == 0 { 1e-4 } else { -1e-4 }; asks.iter_mut().any(|a| a.place(q, TOLERANCE) == occ::Place::Inside) }).collect();
            println!("      {:?}: {:?} for {:?}; the yardstick on inside 0.0001 mm away: {near:?}", points[i], mine[i], theirs[i]);
        }
    }
    println!("{} files, {wrong} answers differ", args.len());
}
