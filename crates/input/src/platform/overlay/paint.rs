use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::{Error, Result, w},
};

const ORANGE: u32 = 0xfff97316;
const WHITE: u32 = 0xffffffff;

pub(super) fn label(name: &str) -> String {
    let mut chars = name.chars();
    let mut text: String = chars.by_ref().take(24).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn px(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

// In 96-DPI coordinates. Stroke the inside of the polygon, including its tip.
fn arrow(x: f64, y: f64) -> u32 {
    let mut a = (0., 0.);
    let mut inside = false;
    let mut distance = f64::MAX;
    for b in [
        (20., 17.),
        (12., 17.),
        (17., 25.),
        (11., 28.),
        (6., 19.),
        (0., 25.),
        (0., 0.),
    ] {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * dx / dy {
            inside = !inside;
        }
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        distance = distance.min((x - a.0 - t * dx).hypot(y - a.1 - t * dy));
        a = b;
    }
    if !inside {
        0
    } else if distance < 1.4 {
        WHITE
    } else {
        ORANGE
    }
}

// GDI's white-on-black glyph mask supplies coverage. All pixels outside
// the rounded label and the arrow are transparent premultiplied BGRA.
fn pixel(x: i32, y: i32, size: SIZE, dpi: u32, coverage: u8) -> u32 {
    let scale = 96. / f64::from(dpi);
    if x < px(20, dpi) {
        return arrow((f64::from(x) + 0.5) * scale, (f64::from(y) + 0.5) * scale);
    }
    let radius = px(6, dpi);
    let dx = (px(21, dpi) + radius - x)
        .max(x - (size.cx - 1 - radius))
        .max(0);
    let dy = (px(19, dpi) + radius - y)
        .max(y - (size.cy - 1 - radius))
        .max(0);
    if dx * dx + dy * dy > radius * radius {
        return 0;
    }
    let alpha = u32::from(coverage);
    let tint = |channel: u32| channel + (255 - channel) * alpha / 255;
    0xff000000 | (tint(249) << 16) | (tint(115) << 8) | tint(22)
}

struct Surface {
    dc: HDC,
    font: HFONT,
    bitmap: HBITMAP,
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: Deleting the private DC first deselects its font and bitmap.
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.font.into());
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }
}

pub(super) fn draw(hwnd: HWND, name: &str, dpi: u32) -> Result<()> {
    let text: Vec<_> = name.encode_utf16().collect();
    // SAFETY: This private DC only selects objects owned by Surface. The top-down
    // 32-bit DIB has exactly cx*cy pixels with DWORD-aligned rows. GdiFlush
    // completes text rendering before direct reads and the slice ends before upload.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err(Error::from_thread());
        }
        let font = CreateFontW(
            -px(14, dpi),
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let mut surface = Surface {
            dc,
            font,
            bitmap: HBITMAP::default(),
        };
        if font.is_invalid() || SelectObject(dc, font.into()).is_invalid() {
            return Err(Error::from_thread());
        }
        let mut extent = SIZE::default();
        GetTextExtentPoint32W(dc, &text, &mut extent).ok()?;
        let size = SIZE {
            cx: px(37, dpi) + extent.cx,
            cy: px(29, dpi) + extent.cy,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        surface.bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        if SelectObject(dc, surface.bitmap.into()).is_invalid() {
            return Err(Error::from_thread());
        }
        let len = (size.cx * size.cy) as usize;
        bits.cast::<u32>().write_bytes(0, len);
        SetBkColor(dc, COLORREF(0));
        SetTextColor(dc, COLORREF(0xffffff));
        TextOutW(dc, px(29, dpi), px(24, dpi), &text).ok()?;
        GdiFlush().ok()?;
        for (i, value) in std::slice::from_raw_parts_mut(bits.cast::<u32>(), len)
            .iter_mut()
            .enumerate()
        {
            *value = pixel(
                i as i32 % size.cx,
                i as i32 / size.cx,
                size,
                dpi,
                *value as u8,
            );
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&size),
            Some(dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
}

#[test]
fn unicode_label_and_dpi_scaled_pixels() {
    let name = "🦀訪客".repeat(8);
    assert_eq!(label(&name), name);
    assert_eq!(label(&format!("{name}a")), format!("{name}…"));
    assert_eq!((px(20, 144), px(28, 144)), (30, 42));
    let size = SIZE { cx: 100, cy: 48 };
    assert_eq!(pixel(0, 0, size, 96, 0), WHITE);
    assert_eq!(pixel(5, 10, size, 96, 0), ORANGE);
    assert_eq!(pixel(21, 19, size, 96, 0), 0);
    assert_eq!(pixel(35, 30, size, 96, 255), WHITE);
    assert_eq!(pixel(35, 30, size, 96, 0), ORANGE);
}
