use std::f32::consts::PI;

/// Simple 2nd-order Biquad filter (stereo) for Low-Pass, High-Pass, and Band-Pass/Crossover.
#[derive(Clone, Copy)]
pub struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl StereoBiquad {
    pub fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    pub fn set_lowpass(&mut self, sample_rate: f32, cutoff_hz: f32, q: f32) {
        let freq = cutoff_hz.clamp(20.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * freq / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));

        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 - cos_w0) * 0.5) / a0;
        self.b1 = (1.0 - cos_w0) / a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn set_highpass(&mut self, sample_rate: f32, cutoff_hz: f32, q: f32) {
        let freq = cutoff_hz.clamp(20.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * freq / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));

        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 + cos_w0) * 0.5) / a0;
        self.b1 = -(1.0 + cos_w0) / a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;

        (out_l, out_r)
    }
}

/// 3-Band Crossover (Low < 250 Hz, Mid 250..4000 Hz, High > 4000 Hz)
#[derive(Clone, Copy)]
pub struct ThreeBandSplitter {
    low_lp: StereoBiquad,
    high_hp: StereoBiquad,
}

impl ThreeBandSplitter {
    pub fn new(sample_rate: f32) -> Self {
        let mut low_lp = StereoBiquad::identity();
        low_lp.set_lowpass(sample_rate, 250.0, 0.707);
        let mut high_hp = StereoBiquad::identity();
        high_hp.set_highpass(sample_rate, 4000.0, 0.707);
        Self { low_lp, high_hp }
    }

    /// Returns ((low_l, low_r), (mid_l, mid_r), (high_l, high_r))
    #[inline]
    pub fn split(&mut self, l: f32, r: f32) -> ((f32, f32), (f32, f32), (f32, f32)) {
        let (low_l, low_r) = self.low_lp.process(l, r);
        let (high_l, high_r) = self.high_hp.process(l, r);
        let mid_l = l - low_l - high_l;
        let mid_r = r - low_r - high_r;
        ((low_l, low_r), (mid_l, mid_r), (high_l, high_r))
    }
}

/// Beat-synced stereo feedback delay for Echo-Out transitions.
pub struct StereoDelay {
    buffer: Vec<f32>,
    write_pos: usize,
    delay_frames: usize,
    feedback: f32,
}

impl StereoDelay {
    pub fn new(delay_frames: usize, feedback: f32) -> Self {
        let frames = delay_frames.max(64);
        Self {
            buffer: vec![0.0_f32; frames * 2],
            write_pos: 0,
            delay_frames: frames,
            feedback: feedback.clamp(0.0, 0.85),
        }
    }

    #[inline]
    pub fn process(&mut self, in_l: f32, in_r: f32, send_gain: f32) -> (f32, f32) {
        let idx = self.write_pos * 2;
        let delayed_l = self.buffer[idx];
        let delayed_r = self.buffer[idx + 1];

        self.buffer[idx] = (in_l * send_gain + delayed_l * self.feedback).clamp(-2.0, 2.0);
        self.buffer[idx + 1] = (in_r * send_gain + delayed_r * self.feedback).clamp(-2.0, 2.0);

        self.write_pos = (self.write_pos + 1) % self.delay_frames;
        (delayed_l, delayed_r)
    }
}
