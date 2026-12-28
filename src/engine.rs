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
        match self.running.effect.next_frame(&mut self.running.ctx) {
            Some(frame) => Ok(frame),
            None => {
                self.running = build_effect(&self.input, &self.options, self.cols, self.rows)?;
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

fn build_effect(input: &str, options: &Options, cols: i32, rows: i32) -> Result<RunningEffect> {
    let mut rng = options
        .seed
        .map(Rng::seeded)
        .unwrap_or_else(Rng::from_entropy);
    let (name, command) = pick_effect(
        options.effect.as_deref(),
        &options.include_effects,
        &options.exclude_effects,
        &options.colors,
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

/// Sets every color option the effect has: gradients and lists get all of `colors`, a single color the first.
fn color_args(name: &str, colors: &[String]) -> Vec<String> {
    let mut args = Vec::new();
    if colors.is_empty() {
        return args;
    }
    let command = Cli::command();
    let Some(effect) = command.find_subcommand(name) else {
        return args;
    };
    for arg in effect.get_arguments() {
        let Some(option) = arg.get_long() else {
            continue;
        };
        if ["gradient-stops", "-colors", "-color-gradient", "-color"]
            .iter()
            .any(|end| option.ends_with(end))
        {
            // The name doesn't say whether it takes a list: swarm's `--base-color` does.
            let takes_list = arg.get_num_args().is_some_and(|num| num.max_values() > 1);
            let count = if takes_list { colors.len() } else { 1 };
            args.push(format!("--{option}"));
            args.extend(colors[..count].iter().cloned());
        }
    }
    args
}

fn effect_by_name(name: &str, colors: &[String]) -> Result<ttfx::effects::EffectCommand> {
    let args = ["ttfx".to_owned(), name.to_owned()]
        .into_iter()
        .chain(color_args(name, colors));
    match Cli::try_parse_from(args) {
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
    colors: &[String],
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
    let command =
        effect_by_name(&name, colors).with_context(|| format!("selecting effect '{name}'"))?;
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
    use super::*;

    fn colors(list: &[&str]) -> Vec<String> {
        list.iter().map(|color| (*color).to_owned()).collect()
    }

    #[test]
    fn every_effect_takes_colors() {
        for name in effect_names() {
            for list in [colors(&["ff0000"]), colors(&["ff0000", "00ff00", "0000ff"])] {
                effect_by_name(&name, &list).unwrap();
            }
        }
    }

    /// An option is a color option when its defaults are colors, so one with a new name fails here.
    #[test]
    fn no_color_option_is_missed() {
        let is_color =
            |value: &str| value.len() == 6 && value.chars().all(|c| c.is_ascii_hexdigit());
        for name in effect_names() {
            let args = color_args(&name, &colors(&["ff0000"]));
            let command = Cli::command();
            for arg in command.find_subcommand(&name).unwrap().get_arguments() {
                let defaults = arg.get_default_values();
                if !defaults.is_empty() && defaults.iter().all(|v| is_color(&v.to_string_lossy())) {
                    let option = format!("--{}", arg.get_long().unwrap());
                    assert!(args.contains(&option), "{name} {option}");
                }
            }
        }
    }

    /// Tries each option with three colors to see if it takes a list, so its name doesn't matter.
    #[test]
    fn color_lists_get_every_color() {
        let list = colors(&["ff0000", "00ff00", "0000ff"]);
        for name in effect_names() {
            let args = color_args(&name, &list);
            for (at, option) in args.iter().enumerate().filter(|(_, a)| a.starts_with("--")) {
                let given = args[at + 1..]
                    .iter()
                    .take_while(|arg| !arg.starts_with("--"))
                    .count();
                let parsed = ["ttfx", &name, option]
                    .into_iter()
                    .chain(list.iter().map(String::as_str));
                let expected = if Cli::try_parse_from(parsed).is_ok() {
                    list.len()
                } else {
                    1
                };
                assert_eq!(given, expected, "{name} {option}");
            }
        }
    }

    #[test]
    fn a_bad_color_is_an_error() {
        assert!(effect_by_name("wipe", &colors(&["not-a-color"])).is_err());
    }

    #[test]
    fn colors_replace_the_effects_own() {
        let only_red = |name: &str, list: Vec<String>| {
            let options = Options {
                effect: Some(name.into()),
                seed: Some(1),
                colors: list,
                ..Options::default()
            };
            let mut animation = Animation::new("some text".into(), options, 20, 5).unwrap();
            let mut drawn = Vec::new();
            for _ in 0..60 {
                animation.advance().unwrap();
                drawn.extend(
                    animation
                        .cells()
                        .iter()
                        .filter(|cell| cell.ch != ' ')
                        .copied(),
                );
            }
            assert!(!drawn.is_empty());
            drawn.iter().all(|cell| cell.fg[1..] == [0, 0])
        };
        // One with a gradient, one with a list, one with single colors.
        for name in ["wipe", "rain", "matrix"] {
            assert!(only_red(name, colors(&["ff0000"])), "{name}");
            assert!(!only_red(name, Vec::new()), "{name}");
        }
    }
}
