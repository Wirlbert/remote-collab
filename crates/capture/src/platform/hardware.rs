use super::Device;
use crate::{EncoderKind, Frame, Pixels, SoftwareEncoder, VideoEncoder};
use anyhow::{Context, Result, bail, ensure};
use std::{
    mem::ManuallyDrop,
    time::{Duration, Instant},
};
use windows::{
    Win32::{Graphics::Direct3D11::ID3D11Texture2D, Media::MediaFoundation::*, System::Com::*},
    core::{GUID, Interface},
};

struct Runtime(std::marker::PhantomData<*mut ()>);
impl Runtime {
    fn start() -> Result<Self> {
        // SAFETY: This dedicated capture thread uses the MTA. Balance every successful initialization.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: Runtime is non-Send, and is dropped after releasing all MF references.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn activate() -> Result<IMFActivate> {
    let mut ptr = std::ptr::null_mut();
    let mut count = 0;
    let kind = |subtype| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    // SAFETY: MFTEnumEx returns count owned COM slots in one COM allocation.
    // Move the selected reference out, release the others, then free the array.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&kind(MFVideoFormat_NV12)),
            Some(&kind(MFVideoFormat_H264)),
            &mut ptr,
            &mut count,
        )?;
        if ptr.is_null() {
            bail!("no hardware AVC encoder");
        }
        let slots = std::slice::from_raw_parts_mut(ptr, count as usize);
        let selected = slots.iter_mut().find_map(Option::take);
        std::ptr::drop_in_place(slots);
        CoTaskMemFree(Some(ptr.cast()));
        selected.context("empty hardware encoder list")
    }
}

fn media_type(size: (u32, u32), subtype: GUID) -> Result<IMFMediaType> {
    let pair = |x: u32, y: u32| (u64::from(x) << 32) | u64::from(y);
    // SAFETY: The attribute values use the types and packed ratios required by MF.
    unsafe {
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        ty.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.0, size.1))?;
        ty.SetUINT64(&MF_MT_FRAME_RATE, pair(30, 1))?;
        ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        if subtype == MFVideoFormat_H264 {
            ty.SetUINT32(&MF_MT_AVG_BITRATE, 8_000_000)?;
            ty.SetUINT32(
                &MF_MT_MPEG2_PROFILE,
                eAVEncH264VProfile_ConstrainedBase.0 as u32,
            )?;
        }
        Ok(ty)
    }
}

struct Hardware {
    activation: IMFActivate,
    transform: IMFTransform,
    events: IMFMediaEventGenerator,
    codec: ICodecAPI,
    _manager: IMFDXGIDeviceManager,
    size: (u32, u32),
    frame: i64,
    credits: usize,
    buffered: usize,
    _runtime: Runtime,
}

impl Drop for Hardware {
    fn drop(&mut self) {
        // SAFETY: No other thread calls the transform. Flush before shutting down the activation.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.activation.ShutdownObject();
        }
    }
}

impl Hardware {
    fn new(gpu: &Device, size: (u32, u32)) -> Result<Self> {
        let runtime = Runtime::start()?;
        let activation = activate()?;
        // SAFETY: Unlock this asynchronous transform before negotiation. The manager
        // and the MTA runtime are retained for the full transform lifetime.
        unsafe {
            let transform: IMFTransform = activation.ActivateObject()?;
            let attributes = transform.GetAttributes()?;
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let mut token = 0;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.context("no DXGI manager")?;
            manager.ResetDevice(&gpu.device, token)?;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            let codec: ICodecAPI = transform.cast()?;
            codec.SetValue(&CODECAPI_AVLowLatencyMode, &true.into())?;
            codec.SetValue(
                &CODECAPI_AVEncCommonRateControlMode,
                &(eAVEncCommonRateControlMode_CBR.0 as u32).into(),
            )?;
            codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &0u32.into())?;
            transform.SetOutputType(0, &media_type(size, MFVideoFormat_H264)?, 0)?;
            transform.SetInputType(0, &media_type(size, MFVideoFormat_NV12)?, 0)?;
            let events = transform.cast()?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self {
                activation,
                transform,
                events,
                codec,
                _manager: manager,
                size,
                frame: 0,
                credits: 0,
                buffered: 0,
                _runtime: runtime,
            })
        }
    }

    fn output(&self) -> Result<Vec<u8>> {
        // SAFETY: The output slot follows the MFT allocation flags. Both returned
        // COM fields are taken once, even on failure. Copy bytes only while locked.
        unsafe {
            let info = self.transform.GetOutputStreamInfo(0)?;
            let mut slot = MFT_OUTPUT_DATA_BUFFER::default();
            if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 == 0 {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize.max(1_048_576))?)?;
                slot.pSample = ManuallyDrop::new(Some(sample));
            }
            let result = self
                .transform
                .ProcessOutput(0, std::slice::from_mut(&mut slot), &mut 0);
            let sample = ManuallyDrop::take(&mut slot.pSample);
            ManuallyDrop::drop(&mut slot.pEvents);
            result?;
            let buffer = sample
                .context("missing H264 output")?
                .ConvertToContiguousBuffer()?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0;
            buffer.Lock(&mut ptr, None, Some(&mut len))?;
            let data = if len == 0 || ptr.is_null() {
                vec![]
            } else {
                std::slice::from_raw_parts(ptr, len as usize).to_vec()
            };
            buffer.Unlock()?;
            ensure!(
                data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1]),
                "expected Annex-B"
            );
            Ok(data)
        }
    }
}

type Size = (u32, u32);

trait HardwareSession {
    fn encode(&mut self, frame: &Frame, key: bool) -> Result<Vec<u8>>;
}

impl HardwareSession for Hardware {
    fn encode(&mut self, frame: &Frame, key: bool) -> Result<Vec<u8>> {
        let Pixels::Nv12 { texture, .. } = &frame.pixels else {
            bail!("expected NV12")
        };
        ensure!(frame.size == self.size, "resolution changed");
        let deadline = Instant::now() + Duration::from_millis(400);
        let mut sent = false;
        let mut output = Vec::new();
        // SAFETY: Only feed samples against NeedInput credits. MF retains the
        // owned DXGI surface after ProcessInput. Read only on HaveOutput.
        unsafe {
            loop {
                ensure!(
                    Instant::now() < deadline && self.buffered < 12,
                    "MFT stalled"
                );
                if !sent && self.credits > 0 {
                    if key {
                        self.codec
                            .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &1u32.into())?;
                    }
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&MFCreateDXGISurfaceBuffer(
                        &ID3D11Texture2D::IID,
                        texture,
                        0,
                        false,
                    )?)?;
                    sample.SetSampleTime(self.frame * 10_000_000 / 30)?;
                    sample.SetSampleDuration(10_000_000 / 30)?;
                    self.transform.ProcessInput(0, &sample, 0)?;
                    self.frame += 1;
                    self.credits -= 1;
                    self.buffered += 1;
                    sent = true;
                }
                if sent && !output.is_empty() {
                    return Ok(output);
                }
                match self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Ok(event) => {
                        event.GetStatus()?.ok()?;
                        let kind = event.GetType()?;
                        if kind == METransformNeedInput.0 as u32 {
                            self.credits += 1;
                        }
                        if kind == METransformHaveOutput.0 as u32 {
                            output.extend(self.output()?);
                            self.buffered = self.buffered.saturating_sub(1);
                        }
                    }
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                        if sent && self.credits > 0 {
                            return Ok(output);
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
}

type OpenHardware = Box<dyn FnMut(Size) -> Result<Box<dyn HardwareSession>>>;

pub struct AdaptiveEncoder {
    gpu: Option<Device>,
    open: OpenHardware,
    hardware: Option<Box<dyn HardwareSession>>,
    source_size: Option<Size>,
    output_size: Size,
    software: Option<SoftwareEncoder>,
    key: bool,
}
impl AdaptiveEncoder {
    pub fn new(gpu: Device, size: (u32, u32), force_software: bool) -> Self {
        Self::with_factory(
            Some(gpu.clone()),
            size,
            force_software,
            Box::new(move |size| Ok(Box::new(Hardware::new(&gpu, size)?))),
        )
    }

    fn with_factory(
        gpu: Option<Device>,
        size: Size,
        force_software: bool,
        open: OpenHardware,
    ) -> Self {
        let mut encoder = Self {
            gpu,
            open,
            hardware: None,
            source_size: None,
            output_size: size,
            software: None,
            key: false,
        };
        if !force_software {
            encoder.open_hardware(size);
        }
        encoder
    }

    fn open_hardware(&mut self, size: Size) {
        // Release the previous MFT first. Some drivers allow only one active session.
        drop(self.hardware.take());
        self.output_size = size;
        self.hardware = (self.open)(size)
            .map_err(|e| eprintln!("Using OpenH264: {e:#}"))
            .ok();
    }

    fn encode_scaled(&mut self, frame: &Frame, source_size: Size) -> Result<Vec<u8>> {
        let resized = self
            .source_size
            .replace(source_size)
            .is_some_and(|prev| prev != source_size)
            || self.output_size != frame.size;
        if self.hardware.is_some() && resized {
            self.open_hardware(frame.size);
            self.key = true;
        }
        let key = std::mem::take(&mut self.key);
        if let Some(hw) = &mut self.hardware {
            match hw.encode(frame, key) {
                Ok(data) => return Ok(data),
                Err(e) => {
                    eprintln!("Hardware encoder failed, switching to OpenH264: {e:#}");
                    self.hardware = None;
                }
            }
        }
        if self.software.is_none() {
            self.software = Some(SoftwareEncoder::new(self.gpu.clone())?);
        }
        let sw = self.software.as_mut().unwrap();
        if key {
            sw.request_keyframe();
        }
        sw.encode(frame)
    }
}

impl VideoEncoder for AdaptiveEncoder {
    fn kind(&self) -> EncoderKind {
        if self.hardware.is_some() {
            EncoderKind::Hardware
        } else {
            EncoderKind::Software
        }
    }

    fn request_keyframe(&mut self) {
        self.key = true;
    }

    fn encode(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        let source_size = match &frame.pixels {
            Pixels::Nv12 { source_size, .. } => *source_size,
            _ => frame.size,
        };
        self.encode_scaled(frame, source_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHardware {
        size: Size,
        generation: u8,
    }

    impl HardwareSession for MockHardware {
        fn encode(&mut self, frame: &Frame, key: bool) -> Result<Vec<u8>> {
            assert_eq!(frame.size, self.size);
            Ok(vec![self.generation, u8::from(key)])
        }
    }

    fn mock_encoder(fail_reopen: bool) -> AdaptiveEncoder {
        let mut generation = 0;
        AdaptiveEncoder::with_factory(
            None,
            (320, 180),
            false,
            Box::new(move |size| {
                generation += 1;
                if fail_reopen && generation == 2 {
                    bail!("mock MFT failed to reopen")
                }
                Ok(Box::new(MockHardware { size, generation }))
            }),
        )
    }

    fn frame(size: Size) -> Frame {
        Frame {
            size,
            pixels: Pixels::I420(vec![128; (size.0 * size.1 * 3 / 2) as usize]),
            timestamp: Instant::now(),
        }
    }

    #[test]
    fn adaptive_encoder_rebuilds_once_per_resolution_change() -> Result<()> {
        let mut encoder = mock_encoder(false);
        let first = frame((320, 180));
        assert_eq!(encoder.encode(&first)?, [1, 0]);
        assert_eq!(encoder.encode(&first)?, [1, 0]);
        let second = frame((640, 360));
        assert_eq!(encoder.encode(&second)?, [2, 1]);
        assert_eq!(encoder.encode(&second)?, [2, 0]);
        let full_hd = frame((1920, 1080));
        assert_eq!(encoder.encode_scaled(&full_hd, (3840, 2160))?, [3, 1]);
        assert_eq!(encoder.encode_scaled(&full_hd, (2560, 1440))?, [4, 1]);
        assert_eq!(encoder.encode_scaled(&full_hd, (2560, 1440))?, [4, 0]);
        // A different output size alone also requires a new MFT.
        assert_eq!(encoder.encode_scaled(&second, (2560, 1440))?, [5, 1]);
        assert_eq!(encoder.kind(), EncoderKind::Hardware);
        Ok(())
    }

    #[test]
    fn adaptive_encoder_uses_software_for_the_same_frame_if_rebuild_fails() -> Result<()> {
        let mut encoder = mock_encoder(true);
        assert_eq!(encoder.encode(&frame((320, 180)))?, [1, 0]);
        assert_eq!(encoder.kind(), EncoderKind::Hardware);
        let bytes = encoder.encode(&frame((640, 360)))?;
        assert_eq!(encoder.kind(), EncoderKind::Software);
        assert!(
            bytes
                .windows(4)
                .any(|n| n[..3] == [0, 0, 1] && n[3] & 31 == 5)
        );
        assert!(!encoder.encode(&frame((320, 180)))?.is_empty());
        assert_eq!(encoder.kind(), EncoderKind::Software);
        Ok(())
    }

    #[test]
    fn forced_software_never_opens_hardware_on_resize() -> Result<()> {
        let mut encoder = AdaptiveEncoder::with_factory(
            None,
            (320, 180),
            true,
            Box::new(|_| panic!("forced software opened hardware")),
        );
        for size in [(320, 180), (640, 360)] {
            assert!(!encoder.encode(&frame(size))?.is_empty());
            assert_eq!(encoder.kind(), EncoderKind::Software);
        }
        Ok(())
    }
}
