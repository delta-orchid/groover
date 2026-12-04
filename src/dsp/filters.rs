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

/// Lightweight stereo Schroeder reverb (4 parallel comb filters + 2 series allpass diffusers).
pub struct StereoReverb {
    combs_l: [CombFilter; 4],
    combs_r: [CombFilter; 4],
    allpass_l: [AllpassFilter; 2],
    allpass_r: [AllpassFilter; 2],
}

struct CombFilter {
    buffer: Vec<f32>,
    pos: usize,
    feedback: f32,
    damp: f32,
    filter_store: f32,
}

impl CombFilter {
    fn new(delay_frames: usize, feedback: f32, damp: f32) -> Self {
        Self {
            buffer: vec![0.0; delay_frames.max(1)],
            pos: 0,
            feedback,
            damp,
            filter_store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.buffer[self.pos];
        self.filter_store = out * (1.0 - self.damp) + self.filter_store * self.damp;
        self.buffer[self.pos] = (input + self.filter_store * self.feedback).clamp(-2.0, 2.0);
        self.pos = (self.pos + 1) % self.buffer.len();
        out
    }
}

struct AllpassFilter {
    buffer: Vec<f32>,
    pos: usize,
    feedback: f32,
}

impl AllpassFilter {
    fn new(delay_frames: usize, feedback: f32) -> Self {
        Self {
            buffer: vec![0.0; delay_frames.max(1)],
            pos: 0,
            feedback,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buffer[self.pos];
        let out = -input + buf_out;
        self.buffer[self.pos] = (input + buf_out * self.feedback).clamp(-2.0, 2.0);
        self.pos = (self.pos + 1) % self.buffer.len();
        out
    }
}

impl StereoReverb {
    pub fn new(sample_rate: f32) -> Self {
        let scale = sample_rate / 44100.0;
        let s = |n: usize| ((n as f32 * scale).round() as usize).max(1);
        let fb = 0.84;
        let damp = 0.35;
        Self {
            combs_l: [
                CombFilter::new(s(1116), fb, damp),
                CombFilter::new(s(1188), fb, damp),
                CombFilter::new(s(1277), fb, damp),
                CombFilter::new(s(1356), fb, damp),
            ],
            combs_r: [
                CombFilter::new(s(1116 + 23), fb, damp),
                CombFilter::new(s(1188 + 23), fb, damp),
                CombFilter::new(s(1277 + 23), fb, damp),
                CombFilter::new(s(1356 + 23), fb, damp),
            ],
            allpass_l: [AllpassFilter::new(s(556), 0.5), AllpassFilter::new(s(441), 0.5)],
            allpass_r: [
                AllpassFilter::new(s(556 + 23), 0.5),
                AllpassFilter::new(s(441 + 23), 0.5),
            ],
        }
    }

    #[inline]
    pub fn process(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let mut out_l = 0.0;
        let mut out_r = 0.0;
        for c in &mut self.combs_l {
            out_l += c.process(in_l * 0.25);
        }
        for c in &mut self.combs_r {
            out_r += c.process(in_r * 0.25);
        }
        for ap in &mut self.allpass_l {
            out_l = ap.process(out_l);
        }
        for ap in &mut self.allpass_r {
            out_r = ap.process(out_r);
        }
        (out_l, out_r)
    }
}

/// 4-stage cascaded first-order stereo allpass phaser.
pub struct StereoPhaser {
    a1: f32,
    zm1_l: [f32; 4],
    zm1_r: [f32; 4],
    fb_l: f32,
    fb_r: f32,
    feedback: f32,
}

impl StereoPhaser {
    pub fn new(feedback: f32) -> Self {
        Self {
            a1: 0.0,
            zm1_l: [0.0; 4],
            zm1_r: [0.0; 4],
            fb_l: 0.0,
            fb_r: 0.0,
            feedback: feedback.clamp(-0.85, 0.85),
        }
    }

    pub fn set_freq(&mut self, sample_rate: f32, freq_hz: f32) {
        let f = freq_hz.clamp(40.0, sample_rate * 0.4);
        let tan_w = (PI * f / sample_rate).tan();
        self.a1 = (tan_w - 1.0) / (tan_w + 1.0);
    }

    #[inline]
    pub fn process(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let mut yl = (in_l + self.fb_l * self.feedback).clamp(-2.0, 2.0);
        let mut yr = (in_r + self.fb_r * self.feedback).clamp(-2.0, 2.0);
        for i in 0..4 {
            let next_l = self.a1 * yl + self.zm1_l[i];
            self.zm1_l[i] = yl - self.a1 * next_l;
            yl = next_l;

            let next_r = self.a1 * yr + self.zm1_r[i];
            self.zm1_r[i] = yr - self.a1 * next_r;
            yr = next_r;
        }
        self.fb_l = yl;
        self.fb_r = yr;
        (0.5 * (in_l + yl), 0.5 * (in_r + yr))
    }
}
