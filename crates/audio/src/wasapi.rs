//! Live WASAPI audio capture and playback backed by `cpal` (feature `wasapi`).
//!
//! Safety & memory guarantees:
//! - Zero `unsafe` code: each `cpal::Stream` lives on its own lightweight OS
//!   thread and stops cleanly when the handle is dropped.
//! - Uses bounded FIFO ring queues so a stalled consumer can never grow memory
//!   unboundedly.
//! - Converts multi-channel `f32`, `i16`, and `u16` device streams to mono
//!   `i16` cleanly without panicking on missing or unplugged devices.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, StreamConfig};
use helldive_protocol::traits::BoxFuture;

use crate::fakes::{AudioError, AudioInput, AudioOutput};
use crate::resample::resample_pcm16;

/// Maximum buffered input frames before oldest frames are dropped.
const MAX_QUEUED_FRAMES: usize = 64;

/// Maximum buffered playback samples (~4 seconds at 48 kHz).
const MAX_PLAYBACK_SAMPLES: usize = 192_000;

fn audio_err(code: &str, err: impl std::fmt::Display) -> AudioError {
    AudioError {
        code: code.to_owned(),
        message: err.to_string(),
    }
}

fn downmix_to_mono_i16<T: Sample>(data: &[T], channels: usize) -> Vec<i16>
where
    i16: FromSample<T>,
{
    let ch = channels.max(1);
    let mut out = Vec::with_capacity(data.len() / ch);
    for frame in data.chunks_exact(ch) {
        let sum: i32 = frame.iter().map(|s| i32::from(i16::from_sample_(*s))).sum();
        out.push((sum / ch as i32).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
    }
    out
}

struct StreamOwner {
    stop_tx: Option<mpsc::Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl Drop for StreamOwner {
    fn drop(&mut self) {
        self.stop_tx.take();
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
    }
}

/// Live microphone input stream implementing [`AudioInput`] over WASAPI (`cpal`).
pub struct CpalAudioInput {
    sample_rate_hz: u32,
    frames: Arc<Mutex<VecDeque<Vec<i16>>>>,
    _owner: StreamOwner,
}

impl CpalAudioInput {
    /// Opens the default OS input device (WASAPI on Windows).
    pub fn open_default() -> Result<Self, AudioError> {
        let frames: Arc<Mutex<VecDeque<Vec<i16>>>> = Arc::new(Mutex::new(VecDeque::new()));
        let q = Arc::clone(&frames);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, AudioError>>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();

        let join = thread::Builder::new()
            .name("helldive-audio-in".to_owned())
            .spawn(move || {
                let res = (|| -> Result<(cpal::Stream, u32), AudioError> {
                    let host = cpal::default_host();
                    let device = host.default_input_device().ok_or_else(|| AudioError {
                        code: "no_input_device".to_owned(),
                        message: "no default microphone input device available".to_owned(),
                    })?;
                    let supported = device
                        .default_input_config()
                        .map_err(|e| audio_err("input_config_failed", e))?;
                    let sample_format = supported.sample_format();
                    let config: StreamConfig = supported.into();
                    let sample_rate_hz = config.sample_rate;
                    let channels = config.channels as usize;

                    let push = move |mono: Vec<i16>| {
                        if mono.is_empty() {
                            return;
                        }
                        if let Ok(mut g) = q.lock() {
                            if g.len() >= MAX_QUEUED_FRAMES {
                                g.pop_front();
                            }
                            g.push_back(mono);
                        }
                    };

                    let stream = match sample_format {
                        SampleFormat::I16 => {
                            let push = push.clone();
                            device.build_input_stream(
                                config,
                                move |data: &[i16], _| push(downmix_to_mono_i16(data, channels)),
                                |_| {},
                                None,
                            )
                        }
                        SampleFormat::U16 => {
                            let push = push.clone();
                            device.build_input_stream(
                                config,
                                move |data: &[u16], _| push(downmix_to_mono_i16(data, channels)),
                                |_| {},
                                None,
                            )
                        }
                        SampleFormat::F32 => device.build_input_stream(
                            config,
                            move |data: &[f32], _| push(downmix_to_mono_i16(data, channels)),
                            |_| {},
                            None,
                        ),
                        other => {
                            return Err(AudioError {
                                code: "unsupported_sample_format".to_owned(),
                                message: format!("unsupported microphone sample format: {other:?}"),
                            });
                        }
                    }
                    .map_err(|e| audio_err("input_stream_failed", e))?;

                    stream
                        .play()
                        .map_err(|e| audio_err("input_play_failed", e))?;
                    Ok((stream, sample_rate_hz))
                })();

                match res {
                    Ok((_stream, rate)) => {
                        let _ = ready_tx.send(Ok(rate));
                        let _ = stop_rx.recv();
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }
            })
            .map_err(|e| audio_err("audio_thread_spawn_failed", e))?;

        let sample_rate_hz = ready_rx.recv().map_err(|_| AudioError {
            code: "audio_init_dropped".to_owned(),
            message: "audio input thread exited before initialization".to_owned(),
        })??;

        Ok(Self {
            sample_rate_hz,
            frames,
            _owner: StreamOwner {
                stop_tx: Some(stop_tx),
                join: Some(join),
            },
        })
    }
}

impl AudioInput for CpalAudioInput {
    fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    fn read_frame(&self) -> BoxFuture<'_, Result<Option<Vec<i16>>, AudioError>> {
        let res = self
            .frames
            .lock()
            .map(|mut g| g.pop_front())
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "cpal input buffer lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }
}

/// Live speaker playback stream implementing [`AudioOutput`] over WASAPI (`cpal`).
pub struct CpalAudioOutput {
    device_rate_hz: u32,
    sample_rate_hz: u32,
    buffer: Arc<Mutex<VecDeque<i16>>>,
    _owner: StreamOwner,
}

impl CpalAudioOutput {
    /// Opens the default OS output device accepting mono PCM16 at `input_rate_hz`.
    pub fn open_default(input_rate_hz: u32) -> Result<Self, AudioError> {
        let buffer: Arc<Mutex<VecDeque<i16>>> = Arc::new(Mutex::new(VecDeque::new()));
        let q = Arc::clone(&buffer);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, AudioError>>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();

        let join = thread::Builder::new()
            .name("helldive-audio-out".to_owned())
            .spawn(move || {
                let res = (|| -> Result<(cpal::Stream, u32), AudioError> {
                    let host = cpal::default_host();
                    let device = host.default_output_device().ok_or_else(|| AudioError {
                        code: "no_output_device".to_owned(),
                        message: "no default speaker output device available".to_owned(),
                    })?;
                    let supported = device
                        .default_output_config()
                        .map_err(|e| audio_err("output_config_failed", e))?;
                    let sample_format = supported.sample_format();
                    let config: StreamConfig = supported.into();
                    let device_rate_hz = config.sample_rate;
                    let channels = config.channels.max(1) as usize;

                    let pop_sample = move || -> i16 {
                        q.lock().ok().and_then(|mut g| g.pop_front()).unwrap_or(0)
                    };

                    let stream = match sample_format {
                        SampleFormat::I16 => {
                            let pop = pop_sample.clone();
                            device.build_output_stream(
                                config,
                                move |out: &mut [i16], _| {
                                    for frame in out.chunks_mut(channels) {
                                        frame.fill(pop());
                                    }
                                },
                                |_| {},
                                None,
                            )
                        }
                        SampleFormat::U16 => {
                            let pop = pop_sample.clone();
                            device.build_output_stream(
                                config,
                                move |out: &mut [u16], _| {
                                    for frame in out.chunks_mut(channels) {
                                        frame.fill(u16::from_sample_(pop()));
                                    }
                                },
                                |_| {},
                                None,
                            )
                        }
                        SampleFormat::F32 => {
                            let pop = pop_sample;
                            device.build_output_stream(
                                config,
                                move |out: &mut [f32], _| {
                                    for frame in out.chunks_mut(channels) {
                                        frame.fill(f32::from_sample_(pop()));
                                    }
                                },
                                |_| {},
                                None,
                            )
                        }
                        other => {
                            return Err(AudioError {
                                code: "unsupported_sample_format".to_owned(),
                                message: format!("unsupported speaker sample format: {other:?}"),
                            });
                        }
                    }
                    .map_err(|e| audio_err("output_stream_failed", e))?;

                    stream
                        .play()
                        .map_err(|e| audio_err("output_play_failed", e))?;
                    Ok((stream, device_rate_hz))
                })();

                match res {
                    Ok((_stream, rate)) => {
                        let _ = ready_tx.send(Ok(rate));
                        let _ = stop_rx.recv();
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }
            })
            .map_err(|e| audio_err("audio_thread_spawn_failed", e))?;

        let device_rate_hz = ready_rx.recv().map_err(|_| AudioError {
            code: "audio_init_dropped".to_owned(),
            message: "audio output thread exited before initialization".to_owned(),
        })??;

        Ok(Self {
            device_rate_hz,
            sample_rate_hz: input_rate_hz.max(1),
            buffer,
            _owner: StreamOwner {
                stop_tx: Some(stop_tx),
                join: Some(join),
            },
        })
    }
}

impl AudioOutput for CpalAudioOutput {
    fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    fn write_frame(&self, samples: Vec<i16>) -> BoxFuture<'_, Result<(), AudioError>> {
        let converted = resample_pcm16(&samples, self.sample_rate_hz, self.device_rate_hz);
        let res = self
            .buffer
            .lock()
            .map(|mut g| {
                for s in converted {
                    if g.len() >= MAX_PLAYBACK_SAMPLES {
                        g.pop_front();
                    }
                    g.push_back(s);
                }
            })
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "cpal output buffer lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }

    fn flush(&self) -> BoxFuture<'_, Result<(), AudioError>> {
        let res = self
            .buffer
            .lock()
            .map(|mut g| g.clear())
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "cpal output flush lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }
}

#[cfg(test)]
mod tests {
    use super::downmix_to_mono_i16;

    #[test]
    fn downmixes_stereo_samples_to_mono_i16() {
        let mono = downmix_to_mono_i16(&[100i16, 300, -200, 0], 2);
        assert_eq!(mono, vec![200, -100]);
    }
}
