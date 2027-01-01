//! Zero-latency, allocation-free polyphase halfband IIR oversampling (1x / 2x / 4x)
//! and musical C1-smooth hyperbolic soft clipper with gentle loudness compensation.

use crate::params::OversamplingMode;

/// 1st-order allpass section for polyphase halfband IIR filterbanks.
#[derive(Clone, Copy, Default)]
struct Allpass1 {
    a: f32,
    z: f32,
}

impl Allpass1 {
    #[inline]
    fn new(a: f32) -> Self {
        Self { a, z: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.a * x + self.z;
        self.z = x - self.a * y;
        if !y.is_finite() || y.abs() < 1e-24 {
            self.z = 0.0;
            0.0
        } else {
            y
        }
    }

    #[inline]
    fn reset(&mut self) {
        self.z = 0.0;
    }
}

/// Classic 8th-order polyphase halfband IIR coefficients (flat passband, strong alias rejection).
const HB_C0: [f32; 2] = [0.079_866_43, 0.545_353_65];
const HB_C1: [f32; 2] = [0.283_829_34, 0.834_411_9];

/// Single-channel 2x polyphase halfband upsampler/downsampler.
#[derive(Clone, Copy)]
struct Halfband2x {
    up_a: [Allpass1; 2],
    up_b: [Allpass1; 2],
    dn_a: [Allpass1; 2],
    dn_b: [Allpass1; 2],
    dn_delay: f32,
}

impl Default for Halfband2x {
    fn default() -> Self {
        Self {
            up_a: [Allpass1::new(HB_C0[0]), Allpass1::new(HB_C0[1])],
            up_b: [Allpass1::new(HB_C1[0]), Allpass1::new(HB_C1[1])],
            dn_a: [Allpass1::new(HB_C0[0]), Allpass1::new(HB_C0[1])],
            dn_b: [Allpass1::new(HB_C1[0]), Allpass1::new(HB_C1[1])],
            dn_delay: 0.0,
        }
    }
}

impl Halfband2x {
    #[inline]
    fn reset(&mut self) {
        for s in &mut self.up_a {
            s.reset();
        }
        for s in &mut self.up_b {
            s.reset();
        }
        for s in &mut self.dn_a {
            s.reset();
        }
        for s in &mut self.dn_b {
            s.reset();
        }
        self.dn_delay = 0.0;
    }

    #[inline]
    fn upsample(&mut self, x: f32) -> (f32, f32) {
        let mut a = x;
        for s in &mut self.up_a {
            a = s.process(a);
        }
        let mut b = x;
        for s in &mut self.up_b {
            b = s.process(b);
        }
        (a, b)
    }

    #[inline]
    fn downsample(&mut self, x0: f32, x1: f32) -> f32 {
        let mut a = x0;
        for s in &mut self.dn_a {
            a = s.process(a);
        }
        let mut b = self.dn_delay;
        self.dn_delay = x1;
        for s in &mut self.dn_b {
            b = s.process(b);
        }
        0.5 * (a + b)
    }
}

/// Stereo zero-latency 1x / 2x / 4x polyphase halfband oversampler.
#[derive(Clone, Copy, Default)]
pub struct StereoOversampler {
    s1_l: Halfband2x,
    s1_r: Halfband2x,
    s2_l: Halfband2x,
    s2_r: Halfband2x,
}

impl StereoOversampler {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn reset(&mut self) {
        self.s1_l.reset();
        self.s1_r.reset();
        self.s2_l.reset();
        self.s2_r.reset();
    }

    /// Runs nonlinear stereo processing closure `f` at 1x, 2x, or 4x sample rate.
    #[inline]
    pub fn process<F>(&mut self, mode: OversamplingMode, l: f32, r: f32, mut f: F) -> (f32, f32)
    where
        F: FnMut(f32, f32) -> (f32, f32),
    {
        match mode {
            OversamplingMode::Off1x => f(l, r),
            OversamplingMode::X2 => {
                let (l0, l1) = self.s1_l.upsample(l);
                let (r0, r1) = self.s1_r.upsample(r);
                let (y0l, y0r) = f(l0, r0);
                let (y1l, y1r) = f(l1, r1);
                (
                    self.s1_l.downsample(y0l, y1l),
                    self.s1_r.downsample(y0r, y1r),
                )
            }
            OversamplingMode::X4 => {
                let (l0, l1) = self.s1_l.upsample(l);
                let (r0, r1) = self.s1_r.upsample(r);

                let (l00, l01) = self.s2_l.upsample(l0);
                let (r00, r01) = self.s2_r.upsample(r0);
                let (y00l, y00r) = f(l00, r00);
                let (y01l, y01r) = f(l01, r01);
                let y0l = self.s2_l.downsample(y00l, y01l);
                let y0r = self.s2_r.downsample(y00r, y01r);

                let (l10, l11) = self.s2_l.upsample(l1);
                let (r10, r11) = self.s2_r.upsample(r1);
                let (y10l, y10r) = f(l10, r10);
                let (y11l, y11r) = f(l11, r11);
                let y1l = self.s2_l.downsample(y10l, y11l);
                let y1r = self.s2_r.downsample(y10r, y11r);

                (
                    self.s1_l.downsample(y0l, y1l),
                    self.s1_r.downsample(y0r, y1r),
                )
            }
        }
    }
}

/// Musical C1-smooth hyperbolic soft clipper with gentle loudness compensation.
/// - `amount <= 0.001`: bit-transparent bypass returning `(x, 0.0)`.
/// - Returns `(clipped_sample, activity_0_to_1)` for live knob glow.
#[inline]
pub fn soft_clip_sample(x: f32, amount: f32) -> (f32, f32) {
    let amt = amount.clamp(0.0, 1.0);
    if amt <= 0.001 {
        return (if x.is_finite() { x } else { 0.0 }, 0.0);
    }
    let clean = if x.is_finite() { x } else { 0.0 };
    let drive = 1.0 + amt * amt * 5.0;
    let u = clean * drive;
    let mag = u.abs();
    let knee = (1.0 - amt * 0.45).clamp(0.45, 0.99);
    let head = (1.0 - knee).max(0.01);

    let (shaped, act) = if mag <= knee {
        (u, 0.0)
    } else {
        let excess = mag - knee;
        let s = u.signum() * (knee + head * (excess / head).tanh());
        (s, (excess * 1.4).clamp(0.0, 1.0))
    };

    // Subtle auto-compensation so engaging Soft Clip sounds glued, not abruptly louder
    let comp = 1.0 / (1.0 + amt * 0.72);
    let out = shaped * comp;
    (if out.is_finite() { out.clamp(-1.0, 1.0) } else { 0.0 }, act)
}
