//! A small page printer. Dimensions are points measured from the top left, and text sits on its baseline.

use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::{Destination, XyzDestination};
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::Document;
use resvg::tiny_skia::Pixmap;
use resvg::usvg::{Options, Resolvers, Tree};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use ttf_parser::Face as FontFace;

pub const WIDTH: f32 = 612.0;
pub const HEIGHT: f32 = 792.0;

/// The four lettering styles of the printed guide.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Fell,
    SmallCaps,
    Body,
    Medium,
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Centre,
    Right,
}

struct Lettering {
    font: Font,
    bytes: Arc<Vec<u8>>,
}

enum Op {
    Rect([f32; 4], String),
    Text(f32, f32, Face, f32, String, Vec<KrillaGlyph>, String),
    Picture([f32; 4], Image),
}

struct Leaf {
    title: Option<(String, Option<String>)>,
    ops: Vec<Op>,
    links: Vec<([f32; 4], String)>,
}

pub struct Printer {
    letterings: HashMap<Face, Lettering>,
    pages: Vec<Leaf>,
}

fn colour(hex: &str) -> Result<rgb::Color, String> {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16)
        .map_err(|_| format!("{hex} is not a colour"))?;
    let [_, r, g, b] = n.to_be_bytes();
    Ok(rgb::Color::new(r, g, b))
}

fn area([x, y, w, h]: [f32; 4]) -> Result<Rect, String> {
    Rect::from_xywh(x, y, w, h).ok_or_else(|| "An empty area on the page".into())
}

/// A picture file as pixels. Drawings are made large enough to print sharply.
pub fn picture(path: &Path) -> Result<Image, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if path.extension().is_none_or(|e| e != "svg") {
        return Image::from_png(bytes.into(), true).map_err(|e| format!("{}: {e}", path.display()));
    }
    let tree = Tree::from_data(&bytes, &Options::default(), &Resolvers::default())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let scale = (1800.0 / tree.size().width()).min(2000.0 / tree.size().height());
    let pixels = |v: f32| (v * scale).round().max(1.0) as u32;
    let (w, h) = (pixels(tree.size().width()), pixels(tree.size().height()));
    let mut map = Pixmap::new(w, h).ok_or("An empty picture")?;
    let fit = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, fit, &mut map.as_mut());
    let plain = map
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Ok(Image::from_rgba8(plain, w, h))
}

impl Printer {
    pub fn new(fonts: &Path) -> Result<Self, String> {
        let mut letterings = HashMap::new();
        for (face, file) in [
            (Face::Fell, "IMFeENrm28P.ttf"),
            (Face::SmallCaps, "IMFeENsc28P.ttf"),
            (Face::Body, "Alegreya-Regular.ttf"),
            (Face::Medium, "Alegreya-Medium.ttf"),
        ] {
            let bytes = Arc::new(fs::read(fonts.join(file)).map_err(|e| format!("{file}: {e}"))?);
            let font = Font::new(bytes.clone().into(), 0)
                .ok_or_else(|| format!("{file} is not a font"))?;
            letterings.insert(face, Lettering { font, bytes });
        }
        Ok(Printer {
            letterings,
            pages: Vec::new(),
        })
    }

    /// One glyph a letter at its plain width, so a line is as long as the sum of its letters.
    fn glyphs(&self, text: &str, face: Face) -> Result<Vec<KrillaGlyph>, String> {
        let font = FontFace::parse(&self.letterings[&face].bytes, 0).map_err(|e| e.to_string())?;
        let em = f32::from(font.units_per_em());
        text.char_indices()
            .map(|(at, letter)| {
                let id = font
                    .glyph_index(letter)
                    .ok_or_else(|| format!("The font has no {letter:?}: {text}"))?;
                Ok(KrillaGlyph {
                    glyph_id: GlyphId::new(u32::from(id.0)),
                    text_range: at..at + letter.len_utf8(),
                    x_advance: f32::from(font.glyph_hor_advance(id).unwrap_or(0)) / em,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    y_advance: 0.0,
                    location: None,
                })
            })
            .collect()
    }

    pub fn width(&self, text: &str, face: Face, size: f32) -> Result<f32, String> {
        let all = self.glyphs(text, face)?;
        Ok(all.iter().map(|g| g.x_advance).sum::<f32>() * size)
    }

    pub fn page(&mut self, title: Option<&str>, key: Option<&str>) {
        self.pages.push(Leaf {
            title: title.map(|t| (t.into(), key.map(String::from))),
            ops: Vec::new(),
            links: Vec::new(),
        });
    }

    /// The number of the page being printed.
    pub fn number(&self) -> usize {
        self.pages.len()
    }

    fn put(&mut self, op: Op) -> Result<(), String> {
        let page = self.pages.last_mut().ok_or("No page is open")?;
        page.ops.push(op);
        Ok(())
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: &str) -> Result<(), String> {
        self.put(Op::Rect([x, y, w, h], fill.into()))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        face: Face,
        size: f32,
        fill: &str,
        align: Align,
    ) -> Result<(), String> {
        let glyphs = self.glyphs(text, face)?;
        let width = glyphs.iter().map(|g| g.x_advance).sum::<f32>() * size;
        let x = match align {
            Align::Left => x,
            Align::Centre => x - width / 2.0,
            Align::Right => x - width,
        };
        if x < 0.0 || x + width > WIDTH + 1.0 {
            return Err(format!(
                "Page {}: this line runs off the page: {text}",
                self.number()
            ));
        }
        self.put(Op::Text(x, y, face, size, text.into(), glyphs, fill.into()))
    }

    /// Wraps words to the width and returns where the next line would sit.
    #[allow(clippy::too_many_arguments)]
    pub fn para(
        &mut self,
        x: f32,
        mut y: f32,
        text: &str,
        width: f32,
        size: f32,
        face: Face,
        fill: &str,
    ) -> Result<f32, String> {
        let mut line = String::new();
        for word in text.split_whitespace() {
            let longer = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.width(&longer, face, size)? > width {
                self.text(x, y, &line, face, size, fill, Align::Left)?;
                y += size * 1.32;
                line = word.into();
            } else {
                line = longer;
            }
        }
        if !line.is_empty() {
            self.text(x, y, &line, face, size, fill, Align::Left)?;
            y += size * 1.32;
        }
        Ok(y)
    }

    /// Fits the picture inside the box, in its middle.
    pub fn picture(&mut self, image: &Image, x: f32, y: f32, w: f32, h: f32) -> Result<(), String> {
        let (iw, ih) = image.size();
        let scale = (w / iw as f32).min(h / ih as f32);
        let (pw, ph) = (iw as f32 * scale, ih as f32 * scale);
        let place = [x + (w - pw) / 2.0, y + (h - ph) / 2.0, pw, ph];
        self.put(Op::Picture(place, image.clone()))
    }

    pub fn link(&mut self, x: f32, y: f32, w: f32, h: f32, key: &str) -> Result<(), String> {
        let page = self.pages.last_mut().ok_or("No page is open")?;
        page.links.push(([x, y, w, h], key.into()));
        Ok(())
    }

    pub fn finish(self, title: &str, author: &str) -> Result<Vec<u8>, String> {
        let top = |page: usize| XyzDestination::new(page, Point::from_xy(0.0, 0.0));
        let named: HashMap<&str, usize> = self
            .pages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((p.title.as_ref()?.1.as_deref()?, i)))
            .collect();
        let mut document = Document::new();
        document.set_metadata(
            Metadata::new()
                .title(title.into())
                .authors(vec![author.into()])
                .language("en".into()),
        );
        let mut outline = Outline::new();
        for (index, leaf) in self.pages.iter().enumerate() {
            if let Some((name, _)) = &leaf.title {
                outline.push_child(OutlineNode::new(name.clone(), top(index)));
            }
            let settings = PageSettings::from_wh(WIDTH, HEIGHT).ok_or("page size")?;
            let mut page = document.start_page_with(settings);
            for (place, key) in &leaf.links {
                let target = *named
                    .get(key.as_str())
                    .ok_or_else(|| format!("No page is called {key}"))?;
                let target = Target::Destination(Destination::Xyz(top(target)));
                page.add_annotation(Annotation::new_link(
                    LinkAnnotation::new(area(*place)?, target),
                    None,
                ));
            }
            let mut surface = page.surface();
            for op in &leaf.ops {
                let fill = |hex: &str| -> Result<Option<Fill>, String> {
                    Ok(Some(Fill {
                        paint: colour(hex)?.into(),
                        ..Fill::default()
                    }))
                };
                match op {
                    Op::Rect(place, hex) => {
                        let mut path = PathBuilder::new();
                        path.push_rect(area(*place)?);
                        surface.set_fill(fill(hex)?);
                        surface.draw_path(&path.finish().ok_or("An empty shape")?);
                    }
                    Op::Text(x, y, face, size, text, glyphs, hex) => {
                        surface.set_fill(fill(hex)?);
                        let font = self.letterings[face].font.clone();
                        surface.draw_glyphs(
                            Point::from_xy(*x, *y),
                            glyphs,
                            font,
                            text,
                            *size,
                            false,
                        );
                    }
                    Op::Picture([x, y, w, h], image) => {
                        surface.push_transform(&Transform::from_translate(*x, *y));
                        let size = Size::from_wh(*w, *h).ok_or("An empty picture")?;
                        surface.draw_image(image.clone(), size);
                        surface.pop();
                    }
                }
            }
            surface.finish();
            page.finish();
        }
        document.set_outline(outline);
        document.finish().map_err(|e| format!("PDF: {e:?}"))
    }
}
