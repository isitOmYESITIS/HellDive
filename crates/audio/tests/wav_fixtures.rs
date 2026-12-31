//! Deterministic WAV voice fixture tests covering steady fan noise,
//! short loud cough impulses, mid-utterance pauses, trailing speech, resampling,
//! silent-mic watchdog, and early pre-transcription.

use std::future::Future;
use std::task::{Context, Poll, Waker};

use helldive_audio::{
    EarlySttMode, EarlySttSession, EnergyVad, FakeSttBackend, MicHealth, SilentMicWatchdog,
    VadConfig, VadEvent, encode_wav_pcm16, le_bytes_to_pcm16, resample_pcm16,
};

fn decode_wav_mono_pcm16(wav: &[u8]) -> (u32, Vec<i16>) {
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[12..16], b"fmt ");
    assert_eq!(&wav[36..40], b"data");
    let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
    let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
    let payload = &wav[44..44 + data_len];
    (rate, le_bytes_to_pcm16(payload))
}

fn synth_tone(sample_rate_hz: u32, frames: usize, amp: f32, freq_hz: f32) -> Vec<i16> {
    (0..frames)
        .map(|i| {
            let t = i as f32 / sample_rate_hz as f32;
            ((2.0 * std::f32::consts::PI * freq_hz * t).sin() * amp * 32_767.0) as i16
        })
        .collect()
}

fn ready<F: Future>(fut: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut fut = std::pin::pin!(fut);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(v) => v,
        Poll::Pending => panic!("expected synchronous future"),
    }
}

#[test]
fn wav_fixtures_handle_fan_noise_cough_and_trailing_speech() {
    let rate = 16_000u32;
    let frame_len = 320usize; // 20 ms at 16 kHz

    // Build a synthetic recording:
    // 1. Quiet silence (5 frames)
    // 2. Single sharp cough impulse (1 frame, amp 0.85)
    // 3. Quiet pause (3 frames)
    // 4. Utterance start (5 frames, amp 0.22)
    // 5. Short breath pause (2 frames, quiet — must NOT clip trailing word!)
    // 6. Trailing word (4 frames, amp 0.18)
    // 7. End silence (8 frames)
    let mut pcm = Vec::new();
    pcm.extend(vec![0i16; frame_len * 5]);
    pcm.extend(synth_tone(rate, frame_len, 0.85, 900.0));
    pcm.extend(vec![0i16; frame_len * 3]);
    pcm.extend(synth_tone(rate, frame_len * 5, 0.22, 220.0));
    pcm.extend(vec![0i16; frame_len * 2]);
    pcm.extend(synth_tone(rate, frame_len * 4, 0.18, 280.0));
    pcm.extend(vec![0i16; frame_len * 8]);

    let wav = encode_wav_pcm16(&pcm, rate).expect("encode wav");
    let (decoded_rate, decoded) = decode_wav_mono_pcm16(&wav);
    assert_eq!(decoded_rate, rate);
    assert_eq!(decoded.len(), pcm.len());

    // Resample 16 kHz -> 24 kHz -> 16 kHz preserves frame count closely.
    let up = resample_pcm16(&decoded, 16_000, 24_000);
    assert!((up.len() as isize - (decoded.len() * 3 / 2) as isize).abs() <= 2);

    let mut vad = EnergyVad::new(VadConfig {
        hangover_frames: 6,
        min_speech_frames: 2,
        ..VadConfig::default()
    });
    let mut coughs = 0usize;
    let mut starts = 0usize;
    let mut ends = 0usize;
    let mut watchdog = SilentMicWatchdog::new(0.001, 100);
    let mut last_health = MicHealth::Healthy;
    for chunk in decoded.chunks_exact(frame_len) {
        last_health = watchdog.observe(chunk, 20);
        match vad.process_frame(chunk) {
            VadEvent::SpeechStart => starts += 1,
            VadEvent::SpeechEnd { was_cough: true } => coughs += 1,
            VadEvent::SpeechEnd { was_cough: false } => ends += 1,
            VadEvent::Silence | VadEvent::Speech => {}
        }
    }
    assert_eq!(coughs, 1, "cough spike must be rejected as cough");
    assert_eq!(starts, 1, "breath pause must keep one utterance open");
    assert_eq!(ends, 1, "trailing word must end cleanly after hangover");
    assert_eq!(last_health, MicHealth::LikelyMutedOrDisconnected);

    // Steady fan/AC hum WAV escapes stuck speech and stays silent afterward.
    let hum = synth_tone(rate, frame_len * 40, 0.055, 60.0);
    let hum_wav = encode_wav_pcm16(&hum, rate).expect("encode hum wav");
    let (_, hum_pcm) = decode_wav_mono_pcm16(&hum_wav);
    let mut hum_vad = EnergyVad::new(VadConfig {
        steady_hum_escape_frames: 6,
        max_noise_floor: 0.06,
        ..VadConfig::default()
    });
    let hum_events: Vec<VadEvent> = hum_pcm
        .chunks_exact(frame_len)
        .map(|f| hum_vad.process_frame(f))
        .collect();
    assert!(hum_events.contains(&VadEvent::SpeechEnd { was_cough: false }));
    assert!(!hum_vad.is_speaking());

    // Early STT caches pause snapshot cleanly.
    let mut early = EarlySttSession::new(EarlySttMode::Auto);
    let stt = FakeSttBackend::ok("local-mock", "open notepad", Some("en"));
    assert!(ready(early.maybe_pretranscribe(&stt, true, &decoded, rate, Some("en"))).unwrap());
    let final_res = ready(early.finalize(&stt, &decoded, rate, Some("en"))).unwrap();
    assert_eq!(final_res.text, "open notepad");
}
