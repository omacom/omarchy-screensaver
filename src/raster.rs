use std::{collections::HashMap, env, fs, path::PathBuf, process::Command};

use anyhow::{Context, Result, anyhow};
use fontdue::{Font, FontSettings, Metrics};

use crate::vt::Cell;

const FONT_PX: f32 = 24.0; // Qt's 18 pt terminal font at the standard 96 DPI.

struct Glyph {
    metrics: Metrics,
    coverage: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Damage {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy)]
pub(crate) struct FrameGeometry {
    pub buffer_size: (i32, i32),
    pub grid: (i32, i32),
    pub scale: i32,
}

pub struct Rasterizer {
    font: Font,
    glyphs: HashMap<(char, i32), Glyph>,
    damage: Vec<Damage>,
    cell_width: i32,
    cell_height: i32,
    ascent: i32,
}

impl Rasterizer {
    pub fn load() -> Result<Self> {
        let path = resolve_monospace_font()?;
        let data = fs::read(&path)
            .with_context(|| format!("cannot read monospace font {}", path.display()))?;
        let font = Font::from_bytes(
            data,
            FontSettings {
                scale: FONT_PX,
                load_substitutions: false,
                ..FontSettings::default()
            },
        )
        .map_err(|error| anyhow!("cannot parse monospace font {}: {error}", path.display()))?;
        let line = font
            .horizontal_line_metrics(FONT_PX)
            .context("selected font has no horizontal metrics")?;
        let cell_width = font.metrics('M', FONT_PX).advance_width.round().max(1.0) as i32;
        let cell_height = line.new_line_size.ceil().max(1.0) as i32;
        let ascent = line.ascent.ceil() as i32;
        Ok(Self {
            font,
            glyphs: HashMap::new(),
            damage: Vec::new(),
            cell_width,
            cell_height,
            ascent,
        })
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
        let scale = scale.max(1);
        let cell_width = self.cell_width * scale;
        let cell_height = self.cell_height * scale;
        let origin_x = (width - cols * cell_width) / 2;
        let origin_y = (height - rows * cell_height) / 2;
        for row in 0..rows {
            let y = origin_y + row * cell_height;
            let row_offset = row as usize * cols as usize;
            for col in 0..cols {
                let x = origin_x + col * cell_width;
                let cell = cells[row_offset + col as usize];
                self.draw_cell(
                    pixels,
                    width,
                    height,
                    x,
                    y,
                    cell_width,
                    cell_height,
                    scale,
                    cell,
                    false,
                );
            }
        }
        Ok(())
    }

    pub(crate) fn render_full(
        &mut self,
        pixels: &mut [u8],
        geometry: FrameGeometry,
        cells: &[Cell],
    ) -> Result<&[Damage]> {
        let (width, height) = geometry.buffer_size;
        let (cols, rows) = geometry.grid;
        self.render(pixels, width, height, cells, cols, rows, geometry.scale)?;
        self.damage.clear();
        if width > 0 && height > 0 {
            self.damage.push(Damage {
                x: 0,
                y: 0,
                width,
                height,
            });
        }
        Ok(&self.damage)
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
    ) -> Result<&[Damage]> {
        let geometry = FrameGeometry {
            buffer_size: (width, height),
            grid: (cols, rows),
            scale,
        };
        self.render_buffer_delta(pixels, geometry, cells, previous, None)
    }

    pub(crate) fn render_buffer_delta(
        &mut self,
        pixels: &mut [u8],
        geometry: FrameGeometry,
        cells: &[Cell],
        buffer_cells: &[Cell],
        displayed: Option<&[Cell]>,
    ) -> Result<&[Damage]> {
        let FrameGeometry {
            buffer_size: (width, height),
            grid: (cols, rows),
            scale,
        } = geometry;
        validate_target(pixels, width, height, cells, cols, rows)?;
        let count = cols.max(0) as usize * rows.max(0) as usize;
        if buffer_cells.len() < count {
            return Err(anyhow!("previous cell buffer is smaller than the frame"));
        }
        if displayed.is_some_and(|frame| frame.len() < count) {
            return Err(anyhow!("displayed cell buffer is smaller than the frame"));
        }

        // Glyphs are clipped to their terminal cell, so only changed cells need repainting
        // and tight per-row runs describe the exact damaged region.
        self.damage.clear();
        let scale = scale.max(1);
        let cell_width = self.cell_width * scale;
        let cell_height = self.cell_height * scale;
        let origin_x = (width - cols * cell_width) / 2;
        let origin_y = (height - rows * cell_height) / 2;

        for row in 0..rows {
            let y = origin_y + row * cell_height;
            let y0 = y.clamp(0, height);
            let y1 = (y + cell_height).clamp(0, height);
            let row_offset = row as usize * cols as usize;
            let mut run_start: Option<i32> = None;

            for col in 0..cols {
                let index = row_offset + col as usize;
                let cell = cells[index];
                let buffer_dirty = cell != buffer_cells[index];
                if buffer_dirty && y1 > y0 {
                    let x = origin_x + col * cell_width;
                    self.draw_cell(
                        pixels,
                        width,
                        height,
                        x,
                        y,
                        cell_width,
                        cell_height,
                        scale,
                        cell,
                        true,
                    );
                }
                let screen_dirty =
                    buffer_dirty || displayed.is_some_and(|front| cell != front[index]);
                if screen_dirty {
                    run_start.get_or_insert(col);
                } else if let Some(start) = run_start.take() {
                    let x0 = (origin_x + start * cell_width).clamp(0, width);
                    let x1 = (origin_x + col * cell_width).clamp(0, width);
                    push_damage(&mut self.damage, x0, x1, y0, y1);
                }
            }
            if let Some(start) = run_start {
                let x0 = (origin_x + start * cell_width).clamp(0, width);
                let x1 = (origin_x + cols * cell_width).clamp(0, width);
                push_damage(&mut self.damage, x0, x1, y0, y1);
            }
        }
        Ok(&self.damage)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cell(
        &mut self,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        x: i32,
        y: i32,
        cell_width: i32,
        cell_height: i32,
        scale: i32,
        cell: Cell,
        clear_black_bg: bool,
    ) {
        if clear_black_bg || cell.bg != [0; 3] {
            fill_rect(
                pixels,
                width,
                height,
                x,
                y,
                cell_width,
                cell_height,
                cell.bg,
                255,
            );
        }
        if cell.ch == ' ' || cell.ch == '\0' {
            return;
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
                255,
            );
            return;
        }
        let key = (cell.ch, scale);
        let font = &self.font;
        let glyph = self.glyphs.entry(key).or_insert_with(|| {
            let (metrics, coverage) = font.rasterize(cell.ch, FONT_PX * scale as f32);
            Glyph { metrics, coverage }
        });
        let glyph_x = x + glyph.metrics.xmin;
        let baseline = y + self.ascent * scale;
        let glyph_y = baseline - glyph.metrics.ymin - glyph.metrics.height as i32;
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
            255,
        );
    }
}
fn push_damage(damage: &mut Vec<Damage>, x0: i32, x1: i32, y0: i32, y1: i32) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let rect = Damage {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    };
    if let Some(last) = damage.last_mut()
        && last.x == rect.x
        && last.width == rect.width
        && last.y + last.height == rect.y
    {
        last.height += rect.height;
    } else {
        damage.push(rect);
    }
}

fn resolve_monospace_font() -> Result<PathBuf> {
    let mut candidates = vec![PathBuf::from(
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf",
    )];
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".local/share/fonts/JetBrainsMonoNerdFont-Regular.ttf"));
        candidates.push(home.join(".fonts/JetBrainsMonoNerdFont-Regular.ttf"));
    }
    if let Some(path) = candidates.into_iter().find(|path| path.is_file()) {
        return Ok(path);
    }
    let output = Command::new("fc-match")
        .args([
            "-f",
            "%{file}\n",
            "JetBrainsMono Nerd Font,JetBrains Mono,monospace:style=Regular",
        ])
        .output()
        .context("cannot locate a monospace font: fc-match failed")?;
    let path = PathBuf::from(
        String::from_utf8(output.stdout)
            .context("fc-match returned a non-UTF-8 font path")?
            .lines()
            .next()
            .unwrap_or_default(),
    );
    if !output.status.success() || !path.is_file() {
        return Err(anyhow!("fc-match did not return a readable monospace font"));
    }
    Ok(path)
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
    for glyph_y in 0..glyph.metrics.height as i32 {
        let target_y = y + glyph_y;
        if !(0..height).contains(&target_y) || !(clip_y..clip_y + clip_height).contains(&target_y) {
            continue;
        }
        for glyph_x in 0..glyph.metrics.width as i32 {
            let target_x = x + glyph_x;
            if !(0..width).contains(&target_x) || !(clip_x..clip_x + clip_width).contains(&target_x)
            {
                continue;
            }
            let coverage =
                glyph.coverage[glyph_y as usize * glyph.metrics.width + glyph_x as usize];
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
    fn delta_emits_tight_damage_and_matches_full_render() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let (cols, rows) = (20, 10);
        let (cell_w, cell_h) = (rasterizer.cell_width, rasterizer.cell_height);
        let (width, height) = (cols * cell_w, rows * cell_h);
        let blank = Cell::default();
        let mut prev = vec![blank; (cols * rows) as usize];
        prev[5 * cols as usize + 10] = Cell {
            ch: 'A',
            fg: [100, 200, 250],
            bg: [10, 20, 30],
        };
        prev[0] = Cell {
            ch: 'X',
            fg: [220, 220, 220],
            bg: [40, 0, 0],
        };
        let mut next = prev.clone();
        next[0] = blank;
        next[(rows - 1) as usize * cols as usize + (cols - 1) as usize] = Cell {
            ch: 'Z',
            fg: [0, 255, 0],
            bg: [5, 5, 5],
        };

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let mut oracle = vec![0u8; (width * height * 4) as usize];
        rasterizer
            .render(&mut pixels, width, height, &prev, cols, rows, 1)
            .unwrap();
        let damage = rasterizer
            .render_delta(&mut pixels, width, height, &next, &prev, cols, rows, 1)
            .unwrap()
            .to_vec();
        rasterizer
            .render(&mut oracle, width, height, &next, cols, rows, 1)
            .unwrap();

        assert_eq!(pixels, oracle);
        assert_eq!(
            damage,
            vec![
                Damage {
                    x: 0,
                    y: 0,
                    width: cell_w,
                    height: cell_h,
                },
                Damage {
                    x: (cols - 1) * cell_w,
                    y: (rows - 1) * cell_h,
                    width: cell_w,
                    height: cell_h,
                },
            ]
        );
    }

    #[test]
    fn delta_coalesces_vertical_block_damage() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let (cols, rows) = (10, 6);
        let (cell_w, cell_h) = (rasterizer.cell_width, rasterizer.cell_height);
        let (width, height) = (cols * cell_w, rows * cell_h);
        let blank = Cell::default();
        let prev = vec![blank; (cols * rows) as usize];
        let mut next = prev.clone();
        for row in 2..5 {
            for col in 3..6 {
                next[row * cols as usize + col] = Cell {
                    ch: '█',
                    fg: [10, 200, 30],
                    bg: [0; 3],
                };
            }
        }
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let mut oracle = vec![0u8; (width * height * 4) as usize];
        rasterizer
            .render(&mut pixels, width, height, &prev, cols, rows, 1)
            .unwrap();
        let damage = rasterizer
            .render_delta(&mut pixels, width, height, &next, &prev, cols, rows, 1)
            .unwrap()
            .to_vec();
        rasterizer
            .render(&mut oracle, width, height, &next, cols, rows, 1)
            .unwrap();

        assert_eq!(pixels, oracle);
        assert_eq!(
            damage,
            vec![Damage {
                x: 3 * cell_w,
                y: 2 * cell_h,
                width: 3 * cell_w,
                height: 3 * cell_h,
            }]
        );
    }

    #[test]
    fn swapping_buffers_repairs_stale_cells_and_damages_displayed_frame() {
        let Ok(mut rasterizer) = Rasterizer::load() else {
            eprintln!("no monospace font; skipping");
            return;
        };
        let blank = Cell::default();
        let block = Cell { ch: '█', ..blank };
        let next = [blank; 3];
        let displayed = [blank, blank, block];
        let (cell_w, cell_h) = (rasterizer.cell_width, rasterizer.cell_height);
        let (width, height) = (3 * cell_w, cell_h);
        let geometry = FrameGeometry {
            buffer_size: (width, height),
            grid: (3, 1),
            scale: 1,
        };
        let mut pixels = vec![0; (width * height * 4) as usize];
        let mut expected = pixels.clone();
        rasterizer
            .render(&mut expected, width, height, &next, 3, 1, 1)
            .unwrap();

        // Stale cell in col 0 and displayed cell in col 2 produce two tight rects (skipping col 1).
        let spare_stale = [block, blank, blank];
        rasterizer
            .render(&mut pixels, width, height, &spare_stale, 3, 1, 1)
            .unwrap();
        let damage = rasterizer
            .render_buffer_delta(&mut pixels, geometry, &next, &spare_stale, Some(&displayed))
            .unwrap()
            .to_vec();
        assert_eq!(
            damage,
            vec![
                Damage {
                    x: 0,
                    y: 0,
                    width: cell_w,
                    height: cell_h,
                },
                Damage {
                    x: 2 * cell_w,
                    y: 0,
                    width: cell_w,
                    height: cell_h,
                },
            ]
        );
        assert_eq!(pixels, expected);

        // Even when the spare already holds the next frame, col 2 must still be damaged.
        rasterizer
            .render(&mut pixels, width, height, &next, 3, 1, 1)
            .unwrap();
        let damage = rasterizer
            .render_buffer_delta(&mut pixels, geometry, &next, &next, Some(&displayed))
            .unwrap()
            .to_vec();
        assert_eq!(
            damage,
            vec![Damage {
                x: 2 * cell_w,
                y: 0,
                width: cell_w,
                height: cell_h,
            }]
        );
        assert_eq!(pixels, expected);
    }
}
