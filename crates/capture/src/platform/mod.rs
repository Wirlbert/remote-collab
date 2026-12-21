pub mod audio;

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*},
    },
    core::Interface,
};

#[derive(Clone)]
pub struct Device {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl Device {
    pub fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: Both output slots live through creation. The default hardware
        // adapter owns the immediate context shared with the media pipeline.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let context = context.context("missing D3D11 context")?;
            let _ = context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            Ok(Self {
                device: device.context("missing D3D11 device")?,
                context,
            })
        }
    }
}

mod wgc;
pub use wgc::Wgc;
use windows::Win32::Graphics::Dxgi::Common::*;

impl Device {
    fn texture(
        &self,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        staging: bool,
    ) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            Format: format,
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: if staging {
                D3D11_USAGE_STAGING
            } else {
                D3D11_USAGE_DEFAULT
            },
            CPUAccessFlags: if staging {
                D3D11_CPU_ACCESS_READ.0 as u32
            } else {
                0
            },
            BindFlags: if staging {
                0
            } else {
                D3D11_BIND_RENDER_TARGET.0 as u32
            },
            ..Default::default()
        };
        let mut output = None;
        // SAFETY: The descriptor describes one non-multisampled texture with no initial data.
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut output))?;
        }
        output.context("texture creation returned null")
    }

    fn copy(&self, source: &ID3D11Texture2D) -> Result<ID3D11Texture2D> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: The copy has the source format, extent and sample count.
        unsafe {
            source.GetDesc(&mut desc);
            let dst = self.texture((desc.Width, desc.Height), desc.Format, false)?;
            self.context.CopyResource(&dst, source);
            Ok(dst)
        }
    }

    pub fn readback(&self, texture: &ID3D11Texture2D) -> Result<Vec<u8>> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: Map only the CPU-readable copy. Each row is copied within
        // RowPitch before unmapping. No borrowed memory escapes this function.
        unsafe {
            texture.GetDesc(&mut desc);
            anyhow::ensure!(
                matches!(desc.Format, DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_NV12)
                    && desc.MipLevels == 1
                    && desc.ArraySize == 1
                    && desc.SampleDesc.Count == 1,
                "expected BGRA8 or NV12"
            );
            let staging = self.texture((desc.Width, desc.Height), desc.Format, true)?;
            self.context.CopyResource(&staging, texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (stride, rows) = if desc.Format == DXGI_FORMAT_NV12 {
                (desc.Width as usize, desc.Height as usize * 3 / 2)
            } else {
                (desc.Width as usize * 4, desc.Height as usize)
            };
            let mut result = Vec::with_capacity(stride * rows);
            for row in 0..rows {
                let p = map.pData.cast::<u8>().add(row * map.RowPitch as usize);
                result.extend_from_slice(std::slice::from_raw_parts(p, stride));
            }
            self.context.Unmap(&staging, 0);
            Ok(result)
        }
    }
}

mod duplication;
pub use duplication::Duplication;

pub fn primary(gpu: Device) -> Result<Box<dyn crate::FrameSource>> {
    match Wgc::new(gpu.clone()) {
        Ok(source) => Ok(Box::new(source)),
        Err(e) => {
            eprintln!("WGC unavailable ({e}), trying Desktop Duplication");
            Ok(Box::new(Duplication::new(gpu)?))
        }
    }
}
mod scale;
pub use scale::{Scaler, output_size};
mod hardware;
pub use hardware::AdaptiveEncoder;
