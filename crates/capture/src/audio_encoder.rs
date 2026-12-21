use crate::platform::audio::AudioFrame;
use opus::{Application, Bitrate, Channels, Encoder};

pub struct AudioEncoder(Encoder);

impl AudioEncoder {
    pub fn new() -> opus::Result<Self> {
        let mut encoder = Encoder::new(48_000, Channels::Stereo, Application::Audio)?;
        encoder.set_bitrate(Bitrate::Bits(96_000))?;
        encoder.set_inband_fec(true)?;
        encoder.set_packet_loss_perc(5)?;
        Ok(Self(encoder))
    }

    pub fn encode(&mut self, frame: &AudioFrame) -> opus::Result<Vec<u8>> {
        self.0.encode_vec_float(frame, 400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn peak_hz(frame: &AudioFrame) -> usize {
        let power = |bin: usize| {
            let mut sum = (0., 0.);
            for (i, sample) in frame.iter().step_by(2).enumerate() {
                let (sin, cos) = (TAU * (bin * i) as f32 / 960.).sin_cos();
                sum.0 += sample * sin;
                sum.1 += sample * cos;
            }
            sum.0 * sum.0 + sum.1 * sum.1
        };
        (0..=480).max_by_key(|&bin| power(bin).to_bits()).unwrap() * 50
    }

    #[test]
    fn audio_encoder_roundtrip() -> opus::Result<()> {
        let mut encoder = AudioEncoder::new()?;
        let mut decoder = opus::Decoder::new(48_000, Channels::Stereo)?;
        let tone = std::array::from_fn(|i| 0.5 * (TAU * (i / 2) as f32 / 48.).sin());
        let mut pcm = [0.; 1920];
        for _ in 0..50 {
            let packet = encoder.encode(&tone)?;
            assert!((1..=400).contains(&packet.len()));
            assert_eq!(decoder.decode_float(&packet, &mut pcm, false)?, 960);
        }
        assert_eq!(peak_hz(&tone), 1000);
        assert_eq!(peak_hz(&pcm), peak_hz(&tone));
        Ok(())
    }

    #[test]
    fn audio_encoder_silence() -> opus::Result<()> {
        let packet = AudioEncoder::new()?.encode(&[0.; 1920])?;
        assert!((1..=10).contains(&packet.len()), "{} bytes", packet.len());
        Ok(())
    }
}
