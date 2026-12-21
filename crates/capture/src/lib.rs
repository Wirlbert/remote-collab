mod audio_encoder;
pub use audio_encoder::AudioEncoder;
pub mod platform;

use anyhow::Result;
use std::time::Instant;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

#[derive(Clone)]
pub enum Pixels {
    Bgra(ID3D11Texture2D),
    Nv12 {
        texture: ID3D11Texture2D,
        // Different desktop resolutions can scale to the same NV12 dimensions.
        source_size: (u32, u32),
    },
    I420(Vec<u8>),
}

#[derive(Clone)]
pub struct Frame {
    pub pixels: Pixels,
    pub size: (u32, u32),
    pub timestamp: Instant,
}

pub trait FrameSource {
    fn next_frame(&mut self) -> Result<Frame>;
    fn size(&self) -> (u32, u32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncoderKind {
    Hardware,
    Software,
}

pub trait VideoEncoder {
    /// One Annex-B access unit, or empty while the encoder buffers input.
    fn encode(&mut self, frame: &Frame) -> Result<Vec<u8>>;
    fn request_keyframe(&mut self);
    fn kind(&self) -> EncoderKind;
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Synthetic;
    impl FrameSource for Synthetic {
        fn size(&self) -> (u32, u32) {
            (2, 2)
        }
        fn next_frame(&mut self) -> Result<Frame> {
            Ok(Frame {
                pixels: Pixels::I420(vec![128; 6]),
                size: self.size(),
                timestamp: Instant::now(),
            })
        }
    }
    #[test]
    fn source_is_replaceable() {
        let source: &mut dyn FrameSource = &mut Synthetic;
        assert_eq!(source.next_frame().unwrap().size, source.size());
    }
}
mod software;
pub use software::SoftwareEncoder;
