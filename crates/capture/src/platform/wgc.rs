use super::Device;
use crate::{Frame, FrameSource, Pixels};
use anyhow::{Result, ensure};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::POINT,
        Graphics::{Dxgi::IDXGIDevice, Gdi::*},
        System::WinRT::{
            Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, RO_INIT_MULTITHREADED,
            RoInitialize, RoUninitialize,
        },
    },
    core::{Interface, factory},
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

struct Apartment(std::marker::PhantomData<*mut ()>);
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The non-Send guard balances a successful initialization on this thread.
        unsafe {
            RoUninitialize();
        }
    }
}

pub struct Wgc {
    gpu: Device,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: (u32, u32),
    ready: mpsc::Receiver<()>,
    token: i64,
    last: Option<Frame>,
    _apartment: Apartment,
}

impl Wgc {
    pub fn new(gpu: Device) -> Result<Self> {
        // SAFETY: Capture runs on a dedicated thread. The apartment guard outlives all WinRT objects.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        let apartment = Apartment(std::marker::PhantomData);
        ensure!(GraphicsCaptureSession::IsSupported()?, "WGC unsupported");
        let interop: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, _>()?;
        // SAFETY: MonitorFromPoint supplies the primary monitor and the device
        // was queried for IDXGIDevice. Both calls return owned COM references.
        let (item, device): (GraphicsCaptureItem, IDirect3DDevice) = unsafe {
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            (
                interop.CreateForMonitor(monitor)?,
                CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)?.cast()?,
            )
        };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, 2, size)?;
        let (tx, ready) = mpsc::sync_channel(2);
        let token = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            let _ = tx.try_send(());
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Older Windows versions and some privacy policies require the border.
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Self {
            gpu,
            device,
            pool,
            session,
            size: (size.Width as u32, size.Height as u32),
            ready,
            token,
            last: None,
            _apartment: apartment,
        })
    }
}

impl FrameSource for Wgc {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn next_frame(&mut self) -> Result<Frame> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(last) = &self.last {
                if self.ready.try_recv().is_err() {
                    return Ok(Frame {
                        timestamp: Instant::now(),
                        ..last.clone()
                    });
                }
            } else {
                self.ready
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
            }
            let Ok(frame) = self.pool.TryGetNextFrame() else {
                continue;
            };
            let size = frame.ContentSize()?;
            let dimensions = (size.Width as u32, size.Height as u32);
            if dimensions != self.size {
                frame.Close()?;
                self.pool.Recreate(&self.device, FORMAT, 2, size)?;
                self.size = dimensions;
                self.last = None;
                continue;
            }
            let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: WGC supplies a BGRA D3D11 surface. Copy it before returning the pool buffer.
            let texture = unsafe { surface.GetInterface()? };
            let pixels = Pixels::Bgra(self.gpu.copy(&texture)?);
            frame.Close()?;
            let frame = Frame {
                pixels,
                size: self.size,
                timestamp: Instant::now(),
            };
            self.last = Some(frame.clone());
            return Ok(frame);
        }
    }
}

impl Drop for Wgc {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.RemoveFrameArrived(self.token);
        let _ = self.pool.Close();
    }
}
