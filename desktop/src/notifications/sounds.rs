//! LettAi's own notification sounds, synthesized at play time: a few short sine
//! tones with soft envelopes. Mail sounds ship as no audio files. The calendar
//! reminder is the one exception: it loops a bundled telephone recording.
//!
//! The system notification of a mail with one of these sounds is shown silent,
//! so the two never play together.
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_os = "macos"))]
use std::{num::NonZero, time::Duration};

use lettai_core::NotificationSound;

const RATE: u32 = 44_100;
/// Well below full scale: these play over whatever the user is listening to.
const VOLUME: f32 = 0.22;

/// One partial of a note: frequency, start, length and relative strength.
/// `glide` is the frequency it ends on, as a multiple of `hz`.
struct Tone {
    hz: f32,
    start: f32,
    length: f32,
    gain: f32,
    glide: f32,
    /// Hold the tone instead of letting it decay like a bell.
    sustain: bool,
    /// Clapper rate in hertz. Zero keeps the tone steady.
    tremolo: f32,
}

const fn tone(hz: f32, start: f32, length: f32, gain: f32) -> Tone {
    slide(hz, hz, start, length, gain)
}

/// A tone whose pitch moves evenly from `from` to `to`.
const fn slide(from: f32, to: f32, start: f32, length: f32, gain: f32) -> Tone {
    Tone {
        hz: from,
        start,
        length,
        gain,
        glide: to / from,
        sustain: false,
        tremolo: 0.0,
    }
}

/// A telephone clapper: the tone chops on and off at `tremolo` hertz.
const fn jangle(hz: f32, start: f32, length: f32, gain: f32, tremolo: f32) -> Tone {
    Tone {
        hz,
        start,
        length,
        gain,
        glide: 1.0,
        sustain: true,
        tremolo,
    }
}

// E6 then A6, the second a little longer: an "arrived" lift.
const CHIME: &[Tone] = &[
    tone(1318.5, 0.0, 0.16, 1.0),
    tone(2637.0, 0.0, 0.10, 0.18),
    tone(1760.0, 0.11, 0.32, 1.0),
    tone(3520.0, 0.11, 0.18, 0.15),
];
// One bell-like C7 with an inharmonic overtone, decaying.
const DING: &[Tone] = &[
    tone(2093.0, 0.0, 0.55, 1.0),
    tone(2093.0 * 2.76, 0.0, 0.18, 0.22),
];
// A quick upward glide, built from three overlapping short notes.
const DROPLET: &[Tone] = &[
    tone(880.0, 0.0, 0.06, 0.7),
    tone(1174.7, 0.04, 0.07, 0.85),
    tone(1568.0, 0.08, 0.16, 1.0),
];

// Two rising pops, like bubbles surfacing.
const BUBBLE: &[Tone] = &[
    slide(620.0, 1400.0, 0.0, 0.08, 0.9),
    slide(820.0, 1850.0, 0.10, 0.09, 1.0),
];
// G5 then C6 with the bright fourth partial of a struck wooden bar.
const MARIMBA: &[Tone] = &[
    tone(784.0, 0.0, 0.30, 1.0),
    tone(784.0 * 4.0, 0.0, 0.04, 0.25),
    tone(1046.5, 0.12, 0.40, 1.0),
    tone(1046.5 * 4.0, 0.12, 0.05, 0.25),
];
// A fast C major arpeggio up to C7, each note a little brighter.
const SPARKLE: &[Tone] = &[
    tone(1046.5, 0.0, 0.18, 0.6),
    tone(1318.5, 0.05, 0.18, 0.7),
    tone(1568.0, 0.10, 0.20, 0.85),
    tone(2093.0, 0.15, 0.30, 1.0),
];
// Two soft low taps, a polite knock.
const KNOCK: &[Tone] = &[
    tone(520.0, 0.0, 0.07, 1.0),
    tone(1300.0, 0.0, 0.02, 0.3),
    tone(520.0, 0.13, 0.08, 0.9),
    tone(1300.0, 0.13, 0.02, 0.25),
];
// C6, E6 and G6 together, ringing out.
const CHORD: &[Tone] = &[
    tone(1046.5, 0.0, 0.60, 1.0),
    tone(1318.5, 0.0, 0.55, 0.8),
    tone(1568.0, 0.0, 0.50, 0.7),
];
// One "丁零零": the telephone pair, chopped by a fast clapper for about a second.
// A pause is added after the tones so the pattern can repeat.
const RING: &[Tone] = &[
    jangle(440.0, 0.0, 1.05, 1.0, 20.0),
    jangle(480.0, 0.0, 1.05, 0.85, 20.0),
];
/// Silence after each jangle, so the rings stay separate.
const RING_GAP: f32 = 1.15;

fn tones(sound: NotificationSound) -> &'static [Tone] {
    match sound {
        NotificationSound::Chime => CHIME,
        NotificationSound::Ding => DING,
        NotificationSound::Droplet => DROPLET,
        NotificationSound::Bubble => BUBBLE,
        NotificationSound::Marimba => MARIMBA,
        NotificationSound::Sparkle => SPARKLE,
        NotificationSound::Knock => KNOCK,
        NotificationSound::Chord => CHORD,
        NotificationSound::Ringtone => RING,
        NotificationSound::System | NotificationSound::None => &[],
    }
}

/// Mono samples of a built-in sound; empty for the system sound and none.
pub(crate) fn samples(sound: NotificationSound) -> Vec<f32> {
    let tones = tones(sound);
    let end = tones
        .iter()
        .map(|tone| tone.start + tone.length)
        .fold(0.0, f32::max);
    let count = (end * RATE as f32).ceil() as usize;
    let mut out = vec![0.0f32; count];
    for tone in tones {
        let first = (tone.start * RATE as f32) as usize;
        let length = (tone.length * RATE as f32) as usize;
        // 5 ms attack against clicks, then an exponential decay to silence.
        let attack = (0.005 * RATE as f32) as usize;
        for index in 0..length {
            let Some(slot) = out.get_mut(first + index) else {
                break;
            };
            let t = index as f32 / RATE as f32;
            let progress = index as f32 / length as f32;
            // Phase of a linear sweep: the integral of the moving frequency.
            let phase = tone.hz * (t + (tone.glide - 1.0) * t * progress / 2.0);
            let rise = (index as f32 / attack as f32).min(1.0);
            let envelope = if tone.sustain {
                let release = (0.015 * RATE as f32) as usize;
                let left = length.saturating_sub(index);
                let fall = if release == 0 || left >= release {
                    1.0
                } else {
                    left as f32 / release as f32
                };
                rise * fall
            } else {
                rise * (-5.0 * progress).exp() * (1.0 - progress)
            };
            let clapper = if tone.tremolo > 0.0 {
                if (TAU * tone.tremolo * t).sin() > 0.0 {
                    1.0
                } else {
                    0.12
                }
            } else {
                1.0
            };
            *slot += (TAU * phase).sin() * tone.gain * envelope * clapper;
        }
    }
    let peak = out
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak > 0.0 {
        out.iter_mut().for_each(|sample| *sample *= VOLUME / peak);
    }
    if sound == NotificationSound::Ringtone {
        let gap = (RING_GAP * RATE as f32) as usize;
        out.extend(std::iter::repeat_n(0.0, gap));
    }
    out
}

/// Plays a built-in sound on the default output device. Without an output
/// device (or with the system / no sound) nothing happens: a missing sound is
/// never worth an error.
pub(crate) fn play(sound: NotificationSound) {
    let data = samples(sound);
    if data.is_empty() {
        return;
    }
    // A CoreAudio stream opened on a background thread stays silent on macOS:
    // the preview button and the test notification both produced no sound.
    // Hand a short WAV to NSSound on the main run loop instead.
    #[cfg(target_os = "macos")]
    {
        speaker::play(&wav_pcm16(&data));
        return;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = std::thread::Builder::new()
            .name("notification-sound".into())
            .spawn(move || {
                let Ok(mut sink) = rodio::DeviceSinkBuilder::open_default_sink() else {
                    return;
                };
                sink.log_on_drop(false);
                let length = Duration::from_secs_f32(data.len() as f32 / RATE as f32);
                sink.mixer().add(rodio::buffer::SamplesBuffer::new(
                    NonZero::<u16>::MIN,
                    NonZero::new(RATE).expect("non-zero rate"),
                    data,
                ));
                // The device closes when the sink drops; keep it until the sound ends.
                std::thread::sleep(length + Duration::from_millis(150));
            });
    }
}

/// The telephone recording looped by the in-app calendar reminder.
const CALENDAR_ALARM_WAV: &[u8] = include_bytes!("calendar-alarm.wav");
/// The recording ends in the middle of the second ring. Let that ring fall to the
/// gap the way the first ring does, instead of cutting it off.
const ALARM_END_FADE: f32 = 1.5;
/// Quiet gap before the second ring. The loop inserts the same gap before the next one.
const ALARM_GAP: f32 = 1.0;

/// Loops the telephone recording until [`stop_alarm`]. A new start replaces the
/// one already playing. The recording is turned into the same mono 44.1 kHz
/// PCM the other sounds use. Its cut-off ending is settled into the gap between
/// the rings, and then left looping.
pub(crate) fn start_alarm() {
    let Some(wav) = calendar_alarm_wav() else {
        return;
    };
    let generation = ALARM_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    #[cfg(target_os = "macos")]
    {
        let _ = generation;
        speaker::play_alarm(wav);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let samples = calendar_alarm_samples();
        let _ = std::thread::Builder::new()
            .name("calendar-alarm".into())
            .spawn(move || {
                let Ok(mut sink) = rodio::DeviceSinkBuilder::open_default_sink() else {
                    return;
                };
                sink.log_on_drop(false);
                let Some(rate) = NonZero::new(RATE) else {
                    return;
                };
                let length = Duration::from_secs_f32(samples.len() as f32 / RATE as f32);
                while ALARM_GEN.load(Ordering::Relaxed) == generation {
                    sink.mixer().add(rodio::buffer::SamplesBuffer::new(
                        NonZero::<u16>::MIN,
                        rate,
                        samples.clone(),
                    ));
                    std::thread::sleep(length);
                }
            });
    }
}

/// Stops the telephone ring. Safe when nothing is ringing.
pub(crate) fn stop_alarm() {
    ALARM_GEN.fetch_add(1, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    speaker::stop_alarm();
}

static ALARM_GEN: AtomicU64 = AtomicU64::new(0);

struct PcmWav {
    channels: u16,
    rate: u32,
    samples: Vec<f32>,
}

/// Reads a plain PCM 16-bit WAV. Anything else is left unplayed.
fn decode_pcm16_wav(bytes: &[u8]) -> Option<PcmWav> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut offset = 12;
    let mut channels = None;
    let mut rate = None;
    let mut bits = None;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let id = bytes.get(offset..offset + 4)?;
        let size = u32::from_le_bytes(bytes.get(offset + 4..offset + 8)?.try_into().ok()?) as usize;
        let start = offset + 8;
        let end = start.checked_add(size)?;
        let chunk = bytes.get(start..end)?;
        match id {
            b"fmt " if chunk.len() >= 16 => {
                let format = u16::from_le_bytes(chunk.get(0..2)?.try_into().ok()?);
                if format != 1 {
                    return None;
                }
                channels = Some(u16::from_le_bytes(chunk.get(2..4)?.try_into().ok()?));
                rate = Some(u32::from_le_bytes(chunk.get(4..8)?.try_into().ok()?));
                bits = Some(u16::from_le_bytes(chunk.get(14..16)?.try_into().ok()?));
            }
            b"data" => data = Some(chunk),
            _ => {}
        }
        offset = end + (size % 2);
    }
    let channels = channels?;
    let rate = rate?;
    if channels == 0 || rate == 0 || bits? != 16 {
        return None;
    }
    let samples = data?
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / i16::MAX as f32)
        .collect();
    Some(PcmWav {
        channels,
        rate,
        samples,
    })
}

/// One seamless loop of the calendar alarm: mono, 44.1 kHz, like the other sounds.
fn calendar_alarm_samples() -> Vec<f32> {
    let Some(recording) = decode_pcm16_wav(CALENDAR_ALARM_WAV) else {
        return Vec::new();
    };
    let mono = mix_down(&recording.samples, recording.channels);
    let mut samples = resample(&mono, recording.rate, RATE);
    settle_alarm_loop(&mut samples);
    samples
}

fn calendar_alarm_wav() -> Option<&'static [u8]> {
    static WAV: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let wav = WAV.get_or_init(|| wav_pcm16(&calendar_alarm_samples()));
    (!wav.is_empty()).then_some(wav.as_slice())
}

fn mix_down(samples: &[f32], channels: u16) -> Vec<f32> {
    let channels = channels.max(1) as usize;
    samples
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if input.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    if from == to {
        return input.to_vec();
    }
    let out_len = (input.len() as u64 * u64::from(to) / u64::from(from)) as usize;
    let mut out = Vec::with_capacity(out_len);
    let last = input.len() - 1;
    for index in 0..out_len {
        let position = index as f64 * f64::from(from) / f64::from(to);
        let at = (position.floor() as usize).min(last);
        let next = (at + 1).min(last);
        let fraction = (position - at as f64) as f32;
        out.push(input[at] + (input[next] - input[at]) * fraction);
    }
    out
}

/// The packaged recording is two rings. The second is cut off while it is still
/// loud, so a plain loop jumps from that cut back to the silence at the start.
/// This lets the second ring settle to the same gap that already sits between
/// the two rings, then returns to the next attack from that gap.
fn settle_alarm_loop(samples: &mut Vec<f32>) {
    let rate = RATE as f32;
    let fade = (ALARM_END_FADE * rate) as usize;
    let hold = (ALARM_GAP * rate) as usize;
    if samples.len() <= fade.saturating_mul(2) + hold {
        return;
    }
    let floor_from = (3.2 * rate) as usize;
    let floor_to = (3.7 * rate) as usize;
    if floor_to > samples.len() {
        return;
    }
    let floor = samples[floor_from..floor_to].iter().sum::<f32>() / (floor_to - floor_from) as f32;
    let lead = samples
        .iter()
        .position(|sample| sample.abs() > 0.001)
        .unwrap_or(0)
        .saturating_sub((0.01 * rate) as usize);
    let mut out = samples[lead..].to_vec();
    let fade = fade.min(out.len() / 2);
    let length = out.len();
    for index in 0..fade {
        let into = index as f32 / fade as f32;
        let weight = 0.5 - 0.5 * (into * std::f32::consts::PI).cos();
        let at = length - fade + index;
        out[at] = out[at] * (1.0 - weight) + floor * weight;
    }
    out.extend(std::iter::repeat_n(floor, hold));
    let join = ((0.02 * rate) as usize).min(out.len());
    for index in 0..join {
        let into = index as f32 / join as f32;
        out[index] = floor * (1.0 - into) + out[index] * into;
    }
    *samples = out;
}

/// 16-bit mono WAV. NSSound plays this; the raw samples do not.
fn wav_pcm16(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod speaker {
    unsafe extern "C" {
        safe fn lettai_play_wav(bytes: *const u8, length: usize) -> bool;
        safe fn lettai_play_alarm(bytes: *const u8, length: usize) -> bool;
        safe fn lettai_stop_alarm();
    }

    pub(super) fn play(wav: &[u8]) {
        if !wav.is_empty() {
            lettai_play_wav(wav.as_ptr(), wav.len());
        }
    }

    /// Replaces a ringing alarm, so a second reminder does not stack on the first.
    pub(super) fn play_alarm(wav: &[u8]) {
        if !wav.is_empty() {
            lettai_play_alarm(wav.as_ptr(), wav.len());
        }
    }

    pub(super) fn stop_alarm() {
        lettai_stop_alarm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: [NotificationSound; 9] = [
        NotificationSound::Chime,
        NotificationSound::Ding,
        NotificationSound::Droplet,
        NotificationSound::Bubble,
        NotificationSound::Marimba,
        NotificationSound::Sparkle,
        NotificationSound::Knock,
        NotificationSound::Chord,
        NotificationSound::Ringtone,
    ];

    #[test]
    fn every_built_in_sound_is_its_own() {
        let all: Vec<Vec<f32>> = OWN.iter().map(|sound| samples(*sound)).collect();
        for (index, one) in all.iter().enumerate() {
            assert!(
                all[index + 1..].iter().all(|other| other != one),
                "{:?}",
                OWN[index]
            );
        }
    }

    #[test]
    fn a_slide_ends_on_its_target_pitch() {
        // Count zero crossings in the last tenth of a 1 s slide from 400 to 800 Hz.
        let tone = slide(400.0, 800.0, 0.0, 1.0, 1.0);
        let (from, to) = ((0.9 * RATE as f32) as usize, RATE as usize);
        let crossings = (from..to)
            .filter(|&index| {
                let at = |index: usize| {
                    let t = index as f32 / RATE as f32;
                    (TAU * tone.hz * (t + (tone.glide - 1.0) * t * t / 2.0)).sin()
                };
                at(index).signum() != at(index + 1).signum()
            })
            .count();
        // About 780 Hz on average over that span: two crossings per cycle.
        assert!((150..=160).contains(&crossings), "{crossings}");
    }

    #[test]
    fn built_in_sounds_are_short_quiet_and_end_in_silence() {
        for sound in OWN {
            if sound == NotificationSound::Ringtone {
                continue;
            }
            let data = samples(sound);
            let seconds = data.len() as f32 / RATE as f32;
            assert!((0.1..=0.8).contains(&seconds), "{sound:?}: {seconds}s");
            let peak = data.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
            assert!((peak - VOLUME).abs() < 1e-4, "{sound:?}: peak {peak}");
            // No click at either end.
            assert!(data[0].abs() < 0.01, "{sound:?} starts with a click");
            assert!(
                data.last().unwrap().abs() < 0.01,
                "{sound:?} ends with a click"
            );
        }
    }

    #[test]
    fn the_calendar_alarm_loops_without_a_click() {
        let data = calendar_alarm_samples();
        let seconds = data.len() as f32 / RATE as f32;
        assert!((7.0..7.6).contains(&seconds), "{seconds}");
        let wav = wav_pcm16(&data);
        assert_eq!(&wav[22..24], &1u16.to_le_bytes());
        assert_eq!(&wav[24..28], &RATE.to_le_bytes());
        assert_eq!(&wav[34..36], &16u16.to_le_bytes());
        let jump = (data[0] - *data.last().unwrap()).abs();
        assert!(jump < 1e-4, "loop seam {jump}");
        let gap = &data[data.len() - RATE as usize / 2..];
        let floor = *data.last().unwrap();
        assert!(gap.iter().all(|sample| (sample - floor).abs() < 1e-4));
        let still_loud = data[data.len() - (2.2 * RATE as f32) as usize..]
            .iter()
            .any(|sample| sample.abs() > 0.2);
        assert!(still_loud, "the second ring was faded away completely");
    }

    #[test]
    fn the_phone_ring_jangles_and_then_pauses() {
        let data = samples(NotificationSound::Ringtone);
        let seconds = data.len() as f32 / RATE as f32;
        assert!((2.0..=2.6).contains(&seconds), "{seconds}");
        let early = &data[..RATE as usize / 2];
        let peak = early
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak > 0.15, "the jangle is silent: {peak}");
        let tail = &data[data.len() - RATE as usize / 2..];
        assert!(tail.iter().all(|sample| sample.abs() < 1e-6));
        assert!(data[0].abs() < 0.01);
    }

    #[test]
    fn a_built_in_sound_is_a_playable_wav() {
        let wav = wav_pcm16(&samples(NotificationSound::Droplet));
        assert!(wav.starts_with(b"RIFF"));
        assert_eq!(&wav[8..12], b"WAVE");
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(wav.len(), 44 + data_len);
        assert!(data_len > 0);
    }

    #[test]
    fn the_system_sound_and_none_synthesize_nothing() {
        assert!(samples(NotificationSound::System).is_empty());
        assert!(samples(NotificationSound::None).is_empty());
    }
}
