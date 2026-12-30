use crate::{Card, Colours, Tone};
use std::path::Path;
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, GENERIC_READ, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BRUSH_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Brush, ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_LINE_METRICS, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, HBITMAP, HDC, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, PrivateExtractIconsW};
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub const WRITING: f32 = 14.0;
const PADDING: f32 = 14.0;
const ICON: f32 = 36.0;
const BESIDE: f32 = 12.0;
const WIDEST: f32 = 320.0;
const ROW: f32 = 34.0;
const BETWEEN: f32 = 8.0;
const CLOSE: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Close,
    Button(usize),
    Choice(usize),
    Field,
}

impl Tone {
    fn look(self, colours: &Colours) -> (&'static str, u32) {
        match self {
            Self::Done => ("\u{e73e}", colours.done),
            Self::Problem => ("\u{e7ba}", colours.warning),
            Self::News => ("\u{ea8f}", colours.ink),
            Self::Asks => ("\u{e897}", colours.warning),
        }
    }
}

pub struct Painter {
    drawing: ID2D1Factory,
    writing: IDWriteFactory,
    imaging: IWICImagingFactory,
}

pub struct Look {
    pub colours: Colours,
    pub scale: f32,
    pub pointed: Option<Part>,
    pub replying: Option<usize>,
}

struct Text {
    layout: IDWriteTextLayout,
    wide: f32,
    high: f32,
}

struct Style {
    face: &'static str,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    lines: usize,
}

const NAME: Style = Style {
    face: "Segoe UI",
    weight: DWRITE_FONT_WEIGHT_NORMAL,
    size: 12.5,
    lines: 1,
};
const TITLE: Style = Style {
    face: "Segoe UI",
    weight: DWRITE_FONT_WEIGHT_SEMI_BOLD,
    size: 15.0,
    lines: 2,
};
const BODY: Style = Style {
    face: "Segoe UI",
    weight: DWRITE_FONT_WEIGHT_NORMAL,
    size: WRITING,
    lines: 4,
};
const LABEL: Style = Style { lines: 1, ..BODY };
const SIGN: Style = Style {
    face: "Segoe MDL2 Assets",
    weight: DWRITE_FONT_WEIGHT_NORMAL,
    size: 17.0,
    lines: 1,
};
const CROSS: Style = Style { size: 10.0, ..SIGN };

struct Row {
    part: Part,
    text: Option<Text>,
    left: f32,
    top: f32,
    wide: f32,
}

pub struct Picture {
    pub canvas: HDC,
    pub size: SIZE,
    pub parts: Vec<(Part, RECT)>,
    bitmap: HBITMAP,
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.canvas);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

impl Picture {
    fn blank(size: SIZE) -> Result<Self> {
        let canvas = unsafe { CreateCompatibleDC(None) };
        let bitmap = unsafe {
            CreateDIBSection(
                Some(canvas),
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: size.cx,
                        biHeight: -size.cy,
                        biPlanes: 1,
                        biBitCount: 32,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut std::ptr::null_mut(),
                None,
                0,
            )
        }
        .inspect_err(|_| unsafe {
            let _ = DeleteDC(canvas);
        })?;
        unsafe { SelectObject(canvas, bitmap.into()) };
        Ok(Self {
            canvas,
            size,
            parts: Vec::new(),
            bitmap,
        })
    }

    pub fn part_at(&self, at: POINT) -> Option<Part> {
        self.parts
            .iter()
            .find(|(_, area)| {
                (area.left..area.right).contains(&at.x) && (area.top..area.bottom).contains(&at.y)
            })
            .map(|(part, _)| *part)
    }

    pub fn area(&self, wanted: Part) -> Option<RECT> {
        self.parts
            .iter()
            .find(|(part, _)| *part == wanted)
            .map(|(_, area)| *area)
    }
}

fn right_to_left(text: &str) -> bool {
    text.chars()
        .find(|letter| letter.is_alphabetic())
        .is_some_and(|letter| {
            matches!(letter, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
        })
}

fn colour(hex: u32, solid: f32) -> D2D1_COLOR_F {
    let part = |shift: u32| (hex >> shift & 0xff) as f32 / 255.0;
    D2D1_COLOR_F {
        r: part(16),
        g: part(8),
        b: part(0),
        a: solid,
    }
}

fn area(left: f32, top: f32, wide: f32, high: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right: left + wide,
        bottom: top + high,
    }
}

fn rounded(rect: D2D_RECT_F, round: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: round,
        radiusY: round,
    }
}

fn own_icon(size: i32) -> Option<HICON> {
    let mut file = [0; 260];
    let mut found = [HICON::default()];
    unsafe {
        GetModuleFileNameW(None, &mut file);
        PrivateExtractIconsW(&file, 0, size, size, Some(&mut found), None, 0);
    }
    (!found[0].is_invalid()).then_some(found[0])
}

struct Brush<'a> {
    target: &'a ID2D1RenderTarget,
    ink: ID2D1SolidColorBrush,
}

impl Brush<'_> {
    fn fill(&self, shape: &D2D1_ROUNDED_RECT, hex: u32, solid: f32) {
        unsafe {
            self.ink.SetColor(&colour(hex, solid));
            self.target.FillRoundedRectangle(shape, &self.ink);
        }
    }

    fn line(&self, mut shape: D2D1_ROUNDED_RECT, hex: u32, thick: f32) {
        let half = thick / 2.0;
        shape.rect.left += half;
        shape.rect.top += half;
        shape.rect.right -= half;
        shape.rect.bottom -= half;
        unsafe {
            self.ink.SetColor(&colour(hex, 1.0));
            self.target
                .DrawRoundedRectangle(&shape, &self.ink, thick, None);
        }
    }

    fn write(&self, text: &Text, left: f32, top: f32, hex: u32) {
        unsafe {
            self.ink.SetColor(&colour(hex, 1.0));
            self.target.DrawTextLayout(
                Vector2 { X: left, Y: top },
                &text.layout,
                &self.ink,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    fn middle(&self, text: &Text, within: D2D_RECT_F, hex: u32) -> Result<()> {
        unsafe {
            text.layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            text.layout.SetMaxWidth(within.right - within.left)?;
        }
        let top = within.top + (within.bottom - within.top - text.high) / 2.0;
        self.write(text, within.left, top, hex);
        Ok(())
    }

    fn picture(&self, source: &IWICBitmapSource, shape: &D2D1_ROUNDED_RECT) -> Result<()> {
        unsafe {
            let brush = self.target.CreateBitmapBrush(
                &self.target.CreateBitmapFromWicBitmap(source, None)?,
                None,
                Some(&D2D1_BRUSH_PROPERTIES {
                    opacity: 1.0,
                    transform: Matrix3x2::translation(shape.rect.left, shape.rect.top),
                }),
            )?;
            self.target
                .FillRoundedRectangle(shape, &brush.cast::<ID2D1Brush>()?);
        }
        Ok(())
    }
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                drawing: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                writing: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                imaging: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            })
        }
    }

    fn text(&self, said: &str, style: &Style, scale: f32, widest: f32) -> Result<Text> {
        let said = said.trim();
        let units = said.encode_utf16().collect::<Vec<_>>();
        unsafe {
            let format = self.writing.CreateTextFormat(
                &HSTRING::from(style.face),
                None,
                style.weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size * scale,
                w!(""),
            )?;
            if right_to_left(said) {
                format.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
            }
            let layout = self
                .writing
                .CreateTextLayout(&units, &format, widest, f32::MAX)?;
            let mut about = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut about)?;
            let mut lines = vec![DWRITE_LINE_METRICS::default(); about.lineCount as usize];
            layout.GetLineMetrics(Some(&mut lines), &mut 0)?;
            let high = if units.is_empty() {
                0.0
            } else {
                lines.iter().take(style.lines).map(|line| line.height).sum()
            };
            if lines.len() > style.lines {
                layout.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &self.writing.CreateEllipsisTrimmingSign(&format)?,
                )?;
            }
            layout.SetMaxHeight(high)?;
            Ok(Text {
                layout,
                wide: (about.width.ceil() + 1.0).min(widest),
                high: high.ceil(),
            })
        }
    }

    fn image(&self, file: &Path, side: u32) -> Result<IWICBitmapSource> {
        unsafe {
            let frame = self
                .imaging
                .CreateDecoderFromFilename(
                    &HSTRING::from(file),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )?
                .GetFrame(0)?;
            let (mut wide, mut high) = (0, 0);
            frame.GetSize(&mut wide, &mut high)?;
            let fill = side as f32 / wide.min(high).max(1) as f32;
            let scaled = self.imaging.CreateBitmapScaler()?;
            scaled.Initialize(
                &frame,
                ((wide as f32 * fill).round() as u32).max(side),
                ((high as f32 * fill).round() as u32).max(side),
                WICBitmapInterpolationModeFant,
            )?;
            self.converted(&scaled.cast()?)
        }
    }

    fn converted(&self, source: &IWICBitmapSource) -> Result<IWICBitmapSource> {
        unsafe {
            let converted = self.imaging.CreateFormatConverter()?;
            converted.Initialize(
                source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            converted.cast()
        }
    }

    pub fn paint(&self, app: &str, card: &Card, look: &Look) -> Result<Picture> {
        let scale = look.scale;
        let px = |size: f32| (size * scale).round();
        let widest = px(WIDEST);
        let written = |said: &str, style| self.text(said, style, scale, widest);
        let acts = card.acts();
        let close = if acts { px(CLOSE) } else { 0.0 };
        let small = px(14.0);
        let icon = own_icon(small as i32);
        let mark = icon.map_or(0.0, |_| small + px(6.0));
        let name = self.text(app, &NAME, scale, widest - mark - close)?;
        let title = written(&card.title, &TITLE)?;
        let body = written(&card.text, &BODY)?;

        let mut wide = (mark + name.wide + close).max(title.wide).max(body.wide);
        let mut rows = Vec::new();
        let mut next = 0.0;
        if let Some(sends) = look.replying {
            wide = widest;
            let whole = |part, text| Row {
                part,
                text,
                left: 0.0,
                top: 0.0,
                wide: widest,
            };
            for (index, choice) in card.choices.iter().enumerate() {
                let inside = self.text(choice, &LABEL, scale, widest - px(24.0))?;
                rows.push(Row {
                    top: next,
                    ..whole(Part::Choice(index), Some(inside))
                });
                next += px(ROW + BETWEEN);
            }
            let label = written("Send", &LABEL)?;
            let button = label.wide + px(28.0);
            rows.push(Row {
                top: next,
                wide: widest - button - px(BETWEEN),
                ..whole(Part::Field, None)
            });
            rows.push(Row {
                top: next,
                left: widest - button,
                wide: button,
                ..whole(Part::Button(sends), Some(label))
            });
            next += px(ROW);
        } else {
            let mut left = 0.0;
            for (index, button) in card.buttons.iter().enumerate() {
                let label = self.text(&button.label, &LABEL, scale, widest - px(28.0))?;
                let needs = label.wide + px(28.0);
                if left > 0.0 && left + needs > widest {
                    left = 0.0;
                    next += px(ROW + BETWEEN);
                }
                rows.push(Row {
                    part: Part::Button(index),
                    text: Some(label),
                    left,
                    top: next,
                    wide: needs,
                });
                wide = wide.max(left + needs);
                left += needs + px(BETWEEN);
            }
            if !rows.is_empty() {
                next += px(ROW);
            }
        }

        let (padding, side) = (px(PADDING), px(ICON));
        let start = padding + side + px(BESIDE);
        let words = name.high + px(2.0) + title.high + body.high;
        let below = padding + words.max(side) + px(10.0);
        let size = SIZE {
            cx: (start + wide + padding).ceil() as i32,
            cy: (if rows.is_empty() {
                below - px(10.0)
            } else {
                below + next
            } + padding)
                .ceil() as i32,
        };
        let mut picture = Picture::blank(size)?;
        for text in [&title, &body] {
            unsafe { text.layout.SetMaxWidth(wide)? };
        }
        let whole = area(0.0, 0.0, size.cx as f32, size.cy as f32);
        let mut place = |part, at: D2D_RECT_F| {
            picture.parts.push((
                part,
                RECT {
                    left: at.left as i32,
                    top: at.top as i32,
                    right: at.right as i32,
                    bottom: at.bottom as i32,
                },
            ));
            at
        };
        let cross = acts.then(|| {
            place(
                Part::Close,
                area(whole.right - close - px(4.0), px(4.0), close, close),
            )
        });
        let placed = rows
            .into_iter()
            .map(|row| {
                let at = area(start + row.left, below + row.top, row.wide, px(ROW));
                (place(row.part, at), row)
            })
            .collect::<Vec<_>>();

        let colours = &look.colours;
        unsafe {
            let target = self
                .drawing
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                })?;
            target.BindDC(
                picture.canvas,
                &RECT {
                    right: size.cx,
                    bottom: size.cy,
                    ..Default::default()
                },
            )?;
            let target = target.cast::<ID2D1RenderTarget>()?;
            let brush = Brush {
                ink: target.CreateSolidColorBrush(&colour(colours.ink, 1.0), None)?,
                target: &target,
            };
            target.BeginDraw();
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(None);
            let shell = rounded(whole, px(12.0));
            brush.fill(&shell, colours.surface, 1.0);
            brush.line(shell, colours.outline, scale.round().max(1.0));

            let at = area(padding, padding, side, side);
            let shown = card
                .image
                .as_deref()
                .and_then(|file| self.image(file, side as u32).ok())
                .is_some_and(|image| brush.picture(&image, &rounded(at, px(8.0))).is_ok());
            if !shown {
                let (sign, hue) = card.tone.look(colours);
                brush.fill(&rounded(at, side / 2.0), hue, 0.16);
                brush.middle(&written(sign, &SIGN)?, at, hue)?;
            }

            let mut top = padding;
            if let Some(icon) = icon {
                let source = self
                    .imaging
                    .CreateBitmapFromHICON(icon)
                    .and_then(|icon| self.converted(&icon.cast()?));
                let _ = DestroyIcon(icon);
                let at = area(
                    start,
                    (top + (name.high - small) / 2.0).round(),
                    small,
                    small,
                );
                brush.picture(&source?, &rounded(at, 0.0))?;
            }
            brush.write(&name, start + mark, top, colours.muted);
            top += name.high + px(2.0);
            brush.write(&title, start, top, colours.ink);
            brush.write(
                &body,
                start,
                top + title.high,
                if card.title.trim().is_empty() {
                    colours.ink
                } else {
                    colours.muted
                },
            );

            if let Some(at) = cross {
                if look.pointed == Some(Part::Close) {
                    brush.fill(&rounded(at, px(8.0)), colours.pointed, 1.0);
                }
                brush.middle(&written("\u{e8bb}", &CROSS)?, at, colours.muted)?;
            }
            for (at, row) in &placed {
                let shape = rounded(*at, px(8.0));
                let fill = match row.part {
                    Part::Field => colours.field,
                    part if look.pointed == Some(part) => colours.pointed,
                    _ => colours.raised,
                };
                brush.fill(&shape, fill, 1.0);
                brush.line(shape, colours.outline, scale.round().max(1.0));
                match (&row.text, row.part) {
                    (Some(text), Part::Choice(_)) => {
                        let top = at.top + (at.bottom - at.top - text.high) / 2.0;
                        text.layout.SetMaxWidth(at.right - at.left - px(24.0))?;
                        brush.write(text, at.left + px(12.0), top.round(), colours.ink);
                    }
                    (Some(text), _) => brush.middle(text, *at, colours.ink)?,
                    (None, _) => {}
                }
            }
            target.EndDraw(None, None).inspect_err(|error| {
                debug_assert_ne!(error.code(), D2DERR_RECREATE_TARGET);
            })?;
        }
        Ok(picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;
    use windows::Win32::Graphics::Gdi::GetPixel;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    fn painter() -> Painter {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Painter::new().unwrap()
    }

    fn look(scale: f32) -> Look {
        Look {
            colours: Colours::default(),
            scale,
            pointed: None,
            replying: None,
        }
    }

    fn said(title: &str, text: &str) -> Card {
        Card {
            title: title.to_owned(),
            text: text.to_owned(),
            ..Card::default()
        }
    }

    fn asks() -> Card {
        Card {
            opens: true,
            buttons: [
                "Decline",
                "Answer on phone",
                "Silence",
                "Reply with a message",
            ]
            .map(|label| Button {
                id: label.to_owned(),
                label: label.to_owned(),
                replies: label.starts_with("Reply"),
            })
            .to_vec(),
            choices: vec!["On my way".to_owned(), "Call you later".to_owned()],
            ..said("Anna", "Incoming call")
        }
    }

    #[test]
    fn a_card_is_solid_inside_clear_at_its_corners_and_grows_with_text_and_scale() {
        let painter = painter();
        let paint = |card: &Card, scale| painter.paint("Slate", card, &look(scale)).unwrap();
        let one = paint(&said("Recording saved", ""), 1.0);
        let more = paint(&said("Mail", "Anna: see you at eight"), 1.0);
        let big = paint(&said("Recording saved", ""), 2.0);
        let long = paint(&said(&"word ".repeat(200), &"word ".repeat(400)), 1.0);
        assert!(more.size.cy > one.size.cy);
        assert!((big.size.cx - one.size.cx * 2).abs() < 24);
        assert!(long.size.cx < 420 && long.size.cy < 180, "{:?}", long.size);
        let at = |x, y| unsafe { GetPixel(one.canvas, x, y).0 };
        assert_eq!(at(0, 0), 0);
        assert_eq!(at(one.size.cx - 6, one.size.cy / 2), 0x2a2424);
        assert!(one.parts.is_empty());
    }

    #[test]
    fn a_card_wears_the_colours_it_is_given() {
        let colours = Colours {
            surface: 0xf4f1ea,
            ..Colours::default()
        };
        let look = Look {
            colours,
            ..look(1.0)
        };
        let light = painter()
            .paint("Slate", &said("Recording saved", ""), &look)
            .unwrap();
        let at = |x, y| unsafe { GetPixel(light.canvas, x, y).0 };
        assert_eq!(at(light.size.cx - 6, light.size.cy / 2), 0xeaf1f4);
    }

    #[test]
    fn everything_that_can_be_pressed_is_inside_the_card_and_apart_from_the_rest() {
        let painter = painter();
        for scale in [1.0, 1.25, 1.5, 2.0, 3.375] {
            for (replying, count) in [(None, 5), (Some(3), 5)] {
                let picture = painter
                    .paint(
                        "Duet",
                        &asks(),
                        &Look {
                            replying,
                            ..look(scale)
                        },
                    )
                    .unwrap();
                assert_eq!(picture.parts.len(), count);
                for (index, (part, area)) in picture.parts.iter().enumerate() {
                    assert!(
                        area.left >= 0
                            && area.top >= 0
                            && area.right <= picture.size.cx
                            && area.bottom <= picture.size.cy,
                        "{part:?} at {scale}"
                    );
                    let middle = POINT {
                        x: (area.left + area.right) / 2,
                        y: (area.top + area.bottom) / 2,
                    };
                    assert_eq!(picture.part_at(middle), Some(*part));
                    for (other, beside) in &picture.parts[index + 1..] {
                        assert!(
                            area.right <= beside.left
                                || beside.right <= area.left
                                || area.bottom <= beside.top
                                || beside.bottom <= area.top,
                            "{part:?} covers {other:?} at {scale}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_missing_image_leaves_the_sign_and_text_from_the_right_is_noticed() {
        let card = Card {
            image: Some("C:/nowhere/at-all.png".into()),
            ..said("Anna", "Hello")
        };
        assert!(painter().paint("Duet", &card, &look(1.0)).is_ok());
        assert!(right_to_left("12: مرحبا Anna"));
        assert!(!right_to_left("Anna: مرحبا"));
    }
}
