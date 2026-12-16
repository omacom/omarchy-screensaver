//! Pen and tablet pad input, which Smithay Client Toolkit does not wrap.

use std::time::Instant;

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::protocols::wp::tablet::zv2::client::{
        zwp_tablet_manager_v2::ZwpTabletManagerV2,
        zwp_tablet_pad_group_v2::{self, ZwpTabletPadGroupV2},
        zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2,
        zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2,
        zwp_tablet_pad_v2::{self, ZwpTabletPadV2},
        zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
        zwp_tablet_tool_v2::{self, ZwpTabletToolV2},
        zwp_tablet_v2::ZwpTabletV2,
    },
};
use wayland_client::{Connection, Proxy, QueueHandle, WEnum, event_created_child};

use crate::{dismiss::Held, wayland::App};

pub struct TabletData;

macro_rules! ignore_events {
    ($($interface:ty),+ $(,)?) => {
        $(impl Dispatch2<$interface, App> for TabletData {
            fn event(
                &self,
                _: &mut App,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &Connection,
                _: &QueueHandle<App>,
            ) {
            }
        })+
    };
}

ignore_events!(
    ZwpTabletManagerV2,
    ZwpTabletV2,
    ZwpTabletPadRingV2,
    ZwpTabletPadStripV2,
);

impl Dispatch2<ZwpTabletSeatV2, App> for TabletData {
    fn event(
        &self,
        _: &mut App,
        _: &ZwpTabletSeatV2,
        _: zwp_tablet_seat_v2::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }

    event_created_child!(App, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, TabletData),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, TabletData),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, TabletData),
    ]);
}

// Some compositors move the pointer with the pen only for clients that do not listen for tablets.
impl Dispatch2<ZwpTabletToolV2, App> for TabletData {
    fn event(
        &self,
        app: &mut App,
        tool: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        use zwp_tablet_tool_v2::{ButtonState, Event};
        let id = tool.id();
        match event {
            Event::ProximityIn { .. } => app.last_pen = None,
            Event::Motion { x, y } => {
                if app.last_pen.is_some_and(|previous| previous != (x, y)) {
                    app.dismissal.wake(Instant::now());
                }
                app.last_pen = Some((x, y));
            }
            Event::Down { .. } => app.dismissal.press(Held::PenTip(id), Instant::now()),
            Event::Up => app.dismissal.release(&Held::PenTip(id)),
            Event::Button { button, state, .. } => {
                let input = Held::PenButton(id, button);
                if state == WEnum::Value(ButtonState::Pressed) {
                    app.dismissal.press(input, Instant::now());
                } else {
                    app.dismissal.release(&input);
                }
            }
            Event::ProximityOut | Event::Removed => app.dismissal.release_where(
                |held| matches!(held, Held::PenTip(tool) | Held::PenButton(tool, _) if *tool == id),
            ),
            _ => {}
        }
    }
}

impl Dispatch2<ZwpTabletPadV2, App> for TabletData {
    fn event(
        &self,
        app: &mut App,
        pad: &ZwpTabletPadV2,
        event: zwp_tablet_pad_v2::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        use zwp_tablet_pad_v2::{ButtonState, Event};
        let id = pad.id();
        match event {
            Event::Button { button, state, .. } => {
                let input = Held::PenButton(id, button);
                if state == WEnum::Value(ButtonState::Pressed) {
                    app.dismissal.press(input, Instant::now());
                } else {
                    app.dismissal.release(&input);
                }
            }
            Event::Leave { .. } | Event::Removed => app
                .dismissal
                .release_where(|held| matches!(held, Held::PenButton(pad, _) if *pad == id)),
            _ => {}
        }
    }

    event_created_child!(App, ZwpTabletPadV2, [
        zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, TabletData),
    ]);
}

impl Dispatch2<ZwpTabletPadGroupV2, App> for TabletData {
    fn event(
        &self,
        _: &mut App,
        _: &ZwpTabletPadGroupV2,
        _: zwp_tablet_pad_group_v2::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }

    event_created_child!(App, ZwpTabletPadGroupV2, [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, TabletData),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, TabletData),
    ]);
}
