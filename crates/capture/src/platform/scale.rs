use super::*;
use crate::{Frame, Pixels};
use anyhow::{bail, ensure};
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::RECT;

pub fn output_size((w, h): (u32, u32)) -> (u32, u32) {
    let (num, den) = if w <= 1920 && h <= 1080 {
        (1, 1)
    } else if w as u64 * 1080 >= h as u64 * 1920 {
        (1920, w)
    } else {
        (1080, h)
    };
    let even = |n: u32| ((n as u64 * num / den as u64) as u32 & !1).max(2);
    (even(w), even(h))
}

pub struct Scaler {
    gpu: Device,
    input: (u32, u32),
    output: (u32, u32),
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl Scaler {
    pub fn new(gpu: Device, input: (u32, u32)) -> Result<Self> {
        let output = output_size(input);
        let rate = DXGI_RATIONAL {
            Numerator: 30,
            Denominator: 1,
        };
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: input.0,
            InputHeight: input.1,
            OutputFrameRate: rate,
            OutputWidth: output.0,
            OutputHeight: output.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let video: ID3D11VideoDevice = gpu.device.cast()?;
        let context: ID3D11VideoContext = gpu.context.cast()?;
        let rect = |(w, h): (u32, u32)| RECT {
            right: w as i32,
            bottom: h as i32,
            ..Default::default()
        };
        // SAFETY: The enumerator and context are from the same device. Stream 0
        // uses progressive frames and the entire input and output rectangles.
        unsafe {
            let enumerator = video.CreateVideoProcessorEnumerator(&desc)?;
            let processor = video.CreateVideoProcessor(&enumerator, 0)?;
            context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&rect(input)));
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&rect(output)));
            context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&rect(output)));
            Ok(Self {
                gpu,
                input,
                output,
                video,
                context,
                enumerator,
                processor,
            })
        }
    }

    pub fn convert(&mut self, frame: &Frame) -> Result<Frame> {
        if self.input != frame.size {
            *self = Self::new(self.gpu.clone(), frame.size)?;
        }
        let Pixels::Bgra(texture) = &frame.pixels else {
            bail!("expected BGRA")
        };
        Ok(Frame {
            size: self.output,
            pixels: Pixels::Nv12 {
                texture: self.blit(texture, DXGI_FORMAT_NV12)?,
                source_size: frame.size,
            },
            timestamp: frame.timestamp,
        })
    }

    pub fn preview(gpu: Device, frame: &Frame) -> Result<ID3D11Texture2D> {
        let Pixels::Nv12 { texture: input, .. } = &frame.pixels else {
            bail!("expected NV12")
        };
        let scaler = Self::new(gpu, frame.size)?;
        ensure!(scaler.input == scaler.output);
        scaler.blit(input, DXGI_FORMAT_B8G8R8A8_UNORM)
    }

    fn blit(&self, input: &ID3D11Texture2D, format: DXGI_FORMAT) -> Result<ID3D11Texture2D> {
        let output = self.gpu.texture(self.output, format, false)?;
        let mut src = None;
        let mut dst = None;
        // SAFETY: Views select mip and array slice zero on single-surface textures.
        // The input reference is released exactly once after the synchronous API call.
        unsafe {
            self.video.CreateVideoProcessorInputView(
                input,
                &self.enumerator,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut src),
            )?;
            self.video.CreateVideoProcessorOutputView(
                &output,
                &self.enumerator,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut dst),
            )?;
            let dst = dst.context("missing output view")?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(src),
                ..Default::default()
            };
            let result = self.context.VideoProcessorBlt(
                &self.processor,
                &dst,
                0,
                std::slice::from_ref(&stream),
            );
            ManuallyDrop::drop(&mut stream.pInputSurface);
            result?;
        }
        Ok(output)
    }
}

#[test]
fn even_dimensions() {
    assert_eq!(output_size((2560, 1440)), (1920, 1080));
    assert_eq!(output_size((3440, 1440)), (1920, 802));
    assert_eq!(output_size((1281, 721)), (1280, 720));
    assert_eq!(output_size((1080, 1920)), (606, 1080));
}
