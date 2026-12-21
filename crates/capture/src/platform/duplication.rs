use super::Device;
use crate::{Frame, FrameSource, Pixels};
use anyhow::{Context, Result, bail};
use std::time::{Duration, Instant};
use windows::{Win32::Graphics::Dxgi::*, core::Interface};

pub struct Duplication {
    gpu: Device,
    output: Option<IDXGIOutputDuplication>,
    size: (u32, u32),
    last: Option<Frame>,
}

impl Duplication {
    pub fn new(gpu: Device) -> Result<Self> {
        // SAFETY: Query outputs on the actual device adapter. The primary
        // desktop rectangle has its upper left corner at the Windows origin.
        unsafe {
            let adapter = gpu.device.cast::<IDXGIDevice>()?.GetAdapter()?;
            for i in 0.. {
                let output = adapter.EnumOutputs(i)?;
                let desc = output.GetDesc()?;
                let r = desc.DesktopCoordinates;
                if desc.AttachedToDesktop.as_bool() && r.left == 0 && r.top == 0 {
                    let dup = output
                        .cast::<IDXGIOutput1>()?
                        .DuplicateOutput(&gpu.device)?;
                    return Ok(Self {
                        gpu,
                        output: Some(dup),
                        size: (r.right as u32, r.bottom as u32),
                        last: None,
                    });
                }
            }
        }
        bail!("no primary output")
    }

    fn snapshot(&self, resource: Option<IDXGIResource>) -> Result<Frame> {
        let source = resource.context("missing desktop surface")?.cast()?;
        let texture = self.gpu.copy(&source)?;
        Ok(Frame {
            pixels: Pixels::Bgra(texture),
            size: self.size,
            timestamp: Instant::now(),
        })
    }
}

impl FrameSource for Duplication {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn next_frame(&mut self) -> Result<Frame> {
        if self.output.is_none() {
            *self = Self::new(self.gpu.clone())?;
        }
        let dup = self.output.as_ref().unwrap().clone();
        let mut resource = None;
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        // SAFETY: Output slots are valid. Each successful acquisition is released even on copy failure.
        let acquired = unsafe {
            dup.AcquireNextFrame(
                if self.last.is_some() { 0 } else { 1000 },
                &mut info,
                &mut resource,
            )
        };
        let status = match acquired {
            Ok(()) => {
                let frame = self.snapshot(resource);
                // SAFETY: This branch exclusively owns one acquired frame.
                let released = unsafe { dup.ReleaseFrame() };
                if released.is_ok() {
                    self.last = Some(frame?);
                }
                released
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT && self.last.is_some() => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = status {
            if e.code() != DXGI_ERROR_ACCESS_LOST {
                return Err(e.into());
            }
            drop(dup);
            self.output = None;
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(50));
                if let Ok(rebuilt) = Self::new(self.gpu.clone()) {
                    *self = rebuilt;
                    return self.next_frame();
                }
            }
            return Err(e.into());
        }
        Ok(Frame {
            timestamp: Instant::now(),
            ..self.last.clone().context("no desktop frame")?
        })
    }
}
