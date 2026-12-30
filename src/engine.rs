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
    options::{self, Options},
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
    pub fn new(input: String, options: Options, cols: i32, rows: i32) -> Result<Self> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let running = build_effect(&input, &options, cols, rows)?;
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

    pub fn resize(&mut self, cols: i32, rows: i32) -> Result<()> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        if (cols, rows) == (self.cols, self.rows) {
            return Ok(());
        }
        self.cols = cols;
        self.rows = rows;
        self.cells
            .resize(cols as usize * rows as usize, Cell::default());
        self.pending_frame = None;
        self.running = build_effect(&self.input, &self.options, cols, rows)?;
        Ok(())
    }

    /// Advances and rasterizes exactly one ttfx simulation frame.
    /// Returns whether the resulting cell grid changed.
    pub fn advance(&mut self) -> Result<bool> {
        self.advance_deferred()?;
        self.rasterize_pending()
    }

    /// Advances the simulation while deferring VT parsing until presentation.
    pub fn advance_deferred(&mut self) -> Result<()> {
        self.pending_frame = Some(self.next_frame()?);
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

    fn next_frame(&mut self) -> Result<String> {
        if let Some(frame) = self.running.effect.next_frame(&mut self.running.ctx) {
            return Ok(frame);
        }
        if let Some(fresh) = options::reload_input(&self.options)
            && fresh != self.input
            && let Ok((running, frame)) = start_effect(&fresh, &self.options, self.cols, self.rows)
        {
            self.input = fresh;
            self.running = running;
            return Ok(frame);
        }
        let (running, frame) = start_effect(&self.input, &self.options, self.cols, self.rows)?;
        self.running = running;
        Ok(frame)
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

fn start_effect(
    input: &str,
    options: &Options,
    cols: i32,
    rows: i32,
) -> Result<(RunningEffect, String)> {
    let mut running = build_effect(input, options, cols, rows)?;
    let frame = running
        .effect
        .next_frame(&mut running.ctx)
        .ok_or_else(|| anyhow!("ttfx effect '{}' produced no frame", running.name))?;
    Ok((running, frame))
}

fn build_effect(input: &str, options: &Options, cols: i32, rows: i32) -> Result<RunningEffect> {
    let mut rng = options
        .seed
        .map(Rng::seeded)
        .unwrap_or_else(Rng::from_entropy);
    let (name, command) = pick_effect(
        options.effect.as_deref(),
        &options.include_effects,
        &options.exclude_effects,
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
    use std::{
        env, fs,
        path::PathBuf,
        process,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::Animation;
    use crate::options::{self, Options};

    struct TempInput {
        path: PathBuf,
    }

    impl TempInput {
        fn new(contents: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!(
                "omarchy-screensaver-test-{}-{id}.txt",
                process::id()
            ));
            fs::write(&path, contents).unwrap();
            Self { path }
        }
    }

    impl Drop for TempInput {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    fn grid_text(animation: &Animation) -> String {
        animation
            .cells()
            .chunks(animation.cols() as usize)
            .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn finish_effect(animation: &mut Animation) {
        for _ in 0..10_000 {
            if animation
                .running
                .effect
                .next_frame(&mut animation.running.ctx)
                .is_none()
            {
                return;
            }
        }
        panic!("effect did not complete within 10000 frames");
    }

    fn run_until_text(animation: &mut Animation, expected: &str) -> String {
        for _ in 0..10_000 {
            animation.advance().unwrap();
            let text = grid_text(animation);
            if text.contains(expected) {
                return text;
            }
        }
        panic!(
            "grid never showed '{expected}'; last grid:\n{}",
            grid_text(animation)
        );
    }

    #[test]
    fn reloads_updated_input_between_effects() {
        let file = TempInput::new("FIRST BANNER\nSECOND LINE");
        let options = Options {
            input_path: Some(file.path.clone()),
            effect: Some("print".into()),
            seed: Some(1),
            ..Options::default()
        };
        let input = options::load_input(&options).unwrap();
        let mut animation = Animation::new(input, options, 32, 8).unwrap();

        // Update the file before the first effect finishes; the current effect
        // continues with the original text until it completes.
        fs::write(&file.path, "NEXT").unwrap();
        let first = run_until_text(&mut animation, "SECOND LINE");
        assert!(first.contains("FIRST BANNER"));

        // Once the effect completes, the next cycle picks up the updated text
        // and leaves no characters behind from the larger previous canvas.
        finish_effect(&mut animation);
        let second = run_until_text(&mut animation, "NEXT");
        assert!(!second.contains("FIRST"));
        assert!(!second.contains("SECOND"));
    }

    #[test]
    fn keeps_previous_input_when_reload_file_is_unavailable() {
        let file = TempInput::new("STEADY");
        let options = Options {
            input_path: Some(file.path.clone()),
            effect: Some("print".into()),
            seed: Some(1),
            ..Options::default()
        };
        let input = options::load_input(&options).unwrap();
        let mut animation = Animation::new(input, options, 32, 8).unwrap();

        // Empty file mid-write keeps the last good text.
        fs::write(&file.path, "").unwrap();
        finish_effect(&mut animation);
        run_until_text(&mut animation, "STEADY");

        // Invalid UTF-8 keeps the last good text.
        fs::write(&file.path, [0xff, 0xfe]).unwrap();
        finish_effect(&mut animation);
        run_until_text(&mut animation, "STEADY");

        // Missing file keeps the last good text.
        fs::remove_file(&file.path).unwrap();
        finish_effect(&mut animation);
        run_until_text(&mut animation, "STEADY");

        // Writing valid text again resumes reloading on the next cycle.
        fs::write(&file.path, "RECOVERED").unwrap();
        finish_effect(&mut animation);
        let recovered = run_until_text(&mut animation, "RECOVERED");
        assert!(!recovered.contains("STEADY"));
    }
}
