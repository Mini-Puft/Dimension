// Draws a sheet from its segments and triangles. Pixels here are those of the finer picture the sheet is drawn into; `step`
// of them make one pixel of the screen.

struct View {
    // Sheet millimetres at the upper left corner of the picture.
    corner: vec2f,
    // Pixels per millimetre.
    scale: f32,
    step: f32,
    // The part of the picture being drawn: its upper left corner and its size.
    tile: vec2f,
    size: vec2f,
}

@group(0) @binding(0) var<uniform> view: View;
// One bit for every item that is highlighted.
@group(0) @binding(1) var<storage, read> lit: array<u32>;

@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var smooth_sampler: sampler;

const LIT = vec3f(200.0, 30.0, 30.0) / 255.0;
const ROUND_START = 1u;
const ROUND_END = 2u;
const SNAP = 4u;

fn pixels(mm: vec2f) -> vec2f {
    return vec2f(mm.x - view.corner.x, view.corner.y - mm.y) * view.scale;
}

fn clip(at: vec2f) -> vec4f {
    let t = (at - view.tile) / view.size * 2.0 - 1.0;
    return vec4f(t.x, -t.y, 0.0, 1.0);
}

fn ink(colour: vec4f, item: u32) -> vec3f {
    if item > 0u && (lit[item / 32u] >> (item % 32u) & 1u) == 1u {
        return LIT;
    }
    return colour.rgb;
}

struct Line {
    @builtin(position) at: vec4f,
    // Along the line from its start, and across it from its middle.
    @location(0) place: vec2f,
    @location(1) @interpolate(flat) length_half: vec2f,
    @location(2) @interpolate(flat) colour: vec3f,
    @location(3) @interpolate(flat) flags: u32,
}

// The middle of a pixel of the screen for an odd width, the edge of one for an even width.
fn sharp(at: vec2f, width: f32) -> vec2f {
    let whole = at / view.step;
    return select(round(whole), floor(whole) + 0.5, width % 2.0 == 1.0) * view.step;
}

@vertex
fn line(@builtin(vertex_index) corner: u32, @location(0) a: vec2f, @location(1) b: vec2f, @location(2) mm: f32, @location(3) colour: vec4f, @location(4) item: u32, @location(5) flags: u32) -> Line {
    var from_ = pixels(a);
    var to = pixels(b);
    // Never thinner than one pixel of the screen.
    var width = max(mm * view.scale / view.step, 1.0);
    if (flags & SNAP) != 0u {
        width = round(width);
        from_ = sharp(from_, width);
        to = sharp(to, width);
    }
    let half = width * view.step / 2.0;
    let run = to - from_;
    let long = length(run);
    var u = vec2f(1.0, 0.0);
    if long > 1e-6 {
        u = run / long;
    }
    let v = vec2f(-u.y, u.x);
    let out = half + 1.0;
    let along = select(-out, long + out, (corner & 1u) == 1u);
    let across = select(-out, out, (corner & 2u) == 2u);
    return Line(clip(from_ + u * along + v * across), vec2f(along, across), vec2f(long, half), ink(colour, item), flags);
}

fn covered(line: Line) -> f32 {
    let long = line.length_half.x;
    let half = line.length_half.y;
    let beyond = max(-line.place.x, line.place.x - long);
    let round_end = select((line.flags & ROUND_END) != 0u, (line.flags & ROUND_START) != 0u, -line.place.x > line.place.x - long);
    if round_end {
        return clamp(half + 0.5 - length(vec2f(max(beyond, 0.0), line.place.y)), 0.0, 1.0);
    }
    return clamp(half + 0.5 - abs(line.place.y), 0.0, 1.0) * clamp(0.5 - beyond, 0.0, 1.0);
}

// For the blending in which the darker wins.
@fragment
fn dark_line(line: Line) -> @location(0) vec4f {
    return vec4f(mix(vec3f(1.0), line.colour, covered(line)), 1.0);
}

@fragment
fn light_line(line: Line) -> @location(0) vec4f {
    let c = covered(line);
    return vec4f(line.colour * c, c);
}

struct Fill {
    @builtin(position) at: vec4f,
    @location(0) @interpolate(flat) colour: vec3f,
}

@vertex
fn fill(@location(0) at: vec2f, @location(1) colour: vec4f, @location(2) item: u32) -> Fill {
    return Fill(clip(pixels(at)), ink(colour, item));
}

@fragment
fn filled(fill: Fill) -> @location(0) vec4f {
    return vec4f(fill.colour, 1.0);
}

struct Pictured {
    @builtin(position) at: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn pictured(@location(0) at: vec2f, @location(1) uv: vec2f) -> Pictured {
    return Pictured(clip(pixels(at)), uv);
}

@fragment
fn from_picture(p: Pictured) -> @location(0) vec4f {
    return textureSample(picture, smooth_sampler, p.uv);
}
