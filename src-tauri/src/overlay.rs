//! Burns the order code, the wall-clock time and the station/operator into every
//! recorded frame, so a clip still shows which order it belongs to and when it was
//! recorded after it has been renamed, re-encoded or sent outside the app.
//!
//! Everything except [`gdi`] is plain Rust so it is unit tested on any OS. ASCII lines
//! (the order code from a barcode scanner and the timestamp) are drawn with the
//! built-in 5×7 bitmap font below, which does not depend on fonts installed on the
//! station. Lines with other characters (for example a Thai operator name) go through
//! a renderer supplied by the caller (GDI on Windows) and fall back to the bitmap font,
//! with `?` for characters it lacks, when that renderer is unavailable.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use chrono::{DateTime, TimeDelta, TimeZone, Utc};

/// 8-bit coverage mask: 0 = transparent, 255 = solid text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextMask {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl TextMask {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width.saturating_mul(height)],
        }
    }

    fn has_ink(&self) -> bool {
        self.width > 0 && self.height > 0 && self.data.iter().any(|&v| v > 0)
    }
}

/// Renders one line of text whose em height is the given number of pixels.
pub type UnicodeRenderer<'a> = dyn Fn(&str, usize) -> Option<TextMask> + 'a;

const GLYPH_W: usize = 5;
const GLYPH_H: usize = 7;
/// Glyph width plus one column of spacing.
const ADVANCE: usize = GLYPH_W + 1;
/// Fraction (out of 256) of the original brightness kept under the text box.
const BOX_KEEP: u32 = 80;

/// Printable ASCII `0x20..=0x7E`, one byte per row, bit 4 = leftmost pixel.
/// `0` carries a diagonal so it cannot be mistaken for `O` in an order code.
const FONT_5X7: [[u8; GLYPH_H]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04], // !
    [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00], // "
    [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A], // #
    [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04], // $
    [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03], // %
    [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D], // &
    [0x0C, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00], // '
    [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02], // (
    [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08], // )
    [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00], // *
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // +
    [0x00, 0x00, 0x00, 0x00, 0x0C, 0x04, 0x08], // ,
    [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00], // -
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C], // .
    [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00], // /
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // 0
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // 1
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F], // 2
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E], // 3
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // 4
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // 5
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // 6
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // 7
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // 8
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // 9
    [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00], // :
    [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08], // ;
    [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02], // <
    [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00], // =
    [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08], // >
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04], // ?
    [0x0E, 0x11, 0x01, 0x0D, 0x15, 0x15, 0x0E], // @
    [0x0E, 0x11, 0x11, 0x11, 0x1F, 0x11, 0x11], // A
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // B
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // C
    [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C], // D
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // E
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // F
    [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F], // G
    [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // H
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // I
    [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C], // J
    [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11], // K
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // L
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // M
    [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11], // N
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // O
    [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10], // P
    [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D], // Q
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11], // R
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // S
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // T
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // U
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04], // V
    [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A], // W
    [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11], // X
    [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04], // Y
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F], // Z
    [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E], // [
    [0x00, 0x10, 0x08, 0x04, 0x02, 0x01, 0x00], // backslash
    [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E], // ]
    [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00], // ^
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F], // _
    [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00], // `
    [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F], // a
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x1E], // b
    [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E], // c
    [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x0F], // d
    [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E], // e
    [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08], // f
    [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x0E], // g
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11], // h
    [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E], // i
    [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C], // j
    [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // k
    [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // l
    [0x00, 0x00, 0x1A, 0x15, 0x15, 0x11, 0x11], // m
    [0x00, 0x00, 0x16, 0x19, 0x11, 0x11, 0x11], // n
    [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // o
    [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10], // p
    [0x00, 0x00, 0x0D, 0x13, 0x0F, 0x01, 0x01], // q
    [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10], // r
    [0x00, 0x00, 0x0E, 0x10, 0x0E, 0x01, 0x1E], // s
    [0x08, 0x08, 0x1C, 0x08, 0x08, 0x09, 0x06], // t
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D], // u
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04], // v
    [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A], // w
    [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11], // x
    [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E], // y
    [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F], // z
    [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02], // {
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // |
    [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08], // }
    [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00], // ~
];

fn glyph(ch: char) -> &'static [u8; GLYPH_H] {
    let code = ch as u32;
    let index = if (0x20..=0x7E).contains(&code) {
        code - 0x20
    } else {
        u32::from(b'?') - 0x20
    };
    &FONT_5X7[index as usize]
}

/// Width in pixels of `columns` characters of the bitmap font at `scale`.
fn builtin_width(columns: usize, scale: usize) -> usize {
    if columns == 0 {
        0
    } else {
        (columns * ADVANCE - 1) * scale
    }
}

/// Draws `text` with the built-in font, each font pixel `scale`×`scale` screen pixels.
/// Characters outside printable ASCII are drawn as `?`.
pub fn builtin_text_mask(text: &str, scale: usize) -> TextMask {
    let scale = scale.max(1);
    let columns = text.chars().count();
    let width = builtin_width(columns, scale);
    let mut mask = TextMask::new(width, GLYPH_H * scale);
    for (i, ch) in text.chars().enumerate() {
        let x0 = i * ADVANCE * scale;
        for (gy, bits) in glyph(ch).iter().enumerate() {
            for gx in 0..GLYPH_W {
                if bits & (1 << (GLYPH_W - 1 - gx)) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    let start = (gy * scale + dy) * width + x0 + gx * scale;
                    mask.data[start..start + scale].fill(255);
                }
            }
        }
    }
    mask
}

/// The wall-clock time of a frame `rel_100ns` (100 ns units) after the clip started,
/// e.g. `2026-12-01 14:32:05 +07:00`.
pub fn frame_time_text<Tz>(started: DateTime<Utc>, rel_100ns: i64, tz: &Tz) -> String
where
    Tz: TimeZone,
    Tz::Offset: std::fmt::Display,
{
    let at = started
        .checked_add_signed(TimeDelta::microseconds(rel_100ns.max(0) / 10))
        .unwrap_or(started);
    at.with_timezone(tz)
        .format("%Y-%m-%d %H:%M:%S %:z")
        .to_string()
}

/// A validated view of a 32-bit BGRA/RGB32 frame. A negative stride means the buffer
/// is bottom-up (its first row in memory is the bottom row of the image), as Media
/// Foundation reports for some RGB32 sources.
struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
    row_bytes: usize,
    bottom_up: bool,
}

impl<'a> Canvas<'a> {
    fn new(pixels: &'a mut [u8], width: usize, height: usize, stride: i32) -> Option<Self> {
        let row_bytes = stride.unsigned_abs() as usize;
        if width == 0 || height == 0 || row_bytes < width.checked_mul(4)? {
            return None;
        }
        if pixels.len() < row_bytes.checked_mul(height)? {
            return None;
        }
        Some(Self {
            pixels,
            width,
            height,
            row_bytes,
            bottom_up: stride < 0,
        })
    }

    /// The visible pixels of image row `y` (top = 0).
    fn row_mut(&mut self, y: usize) -> &mut [u8] {
        let mem_row = if self.bottom_up {
            self.height - 1 - y
        } else {
            y
        };
        let start = mem_row * self.row_bytes;
        &mut self.pixels[start..start + self.width * 4]
    }

    fn darken(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        for iy in y.min(y1)..y1 {
            let row = self.row_mut(iy);
            for px in row[x.min(x1) * 4..x1 * 4].as_chunks_mut::<4>().0 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * BOX_KEEP) / 256) as u8;
                }
            }
        }
    }

    /// Blends white over the frame using `mask` as coverage; clipped to the frame.
    fn draw_white(&mut self, mask: &TextMask, x: usize, y: usize) {
        for my in 0..mask.height {
            let iy = y + my;
            if iy >= self.height {
                break;
            }
            let visible = mask.width.min(self.width.saturating_sub(x));
            if visible == 0 {
                return;
            }
            let coverage = &mask.data[my * mask.width..my * mask.width + visible];
            let row = self.row_mut(iy);
            for (px, &cov) in row[x * 4..(x + visible) * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(coverage)
            {
                if cov == 0 {
                    continue;
                }
                for c in &mut px[..3] {
                    let v = u32::from(*c);
                    *c = (v + ((255 - v) * u32::from(cov) + 127) / 255) as u8;
                }
            }
        }
    }
}

/// Per-clip overlay state: the static lines are rendered once, the time line again
/// only when the displayed second changes.
pub struct FrameOverlay {
    width: usize,
    height: usize,
    scale: usize,
    order_line: TextMask,
    info_line: Option<TextMask>,
    time_text: String,
    time_line: TextMask,
}

impl FrameOverlay {
    pub fn new(
        order: &str,
        operator: &str,
        station: &str,
        width: u32,
        height: u32,
        render_unicode: &UnicodeRenderer<'_>,
    ) -> Self {
        let width = width as usize;
        let height = height as usize;
        let order_text = format!("ORDER: {order}");
        let mut info_parts = Vec::new();
        if !station.is_empty() {
            info_parts.push(format!("STATION: {station}"));
        }
        if !operator.is_empty() {
            info_parts.push(format!("OPERATOR: {operator}"));
        }
        let info_text = info_parts.join("   ");

        // The order and time lines must stay fully visible, so the scale is chosen to
        // fit them; a long station/operator line is clipped at the frame edge instead.
        let sample_time = "0000-00-00 00:00:00 +00:00";
        let columns = order_text.chars().count().max(sample_time.len());
        let mut scale = (height / 240).max(1);
        while scale > 1 && builtin_width(columns, scale) + 8 * scale > width {
            scale -= 1;
        }

        let render_line = |text: &str| -> TextMask {
            if !text.is_ascii() {
                if let Some(mask) = render_unicode(text, 10 * scale).filter(TextMask::has_ink) {
                    return mask;
                }
            }
            builtin_text_mask(text, scale)
        };

        Self {
            width,
            height,
            scale,
            order_line: render_line(&order_text),
            info_line: (!info_text.is_empty()).then(|| render_line(&info_text)),
            time_text: String::new(),
            time_line: TextMask::new(0, 0),
        }
    }

    /// Draws the overlay into `frame` (top-left corner). Returns `false`, leaving the
    /// frame untouched, when the buffer does not match the frame size and `stride`.
    pub fn apply(&mut self, frame: &mut [u8], stride: i32, time_text: &str) -> bool {
        let Some(mut canvas) = Canvas::new(frame, self.width, self.height, stride) else {
            return false;
        };
        if self.time_text != time_text {
            self.time_line = builtin_text_mask(time_text, self.scale);
            self.time_text = time_text.to_owned();
        }

        let margin = 2 * self.scale;
        let pad = 2 * self.scale;
        let gap = 2 * self.scale;
        let lines: Vec<&TextMask> = [Some(&self.order_line), Some(&self.time_line)]
            .into_iter()
            .chain([self.info_line.as_ref()])
            .flatten()
            .filter(|m| m.height > 0)
            .collect();
        let text_w = lines.iter().map(|m| m.width).max().unwrap_or(0);
        let text_h =
            lines.iter().map(|m| m.height).sum::<usize>() + gap * lines.len().saturating_sub(1);

        canvas.darken(margin, margin, text_w + 2 * pad, text_h + 2 * pad);
        let mut y = margin + pad;
        for line in lines {
            canvas.draw_white(line, margin + pad, y);
            y += line.height + gap;
        }
        true
    }
}

/// Renders non-ASCII lines (Thai names) with Windows GDI and the Tahoma font, which
/// ships with every Windows 10/11 install and is shaped by Uniscribe.
#[cfg(target_os = "windows")]
pub mod gdi {
    use super::TextMask;
    use std::ffi::c_void;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        GdiFlush, SelectObject, SetBkMode, SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
        DIB_RGB_COLORS, DT_CALCRECT, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_TOP, FF_DONTCARE,
        FW_BOLD, HDC, OUT_DEFAULT_PRECIS, TRANSPARENT,
    };

    const MAX_MASK_WIDTH: i32 = 8192;
    const MAX_MASK_HEIGHT: i32 = 1024;

    pub fn render_text(text: &str, em_px: usize) -> Option<TextMask> {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return None;
        }
        let em = i32::try_from(em_px).ok()?.clamp(8, 256);
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let font = CreateFontW(
                -em,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                w!("Tahoma"),
            );
            let mask = if font.is_invalid() {
                None
            } else {
                let old_font = SelectObject(dc, font);
                let mask = draw_line(dc, &mut wide);
                SelectObject(dc, old_font);
                let _ = DeleteObject(font);
                mask
            };
            let _ = DeleteDC(dc);
            mask
        }
    }

    /// Draws white text on black into a top-down 32-bit DIB and reads the grayscale
    /// anti-aliasing back as coverage.
    unsafe fn draw_line(dc: HDC, wide: &mut [u16]) -> Option<TextMask> {
        let mut bounds = RECT::default();
        DrawTextW(
            dc,
            wide,
            &mut bounds,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        let w = bounds.right - bounds.left;
        let h = bounds.bottom - bounds.top;
        if w <= 0 || h <= 0 || w > MAX_MASK_WIDTH || h > MAX_MASK_HEIGHT {
            return None;
        }

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(bitmap);
            return None;
        }
        let (w, h) = (w as usize, h as usize);
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), w * h * 4);
        pixels.fill(0);

        let old_bitmap = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut target = RECT {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        DrawTextW(
            dc,
            wide,
            &mut target,
            DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
        );
        let _ = GdiFlush();

        let mut mask = TextMask::new(w, h);
        for (dst, px) in mask.data.iter_mut().zip(pixels.as_chunks::<4>().0) {
            *dst = px[0].max(px[1]).max(px[2]);
        }
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(bitmap);
        Some(mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn no_unicode(_: &str, _: usize) -> Option<TextMask> {
        None
    }

    fn gray_frame(width: usize, height: usize) -> Vec<u8> {
        let mut frame = vec![200u8; width * height * 4];
        for px in frame.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        frame
    }

    fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * width + x) * 4;
        [frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]
    }

    fn render_ascii_art(mask: &TextMask) -> Vec<String> {
        mask.data
            .chunks(mask.width)
            .map(|row| row.iter().map(|&v| if v > 0 { '#' } else { '.' }).collect())
            .collect()
    }

    #[test]
    fn builtin_font_draws_expected_glyphs() {
        let mask = builtin_text_mask("10", 1);
        assert_eq!((mask.width, mask.height), (11, 7));
        // "1", one blank spacing column, then "0" with its diagonal.
        assert_eq!(
            render_ascii_art(&mask),
            [
                "..#....###.",
                ".##...#...#",
                "..#...#..##",
                "..#...#.#.#",
                "..#...##..#",
                "..#...#...#",
                ".###...###.",
            ]
        );
    }

    #[test]
    fn builtin_font_scales_and_replaces_unknown_characters() {
        let scaled = builtin_text_mask("A", 3);
        assert_eq!((scaled.width, scaled.height), (15, 21));
        assert!(scaled.data[..3].iter().all(|&v| v == 0));
        assert!(scaled.data[3..12].iter().all(|&v| v == 255));

        assert_eq!(builtin_text_mask("ก", 2), builtin_text_mask("?", 2));
        for code in 0x21u8..=0x7E {
            let mask = builtin_text_mask(&char::from(code).to_string(), 1);
            assert!(mask.has_ink(), "glyph for {:?} is empty", char::from(code));
        }
        let distinct: std::collections::HashSet<_> = FONT_5X7.iter().collect();
        assert_eq!(distinct.len(), FONT_5X7.len(), "two glyphs share a bitmap");
    }

    #[test]
    fn frame_time_text_uses_local_offset_and_sample_time() {
        let started = DateTime::parse_from_rfc3339("2026-12-01T07:32:05Z")
            .unwrap()
            .with_timezone(&Utc);
        let bangkok = FixedOffset::east_opt(7 * 3600).unwrap();
        assert_eq!(
            frame_time_text(started, 0, &bangkok),
            "2026-12-01 14:32:05 +07:00"
        );
        assert_eq!(
            frame_time_text(started, 15_000_000, &bangkok),
            "2026-12-01 14:32:06 +07:00"
        );
        assert_eq!(
            frame_time_text(started, -5, &bangkok),
            "2026-12-01 14:32:05 +07:00"
        );
    }

    #[test]
    fn overlay_draws_text_box_top_left_without_touching_rest_of_frame() {
        let (w, h) = (640usize, 480usize);
        let mut frame = gray_frame(w, h);
        let mut overlay = FrameOverlay::new("ORD-1", "", "", w as u32, h as u32, &no_unicode);
        assert_eq!(overlay.scale, 2);
        assert!(overlay.apply(&mut frame, (w * 4) as i32, "2026-12-01 14:32:05 +07:00"));

        // Box starts at margin (4, 4); text starts at margin + pad = (8, 8).
        // "O" row 0 is .###. so (8, 8) is box background and (10, 8) is text.
        assert_eq!(pixel(&frame, w, 3, 3), [200, 200, 200, 255]);
        assert_eq!(pixel(&frame, w, 8, 8), [62, 62, 62, 255]);
        assert_eq!(pixel(&frame, w, 10, 8), [255, 255, 255, 255]);
        assert_eq!(pixel(&frame, w, w - 1, h - 1), [200, 200, 200, 255]);
        // Alpha / X channel is never modified.
        assert!(frame.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }

    #[test]
    fn overlay_respects_bottom_up_stride() {
        let (w, h) = (320usize, 240usize);
        let stride = (w * 4) as i32;
        let mut top_down = gray_frame(w, h);
        let mut bottom_up = gray_frame(w, h);
        let mut a = FrameOverlay::new("X1", "", "", w as u32, h as u32, &no_unicode);
        let mut b = FrameOverlay::new("X1", "", "", w as u32, h as u32, &no_unicode);
        assert!(a.apply(&mut top_down, stride, "T"));
        assert!(b.apply(&mut bottom_up, -stride, "T"));

        // The bottom-up buffer is the top-down one with its rows in reverse order.
        let flipped: Vec<u8> = top_down
            .chunks_exact(w * 4)
            .rev()
            .flatten()
            .copied()
            .collect();
        assert_eq!(bottom_up, flipped);
        assert_ne!(top_down, gray_frame(w, h));
    }

    #[test]
    fn overlay_rejects_buffers_that_do_not_match_the_frame() {
        let (w, h) = (320usize, 240usize);
        let mut overlay = FrameOverlay::new("X1", "", "", w as u32, h as u32, &no_unicode);
        let mut short = vec![7u8; w * 4 * (h - 1)];
        assert!(!overlay.apply(&mut short, (w * 4) as i32, "T"));
        assert!(short.iter().all(|&v| v == 7));
        let mut frame = gray_frame(w, h);
        assert!(!overlay.apply(&mut frame, (w * 4 - 4) as i32, "T"));
        assert!(!overlay.apply(&mut frame, 0, "T"));
        assert_eq!(frame, gray_frame(w, h));
    }

    #[test]
    fn overlay_scale_follows_resolution_and_keeps_long_orders_inside_frame() {
        let short = |w, h| FrameOverlay::new("A1", "", "", w, h, &no_unicode).scale;
        assert_eq!(short(1280, 720), 3);
        assert_eq!(short(1920, 1080), 4);
        assert_eq!(short(3840, 2160), 9);

        let long_order = "X".repeat(64);
        let overlay = FrameOverlay::new(&long_order, "", "", 1280, 720, &no_unicode);
        let margin_and_pad = 4 * overlay.scale;
        assert!(margin_and_pad + overlay.order_line.width + margin_and_pad <= 1280);
    }

    #[test]
    fn overlay_redraws_time_line_when_second_changes() {
        let (w, h) = (640usize, 480usize);
        let stride = (w * 4) as i32;
        let mut overlay = FrameOverlay::new("ORD-1", "", "", w as u32, h as u32, &no_unicode);
        let mut first = gray_frame(w, h);
        let mut second = gray_frame(w, h);
        let mut again = gray_frame(w, h);
        assert!(overlay.apply(&mut first, stride, "2026-12-01 14:32:05 +07:00"));
        assert!(overlay.apply(&mut second, stride, "2026-12-01 14:32:06 +07:00"));
        assert!(overlay.apply(&mut again, stride, "2026-12-01 14:32:05 +07:00"));
        assert_ne!(first, second);
        assert_eq!(first, again);
    }

    #[test]
    fn overlay_uses_unicode_renderer_only_for_non_ascii_lines() {
        let calls = std::cell::RefCell::new(Vec::new());
        let renderer = |text: &str, em: usize| -> Option<TextMask> {
            calls.borrow_mut().push((text.to_string(), em));
            let mut mask = TextMask::new(40, 30);
            mask.data.fill(255);
            Some(mask)
        };
        let overlay = FrameOverlay::new("ORD-1", "สมชาย", "PACK-01", 1280, 720, &renderer);
        assert_eq!(
            calls.borrow().as_slice(),
            [("STATION: PACK-01   OPERATOR: สมชาย".to_string(), 30)]
        );
        assert_eq!(overlay.info_line.as_ref().map(|m| m.width), Some(40));
        assert_eq!(overlay.order_line, builtin_text_mask("ORDER: ORD-1", 3));
    }

    #[test]
    fn overlay_falls_back_to_builtin_font_when_renderer_fails() {
        let blank = |_: &str, _: usize| Some(TextMask::new(10, 10));
        let overlay = FrameOverlay::new("ORD-1", "สม", "", 1280, 720, &blank);
        assert_eq!(
            overlay.info_line,
            Some(builtin_text_mask("OPERATOR: ??", 3))
        );
        let overlay = FrameOverlay::new("ORD-1", "สม", "", 1280, 720, &no_unicode);
        assert_eq!(
            overlay.info_line,
            Some(builtin_text_mask("OPERATOR: ??", 3))
        );
    }

    #[test]
    fn overlay_omits_info_line_when_station_and_operator_are_empty() {
        let overlay = FrameOverlay::new("ORD-1", "", "", 1280, 720, &no_unicode);
        assert!(overlay.info_line.is_none());
        let overlay = FrameOverlay::new("ORD-1", "", "PACK-01", 1280, 720, &no_unicode);
        assert_eq!(
            overlay.info_line,
            Some(builtin_text_mask("STATION: PACK-01", 3))
        );
    }
}
