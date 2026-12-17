use std::{
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM},
    flag,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::EventLoop,
        calloop_wayland_source::WaylandSource,
        protocols::wp::tablet::zv2::client::{
            zwp_tablet_manager_v2::ZwpTabletManagerV2, zwp_tablet_seat_v2::ZwpTabletSeatV2,
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{AxisScroll, PointerEvent, PointerEventKind, PointerHandler},
        touch::TouchHandler,
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface, wl_touch},
};

use crate::{
    dismiss::{Dismissal, Held},
    engine::{Animation, FRAME_RATE},
    launch::CursorGuard,
    options::Options,
    raster::{Damage, Rasterizer},
    tablet::TabletData,
    vt::Cell,
};

const NAMESPACE: &str = "org.omarchy.screensaver";

struct OutputSurface {
    output: wl_output::WlOutput,
    layer: LayerSurface,
    width: i32,
    height: i32,
    scale: i32,
    configured: bool,
    dirty: bool,
    frame_ready: bool,
    buffer: Option<Buffer>,
    buffer_size: (i32, i32),
    rendered_cells: Vec<Cell>,
    rendered_grid: (i32, i32),
    opaque_region: Option<(i32, i32)>,
    hidden: bool,
}

impl OutputSurface {
    fn matches(&self, surface: &wl_surface::WlSurface) -> bool {
        self.layer.wl_surface() == surface
    }
}

pub struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    surfaces: Vec<OutputSurface>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    tablet_manager: Option<ZwpTabletManagerV2>,
    tablet_seat: Option<ZwpTabletSeatV2>,
    last_pointer: Option<(f64, f64)>,
    pub(crate) dismissal: Dismissal,
    pub(crate) last_pen: Option<(f64, f64)>,
    rasterizer: Rasterizer,
    animation: Option<Animation>,
    input: String,
    options: Options,
    next_engine_tick: Instant,
    next_present: Instant,
    terminated: Arc<AtomicBool>,
    exit: bool,
    failure: Option<anyhow::Error>,
}

/// Installed before the cursor is hidden, so a signal at any point still runs the cursor guard.
pub fn termination_flag() -> Result<Arc<AtomicBool>> {
    let terminated = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP, SIGQUIT] {
        flag::register(signal, Arc::clone(&terminated)).context("installing signal handler")?;
    }
    Ok(terminated)
}

pub fn run(
    input: String,
    options: Options,
    terminated: Arc<AtomicBool>,
    cursor: &mut CursorGuard,
) -> Result<()> {
    let connection = Connection::connect_to_env().context("connecting to Wayland")?;
    let (globals, event_queue) =
        registry_queue_init(&connection).context("reading Wayland globals")?;
    let qh = event_queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new().context("creating event loop")?;
    WaylandSource::new(connection, event_queue)
        .insert(event_loop.handle())
        .context("registering Wayland event source")?;

    let compositor = CompositorState::bind(&globals, &qh).context("wl_compositor unavailable")?;
    let layer_shell = LayerShell::bind(&globals, &qh).context("wlr-layer-shell unavailable")?;
    let shm = Shm::bind(&globals, &qh).context("wl_shm unavailable")?;
    let pool = SlotPool::new(4, &shm).context("creating shared-memory pool")?;
    let now = Instant::now();
    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        pool,
        surfaces: Vec::new(),
        keyboard: None,
        pointer: None,
        touch: None,
        tablet_manager: globals.bind(&qh, 1..=1, TabletData).ok(),
        tablet_seat: None,
        last_pointer: None,
        dismissal: Dismissal::default(),
        last_pen: None,
        rasterizer: Rasterizer::load()?,
        animation: None,
        input,
        options,
        next_engine_tick: now,
        next_present: now,
        terminated,
        exit: false,
        failure: None,
    };

    while !app.exit {
        let now = Instant::now();
        let poll = Duration::from_millis(8);
        // The animation stops once dismissed, which leaves its next tick in the past.
        let timeout = if app.dismissal.woken() {
            poll
        } else {
            app.next_engine_tick
                .saturating_duration_since(now)
                .min(poll)
        };
        event_loop
            .dispatch(timeout, &mut app)
            .context("dispatching Wayland events")?;
        app.tick(&qh);
        if app.dismissal.woken() {
            cursor.restore();
        }
        if let Some(error) = app.failure.take() {
            return Err(error);
        }
    }
    Ok(())
}

impl App {
    fn add_output(&mut self, output: wl_output::WlOutput, qh: &QueueHandle<Self>) {
        if self.surfaces.iter().any(|surface| surface.output == output) {
            return;
        }
        let wl_surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Overlay,
            Some(NAMESPACE),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        self.surfaces.push(OutputSurface {
            output,
            layer,
            width: 1,
            height: 1,
            scale: 1,
            configured: false,
            dirty: true,
            frame_ready: true,
            buffer: None,
            buffer_size: (0, 0),
            rendered_cells: Vec::new(),
            rendered_grid: (0, 0),
            opaque_region: None,
            hidden: false,
        });
    }

    /// Shows the desktop at once while the overlay stays mapped to absorb the rest of the waking input.
    fn hide(&mut self) -> Result<()> {
        for surface in &mut self.surfaces {
            if !surface.configured || surface.hidden {
                continue;
            }
            let width = surface.width * surface.scale;
            let height = surface.height * surface.scale;
            let (buffer, canvas) = self
                .pool
                .create_buffer(width, height, width * 4, wl_shm::Format::Argb8888)
                .context("creating transparent buffer")?;
            canvas.fill(0);
            let wl_surface = surface.layer.wl_surface();
            buffer
                .attach_to(wl_surface)
                .context("attaching transparent buffer")?;
            wl_surface.set_opaque_region(None);
            wl_surface.damage_buffer(0, 0, width, height);
            surface.layer.commit();
            surface.buffer = Some(buffer);
            surface.hidden = true;
        }
        Ok(())
    }

    fn tick(&mut self, qh: &QueueHandle<Self>) {
        let now = Instant::now();
        // Omarchy's idle service sends SIGTERM on any activity, which can be input the overlay has yet to
        // see: a pen nearing the screen before it touches. A signal therefore absorbs like input does.
        if self.terminated.load(Ordering::Relaxed) {
            self.dismissal.wake(now);
        }
        if self.dismissal.woken() {
            // Every tick, as a display can appear or change size while the input is absorbed.
            if let Err(error) = self.hide() {
                self.failure = Some(error);
            }
            self.exit = self.dismissal.finished(now);
            return;
        }
        if let Err(error) = self.ensure_animation() {
            self.failure = Some(error);
            self.exit = true;
            return;
        }
        let frame_duration = Duration::from_secs_f64(1.0 / FRAME_RATE as f64);
        let mut catchup = 0;
        while now >= self.next_engine_tick && catchup < 8 {
            if let Some(animation) = &mut self.animation
                && let Err(error) = animation.advance_deferred()
            {
                self.failure = Some(error);
                self.exit = true;
                return;
            }
            self.next_engine_tick += frame_duration;
            catchup += 1;
        }
        if catchup == 8 && now >= self.next_engine_tick {
            self.next_engine_tick = now + frame_duration;
        }
        let presentation_ready = now >= self.next_present
            && self
                .surfaces
                .iter()
                .any(|surface| surface.configured && surface.frame_ready);
        let changed = if presentation_ready {
            match self
                .animation
                .as_mut()
                .expect("animation exists")
                .rasterize_pending()
            {
                Ok(changed) => changed,
                Err(error) => {
                    self.failure = Some(error);
                    self.exit = true;
                    return;
                }
            }
        } else {
            false
        };
        if changed {
            for surface in &mut self.surfaces {
                surface.dirty = true;
            }
        }
        self.present_dirty(qh, false);
    }

    fn ensure_animation(&mut self) -> Result<()> {
        let Some((cols, rows)) = self
            .surfaces
            .iter()
            .filter(|surface| surface.configured)
            .map(|surface| {
                let (width, height) = (
                    surface.width * surface.scale,
                    surface.height * surface.scale,
                );
                self.rasterizer.grid_size(width, height, surface.scale)
            })
            .max_by_key(|(cols, rows)| i64::from(*cols) * i64::from(*rows))
        else {
            return Ok(());
        };
        let cols = if self.options.cols > 0 {
            self.options.cols
        } else {
            cols
        };
        let rows = if self.options.rows > 0 {
            self.options.rows
        } else {
            rows
        };
        match &mut self.animation {
            Some(animation) => animation.resize(cols, rows)?,
            None => {
                let mut animation =
                    Animation::new(self.input.clone(), self.options.clone(), cols, rows)?;
                // The overlay is opaque from its first commit, so that commit needs the first frame on it.
                animation.advance()?;
                self.animation = Some(animation);
            }
        }
        Ok(())
    }

    fn present_dirty(&mut self, qh: &QueueHandle<Self>, force: bool) {
        let now = Instant::now();
        if self.dismissal.woken() || (!force && now < self.next_present) {
            return;
        }
        let Some(animation) = &self.animation else {
            return;
        };
        let (cells, cols, rows) = (animation.cells(), animation.cols(), animation.rows());
        let mut committed = false;
        for surface in &mut self.surfaces {
            if !surface.configured || !surface.dirty || !surface.frame_ready {
                continue;
            }
            match present_surface(
                &self.compositor,
                &mut self.pool,
                &mut self.rasterizer,
                surface,
                qh,
                cells,
                cols,
                rows,
            ) {
                Ok(did_commit) => committed |= did_commit,
                Err(error) => {
                    self.failure = Some(error);
                    self.exit = true;
                    return;
                }
            }
        }
        if committed {
            self.next_present = now + Duration::from_secs_f64(1.0 / FRAME_RATE as f64);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn present_surface(
    compositor: &CompositorState,
    pool: &mut SlotPool,
    rasterizer: &mut Rasterizer,
    surface: &mut OutputSurface,
    qh: &QueueHandle<App>,
    cells: &[Cell],
    cols: i32,
    rows: i32,
) -> Result<bool> {
    let width = surface.width * surface.scale;
    let height = surface.height * surface.scale;
    let stride = width * 4;
    if surface.buffer_size != (width, height) {
        surface.buffer = None;
        surface.buffer_size = (width, height);
        surface.rendered_cells.clear();
    }

    let damage = if surface.buffer.is_none() {
        let (buffer, canvas) = pool
            .create_buffer(width, height, stride, wl_shm::Format::Argb8888)
            .context("creating layer buffer")?;
        let damage = raster_surface(
            rasterizer, surface, canvas, width, height, cells, cols, rows,
        )?;
        buffer
            .attach_to(surface.layer.wl_surface())
            .context("attaching layer buffer")?;
        surface.buffer = Some(buffer);
        damage
    } else {
        let Some(canvas) = pool.canvas(surface.buffer.as_ref().expect("buffer exists")) else {
            return Ok(false);
        };
        let damage = raster_surface(
            rasterizer, surface, canvas, width, height, cells, cols, rows,
        )?;
        let Some(damage) = damage else {
            surface.dirty = false;
            return Ok(false);
        };
        surface
            .buffer
            .as_ref()
            .expect("buffer exists")
            .attach_to(surface.layer.wl_surface())
            .context("attaching layer buffer")?;
        Some(damage)
    };
    let Some(damage) = damage else {
        surface.dirty = false;
        return Ok(false);
    };
    update_opaque_region(compositor, surface)?;
    surface
        .layer
        .wl_surface()
        .damage_buffer(damage.x, damage.y, damage.width, damage.height);
    surface
        .layer
        .wl_surface()
        .frame(qh, FrameCallbackData(surface.layer.wl_surface().clone()));
    surface.layer.commit();
    surface.dirty = false;
    surface.frame_ready = false;
    Ok(true)
}

fn update_opaque_region(compositor: &CompositorState, surface: &mut OutputSurface) -> Result<()> {
    let target = Some((surface.width, surface.height));
    if surface.opaque_region == target {
        return Ok(());
    }
    if let Some((width, height)) = target {
        let region = Region::new(compositor).context("creating opaque region")?;
        region.add(0, 0, width, height);
        surface
            .layer
            .wl_surface()
            .set_opaque_region(Some(region.wl_region()));
    } else {
        surface.layer.wl_surface().set_opaque_region(None);
    }
    surface.opaque_region = target;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn raster_surface(
    rasterizer: &mut Rasterizer,
    surface: &mut OutputSurface,
    pixels: &mut [u8],
    width: i32,
    height: i32,
    cells: &[Cell],
    cols: i32,
    rows: i32,
) -> Result<Option<Damage>> {
    let can_update_incrementally =
        surface.rendered_grid == (cols, rows) && surface.rendered_cells.len() == cells.len();
    let damage = if can_update_incrementally {
        rasterizer.render_delta(
            pixels,
            width,
            height,
            cells,
            &surface.rendered_cells,
            cols,
            rows,
            surface.scale,
        )?
    } else {
        rasterizer.render(pixels, width, height, cells, cols, rows, surface.scale)?;
        Some(Damage {
            x: 0,
            y: 0,
            width,
            height,
        })
    };
    if damage.is_some() {
        surface.rendered_cells.resize(cells.len(), Cell::default());
        surface.rendered_cells.copy_from_slice(cells);
        surface.rendered_grid = (cols, rows);
    }
    Ok(damage)
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        if let Some(output) = self
            .surfaces
            .iter_mut()
            .find(|candidate| candidate.matches(surface))
        {
            output.scale = factor.max(1);
            output.layer.wl_surface().set_buffer_scale(output.scale);
            output.buffer = None;
            output.rendered_cells.clear();
            output.hidden = false;
            output.dirty = true;
        }
        if let Err(error) = self.ensure_animation() {
            self.failure = Some(error);
            self.exit = true;
        } else {
            self.present_dirty(qh, true);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(output) = self
            .surfaces
            .iter_mut()
            .find(|candidate| candidate.matches(surface))
        {
            output.frame_ready = true;
        }
        self.present_dirty(qh, false);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_output(output, qh);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.surfaces.retain(|surface| surface.output != output);
        if self.surfaces.is_empty() {
            self.exit = true;
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.layer.wl_surface() == layer.wl_surface())
        else {
            return;
        };
        surface.width = NonZeroU32::new(configure.new_size.0)
            .map_or(surface.width.max(1), |value| value.get() as i32);
        surface.height = NonZeroU32::new(configure.new_size.1)
            .map_or(surface.height.max(1), |value| value.get() as i32);
        surface.configured = true;
        surface.hidden = false;
        surface.dirty = true;
        surface.frame_ready = true;
        if let Err(error) = self.ensure_animation() {
            self.failure = Some(error);
            self.exit = true;
        } else {
            self.present_dirty(qh, true);
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            match self.seat_state.get_keyboard(qh, &seat, None) {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(error) => self.failure = Some(anyhow!("creating keyboard: {error}")),
            }
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            match self.seat_state.get_pointer(qh, &seat) {
                Ok(pointer) => self.pointer = Some(pointer),
                Err(error) => self.failure = Some(anyhow!("creating pointer: {error}")),
            }
        }
        if capability == Capability::Touch && self.touch.is_none() {
            match self.seat_state.get_touch(qh, &seat) {
                Ok(touch) => self.touch = Some(touch),
                Err(error) => self.failure = Some(anyhow!("creating touch: {error}")),
            }
        }
        if self.tablet_seat.is_none()
            && let Some(manager) = &self.tablet_manager
        {
            self.tablet_seat = Some(manager.get_tablet_seat(&seat, qh, TabletData));
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            self.keyboard.take();
            self.dismissal
                .release_where(|held| matches!(held, Held::Key(_)));
        }
        if capability == Capability::Pointer {
            self.pointer.take();
            self.dismissal
                .release_where(|held| matches!(held, Held::Button(_)));
        }
        if capability == Capability::Touch {
            self.touch.take();
            self.dismissal
                .release_where(|held| matches!(held, Held::Touch(_)));
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        raw: &[u32],
        _: &[Keysym],
    ) {
        for key in raw {
            self.dismissal.hold(Held::Key(*key));
        }
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
        // Hyprland transfers focus between per-output layer surfaces during startup.
        // The surface that gains focus is told which keys are still down.
        self.dismissal
            .release_where(|held| matches!(held, Held::Key(_)));
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.dismissal
            .press(Held::Key(event.raw_code), Instant::now());
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.dismissal.release(&Held::Key(event.raw_code));
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if !self
                .surfaces
                .iter()
                .any(|surface| surface.matches(&event.surface))
            {
                continue;
            }
            match event.kind {
                PointerEventKind::Enter { .. } => self.last_pointer = Some(event.position),
                PointerEventKind::Motion { .. } => {
                    if self
                        .last_pointer
                        .is_some_and(|previous| previous != event.position)
                    {
                        self.dismissal.wake(Instant::now());
                    }
                    self.last_pointer = Some(event.position);
                }
                PointerEventKind::Press { button, .. } => {
                    self.dismissal.press(Held::Button(button), Instant::now());
                }
                PointerEventKind::Release { button, .. } => {
                    self.dismissal.release(&Held::Button(button));
                }
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } if scrolled(&horizontal) || scrolled(&vertical) => {
                    self.dismissal.scroll(Instant::now());
                }
                PointerEventKind::Leave { .. } => self.last_pointer = None,
                PointerEventKind::Axis { .. } => {}
            }
        }
    }
}

impl TouchHandler for App {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        _: wl_surface::WlSurface,
        id: i32,
        _: (f64, f64),
    ) {
        self.dismissal.press(Held::Touch(id), Instant::now());
    }
    fn up(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        id: i32,
    ) {
        self.dismissal.release(&Held::Touch(id));
    }
    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: i32,
        _: (f64, f64),
    ) {
    }
    fn shape(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: i32,
        _: f64,
        _: f64,
    ) {
    }
    fn orientation(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: i32,
        _: f64,
    ) {
    }
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch) {
        self.dismissal
            .release_where(|held| matches!(held, Held::Touch(_)));
    }
}

// A scroll's closing stop event carries no distance, so only a real scroll counts as input.
fn scrolled(axis: &AxisScroll) -> bool {
    axis.absolute != 0.0 || axis.discrete != 0 || axis.value120 != 0
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(App);
impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}
smithay_client_toolkit::delegate_dispatch2!(App);

#[cfg(test)]
mod tests {
    use super::{AxisScroll, scrolled};

    #[test]
    fn only_a_scroll_with_distance_is_user_activity() {
        let stop = AxisScroll {
            stop: true,
            ..AxisScroll::default()
        };
        assert!(!scrolled(&stop));
        assert!(scrolled(&AxisScroll {
            value120: 120,
            ..AxisScroll::default()
        }));
        assert!(scrolled(&AxisScroll {
            absolute: 4.5,
            ..AxisScroll::default()
        }));
    }
}
