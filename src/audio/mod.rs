//! Zero-file synthesized cockpit audio feedback via Windows `winmm.dll` (`PlaySoundW`).
//!
//! Runs on a dedicated low-overhead background thread so the 200 Hz TCU loop never blocks.

use std::f32::consts::PI;
use std::ptr;
use std::thread;

use crossbeam_channel::{bounded, Sender};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

use crate::config::DriveMode;

const SAMPLE_RATE: u32 = 44_100;
const AMPLITUDE: f32 = 0.22; // subtle, non-startling cockpit click

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCue {
    Mode(DriveMode),
    Disabled,
    ManualOverride,
}

/// Synthesize a complete in-memory 44.1 kHz 16-bit mono PCM WAV buffer for `cue`.
pub fn build_wav_cue(cue: AudioCue) -> Vec<u8> {
    let mut pcm: Vec<i16> = Vec::with_capacity(4096);
    match cue {
        AudioCue::Mode(DriveMode::Eco) => append_tone(&mut pcm, 520.0, 35),
        AudioCue::Mode(DriveMode::Comfort) => append_tone(&mut pcm, 660.0, 35),
        AudioCue::Mode(DriveMode::Sport) => append_tone(&mut pcm, 820.0, 35),
        AudioCue::Mode(DriveMode::Track) => {
            append_tone(&mut pcm, 920.0, 25);
            append_silence(&mut pcm, 15);
            append_tone(&mut pcm, 1180.0, 30);
        }
        AudioCue::Mode(DriveMode::AutoSync) => append_tone(&mut pcm, 740.0, 35),
        AudioCue::Mode(DriveMode::Manual) => {
            append_tone(&mut pcm, 580.0, 22);
            append_silence(&mut pcm, 12);
            append_tone(&mut pcm, 420.0, 28);
        }
        AudioCue::Disabled | AudioCue::ManualOverride => append_tone(&mut pcm, 440.0, 30),
    }

    let data_len = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

fn append_tone(out: &mut Vec<i16>, freq_hz: f32, duration_ms: u32) {
    let n = (SAMPLE_RATE * duration_ms) / 1000;
    let fade = (n / 6).max(1);
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = if i < fade {
            0.5 * (1.0 - (PI * i as f32 / fade as f32).cos())
        } else if i >= n - fade {
            let rem = n - 1 - i;
            0.5 * (1.0 - (PI * rem as f32 / fade as f32).cos())
        } else {
            1.0
        };
        let sample = (2.0 * PI * freq_hz * t).sin() * env * AMPLITUDE;
        out.push((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
    }
}

fn append_silence(out: &mut Vec<i16>, duration_ms: u32) {
    let n = (SAMPLE_RATE * duration_ms) / 1000;
    out.resize(out.len() + n as usize, 0);
}

pub struct AudioFeedback {
    tx: Sender<AudioCue>,
}

impl Default for AudioFeedback {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioFeedback {
    pub fn new() -> Self {
        let (tx, rx) = bounded::<AudioCue>(4);
        let _ = thread::Builder::new()
            .name("evoshift-audio".to_string())
            .spawn(move || {
                let eco = build_wav_cue(AudioCue::Mode(DriveMode::Eco));
                let comfort = build_wav_cue(AudioCue::Mode(DriveMode::Comfort));
                let sport = build_wav_cue(AudioCue::Mode(DriveMode::Sport));
                let track = build_wav_cue(AudioCue::Mode(DriveMode::Track));
                let auto_sync = build_wav_cue(AudioCue::Mode(DriveMode::AutoSync));
                let manual = build_wav_cue(AudioCue::Mode(DriveMode::Manual));
                let other = build_wav_cue(AudioCue::Disabled);

                while let Ok(cue) = rx.recv() {
                    let buf = match cue {
                        AudioCue::Mode(DriveMode::Eco) => &eco,
                        AudioCue::Mode(DriveMode::Comfort) => &comfort,
                        AudioCue::Mode(DriveMode::Sport) => &sport,
                        AudioCue::Mode(DriveMode::Track) => &track,
                        AudioCue::Mode(DriveMode::AutoSync) => &auto_sync,
                        AudioCue::Mode(DriveMode::Manual) => &manual,
                        AudioCue::Disabled | AudioCue::ManualOverride => &other,
                    };
                    unsafe {
                        PlaySoundW(
                            buf.as_ptr() as *const u16,
                            ptr::null_mut(),
                            SND_MEMORY | SND_NODEFAULT | SND_SYNC,
                        );
                    }
                }
            });
        Self { tx }
    }

    /// Enqueue a cockpit cue non-blockingly; drops silently if the queue is saturated.
    pub fn play(&self, cue: AudioCue) {
        let _ = self.tx.try_send(cue);
    }
}
