//! Offline Windows SAPI 5 text-to-speech backend (`win-tts` feature).
//!
//! Runs `ISpVoice` on a dedicated STA worker thread so `speak()` and `stop()`
//! stay non-blocking, safe, and cleanly purged on `Esc×2` / PTT press.

use helldive_protocol::traits::BoxFuture;

use crate::fakes::AudioError;
use crate::tts::TtsBackend;

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::sync::mpsc::{self, Sender};
    use std::thread::{self, JoinHandle};

    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::Media::Speech::{ISpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK, SpVoice};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::core::PCWSTR;

    use crate::fakes::AudioError;

    enum TtsCmd {
        Speak(String),
        Stop,
        Shutdown,
    }

    pub(super) struct SapiWorker {
        tx: Sender<TtsCmd>,
        join: Option<JoinHandle<()>>,
    }

    impl SapiWorker {
        pub(super) fn start() -> Result<Self, AudioError> {
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), AudioError>>(1);
            let (tx, rx) = mpsc::channel::<TtsCmd>();
            let join = thread::Builder::new()
                .name("helldive-sapi-tts".to_owned())
                .spawn(move || {
                    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                    let should_uninit = hr == S_OK || hr == S_FALSE;
                    if !should_uninit && hr != RPC_E_CHANGED_MODE {
                        let _ = ready_tx.send(Err(AudioError {
                            code: "tts_com_init_failed".to_owned(),
                            message: format!("CoInitializeEx failed: {hr:?}"),
                        }));
                        return;
                    }
                    let voice: Result<ISpVoice, _> =
                        unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) };
                    let voice = match voice {
                        Ok(v) => {
                            let _ = ready_tx.send(Ok(()));
                            v
                        }
                        Err(e) => {
                            let _ = ready_tx.send(Err(AudioError {
                                code: "sapi_init_failed".to_owned(),
                                message: format!("failed to initialize Windows SAPI voice: {e}"),
                            }));
                            if should_uninit {
                                unsafe { CoUninitialize() };
                            }
                            return;
                        }
                    };

                    while let Ok(cmd) = rx.recv() {
                        match cmd {
                            TtsCmd::Speak(text) => {
                                let wide: Vec<u16> =
                                    text.encode_utf16().chain(std::iter::once(0)).collect();
                                let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                                let _ = unsafe { voice.Speak(PCWSTR(wide.as_ptr()), flags, None) };
                            }
                            TtsCmd::Stop => {
                                let empty = [0u16];
                                let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                                let _ = unsafe { voice.Speak(PCWSTR(empty.as_ptr()), flags, None) };
                            }
                            TtsCmd::Shutdown => {
                                let empty = [0u16];
                                let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                                let _ = unsafe { voice.Speak(PCWSTR(empty.as_ptr()), flags, None) };
                                break;
                            }
                        }
                    }

                    drop(voice);
                    if should_uninit {
                        unsafe { CoUninitialize() };
                    }
                })
                .map_err(|e| AudioError {
                    code: "tts_thread_spawn_failed".to_owned(),
                    message: e.to_string(),
                })?;

            ready_rx.recv().map_err(|_| AudioError {
                code: "tts_init_dropped".to_owned(),
                message: "Windows SAPI thread exited before initialization".to_owned(),
            })??;

            Ok(Self {
                tx,
                join: Some(join),
            })
        }

        pub(super) fn speak(&self, text: &str) -> Result<(), AudioError> {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(());
            }
            self.tx
                .send(TtsCmd::Speak(trimmed.to_owned()))
                .map_err(|_| AudioError {
                    code: "tts_worker_stopped".to_owned(),
                    message: "Windows SAPI TTS worker is not running".to_owned(),
                })
        }

        pub(super) fn stop(&self) {
            let _ = self.tx.send(TtsCmd::Stop);
        }
    }

    impl Drop for SapiWorker {
        fn drop(&mut self) {
            let _ = self.tx.send(TtsCmd::Shutdown);
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }
}

/// Native offline Windows SAPI 5 speech synthesizer (opt-in; off by default).
#[cfg(windows)]
pub struct SapiTtsBackend {
    worker: sys::SapiWorker,
}

#[cfg(windows)]
impl SapiTtsBackend {
    /// Initializes a SAPI 5 voice on a dedicated worker thread.
    pub fn new() -> Result<Self, AudioError> {
        Ok(Self {
            worker: sys::SapiWorker::start()?,
        })
    }
}

#[cfg(windows)]
impl TtsBackend for SapiTtsBackend {
    fn id(&self) -> &str {
        "windows-offline"
    }

    fn speak<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), AudioError>> {
        let res = self.worker.speak(text);
        Box::pin(async move { res })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        self.worker.stop();
        Box::pin(async {})
    }
}
