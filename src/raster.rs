use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::PathBuf,
    process::Command,
};

use ab_glyph_rasterizer::{Point, Rasterizer as OutlineRasterizer, point};
use anyhow::{Context, Result, anyhow};
use skrifa::{
    FontRef, GlyphId, MetadataProvider, Tag,
    instance::{Location, LocationRef, Size},
    outline::{OutlinePen, pen::ControlBoundsPen},
};

use crate::vt::Cell;

const FONT_PX: f32 = 24.0; // Qt's 18 pt terminal font at the standard 96 DPI.
const MONOSPACE_PATTERN: &str = "JetBrainsMono Nerd Font,JetBrains Mono,monospace:style=Regular";
const WEIGHT_AXIS: Tag = Tag::new(b"wght");
const REGULAR_WEIGHT: f32 = 400.0;

#[derive(Clone, Default, Debug, Eq, PartialEq)]
struct Glyph {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    coverage: Vec<u8>,
}

struct FontFace {
    data: Vec<u8>,
    face_index: u32,
    location: Location,
}

impl FontFace {
    fn load(path: &PathBuf, raw_index: u32) -> Result<Self> {
        let data =
            fs::read(path).with_context(|| format!("cannot read font {}", path.display()))?;
        // Fontconfig packs a 1-based VF named-instance index in the upper 16 bits
        // and the collection face index in the lower 16 bits.
        let (face_index, named_instance) = (raw_index & 0xffff, raw_index >> 16);
        let font = FontRef::from_index(&data, face_index)
            .map_err(|error| anyhow!("cannot parse font {}: {error}", path.display()))?;
        if font.metrics(Size::unscaled(), LocationRef::default()).units_per_em == 0 {
            return Err(anyhow!("font {} has zero units_per_em", path.display()));
        }
        let location = named_instance
            .checked_sub(1)
            .and_then(|i| font.named_instances().get(i as usize).map(|inst| inst.location()))
            .unwrap_or_else(|| font.axes().location([(WEIGHT_AXIS, REGULAR_WEIGHT)]));
        Ok(Self {
            data,
            face_index,
            location,
        })
    }

    fn font_ref(&self) -> FontRef<'_> {
        FontRef::from_index(&self.data, self.face_index).expect("validated font face")
    }

    fn glyph_index(&self, ch: char) -> Option<GlyphId> {
        self.font_ref()
            .charmap()
            .map(ch)
            .filter(|gid| gid.to_u32() != 0)
    }

    fn rasterize_glyph(&self, gid: GlyphId, px: f32, cell_width: i32, fit_cell: bool) -> Glyph {
        let font = self.font_ref();
        let location = LocationRef::from(&self.location);
        let (effective_px, scale_x, x_shift) = if fit_cell
            && let Some(advance) = font
                .glyph_metrics(Size::new(px), location)
                .advance_width(gid)
                .filter(|&advance| advance > 0.0)
        {
            let cell_w = cell_width.max(1) as f32;
            if advance > cell_w {
                (px * (cell_w / advance), 1.0, 0)
            } else {
                // Match near-cell-width fallbacks (e.g. 0.5 em half-width katakana) to the
                // ~0.6 em JetBrains Mono cell so they don't look cramped next to ASCII.
                let scale_x = if advance >= cell_w * 0.6 {
                    (cell_w / advance).min(1.2)
                } else {
                    1.0
                };
                (px, scale_x, ((cell_w - advance * scale_x) * 0.5).round() as i32)
            }
        } else {
            (px, 1.0, 0)
        };

        let Some(outline) = font.outline_glyphs().get(gid) else {
            return Glyph::default();
        };
        let settings = (Size::new(effective_px), location);
        let mut bounds = ControlBoundsPen::new();
        let _ = outline.draw(settings, &mut bounds);
        let Some(bb) = bounds.bounding_box() else {
            return Glyph::default();
        };
        let (px_min_x, px_max_x) = ((bb.x_min * scale_x).floor() as i32, (bb.x_max * scale_x).ceil() as i32);
        let (px_min_y, px_max_y) = (bb.y_min.floor() as i32, bb.y_max.ceil() as i32);
        let (width, height) = ((px_max_x - px_min_x).max(0) as usize, (px_max_y - px_min_y).max(0) as usize);
        if width == 0 || height == 0 {
            return Glyph::default();
        }
        let mut pen = RasterPen {
            raster: OutlineRasterizer::new(width, height),
            scale_x,
            origin_x: px_min_x as f32,
            top_y: px_max_y as f32,
            start: point(0.0, 0.0),
            last: point(0.0, 0.0),
        };
        let _ = outline.draw(settings, &mut pen);
        let mut coverage = vec![0u8; width * height];
        pen.raster.for_each_pixel(|i, alpha| {
            coverage[i] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        });
        Glyph {
            xmin: px_min_x + x_shift,
            ymin: px_min_y,
            width,
            height,
            coverage,
        }
    }
}

struct RasterPen {
    raster: OutlineRasterizer,
    scale_x: f32,
    origin_x: f32,
    top_y: f32,
    start: Point,
    last: Point,
}

impl RasterPen {
    fn map(&self, x: f32, y: f32) -> Point {
        point(x * self.scale_x - self.origin_x, self.top_y - y)
    }
}

impl OutlinePen for RasterPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.map(x, y);
        self.last = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.raster.draw_line(self.last, p);
        self.last = p;
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let p = self.map(x, y);
        self.raster.draw_quad(self.last, self.map(cx0, cy0), p);
        self.last = p;
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let p = self.map(x, y);
        self.raster
            .draw_cubic(self.last, self.map(cx0, cy0), self.map(cx1, cy1), p);
        self.last = p;
    }

    fn close(&mut self) {
        if self.last != self.start {
            self.raster.draw_line(self.last, self.start);
            self.last = self.start;
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Damage {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub struct Rasterizer {
    fonts: Vec<FontFace>,
    seen_fonts: HashSet<(PathBuf, u32)>,
    glyphs: HashMap<(char, i32), Glyph>,
    cell_width: i32,
    cell_height: i32,
    ascent: i32,
}

impl Rasterizer {
    pub fn load() -> Result<Self> {
        let (path, raw_index) = resolve_monospace_font()?;
        let primary = FontFace::load(&path, raw_index)?;
        let font = primary.font_ref();
        let location = LocationRef::from(&primary.location);
        let size = Size::new(FONT_PX);
        let metrics = font.metrics(size, location);
        let m_gid = font.charmap().map('M').unwrap_or(GlyphId::NOTDEF);
        let advance = font
            .glyph_metrics(size, location)
            .advance_width(m_gid)
            .unwrap_or(0.0);
        let cell_width = advance.round().max(1.0) as i32;
        let cell_height = (metrics.ascent - metrics.descent + metrics.leading)
            .ceil()
            .max(1.0) as i32;
        let ascent = metrics.ascent.ceil() as i32;
        Ok(Self {
            fonts: vec![primary],
            seen_fonts: HashSet::from([(path, raw_index)]),
            glyphs: HashMap::new(),
            cell_width,
            cell_height,
            ascent,
        })
    }

    fn glyph(&mut self, ch: char, scale: i32) -> &Glyph {
        let key = (ch, scale);
        if !self.glyphs.contains_key(&key) {
            let glyph = self.rasterize_char(ch, scale);
            self.glyphs.insert(key, glyph);
        }
        &self.glyphs[&key]
    }

    fn rasterize_char(&mut self, ch: char, scale: i32) -> Glyph {
        let (px, cell_width) = (FONT_PX * scale as f32, self.cell_width * scale);
        if let Some((i, gid)) = self
            .fonts
            .iter()
            .enumerate()
            .find_map(|(i, font)| font.glyph_index(ch).map(|gid| (i, gid)))
        {
            return self.fonts[i].rasterize_glyph(gid, px, cell_width, i > 0);
        }
        if let Some((path, raw_index)) = resolve_fallback_font(ch)
            && self.seen_fonts.insert((path.clone(), raw_index))
            && let Ok(font) = FontFace::load(&path, raw_index)
        {
            self.fonts.push(font);
            let fallback = self.fonts.last().expect("fallback pushed");
            if let Some(gid) = fallback.glyph_index(ch) {
                return fallback.rasterize_glyph(gid, px, cell_width, true);
            }
        }
        self.fonts[0].rasterize_glyph(GlyphId::NOTDEF, px, cell_width, false)
    }

    pub fn grid_size(&self, width: i32, height: i32, scale: i32) -> (i32, i32) {
        let scale = scale.max(1);
        (
            (width / (self.cell_width * scale)).max(1),
            (height / (self.cell_height * scale)).max(1),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        cells: &[Cell],
        cols: i32,
        rows: i32,
        scale: i32,
    ) -> Result<()> {
        validate_target(pixels, width, height, cells, cols, rows)?;
        fill_rect(pixels, width, height, 0, 0, width, height, [0; 3], 255);
        self.draw_region(
            pixels, width, height, cells, cols, rows, 255, scale, 0, cols, 0, rows,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_delta(
        &mut self,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        cells: &[Cell],
        previous: &[Cell],
        cols: i32,
        rows: i32,
        scale: i32,
    ) -> Result<Option<Damage>> {
        validate_target(pixels, width, height, cells, cols, rows)?;
        let count = cols.max(0) as usize * rows.max(0) as usize;
        if previous.len() < count {
            return Err(anyhow!("previous cell buffer is smaller than the frame"));
        }
        let (mut min_col, mut min_row) = (cols, rows);
        let (mut max_col, mut max_row) = (-1, -1);
        for row in 0..rows {
            for col in 0..cols {
                let index = row as usize * cols as usize + col as usize;
                if cells[index] != previous[index] {
                    min_col = min_col.min(col);
                    min_row = min_row.min(row);
                    max_col = max_col.max(col);
                    max_row = max_row.max(row);
                }
            }
        }
        if max_col < 0 {
            return Ok(None);
        }
        // Glyphs are clipped to their terminal cell, so the changed-cell
        // bounding box is sufficient and exactly reproducible.
        let col_start = min_col;
        let col_end = max_col + 1;
        let row_start = min_row;
        let row_end = max_row + 1;
        let scale = scale.max(1);
        let cell_width = self.cell_width * scale;
        let cell_height = self.cell_height * scale;
        let origin_x = (width - cols * cell_width) / 2;
        let origin_y = (height - rows * cell_height) / 2;
        let x0 = (origin_x + col_start * cell_width).clamp(0, width);
        let y0 = (origin_y + row_start * cell_height).clamp(0, height);
        let x1 = (origin_x + col_end * cell_width).clamp(0, width);
        let y1 = (origin_y + row_end * cell_height).clamp(0, height);
        if x1 <= x0 || y1 <= y0 {
            return Ok(None);
        }
        fill_rect(pixels, width, height, x0, y0, x1 - x0, y1 - y0, [0; 3], 255);
        self.draw_region(
            pixels, width, height, cells, cols, rows, 255, scale, col_start, col_end, row_start,
            row_end,
        );
        Ok(Some(Damage {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_region(
        &mut self,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        cells: &[Cell],
        cols: i32,
        rows: i32,
        alpha: u8,
        scale: i32,
        col_start: i32,
        col_end: i32,
        row_start: i32,
        row_end: i32,
    ) {
        let scale = scale.max(1);
        let cell_width = self.cell_width * scale;
        let cell_height = self.cell_height * scale;
        let origin_x = (width - cols * cell_width) / 2;
        let origin_y = (height - rows * cell_height) / 2;
        for row in row_start..row_end {
            for col in col_start..col_end {
                let cell = cells[row as usize * cols as usize + col as usize];
                let x = origin_x + col * cell_width;
                let y = origin_y + row * cell_height;
                if cell.bg != [0; 3] {
                    fill_rect(
                        pixels,
                        width,
                        height,
                        x,
                        y,
                        cell_width,
                        cell_height,
                        cell.bg,
                        alpha,
                    );
                }
                if cell.ch == ' ' || cell.ch == '\0' {
                    continue;
                }
                if let Some(block) = block_element(cell.ch) {
                    draw_block(
                        pixels,
                        width,
                        height,
                        x,
                        y,
                        cell_width,
                        cell_height,
                        block,
                        cell.fg,
                        cell.bg,
                        alpha,
                    );
                    continue;
                }
                let baseline = y + self.ascent * scale;
                let glyph = self.glyph(cell.ch, scale);
                let glyph_x = x + glyph.xmin;
                let glyph_y = baseline - glyph.ymin - glyph.height as i32;
                draw_glyph(
                    pixels,
                    width,
                    height,
                    glyph_x,
                    glyph_y,
                    x,
                    y,
                    cell_width,
                    cell_height,
                    glyph,
                    cell.fg,
                    cell.bg,
                    alpha,
                );
            }
        }
    }
}

fn resolve_monospace_font() -> Result<(PathBuf, u32)> {
    let mut candidates = vec![PathBuf::from(
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf",
    )];
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".local/share/fonts/JetBrainsMonoNerdFont-Regular.ttf"));
        candidates.push(home.join(".fonts/JetBrainsMonoNerdFont-Regular.ttf"));
    }
    if let Some(path) = candidates.into_iter().find(|path| path.is_file()) {
        return Ok((path, 0));
    }
    fc_match(MONOSPACE_PATTERN).context("cannot locate a monospace font via fc-match")
}

fn resolve_fallback_font(ch: char) -> Option<(PathBuf, u32)> {
    let pattern = format!("{MONOSPACE_PATTERN}:outline=true:charset={:x}", u32::from(ch));
    fc_match(&pattern).ok()
}

fn fc_match(pattern: &str) -> Result<(PathBuf, u32)> {
    let output = Command::new("fc-match")
        .args(["-f", "%{file}\t%{index}\n", pattern])
        .output()
        .context("fc-match failed")?;
    if !output.status.success() {
        return Err(anyhow!("fc-match exited with {}", output.status));
    }
    let stdout =
        String::from_utf8(output.stdout).context("fc-match returned a non-UTF-8 font path")?;
    let line = stdout
        .lines()
        .next()
        .ok_or_else(|| anyhow!("fc-match returned empty output"))?;
    let (file, raw_index) = line.split_once('\t').unwrap_or((line, "0"));
    let path = PathBuf::from(file);
    if !path.is_file() {
        return Err(anyhow!("fc-match did not return a readable font"));
    }
    let raw_index = raw_index.trim().parse::<u32>().unwrap_or(0);
    Ok((path, raw_index))
}

fn validate_target(
    pixels: &[u8],
    width: i32,
    height: i32,
    cells: &[Cell],
    cols: i32,
    rows: i32,
) -> Result<()> {
    let pixel_count = width.max(0) as usize * height.max(0) as usize * 4;
    let cell_count = cols.max(0) as usize * rows.max(0) as usize;
    if pixels.len() < pixel_count || cells.len() < cell_count {
        return Err(anyhow!("raster target is smaller than the frame"));
    }
    Ok(())
}

/// A block element, drawn as exact fractions of the cell the way terminals draw them: the font's
/// glyphs stop short of the line gap and leave a seam between rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Block {
    /// Rectangles as (left, top, right, bottom) in eighths of the cell.
    Rects(&'static [[i32; 4]]),
    /// The whole cell, with this many quarters of the foreground over the background.
    Shade(u16),
}

fn block_element(ch: char) -> Option<Block> {
    const UL: [i32; 4] = [0, 0, 4, 4];
    const UR: [i32; 4] = [4, 0, 8, 4];
    const LL: [i32; 4] = [0, 4, 4, 8];
    const LR: [i32; 4] = [4, 4, 8, 8];
    let rects: &'static [[i32; 4]] = match ch {
        '▀' => &[[0, 0, 8, 4]],
        '▁' => &[[0, 7, 8, 8]],
        '▂' => &[[0, 6, 8, 8]],
        '▃' => &[[0, 5, 8, 8]],
        '▄' => &[[0, 4, 8, 8]],
        '▅' => &[[0, 3, 8, 8]],
        '▆' => &[[0, 2, 8, 8]],
        '▇' => &[[0, 1, 8, 8]],
        '█' => &[[0, 0, 8, 8]],
        '▉' => &[[0, 0, 7, 8]],
        '▊' => &[[0, 0, 6, 8]],
        '▋' => &[[0, 0, 5, 8]],
        '▌' => &[[0, 0, 4, 8]],
        '▍' => &[[0, 0, 3, 8]],
        '▎' => &[[0, 0, 2, 8]],
        '▏' => &[[0, 0, 1, 8]],
        '▐' => &[[4, 0, 8, 8]],
        '░' => return Some(Block::Shade(1)),
        '▒' => return Some(Block::Shade(2)),
        '▓' => return Some(Block::Shade(3)),
        '▔' => &[[0, 0, 8, 1]],
        '▕' => &[[7, 0, 8, 8]],
        '▖' => &[LL],
        '▗' => &[LR],
        '▘' => &[UL],
        '▙' => &[UL, LL, LR],
        '▚' => &[UL, LR],
        '▛' => &[UL, UR, LL],
        '▜' => &[UL, UR, LR],
        '▝' => &[UR],
        '▞' => &[UR, LL],
        '▟' => &[UR, LL, LR],
        _ => return None,
    };
    Some(Block::Rects(rects))
}

#[allow(clippy::too_many_arguments)]
fn draw_block(
    pixels: &mut [u8],
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    cell_width: i32,
    cell_height: i32,
    block: Block,
    fg: [u8; 3],
    bg: [u8; 3],
    alpha: u8,
) {
    match block {
        Block::Rects(rects) => {
            for [left, top, right, bottom] in rects {
                // Edges snap to the same pixels in neighbouring cells, so blocks meet without a seam.
                let x0 = x + cell_width * left / 8;
                let y0 = y + cell_height * top / 8;
                let x1 = x + cell_width * right / 8;
                let y1 = y + cell_height * bottom / 8;
                fill_rect(pixels, width, height, x0, y0, x1 - x0, y1 - y0, fg, alpha);
            }
        }
        Block::Shade(quarters) => {
            let mix = |f: u8, b: u8| {
                ((u16::from(f) * quarters + u16::from(b) * (4 - quarters)) / 4) as u8
            };
            let rgb = [mix(fg[0], bg[0]), mix(fg[1], bg[1]), mix(fg[2], bg[2])];
            fill_rect(
                pixels,
                width,
                height,
                x,
                y,
                cell_width,
                cell_height,
                rgb,
                alpha,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(
    pixels: &mut [u8],
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    rect_width: i32,
    rect_height: i32,
    rgb: [u8; 3],
    alpha: u8,
) {
    let x0 = x.clamp(0, width);
    let y0 = y.clamp(0, height);
    let x1 = (x + rect_width).clamp(0, width);
    let y1 = (y + rect_height).clamp(0, height);
    let premultiplied = [
        multiply(rgb[2], alpha),
        multiply(rgb[1], alpha),
        multiply(rgb[0], alpha),
        alpha,
    ];
    let fill = |bytes: &mut [u8]| {
        // Vec and wl_shm storage are word-aligned; keep a byte fallback for the
        // generic slice contract.
        let (prefix, words, suffix) = unsafe { bytes.align_to_mut::<u32>() };
        if prefix.is_empty() && suffix.is_empty() {
            words.fill(u32::from_ne_bytes(premultiplied));
        } else {
            let (pixels, remainder) = bytes.as_chunks_mut::<4>();
            debug_assert!(remainder.is_empty());
            pixels.fill(premultiplied);
        }
    };
    if x0 == 0 && y0 == 0 && x1 == width && y1 == height {
        fill(&mut pixels[..width as usize * height as usize * 4]);
        return;
    }
    for row in y0..y1 {
        let start = (row as usize * width as usize + x0 as usize) * 4;
        let end = (row as usize * width as usize + x1 as usize) * 4;
        fill(&mut pixels[start..end]);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph(
    pixels: &mut [u8],
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    clip_x: i32,
    clip_y: i32,
    clip_width: i32,
    clip_height: i32,
    glyph: &Glyph,
    foreground: [u8; 3],
    background: [u8; 3],
    alpha: u8,
) {
    for glyph_y in 0..glyph.height as i32 {
        let target_y = y + glyph_y;
        if !(0..height).contains(&target_y) || !(clip_y..clip_y + clip_height).contains(&target_y) {
            continue;
        }
        for glyph_x in 0..glyph.width as i32 {
            let target_x = x + glyph_x;
            if !(0..width).contains(&target_x) || !(clip_x..clip_x + clip_width).contains(&target_x)
            {
                continue;
            }
            let coverage = glyph.coverage[glyph_y as usize * glyph.width + glyph_x as usize];
            if coverage == 0 {
                continue;
            }
            let mix = |foreground: u8, background: u8| {
                let value = u16::from(foreground) * u16::from(coverage)
                    + u16::from(background) * u16::from(255 - coverage);
                (value / 255) as u8
            };
            let rgb = [
                mix(foreground[0], background[0]),
                mix(foreground[1], background[1]),
                mix(foreground[2], background[2]),
            ];
            let offset = (target_y as usize * width as usize + target_x as usize) * 4;
            pixels[offset..offset + 4].copy_from_slice(&[
                multiply(rgb[2], alpha),
                multiply(rgb[1], alpha),
                multiply(rgb[0], alpha),
                alpha,
            ]);
        }
    }
}

fn multiply(color: u8, alpha: u8) -> u8 {
    (u16::from(color) * u16::from(alpha) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacked_full_blocks_leave_no_seam() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let fg = [200, 100, 50];
        let cell = Cell {
            ch: '█',
            fg,
            bg: [0; 3],
        };
        let (width, height) = (rasterizer.cell_width, rasterizer.cell_height * 2);
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        rasterizer
            .render(&mut pixels, width, height, &[cell, cell], 1, 2, 1)
            .unwrap();
        let expected = [fg[2], fg[1], fg[0], 255];
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(
                *pixel, expected,
                "pixel {index} of a 1x2 block column is not foreground"
            );
        }
    }

    #[test]
    fn a_lower_half_meets_the_upper_half_below_it() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let fg = [200, 100, 50];
        let lower = Cell {
            ch: '▄',
            fg,
            bg: [0; 3],
        };
        let upper = Cell {
            ch: '▀',
            fg,
            bg: [0; 3],
        };
        let (width, cell_height) = (rasterizer.cell_width, rasterizer.cell_height);
        let height = cell_height * 2;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        rasterizer
            .render(&mut pixels, width, height, &[lower, upper], 1, 2, 1)
            .unwrap();
        let (band_top, band_bottom) = (cell_height * 4 / 8, cell_height + cell_height * 4 / 8);
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let row = index as i32 / width;
            let expected = if (band_top..band_bottom).contains(&row) {
                [fg[2], fg[1], fg[0], 255]
            } else {
                [0, 0, 0, 255]
            };
            assert_eq!(
                *pixel, expected,
                "row {row} of a lower half over an upper half"
            );
        }
    }

    #[test]
    fn matrix_katakana_and_wide_fallbacks_render_cleanly() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let has_katakana = has_font_for(&rasterizer.fonts[0], 'ｱ');
        let has_wide = has_font_for(&rasterizer.fonts[0], 'ア');
        if !has_katakana {
            eprintln!("no katakana fallback font; skipping");
            return;
        }
        let notdef = rasterizer.fonts[0].rasterize_glyph(
            GlyphId::NOTDEF,
            FONT_PX,
            rasterizer.cell_width,
            false,
        );
        for ch in "ｦｱｳｴｵｶｷｹｺｻｼｽｾｿﾀﾂﾃﾅﾆﾇﾈﾊﾋﾎﾏﾐﾑﾒﾓﾔﾕﾗﾘﾜ".chars() {
            let glyph = rasterizer.glyph(ch, 1).clone();
            assert!(glyph.coverage.iter().any(|&a| a > 0), "empty '{ch}'");
            assert_ne!(glyph, notdef, "'{ch}' fell back to .notdef");
        }
        if has_wide {
            let wide = rasterizer.glyph('ア', 1).clone();
            assert!(wide.width > 0 && wide.width as i32 <= rasterizer.cell_width + 2);
        }
    }

    fn has_font_for(primary: &FontFace, ch: char) -> bool {
        primary.glyph_index(ch).is_some()
            || resolve_fallback_font(ch)
                .and_then(|(path, index)| FontFace::load(&path, index).ok())
                .is_some_and(|face| face.glyph_index(ch).is_some())
    }

    #[test]
    fn render_delta_matches_full_render_for_matrix_effect() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let (width, height, scale) = (640, 360, 1);
        let (cols, rows) = rasterizer.grid_size(width, height, scale);
        let options = crate::options::Options {
            effect: Some("matrix".into()),
            seed: Some(1),
            ..crate::options::Options::default()
        };
        let mut animation = crate::engine::Animation::new(
            include_str!("../assets/screensaver.txt").to_owned(),
            options,
            cols,
            rows,
        )
        .unwrap();
        let mut incremental = vec![0u8; width as usize * height as usize * 4];
        let mut oracle = vec![0u8; incremental.len()];
        let mut previous = Vec::new();
        for frame in 0..80 {
            animation.advance().unwrap();
            let current = animation.cells();
            if previous.len() == current.len() {
                rasterizer
                    .render_delta(&mut incremental, width, height, current, &previous, cols, rows, scale)
                    .unwrap();
            } else {
                rasterizer
                    .render(&mut incremental, width, height, current, cols, rows, scale)
                    .unwrap();
                previous.resize(current.len(), Cell::default());
            }
            rasterizer
                .render(&mut oracle, width, height, current, cols, rows, scale)
                .unwrap();
            assert_eq!(incremental, oracle, "frame {frame} diverged from full render");
            previous.copy_from_slice(current);
        }
    }
}
