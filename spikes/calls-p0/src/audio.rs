//! Audio without devices: a generated tone or a WAV file in, remote audio
//! out to a WAV file, and a small analysis (RMS, peak, dominant frequency)
//! to check what was heard.

use std::f32::consts::TAU;
use std::path::Path;

use crate::Res;

pub const RATE: u32 = 48_000;
/// 20 ms at 48 kHz, mono.
pub const FRAME: usize = 960;

/// Fills 20 ms frames of mono 48 kHz audio.
pub trait Source: Send {
    fn fill(&mut self, out: &mut [i16; FRAME]);
}

/// A sine tone in bursts. A steady tone has a steady level, and the SFU's
/// voice activity detection fires on the *variation* of the level (the
/// standard deviation over the last 50 packets), so a constant tone would
/// never show as speaking.
pub struct Tone {
    pub hz: f32,
    pub on_ms: u32,
    pub off_ms: u32,
    pub amplitude: f32,
    n: u64,
}

impl Tone {
    pub fn new(hz: f32) -> Self {
        Self {
            hz,
            on_ms: 400,
            off_ms: 300,
            amplitude: 0.25,
            n: 0,
        }
    }

    fn sample(&self, n: u64) -> f32 {
        let period = u64::from(self.on_ms + self.off_ms) * u64::from(RATE) / 1000;
        let on = u64::from(self.on_ms) * u64::from(RATE) / 1000;
        let at = n % period;
        if at >= on {
            return 0.0;
        }
        // 5 ms ramps, so bursts don't click.
        let ramp = (u64::from(RATE) / 200) as f32;
        let gain = (at as f32 / ramp).min((on - at) as f32 / ramp).min(1.0);
        let t = n as f32 / RATE as f32;
        self.amplitude * gain * (TAU * self.hz * t).sin()
    }

    pub fn render(&mut self, samples: usize) -> Vec<i16> {
        (0..samples)
            .map(|_| {
                let s = self.sample(self.n);
                self.n += 1;
                to_i16(s)
            })
            .collect()
    }
}

impl Source for Tone {
    fn fill(&mut self, out: &mut [i16; FRAME]) {
        for o in out.iter_mut() {
            *o = to_i16(self.sample(self.n));
            self.n += 1;
        }
    }
}

/// A WAV file, looped, converted to mono 48 kHz.
pub struct WavFile {
    samples: Vec<i16>,
    pos: usize,
}

impl WavFile {
    pub fn open(path: &Path) -> Res<Self> {
        let mut reader = hound::WavReader::open(path)?;
        let spec = reader.spec();
        let channels = usize::from(spec.channels.max(1));
        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Int => {
                let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|s| s as f32 / scale))
                    .collect::<Result<_, _>>()?
            }
            hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        };
        let mono: Vec<f32> = interleaved
            .chunks(channels)
            .map(|c| c.iter().sum::<f32>() / channels as f32)
            .collect();
        let samples = resample(&mono, spec.sample_rate, RATE)
            .into_iter()
            .map(to_i16)
            .collect::<Vec<_>>();
        if samples.is_empty() {
            return Err(format!("{} has no samples", path.display()).into());
        }
        Ok(Self { samples, pos: 0 })
    }
}

impl Source for WavFile {
    fn fill(&mut self, out: &mut [i16; FRAME]) {
        for o in out.iter_mut() {
            *o = self.samples[self.pos];
            self.pos = (self.pos + 1) % self.samples.len();
        }
    }
}

/// Linear resampling; good enough for a test signal.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let len = (input.len() as u64 * u64::from(to) / u64::from(from)) as usize;
    let step = from as f64 / to as f64;
    (0..len)
        .map(|i| {
            let x = i as f64 * step;
            let i0 = x.floor() as usize;
            let i1 = (i0 + 1).min(input.len() - 1);
            let f = (x - i0 as f64) as f32;
            input[i0.min(input.len() - 1)] * (1.0 - f) + input[i1] * f
        })
        .collect()
}

fn to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}

fn dbfs(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return -127.0;
    }
    let sum: f64 = samples
        .iter()
        .map(|&s| {
            let x = f64::from(s) / 32768.0;
            x * x
        })
        .sum();
    let rms = (sum / samples.len() as f64).sqrt();
    if rms <= 1e-7 {
        -127.0
    } else {
        (20.0 * rms.log10()) as f32
    }
}

pub fn write_wav(path: &Path, samples: &[i16]) -> Res<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for &s in samples {
        writer.write_sample(s)?;
    }
    writer.finalize()?;
    Ok(())
}

pub struct Analysis {
    pub seconds: f32,
    pub rms_dbfs: f32,
    pub peak: f32,
    /// Share of 20 ms windows above -40 dBFS.
    pub active: f32,
    /// The strongest frequency in the active windows (Goertzel scan over
    /// 100 to 2000 Hz in 5 Hz steps), if any window is active.
    pub dominant_hz: Option<f32>,
}

pub fn analyze(samples: &[i16]) -> Analysis {
    let seconds = samples.len() as f32 / RATE as f32;
    let peak = samples
        .iter()
        .map(|&s| f32::from(s).abs() / 32768.0)
        .fold(0.0, f32::max);
    let windows: Vec<&[i16]> = samples.chunks(FRAME).collect();
    let active: Vec<&[i16]> = windows
        .iter()
        .copied()
        .filter(|w| dbfs(w) > -40.0)
        .collect();
    let active_share = if windows.is_empty() {
        0.0
    } else {
        active.len() as f32 / windows.len() as f32
    };
    // Up to 50 active windows, spread over the file.
    let stride = (active.len() / 50).max(1);
    let picked: Vec<&[i16]> = active.iter().step_by(stride).take(50).copied().collect();
    let dominant_hz = (!picked.is_empty()).then(|| {
        let mut best = (0.0f32, 0.0f64);
        let mut hz = 100.0f32;
        while hz <= 2000.0 {
            let power: f64 = picked.iter().map(|w| goertzel(w, hz)).sum();
            if power > best.1 {
                best = (hz, power);
            }
            hz += 5.0;
        }
        best.0
    });
    Analysis {
        seconds,
        rms_dbfs: dbfs(samples),
        peak,
        active: active_share,
        dominant_hz,
    }
}

fn goertzel(window: &[i16], hz: f32) -> f64 {
    let w = f64::from(TAU) * f64::from(hz) / f64::from(RATE);
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in window {
        let s = f64::from(x) / 32768.0 + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    s1 * s1 + s2 * s2 - coeff * s1 * s2
}

impl std::fmt::Display for Analysis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:.1} s, RMS {:.1} dBFS, peak {:.3}, active {:.0}%, dominant {}",
            self.seconds,
            self.rms_dbfs,
            self.peak,
            self.active * 100.0,
            self.dominant_hz
                .map_or("none".into(), |hz| format!("{hz:.0} Hz")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_finds_the_tone() {
        let samples = Tone::new(660.0).render(3 * RATE as usize);
        let report = analyze(&samples);
        assert!(report.rms_dbfs > -30.0, "{report}");
        let hz = report.dominant_hz.expect("active");
        assert!((hz - 660.0).abs() <= 5.0, "{report}");
        assert!(report.active > 0.4 && report.active < 0.7, "{report}");
    }
}
