//! WASAPI objects stay on the audio thread, including their destruction.
use anyhow::{Context, Result, ensure};
use std::{
    collections::VecDeque,
    marker::PhantomData,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::{
            Com::{StructuredStorage::*, *},
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, Interface, Ref, implement},
};

pub const PERIOD: Duration = Duration::from_millis(20);
pub type AudioFrame = [f32; 1920];

struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: A successful call, including S_FALSE, is paired with Drop on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self(PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Non-Send guard drops after all its audio clients.
        unsafe { CoUninitialize() }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Completion(mpsc::Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Completion_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows_core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

fn process_client(mode: PROCESS_LOOPBACK_MODE) -> Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: std::process::id(),
                ProcessLoopbackMode: mode,
            },
        },
    };
    let blob = BLOB {
        cbSize: size_of_val(&params) as u32,
        pBlobData: (&raw mut params).cast(),
    };
    // The blob borrows stack memory. PropVariantClear would CoTaskMemFree it.
    let variant = std::mem::ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 { blob },
                ..Default::default()
            }),
        },
    });
    let (tx, rx) = mpsc::channel();
    let callback: IActivateAudioInterfaceCompletionHandler = Completion(tx).into();
    // SAFETY: Activation copies the input blob and retains the COM callback. Only
    // query its out parameters after completion, on the calling MTA thread.
    unsafe {
        let op = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &callback,
        )?;
        rx.recv_timeout(Duration::from_millis(500))?;
        let mut status = HRESULT::default();
        let mut object = None;
        op.GetActivateResult(&mut status, &mut object)?;
        status.ok()?;
        Ok(object.context("missing audio interface")?.cast()?)
    }
}

fn endpoint() -> Result<(IMMDevice, String)> {
    // SAFETY: COM is initialized. GetId returns a task-allocated UTF-16 string.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = device.GetId()?;
        let name = id.to_string();
        CoTaskMemFree(Some(id.0.cast()));
        Ok((device, name?))
    }
}

const FLOAT_STEREO: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: 3,
    nChannels: 2,
    nSamplesPerSec: 48000,
    nAvgBytesPerSec: 384000,
    nBlockAlign: 8,
    wBitsPerSample: 32,
    cbSize: 0,
};

#[derive(Default)]
struct Mixer {
    previous: Option<[f32; 2]>,
    phase: u64,
    samples: VecDeque<f32>,
}
impl Mixer {
    // Preserve the interpolation phase across packet boundaries. Positions
    // are in units of 1/48000 of an input sample, avoiding cumulative drift.
    fn push(&mut self, input: &[f32], rate: u32) {
        let stereo = match input {
            [mono] => [*mono, *mono],
            [left, right] => [*left, *right],
            _ => {
                // Standard 5.1/7.1 order: front L/R, center, LFE, rear/side pairs.
                let mut pair = [input[0], input[1]];
                for (i, &x) in input.iter().enumerate().skip(2) {
                    if i == 2 || (i == 3 && input.len() >= 6) {
                        for v in &mut pair {
                            *v += x * if i == 2 { 0.707 } else { 0.5 };
                        }
                    } else {
                        pair[i % 2] += x * 0.707;
                    }
                }
                pair.map(|x| x.clamp(-1., 1.))
            }
        };
        let prev = self.previous.replace(stereo).unwrap_or(stereo);
        while self.phase < 48000 {
            let t = self.phase as f32 / 48000.;
            for c in 0..2 {
                self.samples.push_back(prev[c] + (stereo[c] - prev[c]) * t);
            }
            self.phase += rate as u64;
        }
        self.phase -= 48000;
    }

    fn frame(&mut self) -> AudioFrame {
        let mut frame = [0.; 1920];
        let excess = self.samples.len().saturating_sub(frame.len() * 5);
        self.samples.drain(..excess);
        let count = frame.len().min(self.samples.len());
        for (out, x) in frame.iter_mut().zip(self.samples.drain(..count)) {
            *out = x;
        }
        frame
    }
}

struct Loopback {
    capture: IAudioCaptureClient,
    _client: IAudioClient,
    endpoint_id: Option<String>,
    format: WAVEFORMATEX,
    mixer: Mixer,
}
impl Loopback {
    fn open() -> Result<Self> {
        let (device, id) = endpoint()?;
        if let Ok(stream) = Self::process() {
            return Ok(stream);
        }
        // SAFETY: The endpoint supplies the complete mix format (possibly
        // extensible). Keep it alive through Initialize and free on either result.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let stream = Self::start(client, format, Some(id));
            CoTaskMemFree(Some(format.cast()));
            stream
        }
    }

    fn process() -> Result<Self> {
        // SAFETY: FLOAT_STEREO is a complete, non-extensible WAVEFORMATEX.
        unsafe {
            Self::start(
                process_client(PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)?,
                &FLOAT_STEREO,
                None,
            )
        }
    }

    /// # Safety
    /// `format` must point to a complete format including any declared extension.
    unsafe fn start(
        client: IAudioClient,
        format: *const WAVEFORMATEX,
        endpoint_id: Option<String>,
    ) -> Result<Self> {
        // WASAPI shared mix format is IEEE float, usually WAVEFORMATEXTENSIBLE.
        // SAFETY: The caller guarantees a readable format header.
        let mut fmt = unsafe { *format };
        ensure!(
            (1..=32).contains(&{ fmt.nChannels }) && fmt.nSamplesPerSec > 0,
            "invalid mix format"
        );
        // SAFETY: The only extended format passed here is GetMixFormat's
        // allocation. Check its extension length before reading the subtype.
        unsafe {
            if fmt.wFormatTag == 0xfffe {
                ensure!(fmt.cbSize >= 22, "invalid extension length");
                fmt.wFormatTag = (*format.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat.data1 as u16;
            }
            ensure!(
                matches!(
                    (fmt.wFormatTag, fmt.wBitsPerSample),
                    (3, 32) | (1, 16 | 24 | 32)
                ) && fmt.nBlockAlign == fmt.nChannels * (fmt.wBitsPerSample / 8),
                "unsupported mix format"
            );
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                1_000_000,
                0,
                format,
                None,
            )?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                capture,
                _client: client,
                endpoint_id,
                format: fmt,
                mixer: Mixer::default(),
            })
        }
    }

    fn poll(&mut self) -> Result<()> {
        let fmt = self.format;
        let channels = fmt.nChannels as usize;
        let bytes = fmt.wBitsPerSample as usize / 8;
        // SAFETY: Each successful nonempty GetBuffer grants exactly n frames
        // until ReleaseBuffer. Silent buffers need not have a valid pointer.
        unsafe {
            while self.capture.GetNextPacketSize()? != 0 {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                if n == 0 {
                    break;
                }
                let mut values = [0.; 32];
                for i in 0..n as usize {
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                        for (c, x) in values[..channels].iter_mut().enumerate() {
                            let p = data.add((i * channels + c) * bytes);
                            *x = match (fmt.wFormatTag, bytes) {
                                (3, _) => p.cast::<f32>().read_unaligned(),
                                (_, 2) => p.cast::<i16>().read_unaligned() as f32 / 32768.,
                                (_, 3) => {
                                    i32::from_le_bytes([0, *p, *p.add(1), *p.add(2)]) as f32
                                        / 2147483648.
                                }
                                _ => p.cast::<i32>().read_unaligned() as f32 / 2147483648.,
                            };
                        }
                    }
                    self.mixer.push(&values[..channels], fmt.nSamplesPerSec);
                }
                self.capture.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
}

/// Poll halfway through each 20 ms period, then take a padded frame at its end.
/// None denotes an unavailable device, distinct from an idle (silent) mixer.
pub struct AudioSource {
    stream: Option<Loopback>,
    check: Instant,
    _com: Apartment,
}
impl AudioSource {
    pub fn new() -> Result<Self> {
        let com = Apartment::enter()?;
        let mut source = Self {
            stream: None,
            check: Instant::now(),
            _com: com,
        };
        source.reopen();
        Ok(source)
    }

    fn reopen(&mut self) {
        self.stream = Loopback::open().ok();
        self.check =
            Instant::now() + Duration::from_secs(if self.stream.is_some() { 2 } else { 10 });
    }

    pub fn poll(&mut self, now: Instant) {
        if now >= self.check {
            self.check = now + Duration::from_secs(2);
            if self.stream.as_ref().is_none_or(|s| {
                endpoint().map_or(true, |(_, id)| {
                    s.endpoint_id.as_ref().is_some_and(|old| *old != id)
                })
            }) {
                self.reopen();
            }
        }
        if self.stream.as_mut().is_some_and(|s| s.poll().is_err()) {
            self.reopen();
        }
    }

    pub fn next_frame(&mut self, now: Instant) -> Option<AudioFrame> {
        self.poll(now);
        Some(self.stream.as_mut()?.mixer.frame())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{f32::consts::TAU, thread::sleep};

    #[test]
    fn audio_mix_and_resample() {
        let mut m = Mixer::default();
        for n in 0..882 {
            m.push(&[n as f32], 44100);
        }
        assert_eq!(m.samples.len(), 1920);
        let frame = m.frame();
        assert_eq!(frame[20], frame[21]);
        assert!((frame[20] - 8.1875).abs() < 0.001);
        let mut surround = Mixer::default();
        surround.push(&[0., 0., 0.5, 0., 0.5, 0.], 48000);
        let f = surround.frame();
        assert!((f[0] - 0.707).abs() < 0.001 && (f[1] - 0.3535).abs() < 0.001);
    }

    #[test]
    fn audio_pads_and_keeps_latest_100ms() {
        let mut mixer = Mixer::default();
        let start = Instant::now();
        let mut now = start;
        while now < start + PERIOD * 6 {
            mixer
                .samples
                .extend([now.duration_since(start).as_millis() as f32; 1920]);
            now += PERIOD;
        }
        assert_eq!(mixer.frame(), [20.; 1920]);
        for _ in 0..4 {
            mixer.frame();
        }
        mixer.samples.extend([1., -1.]);
        let padded = mixer.frame();
        assert_eq!(&padded[..2], &[1., -1.]);
        assert_eq!(padded[2..], [0.; 1918]);
    }

    #[test]
    fn audio_live_cadence() -> Result<()> {
        let mut source = AudioSource::new()?;
        if let Err(e) = endpoint() {
            eprintln!("skip audio_live_cadence: no playback device: {e}");
            return Ok(());
        }
        let start = Instant::now();
        let mut frames = 0;
        for i in 1..=30 {
            sleep((start + PERIOD * i / 2).saturating_duration_since(Instant::now()));
            let now = Instant::now();
            if i % 2 == 0 {
                if source.next_frame(now).is_some() && start.elapsed() <= PERIOD * 15 {
                    frames += 1;
                }
            } else {
                source.poll(now);
            }
        }
        assert!(frames >= 14, "only {frames} frames in 300 ms");
        Ok(())
    }

    #[test]
    fn audio_excludes_own_tone() -> Result<()> {
        let _com = Apartment::enter()?;
        let (device, _) = match endpoint() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("skip audio_excludes_own_tone: no playback device: {e}");
                return Ok(());
            }
        };
        let mut stream = Loopback::process()?;
        let control = process_client(PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)?;
        // SAFETY: FLOAT_STEREO is the complete non-extensible render format.
        let mut reference = unsafe { Loopback::start(control, &FLOAT_STEREO, None)? };
        // SAFETY: Fill the exact shared stereo float buffer acquired from the
        // render client, release it before Start and keep the client alive.
        let player: IAudioClient = unsafe {
            let player: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            player.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                3_000_000,
                0,
                &FLOAT_STEREO,
                None,
            )?;
            let render: IAudioRenderClient = player.GetService()?;
            let n = player.GetBufferSize()?.min(14400);
            let buffer = render.GetBuffer(n)?.cast::<f32>();
            for i in 0..n as usize * 2 {
                buffer
                    .add(i)
                    .write(0.08 * (TAU * (i / 2) as f32 / 48.).sin());
            }
            render.ReleaseBuffer(n, 0)?;
            player.Start()?;
            player
        };
        // Integrate the coherent 1 kHz tone over 240 ms. Squaring each 20 ms
        // projection separately also counts short transients from unrelated apps.
        let mut signals = [(0., 0.); 2];
        for _ in 0..12 {
            sleep(PERIOD);
            for (source, (sin, cos)) in [&mut stream, &mut reference].into_iter().zip(&mut signals)
            {
                source.poll()?;
                for (i, x) in source.mixer.frame().iter().step_by(2).enumerate() {
                    let (s, c) = (TAU * i as f32 / 48.).sin_cos();
                    *sin += x * s;
                    *cos += x * c;
                }
            }
        }
        drop(player);
        let [excluded, included] = signals.map(|(s, c)| (s * s + c * c) / (12. * 480_f32).powi(2));
        eprintln!("1 kHz energy: included {included}, excluded {excluded}");
        assert!(included > 0.0001, "positive control did not hear the tone");
        assert!(excluded < 0.0001, "unexpected 1 kHz energy {excluded}");
        Ok(())
    }
}
