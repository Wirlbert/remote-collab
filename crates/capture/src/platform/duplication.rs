use super::{D3D11_BOX, DXGI_FORMAT_B8G8R8A8_UNORM, Device, ID3D11Texture2D};
use crate::{Frame, FrameSource, Pixels};
use anyhow::{Context, Result, bail};
use std::time::{Duration, Instant};
use windows::{Win32::Graphics::Dxgi::*, core::Interface};

#[derive(Default)]
struct Pointer {
    shape: Vec<u8>,
    info: DXGI_OUTDUPL_POINTER_SHAPE_INFO,
    position: DXGI_OUTDUPL_POINTER_POSITION,
}

impl Pointer {
    fn blend(&self, x: u32, y: u32, pixel: &mut [u8]) {
        let pitch = self.info.Pitch as usize;
        let row = y as usize * pitch;
        if self.info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32 {
            let offset = row + x as usize / 8;
            let mask = 128 >> (x % 8);
            let and = if self.shape[offset] & mask != 0 {
                255
            } else {
                0
            };
            let xor = if self.shape[offset + pitch * (self.info.Height as usize / 2)] & mask != 0 {
                255
            } else {
                0
            };
            for b in &mut pixel[..3] {
                *b = (*b & and) ^ xor;
            }
        } else {
            let i = row + x as usize * 4;
            let rgba = &self.shape[i..i + 4];
            for n in 0..3 {
                if self.info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 as u32 {
                    pixel[n] = if rgba[3] == 0 {
                        rgba[n]
                    } else {
                        pixel[n] ^ rgba[n]
                    };
                } else {
                    let alpha = rgba[3] as u32;
                    pixel[n] =
                        ((rgba[n] as u32 * alpha + pixel[n] as u32 * (255 - alpha)) / 255) as u8;
                }
            }
        }
        pixel[3] = 255;
    }

    fn overlay(
        &self,
        gpu: &Device,
        texture: &ID3D11Texture2D,
        (width, height): (u32, u32),
    ) -> Result<()> {
        if !self.position.Visible.as_bool() || self.shape.is_empty() {
            return Ok(());
        }
        let pos = self.position.Position;
        let rows = if self.info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32 {
            self.info.Height / 2
        } else {
            self.info.Height
        };
        let left = pos.x.max(0) as u32;
        let top = pos.y.max(0) as u32;
        let right = (pos.x + self.info.Width as i32).clamp(0, width as i32) as u32;
        let bottom = (pos.y + rows as i32).clamp(0, height as i32) as u32;
        if left >= right || top >= bottom {
            return Ok(());
        }
        let region = D3D11_BOX {
            left,
            top,
            right,
            bottom,
            front: 0,
            back: 1,
        };
        let size = (right - left, bottom - top);
        let cursor = gpu.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, false)?;
        // SAFETY: The clipped rectangle fits the desktop; the destination has exactly its dimensions.
        unsafe {
            gpu.context
                .CopySubresourceRegion(&cursor, 0, 0, 0, 0, texture, 0, Some(&region));
        }
        let mut data = gpu.readback(&cursor)?;
        for (i, pixel) in data.chunks_exact_mut(4).enumerate() {
            self.blend(
                (left as i32 - pos.x) as u32 + i as u32 % size.0,
                (top as i32 - pos.y) as u32 + i as u32 / size.0,
                pixel,
            );
        }
        // SAFETY: The packed BGRA buffer covers the clipped rectangle, with four bytes per pixel.
        unsafe {
            gpu.context.UpdateSubresource(
                texture,
                0,
                Some(&region),
                data.as_ptr().cast(),
                size.0 * 4,
                0,
            );
        }
        Ok(())
    }
}

pub struct Duplication {
    gpu: Device,
    output: Option<IDXGIOutputDuplication>,
    size: (u32, u32),
    pointer: Pointer,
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
                        pointer: Pointer::default(),
                        last: None,
                    });
                }
            }
        }
        bail!("no primary output")
    }

    fn snapshot(
        &mut self,
        dup: &IDXGIOutputDuplication,
        info: DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
    ) -> Result<Frame> {
        if info.LastMouseUpdateTime != 0 {
            self.pointer.position = info.PointerPosition;
        }
        if info.PointerShapeBufferSize > 0 {
            self.pointer
                .shape
                .resize(info.PointerShapeBufferSize as usize, 0);
            let mut used = 0;
            // SAFETY: The allocated buffer length matches the size returned for the acquired frame.
            unsafe {
                dup.GetFramePointerShape(
                    info.PointerShapeBufferSize,
                    self.pointer.shape.as_mut_ptr().cast(),
                    &mut used,
                    &mut self.pointer.info,
                )?;
            }
        }
        let source = resource.context("missing desktop surface")?.cast()?;
        let texture = self.gpu.copy(&source)?;
        self.pointer.overlay(&self.gpu, &texture, self.size)?;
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
                let frame = self.snapshot(&dup, info, resource);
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

#[test]
fn pointer_masks() {
    let mut pointer = Pointer {
        shape: vec![0x80, 0x80],
        info: DXGI_OUTDUPL_POINTER_SHAPE_INFO {
            Type: 1,
            Pitch: 1,
            Height: 2,
            Width: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixel = [0, 128, 255, 0];
    pointer.blend(0, 0, &mut pixel);
    assert_eq!(pixel, [255, 127, 0, 255]);
    pointer.info.Type = 4;
    pointer.shape = vec![255, 0, 1, 255];
    pointer.blend(0, 0, &mut pixel);
    assert_eq!(pixel, [0, 127, 1, 255]);
}
