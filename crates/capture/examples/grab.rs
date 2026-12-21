use anyhow::{Result, bail, ensure};
use capture::{
    FrameSource, Pixels,
    platform::{Device, Duplication, Scaler, Wgc, primary},
};
use std::{
    env,
    fs::File,
    thread,
    time::{Duration, Instant},
};

mod platform {
    use windows::Win32::{
        Foundation::POINT,
        UI::{HiDpi::*, WindowsAndMessaging::GetCursorPos},
    };

    pub fn print_cursor() {
        let mut p = POINT::default();
        // SAFETY: Use physical coordinates on this thread only and restore the previous context.
        unsafe {
            let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            match GetCursorPos(&mut p) {
                Ok(()) => println!("GetCursorPos (unscaled): {}, {}", p.x, p.y),
                Err(err) => eprintln!("GetCursorPos unavailable: {err}"),
            }
            if !previous.0.is_null() {
                let _ = SetThreadDpiAwarenessContext(previous);
            }
        }
    }
}

fn arg(key: &str, default: &str) -> String {
    env::args()
        .skip_while(|a| a != key)
        .nth(1)
        .unwrap_or_else(|| default.into())
}
fn main() -> Result<()> {
    let gpu = Device::new()?;
    let mut source: Box<dyn FrameSource> = match arg("--source", "auto").as_str() {
        "wgc" => Box::new(Wgc::new(gpu.clone())?),
        "dxgi" => Box::new(Duplication::new(gpu.clone())?),
        "auto" => primary(gpu.clone())?,
        _ => bail!("unknown source"),
    };
    let count: u32 = arg("--frames", "60").parse()?;
    ensure!(count > 0);
    let start = Instant::now();
    let mut last = source.next_frame()?;
    for i in 1..count {
        thread::sleep(
            (start + Duration::from_secs_f64(i as f64 / 60.))
                .saturating_duration_since(Instant::now()),
        );
        last = source.next_frame()?;
    }
    platform::print_cursor();
    println!(
        "Average FPS: {:.1}",
        count as f64 / start.elapsed().as_secs_f64()
    );
    if env::args().any(|a| a == "--scale") {
        let scaled = Scaler::new(gpu.clone(), last.size)?.convert(&last)?;
        last.size = scaled.size;
        last.pixels = Pixels::Bgra(Scaler::preview(gpu.clone(), &scaled)?);
    }
    let Pixels::Bgra(texture) = last.pixels else {
        bail!("expected BGRA")
    };
    let mut rgba = gpu.readback(&texture)?;
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let mut png = png::Encoder::new(
        File::create(arg("--out", "target/grab.png"))?,
        last.size.0,
        last.size.1,
    );
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&rgba)?;
    Ok(())
}
