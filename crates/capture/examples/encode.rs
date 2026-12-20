use anyhow::Result;
use capture::{
    VideoEncoder,
    platform::{AdaptiveEncoder, Device, Scaler, output_size, primary},
};
use std::{
    env,
    fs::File,
    io::Write,
    time::{Duration, Instant},
};

fn main() -> Result<()> {
    let arg = |key: &str, default: &str| {
        env::args()
            .skip_while(|a| a != key)
            .nth(1)
            .unwrap_or_else(|| default.into())
    };
    let count = arg("--seconds", "5").parse::<u32>()? * 30;
    let mut output = File::create(arg("--out", "target/out.h264"))?;
    let gpu = Device::new()?;
    let mut source = primary(gpu.clone())?;
    let mut scaler = Scaler::new(gpu.clone(), source.size())?;
    let mut encoder = AdaptiveEncoder::new(
        gpu,
        output_size(source.size()),
        env::args().any(|a| a == "--force-software-encoder"),
    );
    let start = Instant::now();
    for i in 0..count {
        let frame = scaler.convert(&source.next_frame()?)?;
        output.write_all(&encoder.encode(&frame)?)?;
        std::thread::sleep(
            (start + Duration::from_secs_f64((i + 1) as f64 / 30.))
                .saturating_duration_since(Instant::now()),
        );
    }
    println!("EncoderKind: {:?}", encoder.kind());
    Ok(())
}
