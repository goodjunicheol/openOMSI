//! The crash sound (edited build, setting `crash_sound`): a bang when the player's bus hits
//! something. OMSI 2 has none of its own, and most buses play none either - a blow that
//! dented the body, broke the lamps and stalled the engine went by in silence.
//!
//! Three bangs, made here (no file is shipped): a knock for a bump, a crunch for a proper
//! hit, and a crash with a ring of the bodywork and glass for a heavy one - picked, and
//! made louder, by the blow's energy. A sound of one's own replaces each when it is there:
//! `Sounds/openOMSI/crash_light.wav`, `crash.wav` and `crash_heavy.wav` in the OMSI folder.

use std::sync::Arc;

use omsi_audio::mixer::{Clip, VoiceParams};

const RATE: u32 = 44_100;

/// kJ below which a touch makes no sound (a kerb, a brush of a hedge), and the steps to a
/// crunch and to a crash.
const QUIET_KJ: f32 = 0.3;
const CRUNCH_KJ: f32 = 5.0;
const CRASH_KJ: f32 = 80.0;
/// Seconds before another blow is heard (a scrape counts a blow every frame), unless it is
/// much harder than the last.
const COOL: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Knock,
    Crunch,
    Crash,
}

/// The sound for a blow of `kj` kJ, and its loudness (none for a touch).
pub(crate) fn pick(kj: f32) -> Option<(Kind, f32)> {
    if !(kj >= QUIET_KJ) {
        return None;
    }
    let kind = if kj < CRUNCH_KJ {
        Kind::Knock
    } else if kj < CRASH_KJ {
        Kind::Crunch
    } else {
        Kind::Crash
    };
    let gain = (0.35 + 0.22 * (kj + 1.0).log10()).clamp(0.0, 1.0);
    Some((kind, gain))
}

/// A small fixed noise source: the same bang every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// The bang of `kind`, mono at 44.1 kHz.
pub(crate) fn synth(kind: Kind) -> Clip {
    let (secs, thump_tau, crunch_tau, ring, glass) = match kind {
        Kind::Knock => (0.45, 0.06, 0.035, 0.0, 0.0),
        Kind::Crunch => (1.0, 0.11, 0.12, 0.10, 0.0),
        Kind::Crash => (1.7, 0.18, 0.25, 0.16, 0.10),
    };
    let n = (secs * RATE as f32) as usize;
    let dt = 1.0 / RATE as f32;
    let mut noise = Noise(0x9E37_79B9);
    let mut out = vec![0.0f32; n];
    // the body's thud: a low tone falling from 95 to 38 Hz
    let mut phase = 0.0f32;
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f32 * dt;
        let f = 38.0 + 57.0 * (-t / 0.05).exp();
        phase += std::f32::consts::TAU * f * dt;
        *o += phase.sin() * (-t / thump_tau).exp() * 0.9;
    }
    // the crunch: noise between about 150 Hz and 3 kHz, in a few bursts as the panels give
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    let (a_lo, a_hi) = (
        1.0 - (-std::f32::consts::TAU * 150.0 * dt).exp(),
        1.0 - (-std::f32::consts::TAU * 3000.0 * dt).exp(),
    );
    let bursts: &[(f32, f32)] = match kind {
        Kind::Knock => &[(0.0, 1.0)],
        Kind::Crunch => &[(0.0, 1.0), (0.06, 0.6), (0.15, 0.35)],
        Kind::Crash => &[
            (0.0, 1.0),
            (0.05, 0.8),
            (0.12, 0.6),
            (0.22, 0.45),
            (0.35, 0.3),
        ],
    };
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f32 * dt;
        let x = noise.next();
        hi += (x - hi) * a_hi;
        lo += (hi - lo) * a_lo;
        let band = hi - lo;
        let env: f32 = bursts
            .iter()
            .filter(|(at, _)| t >= *at)
            .map(|(at, g)| g * (-(t - at) / crunch_tau).exp())
            .sum();
        *o += band * env * 1.6;
    }
    // the bodywork ringing: a few out-of-tune partials, dying away
    if ring > 0.0 {
        for (k, (f, tau)) in [
            (212.0, 0.55),
            (347.0, 0.42),
            (563.0, 0.35),
            (811.0, 0.28),
            (1187.0, 0.2),
            (1693.0, 0.15),
        ]
        .iter()
        .enumerate()
        {
            let g = ring / (1.0 + k as f32 * 0.35);
            for (i, o) in out.iter_mut().enumerate() {
                let t = i as f32 * dt;
                *o += (std::f32::consts::TAU * f * t + k as f32).sin() * (-t / tau).exp() * g;
            }
        }
    }
    // glass: short bright tinkles, thinning out
    if glass > 0.0 {
        let mut t = 0.04f32;
        while t < secs - 0.05 {
            let f = 2800.0 + 4200.0 * (noise.next() * 0.5 + 0.5);
            let g = glass * (-(t - 0.04) / 0.5).exp() * (0.5 + 0.5 * noise.next().abs());
            let start = (t * RATE as f32) as usize;
            for j in 0..(0.03 * RATE as f32) as usize {
                if let Some(o) = out.get_mut(start + j) {
                    let s = j as f32 * dt;
                    *o += (std::f32::consts::TAU * f * s).sin() * (-s / 0.008).exp() * g;
                }
            }
            t += 0.012 + 0.09 * (noise.next() * 0.5 + 0.5) * (1.0 + t * 2.0);
        }
    }
    // to full scale, the peaks rounded off
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs())).max(1e-6);
    let samples = out
        .iter()
        .map(|x| ((x / peak * 1.3).tanh() * 0.95 * i16::MAX as f32) as i16)
        .collect();
    Clip {
        sample_rate: RATE,
        channels: 1,
        samples,
    }
}

#[derive(Default)]
pub(crate) struct CrashSound {
    clips: Option<[Arc<Clip>; 3]>,
    /// The bus's blow count when last looked at (none: no bus yet).
    seen: Option<u32>,
    cool: f32,
    last_kj: f32,
}

impl CrashSound {
    /// Whether to sound a blow now: the count went up to `crashes`, the last one `kj` hard.
    pub(crate) fn step(&mut self, dt: f32, crashes: u32, kj: f32) -> Option<(Kind, f32)> {
        self.cool = (self.cool - dt).max(0.0);
        let before = self.seen.replace(crashes);
        let hit = before.is_some_and(|b| crashes > b);
        if !hit {
            return None;
        }
        let picked = pick(kj)?;
        if self.cool > 0.0 && kj < self.last_kj * 3.0 {
            return None;
        }
        self.cool = COOL;
        self.last_kj = kj;
        Some(picked)
    }

    /// A new bus: its blows are counted from here.
    pub(crate) fn reset(&mut self) {
        self.seen = None;
        self.cool = 0.0;
        self.last_kj = 0.0;
    }

    fn clip(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        root: &std::path::Path,
        kind: Kind,
    ) -> Arc<Clip> {
        let clips = self.clips.get_or_insert_with(|| {
            let own = |name: &str, kind: Kind| {
                let p = root.join("Sounds").join("openOMSI").join(name);
                omsi_cfg::vfs::is_file(&p)
                    .then(|| audio.load_clip(&p))
                    .flatten()
                    .unwrap_or_else(|| Arc::new(synth(kind)))
            };
            [
                own("crash_light.wav", Kind::Knock),
                own("crash.wav", Kind::Crunch),
                own("crash_heavy.wav", Kind::Crash),
            ]
        });
        clips[kind as usize].clone()
    }
}

impl crate::App {
    /// The crash sound's step (once a frame).
    pub(crate) fn frame_crash_sound(&mut self, dt: f32) {
        let Some(p) = self.player.as_ref() else {
            self.session.crash_sound.reset();
            return;
        };
        let v = &p.vehicle;
        let (crashes, kj, at) = (v.crashes, v.last_impact / 1000.0, v.position);
        let Some((kind, gain)) = self.session.crash_sound.step(dt, crashes, kj) else {
            return;
        };
        if !self.settings.crash_sound {
            return;
        }
        let Some(audio) = self.sound.audio.as_ref() else {
            return;
        };
        let clip = self.session.crash_sound.clip(audio, &self.args.root, kind);
        let in_cab = self.cam.in_cab;
        audio.play(
            clip,
            VoiceParams {
                gain: gain * self.settings.vol_own_bus,
                pitch: 0.94 + 0.12 * ((crashes.wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0),
                looping: false,
                position: Some((at + glam::DVec3::Z * 1.0).as_vec3()),
                doppler: false,
                range: if in_cab { 30.0 } else { 15.0 },
                // (heard through the body from the cab: duller, as loud)
                lowpass_hz: if in_cab { 4500.0 } else { 0.0 },
                important: true,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_is_silent_and_harder_blows_are_bigger_and_louder() {
        assert_eq!(pick(0.1), None);
        assert_eq!(pick(f32::NAN), None);
        let (k1, g1) = pick(1.0).unwrap();
        let (k2, g2) = pick(20.0).unwrap();
        let (k3, g3) = pick(500.0).unwrap();
        assert_eq!((k1, k2, k3), (Kind::Knock, Kind::Crunch, Kind::Crash));
        assert!(g1 < g2 && g2 < g3 && g3 <= 1.0);
    }

    #[test]
    fn the_bangs_are_made_full_scale_and_the_heavier_last_longer() {
        let [a, b, c] = [Kind::Knock, Kind::Crunch, Kind::Crash].map(synth);
        for s in [&a, &b, &c] {
            let peak = s.samples.iter().map(|x| x.unsigned_abs()).max().unwrap();
            assert!(peak > 20_000, "{peak}");
            // it dies away: the last tenth is far quieter than the start
            let tail = &s.samples[s.samples.len() * 9 / 10..];
            assert!(tail.iter().map(|x| x.unsigned_abs()).max().unwrap() < peak / 4);
        }
        assert!(a.frames() < b.frames() && b.frames() < c.frames());
    }

    #[test]
    fn a_scrape_bangs_once_and_a_harder_blow_through_it_again() {
        let mut s = CrashSound::default();
        assert_eq!(s.step(0.016, 0, 0.0), None); // the first look only counts
        assert!(s.step(0.016, 1, 10.0).is_some());
        // a scrape: a blow every frame, as hard
        for k in 2..10 {
            assert_eq!(s.step(0.016, k, 10.0), None);
        }
        // a much harder one in the middle of it is heard
        assert_eq!(s.step(0.016, 10, 200.0).map(|x| x.0), Some(Kind::Crash));
        // after the pause the next is heard again
        assert!(s.step(0.5, 11, 10.0).is_some());
        // a new bus starts its count afresh
        s.reset();
        assert_eq!(s.step(0.016, 3, 50.0), None);
    }
}
