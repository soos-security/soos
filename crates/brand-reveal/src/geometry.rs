//! Brand contours, flattening, unrolling and laser trails (architect spec 2.1 "Geometry").
//!
//! The contours are the V17 prototype's (`Docs/prototypes/brand_reveal_prototype.html`):
//! `SYM = [OUTER_L, HOLE_L, rot(OUTER_L), rot(HOLE_L)]`, the unions "S + O" and "O + S" without
//! an inner seam, where `rot` is the half-turn `(x, y) -> (1752 − x, 219 − y)` about the centre.

/// Wordmark contour units: width and height.
pub const WORDMARK_SIZE: [f32; 2] = [1752.0, 219.0];
/// Centre of the wordmark, where every outer contour starts.
pub const WORDMARK_CENTRE: [f32; 2] = [876.0, 109.5];
/// Side of the star square in its own units.
pub const STAR_SIDE: f32 = 296.0;

/// The V17 wordmark union contours (prototype `SYM`): `OUTER_L`, `HOLE_L` and their half-turns
/// about the centre, absolute SVG path data (`M`, `L`, `H`, `V`, `C`, `Z` only).
pub const WORDMARK_CONTOURS: [&str; 4] = [
    "M876 109.5H821.25C851.488 109.5 876 134.012 876 164.25C876 194.488 851.488 219 821.25 219H492.75C462.512 219 438 194.488 438 164.25V191.625C438 206.744 425.744 219 410.625 219H0V109.5H54.75V164.25H238.97C251.223 164.25 254.228 147.195 242.713 143.008L0 54.75V27.375C0 12.2562 12.2562 0 27.375 0H438V54.75C438 24.5124 462.512 0 492.75 0H821.25C851.488 0 876 24.5124 876 54.75Z",
    "M821.25 164.25V82.125C821.25 67.0062 808.994 54.75 793.875 54.75H520.125C505.006 54.75 492.75 67.0062 492.75 82.125V109.5H383.25V54.75H199.03C186.778 54.7502 183.773 71.805 195.287 75.9924L438 164.25Z",
    "M876 109.5H930.75C900.512 109.5 876 84.988 876 54.75C876 24.512 900.512 0 930.75 0H1259.25C1289.488 0 1314 24.512 1314 54.75V27.375C1314 12.256 1326.256 0 1341.375 0H1752V109.5H1697.25V54.75H1513.03C1500.777 54.75 1497.772 71.805 1509.287 75.992L1752 164.25V191.625C1752 206.7438 1739.7438 219 1724.625 219H1314V164.25C1314 194.4876 1289.488 219 1259.25 219H930.75C900.512 219 876 194.4876 876 164.25Z",
    "M930.75 54.75V136.875C930.75 151.9938 943.006 164.25 958.125 164.25H1231.875C1246.994 164.25 1259.25 151.9938 1259.25 136.875V109.5H1368.75V164.25H1552.97C1565.222 164.2498 1568.227 147.195 1556.713 143.0076L1314 54.75Z",
];

/// The two star blades, each starting at the centre `(148, 148)`; the second is the half-turn of
/// the first.
pub const STAR_CONTOURS: [&str; 2] = [
    "M148 148V0C148 81.7381 214.262 148 296 148Z",
    "M148 148V296C148 214.262 81.7381 148 0 148Z",
];

/// Point of each wordmark contour where its two unroll fronts meet (prototype `ltr[i].e`, the
/// `out` title mode); every contour unrolls from its path start (length 0).
pub const WORDMARK_UNROLL_END_POINTS: [[f32; 2]; 4] = [
    [0.0, 164.25],
    [199.03, 54.75],
    [1752.0, 54.75],
    [1552.97, 164.25],
];

/// Indices of the wordmark contours that carry laser trails (the two outer contours).
pub const LASER_CONTOURS: [usize; 2] = [0, 2];

/// Distance between two trail samples on the wordmark, contour units.
pub const WORD_TRAIL_STEP: f32 = 5.5;
/// Distance between two trail samples on the star, contour units.
pub const STAR_TRAIL_STEP: f32 = 0.8;

/// Largest accepted `segments_per_cubic` of [`flatten`] (bounded allocation).
const MAX_SEGMENTS_PER_CUBIC: usize = 256;

/// One tracing front on a closed contour of length `L`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Front {
    /// Position of the front along the contour, `[0, L]`.
    pub at: f32,
    /// Direction the trail lies in: −1 behind a forward front, +1 behind a backward front.
    pub back: f32,
    /// Distance the front has travelled since it left its start (caps the trail length).
    pub travelled: f32,
}

/// Parses the numbers of one command's argument list; `None` when one is not a finite number.
fn parse_args(args: &str, out: &mut Vec<f32>) -> Option<()> {
    out.clear();
    for token in args
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
    {
        let v: f32 = token.parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        out.push(v);
    }
    Some(())
}

fn cubic_point(p0: [f32; 2], c1: [f32; 2], c2: [f32; 2], p3: [f32; 2], t: f32) -> [f32; 2] {
    let m = 1.0 - t;
    let a = m * m * m;
    let b = 3.0 * m * m * t;
    let c = 3.0 * m * t * t;
    let d = t * t * t;
    [
        a * p0[0] + b * c1[0] + c * c2[0] + d * p3[0],
        a * p0[1] + b * c1[1] + c * c2[1] + d * p3[1],
    ]
}

/// Applies one command with its (complete) argument list; `None` on a malformed command.
fn apply_command(
    cmd: char,
    args: &[f32],
    segments: usize,
    points: &mut Vec<[f32; 2]>,
    current: &mut Option<[f32; 2]>,
    first: &mut Option<[f32; 2]>,
) -> Option<()> {
    let arity = match cmd {
        'M' | 'L' => 2,
        'H' | 'V' => 1,
        'C' => 6,
        'Z' => 0,
        _ => return None,
    };
    if arity == 0 {
        if !args.is_empty() {
            return None;
        }
        let start = (*first)?;
        points.push(start);
        *current = Some(start);
        return Some(());
    }
    if args.is_empty() || !args.len().is_multiple_of(arity) {
        return None;
    }
    for (index, group) in args.chunks_exact(arity).enumerate() {
        match (cmd, group) {
            ('M', [x, y]) if index == 0 => {
                // A second sub-path is not one closed polyline.
                if first.is_some() {
                    return None;
                }
                let p = [*x, *y];
                *first = Some(p);
                points.push(p);
                *current = Some(p);
            }
            // Extra coordinate pairs after a move are implicit line-tos.
            ('M' | 'L', [x, y]) => {
                current.as_ref()?;
                let p = [*x, *y];
                points.push(p);
                *current = Some(p);
            }
            ('H', [x]) => {
                let c = (*current)?;
                let p = [*x, c[1]];
                points.push(p);
                *current = Some(p);
            }
            ('V', [y]) => {
                let c = (*current)?;
                let p = [c[0], *y];
                points.push(p);
                *current = Some(p);
            }
            ('C', [x1, y1, x2, y2, x, y]) => {
                let p0 = (*current)?;
                let c1 = [*x1, *y1];
                let c2 = [*x2, *y2];
                let p3 = [*x, *y];
                for k in 1..=segments {
                    let t = k as f32 / segments as f32;
                    points.push(cubic_point(p0, c1, c2, p3, t));
                }
                *current = Some(p3);
            }
            _ => return None,
        }
    }
    Some(())
}

fn flatten_inner(path: &str, segments: usize) -> Option<Vec<[f32; 2]>> {
    let mut points: Vec<[f32; 2]> = Vec::new();
    let mut args: Vec<f32> = Vec::new();
    let mut current: Option<[f32; 2]> = None;
    let mut first: Option<[f32; 2]> = None;
    let mut rest = path.trim_start();
    // The path must start with a move.
    if !rest.starts_with('M') {
        return None;
    }
    while let Some(cmd) = rest.chars().next() {
        let body = rest.get(cmd.len_utf8()..)?;
        let end = body
            .find(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
            .unwrap_or(body.len());
        let (arg_text, tail) = body.split_at(end);
        parse_args(arg_text, &mut args)?;
        apply_command(cmd, &args, segments, &mut points, &mut current, &mut first)?;
        rest = tail;
    }
    let start = first?;
    if points.last() != Some(&start) || points.len() < 2 {
        points.push(start);
    }
    Some(points)
}

/// Flattens absolute SVG path data into one closed polyline (the first point is repeated at the
/// end); each cubic becomes `segments_per_cubic` (at least 1) segments. Malformed data yields an
/// empty polyline. The only allocating function of the crate.
pub fn flatten(path: &str, segments_per_cubic: usize) -> Vec<[f32; 2]> {
    let segments = segments_per_cubic.clamp(1, MAX_SEGMENTS_PER_CUBIC);
    flatten_inner(path, segments).unwrap_or_default()
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

fn finite_pt(p: [f32; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

/// Total length of a polyline.
pub fn polyline_length(polyline: &[[f32; 2]]) -> f32 {
    polyline
        .windows(2)
        .map(|w| match w {
            [a, b] => distance(*a, *b),
            _ => 0.0,
        })
        .sum()
}

/// Point at arc length `length` (clamped to `[0, L]`) along a polyline.
pub fn point_at_length(polyline: &[[f32; 2]], length: f32) -> [f32; 2] {
    let Some(first) = polyline.first().copied() else {
        return [0.0, 0.0];
    };
    let fallback = if finite_pt(first) { first } else { [0.0, 0.0] };
    let total = polyline_length(polyline);
    if !total.is_finite() || total <= 0.0 {
        return fallback;
    }
    let mut remaining = if length.is_nan() {
        0.0
    } else {
        length.clamp(0.0, total)
    };
    let mut last = first;
    for w in polyline.windows(2) {
        let [a, b] = w else { continue };
        let seg_len = distance(*a, *b);
        last = *b;
        if remaining <= seg_len && seg_len > 0.0 {
            let k = remaining / seg_len;
            let p = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
            return if finite_pt(p) { p } else { fallback };
        }
        remaining -= seg_len;
    }
    if finite_pt(last) {
        last
    } else {
        fallback
    }
}

/// Arc length of the polyline point nearest `point` (prototype `lengthAt`).
pub fn length_at_point(polyline: &[[f32; 2]], point: [f32; 2]) -> f32 {
    let mut best = 0.0f32;
    let mut best_d = f32::INFINITY;
    let mut walked = 0.0f32;
    for w in polyline.windows(2) {
        let [a, b] = w else { continue };
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len2 = dx * dx + dy * dy;
        let k = if len2 > 0.0 {
            (((point[0] - a[0]) * dx + (point[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = [a[0] + dx * k, a[1] + dy * k];
        let d = (q[0] - point[0]).powi(2) + (q[1] - point[1]).powi(2);
        let seg_len = len2.sqrt();
        if d < best_d {
            best_d = d;
            best = walked + seg_len * k;
        }
        walked += seg_len;
    }
    if best.is_finite() {
        best
    } else {
        0.0
    }
}

/// `a mod n` in `[0, n)`, 0 when the result would not be finite.
fn wrap(a: f32, n: f32) -> f32 {
    let r = a.rem_euclid(n);
    if r.is_finite() {
        r
    } else {
        0.0
    }
}

/// `x` when finite, else 0.
fn finite_or_zero(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

/// A usable contour length: finite and positive, else `None`.
fn usable_length(length: f32) -> Option<f32> {
    (length.is_finite() && length > 0.0).then_some(length)
}

/// Progress made finite and clamped to `[0, 1]` (NaN read as 0).
fn progress(q: f32) -> f32 {
    if q.is_nan() {
        0.0
    } else {
        q.clamp(0.0, 1.0)
    }
}

/// The two fronts of a closed contour of length `length` unrolling both ways from `start` until
/// they meet at `end`, at progress 0..1 (prototype `unroll`): `[forward, backward]`.
pub fn unroll(length: f32, start: f32, end: f32, progress_q: f32) -> [Front; 2] {
    let Some(l) = usable_length(length) else {
        return [
            Front {
                at: 0.0,
                back: -1.0,
                travelled: 0.0,
            },
            Front {
                at: 0.0,
                back: 1.0,
                travelled: 0.0,
            },
        ];
    };
    let s = finite_or_zero(start);
    let e = finite_or_zero(end);
    let q = progress(progress_q);
    let d1 = match wrap(e - s, l) {
        d if d > 0.0 => d,
        _ => l,
    };
    let d2 = l - d1;
    [
        Front {
            at: wrap(s + q * d1, l),
            back: -1.0,
            travelled: q * d1,
        },
        Front {
            at: wrap(s - q * d2, l),
            back: 1.0,
            travelled: q * d2,
        },
    ]
}

/// The single front of a contour traced one way from its start (the star blades).
pub fn trace_one_way(length: f32, progress_q: f32) -> Front {
    let l = usable_length(length).unwrap_or(0.0);
    let d = l * progress(progress_q);
    Front {
        at: d,
        back: -1.0,
        travelled: d,
    }
}

/// Writes the `n + 1` trail samples `point_at(mod(at + back · min(j · step, travelled), L))`,
/// `j = 0..=n`, into `out` (prototype `drawLaser`) and returns how many were written
/// (`min(n + 1, out.len())`). No allocation.
pub fn trail(
    polyline: &[[f32; 2]],
    at: f32,
    back: f32,
    travelled: f32,
    step: f32,
    n: usize,
    out: &mut [[f32; 2]],
) -> usize {
    let count = n.saturating_add(1).min(out.len());
    let length = usable_length(polyline_length(polyline));
    let at = finite_or_zero(at);
    let back = finite_or_zero(back);
    let travelled = if travelled.is_nan() {
        0.0
    } else {
        travelled.clamp(0.0, f32::MAX)
    };
    let step = if step.is_finite() { step.max(0.0) } else { 0.0 };
    for (j, slot) in out.iter_mut().take(count).enumerate() {
        let behind = (j as f32 * step).min(travelled);
        let pos = match length {
            Some(l) => wrap(at + back * behind, l),
            None => 0.0,
        };
        *slot = point_at_length(polyline, pos);
    }
    count
}
