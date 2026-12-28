//! What every drawing shares: triangles, colours, easings and one spring.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "colour bytes are clamped to 0..=255 just before the cast"
)]

/// One corner of a triangle: position in points, place in the light table (0 without a texture) and
/// colour premultiplied by its alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub color: [u8; 4],
}

/// Triangles in painting order. Kept from one frame to the next, so a frame allocates nothing.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Empties the mesh and keeps its memory.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Adds a corner without a texture and returns its number.
    pub(crate) fn corner(&mut self, x: f32, y: f32, color: [u8; 4]) -> u32 {
        let at = u32::try_from(self.vertices.len()).unwrap_or(u32::MAX);
        self.vertices.push(Vertex {
            x: finite(x),
            y: finite(y),
            u: 0.0,
            v: 0.0,
            color,
        });
        at
    }
}

/// A colour, gamma-encoded sRGB, each part in `0.0..=1.0`.
pub(crate) type Rgb = [f32; 3];

pub(crate) const BLUE: Rgb = [0.0, 71.0 / 255.0, 187.0 / 255.0];
pub(crate) const PINK: Rgb = [229.0 / 255.0, 155.0 / 255.0, 220.0 / 255.0];
pub(crate) const PALE: Rgb = [237.0 / 255.0, 241.0 / 255.0, 1.0];

/// `x`, or 0 when it is not a number that can be drawn.
pub(crate) fn finite(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

/// `x` limited to `0.0..=1.0`; anything that is not a number reads as 0.
pub(crate) fn clamp01(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

/// Where `t` stands between `a` and `b`, limited to `0.0..=1.0`.
pub(crate) fn seg(t: f32, a: f32, b: f32) -> f32 {
    if a == b {
        return if t >= b { 1.0 } else { 0.0 };
    }
    clamp01((t - a) / (b - a))
}

pub(crate) fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

pub(crate) fn mix3(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [mix(a[0], b[0], k), mix(a[1], b[1], k), mix(a[2], b[2], k)]
}

/// Smoothstep of a value already in `0.0..=1.0`.
pub(crate) fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

/// Smoothstep of `t` between `a` and `b`.
pub(crate) fn sm(a: f32, b: f32, t: f32) -> f32 {
    smooth(seg(t, a, b))
}

/// Weight: held start, strong push, long damped stop.
pub(crate) fn heavy(x: f32) -> f32 {
    let y = 1.0 - (1.0 - clamp01(x)).powf(2.1);
    y * y * (3.0 - 2.0 * y)
}

/// Premultiplied bytes of a colour.
pub(crate) fn rgba(c: Rgb, alpha: f32) -> [u8; 4] {
    let a = clamp01(alpha);
    let byte = |x: f32| (clamp01(x) * a * 255.0).round() as u8;
    [
        byte(c[0]),
        byte(c[1]),
        byte(c[2]),
        (a * 255.0).round() as u8,
    ]
}

/// A damped spring. A long step is cut in short ones, so it stays stable at any frame rate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Spring {
    pub(crate) value: f32,
    pub(crate) speed: f32,
}

impl Spring {
    pub(crate) fn at(value: f32) -> Self {
        Self { value, speed: 0.0 }
    }

    pub(crate) fn step(&mut self, to: f32, stiffness: f32, damping: f32, dt: f32) {
        /// Longest step the springs of this crate take without ringing.
        const STEP_S: f32 = 1.0 / 120.0;
        let mut left = finite(dt).clamp(0.0, 0.1);
        while left > 0.0 {
            let h = left.min(STEP_S);
            self.speed += ((to - self.value) * stiffness - self.speed * damping) * h;
            self.value += self.speed * h;
            left -= h;
        }
        if !(self.value.is_finite() && self.speed.is_finite()) {
            *self = Self::at(finite(to));
        }
    }

    /// Close enough to `to` and slow enough that the next frames would show the same picture.
    pub(crate) fn rests_at(&self, to: f32, tolerance: f32) -> bool {
        (self.value - to).abs() < tolerance && self.speed.abs() < tolerance
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test code asserts on fixed values"
)]
mod tests {
    use super::*;

    #[test]
    fn test_dui1_colour_bytes_are_premultiplied_and_bounded() {
        assert_eq!(rgba(PALE, 1.0), [237, 241, 255, 255]);
        assert_eq!(rgba([1.0, 1.0, 1.0], 0.5), [128, 128, 128, 128]);
        assert_eq!(rgba([2.0, -1.0, f32::NAN], 1.0), [255, 0, 0, 255]);
        assert_eq!(rgba(PINK, f32::NAN), [0, 0, 0, 0]);
    }

    #[test]
    fn test_dui1_easings_are_finite_bounded_and_monotonic() {
        for f in [heavy as fn(f32) -> f32, |x| smooth(clamp01(x))] {
            let mut last = f(0.0);
            assert_eq!(last, 0.0);
            for k in 1..=100 {
                let y = f(k as f32 / 100.0);
                assert!(y >= last && y <= 1.0);
                last = y;
            }
            assert!((last - 1.0).abs() < 1e-6);
            for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert!((0.0..=1.0).contains(&f(x)));
            }
        }
        assert_eq!(seg(3.0, 2.0, 2.0), 1.0);
        assert_eq!(seg(f32::NAN, 0.0, 1.0), 0.0);
    }

    #[test]
    fn test_dui1_spring_settles_at_any_frame_rate() {
        for (stiffness, damping) in [(120.0, 15.0), (70.0, 16.0), (70.0, 15.0)] {
            for dt in [1.0 / 144.0, 1.0 / 60.0, 1.0 / 20.0, 5.0] {
                let mut s = Spring::at(0.0);
                for _ in 0..800 {
                    s.step(1.0, stiffness, damping, dt);
                    assert!((-0.2..=1.4).contains(&s.value), "{s:?}");
                }
                assert!(s.rests_at(1.0, 1e-3), "{s:?} dt {dt}");
            }
        }
        let mut s = Spring {
            value: f32::NAN,
            speed: 1.0,
        };
        s.step(0.4, 120.0, 15.0, 0.016);
        assert_eq!(s, Spring::at(0.4));
        s.step(0.4, 120.0, 15.0, f32::NAN);
        assert_eq!(s, Spring::at(0.4));
    }
}
