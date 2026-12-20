use crate::{EncoderKind, Frame, Pixels, VideoEncoder, platform::Device};
use anyhow::{Context, Result, bail, ensure};
use openh264::{
    OpenH264API,
    encoder::{BitRate, Encoder, EncoderConfig, FrameRate, Profile},
    formats::YUVBuffer,
};

pub struct SoftwareEncoder {
    gpu: Option<Device>,
    encoder: Encoder,
    keyframe: bool,
}

fn planar(mut data: Vec<u8>, area: usize) -> Vec<u8> {
    let uv = data[area..].to_vec();
    for (i, pair) in uv.chunks_exact(2).enumerate() {
        data[area + i] = pair[0];
        data[area + area / 4 + i] = pair[1];
    }
    data
}

impl SoftwareEncoder {
    pub fn new(gpu: Option<Device>) -> Result<Self> {
        let config = EncoderConfig::new()
            .profile(Profile::Baseline)
            .bitrate(BitRate::from_bps(8_000_000))
            .max_frame_rate(FrameRate::from_hz(30.))
            .skip_frames(false);
        Ok(Self {
            gpu,
            encoder: Encoder::with_api_config(OpenH264API::from_source(), config)?,
            keyframe: false,
        })
    }
}

impl VideoEncoder for SoftwareEncoder {
    fn kind(&self) -> EncoderKind {
        EncoderKind::Software
    }
    fn request_keyframe(&mut self) {
        self.keyframe = true;
    }
    fn encode(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        let (w, h) = (frame.size.0 as usize, frame.size.1 as usize);
        ensure!(
            w > 0 && h > 0 && w.is_multiple_of(2) && h.is_multiple_of(2) && w <= 1920 && h <= 1080,
            "invalid frame dimensions"
        );
        let area = w * h;
        let data = match &frame.pixels {
            Pixels::I420(data) => data.clone(),
            Pixels::Nv12 { texture, .. } => {
                let bytes = self
                    .gpu
                    .as_ref()
                    .context("GPU required for NV12")?
                    .readback(texture)?;
                ensure!(bytes.len() == area * 3 / 2, "unexpected NV12 size");
                planar(bytes, area)
            }
            _ => bail!("convert BGRA to NV12 first"),
        };
        ensure!(data.len() == area * 3 / 2, "invalid I420 length");
        if std::mem::take(&mut self.keyframe) {
            self.encoder.force_intra_frame();
        }
        Ok(self
            .encoder
            .encode(&YUVBuffer::from_vec(data, w, h))?
            .to_vec())
    }
}

#[test]
fn openh264_annex_b_and_forced_idr() -> Result<()> {
    assert_eq!(
        planar(vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4], 8),
        vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 3, 2, 4]
    );
    let mut encoder = SoftwareEncoder::new(None)?;
    let frame = Frame {
        size: (320, 180),
        pixels: Pixels::I420(vec![128; 320 * 180 * 3 / 2]),
        timestamp: std::time::Instant::now(),
    };
    for i in 0..3 {
        if i == 2 {
            encoder.request_keyframe();
        }
        let bytes = encoder.encode(&frame)?;
        assert!(bytes.starts_with(&[0, 0, 0, 1]) || bytes.starts_with(&[0, 0, 1]));
        assert_eq!(
            bytes
                .windows(4)
                .any(|n| n[..3] == [0, 0, 1] && n[3] & 31 == 5),
            i != 1
        );
    }
    Ok(())
}
