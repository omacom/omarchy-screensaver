use anyhow::{Context, Result, anyhow, bail};
use clap::{CommandFactory, Parser};
use ttfx::{
    cli::Cli,
    engine::{
        canvas::Anchor,
        ctx::{Clock, EngineCtx},
        effect::Effect,
        terminal::TerminalConfig,
    },
    utils::rng::Rng,
};

use crate::{
    options::Options,
    vt::{self, Cell},
};

struct RunningEffect {
    ctx: EngineCtx,
    effect: Box<dyn Effect>,
    name: String,
}

pub struct Animation {
    input: String,
    options: Options,
    running: RunningEffect,
    cells: Vec<Cell>,
    pending_frame: Option<String>,
    cols: i32,
    rows: i32,
}

impl Animation {
    /// `avoid` names effects to skip in a random pick, such as those other outputs are showing.
    pub fn new(
        input: String,
        options: Options,
        cols: i32,
        rows: i32,
        avoid: &[&str],
    ) -> Result<Self> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let running = build_effect(&input, &options, cols, rows, avoid)?;
        Ok(Self {
            input,
            options,
            running,
            cells: vec![Cell::default(); cols as usize * rows as usize],
            pending_frame: None,
            cols,
            rows,
        })
    }

    /// `avoid` is called only when an effect is picked, so callers can gather the names lazily.
    pub fn resize<'a>(
        &mut self,
        cols: i32,
        rows: i32,
        avoid: impl FnOnce() -> Vec<&'a str>,
    ) -> Result<()> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        if (cols, rows) == (self.cols, self.rows) {
            return Ok(());
        }
        self.cols = cols;
        self.rows = rows;
        self.cells
            .resize(cols as usize * rows as usize, Cell::default());
        self.pending_frame = None;
        self.running = build_effect(&self.input, &self.options, cols, rows, &avoid())?;
        Ok(())
    }

    /// Advances and rasterizes exactly one ttfx simulation frame.
    /// Returns whether the resulting cell grid changed.
    pub fn advance<'a>(&mut self, avoid: impl FnOnce() -> Vec<&'a str>) -> Result<bool> {
        self.advance_deferred(avoid)?;
        self.rasterize_pending()
    }

    /// Advances the simulation while deferring VT parsing until presentation.
    /// An effect that ends is followed by a new pick, which skips the effects `avoid` returns.
    pub fn advance_deferred<'a>(&mut self, avoid: impl FnOnce() -> Vec<&'a str>) -> Result<()> {
        self.pending_frame = Some(self.next_frame(avoid)?);
        Ok(())
    }

    /// Rasterizes the latest deferred frame, if any.
    pub fn rasterize_pending(&mut self) -> Result<bool> {
        let Some(frame) = self.pending_frame.take() else {
            return Ok(false);
        };
        vt::raster(frame.as_bytes(), &mut self.cells, self.cols, self.rows)
            .map_err(anyhow::Error::msg)
    }

    fn next_frame<'a>(&mut self, avoid: impl FnOnce() -> Vec<&'a str>) -> Result<String> {
        match self.running.effect.next_frame(&mut self.running.ctx) {
            Some(frame) => Ok(frame),
            None => {
                self.running =
                    build_effect(&self.input, &self.options, self.cols, self.rows, &avoid())?;
                self.running
                    .effect
                    .next_frame(&mut self.running.ctx)
                    .ok_or_else(|| anyhow!("ttfx effect '{}' produced no frame", self.running.name))
            }
        }
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    pub fn cols(&self) -> i32 {
        self.cols
    }

    pub fn rows(&self) -> i32 {
        self.rows
    }

    pub fn effect_name(&self) -> &str {
        &self.running.name
    }
}

fn build_effect(
    input: &str,
    options: &Options,
    cols: i32,
    rows: i32,
    avoid: &[&str],
) -> Result<RunningEffect> {
    let mut rng = options
        .seed
        .map(Rng::seeded)
        .unwrap_or_else(Rng::from_entropy);
    let (name, command) = pick_effect(
        options.effect.as_deref(),
        &options.include_effects,
        &options.exclude_effects,
        avoid,
        &mut rng,
    )?;
    let config = terminal_config(options, cols, rows);
    let clock = Clock::virtual_with_frame_rate(config.frame_rate);
    let mut ctx = EngineCtx::new(input, config, rng, clock)
        .map_err(|error| anyhow!("EngineCtx::new: {error}"))?;
    let mut effect = command.build_effect();
    effect
        .build(&mut ctx)
        .map_err(|error| anyhow!("effect.build: {error}"))?;
    Ok(RunningEffect { ctx, effect, name })
}

pub(crate) fn effect_names() -> Vec<String> {
    Cli::command()
        .get_subcommands()
        .map(|command| command.get_name().to_owned())
        .collect()
}

fn effect_by_name(name: &str) -> Result<ttfx::effects::EffectCommand> {
    match Cli::try_parse_from(["ttfx", name]) {
        Ok(Cli {
            effect: Some(effect),
            ..
        }) => Ok(effect),
        Ok(_) => bail!("no effect in parse of '{name}'"),
        Err(error) => bail!("unknown effect '{name}': {error}"),
    }
}

fn pick_effect(
    requested: Option<&str>,
    include: &[String],
    exclude: &[String],
    avoid: &[&str],
    rng: &mut Rng,
) -> Result<(String, ttfx::effects::EffectCommand)> {
    let all = effect_names();
    if all.is_empty() {
        bail!("ttfx has no effects");
    }
    let name = match requested {
        None | Some("") | Some("random") => {
            for item in include {
                if !all.contains(item) {
                    bail!("unknown effect in --include-effects: '{item}'");
                }
            }
            for item in exclude {
                if !all.contains(item) {
                    bail!("unknown effect in --exclude-effects: '{item}'");
                }
            }
            let mut names = all;
            if !include.is_empty() {
                names.retain(|name| include.contains(name));
            }
            names.retain(|name| !exclude.contains(name));
            if names.is_empty() {
                bail!("no effects left after include/exclude");
            }
            // Avoiding is a preference: with too few effects left, repeats are allowed.
            if names.iter().any(|name| !avoid.contains(&name.as_str())) {
                names.retain(|name| !avoid.contains(&name.as_str()));
            }
            names[rng.choice_index(names.len())].clone()
        }
        Some(name) => {
            if !all.iter().any(|available| available == name) {
                bail!("unknown effect '{name}' (have: {})", all.join(", "));
            }
            name.to_owned()
        }
    };
    let command = effect_by_name(&name).with_context(|| format!("selecting effect '{name}'"))?;
    Ok((name, command))
}

/// ttfx steps and the overlay redraws at this rate.
pub const FRAME_RATE: u32 = 120;

fn terminal_config(options: &Options, cols: i32, rows: i32) -> TerminalConfig {
    TerminalConfig {
        frame_rate: i64::from(FRAME_RATE),
        canvas_width: i64::from(if options.canvas_width > 0 {
            options.canvas_width
        } else {
            cols
        }),
        canvas_height: i64::from(if options.canvas_height > 0 {
            options.canvas_height
        } else {
            rows
        }),
        ignore_terminal_dimensions: true,
        reuse_canvas: options.reuse_canvas,
        no_eol: options.no_eol,
        no_restore_cursor: options.no_restore_cursor,
        anchor_canvas: Anchor::parse(&options.anchor_canvas).unwrap_or(Anchor::C),
        anchor_text: Anchor::parse(&options.anchor_text).unwrap_or(Anchor::C),
        ..TerminalConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{effect_names, pick_effect};
    use ttfx::utils::rng::Rng;

    fn pick(include: &[&str], avoid: &[&str], seed: u64) -> String {
        let include: Vec<String> = include.iter().map(|name| (*name).to_owned()).collect();
        pick_effect(None, &include, &[], avoid, &mut Rng::seeded(seed))
            .expect("pick effect")
            .0
    }

    #[test]
    fn random_pick_skips_effects_other_outputs_show() {
        for seed in 0..64 {
            let name = pick(&["beams", "decrypt", "matrix"], &["beams", "matrix"], seed);
            assert_eq!(name, "decrypt");
        }
    }

    #[test]
    fn random_pick_repeats_when_avoiding_leaves_nothing() {
        assert_eq!(pick(&["matrix"], &["matrix"], 1), "matrix");
    }

    #[test]
    fn pinned_effect_ignores_avoid() {
        let (name, _) = pick_effect(Some("matrix"), &[], &[], &["matrix"], &mut Rng::seeded(1))
            .expect("pick effect");
        assert_eq!(name, "matrix");
        assert!(effect_names().contains(&name));
    }
}
