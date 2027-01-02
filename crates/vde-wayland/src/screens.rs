use vde_core::{Point, Rect, Scale, Size, Turn};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child,
    protocol::{
        wl_output::Transform,
        wl_registry::{self, WlRegistry},
    },
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

use crate::{
    Error, Result,
    hearing::{Globals, Offers},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModeHere {
    pub width: i32,
    pub height: i32,
    pub millihertz: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenHere {
    pub name: String,
    pub model: String,
    pub modes: Vec<ModeHere>,
    pub current: Option<ModeHere>,
    pub is_on: bool,
    pub at: Point,
    pub scale: f64,
    pub turned: Turn,
    pub may_vary: bool,
}

impl ScreenHere {
    pub fn area(&self) -> Rect {
        let mode = self.current.unwrap_or_default();
        let picture = self.turned.size(Size {
            width: mode.width,
            height: mode.height,
        });
        let scale = Scale::nearest(self.scale).unwrap_or(Scale::ONE);

        Rect {
            origin: self.at,
            size: scale.covered(picture),
        }
    }
}

#[derive(Debug, Default)]
struct Told {
    heads: Vec<(ZwlrOutputHeadV1, ScreenHere)>,
    modes: Vec<(ZwlrOutputModeV1, ModeHere)>,
    of_heads: Vec<(ZwlrOutputHeadV1, ZwlrOutputModeV1)>,
    current: Vec<(ZwlrOutputHeadV1, ZwlrOutputModeV1)>,
}

pub fn screens_here() -> Result<Vec<ScreenHere>> {
    let connection =
        Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;
    let (globals, mut queue) =
        Globals::offered::<Told>(&connection).map_err(|source| Error::NoRegistry { source })?;
    let mut told = Told::default();

    let _manager: ZwlrOutputManagerV1 =
        globals
            .bind(&queue.handle(), 1..=4, ())
            .map_err(|_| Error::NotOffered {
                interface: ZwlrOutputManagerV1::interface().name,
            })?;

    queue
        .catch_up(&mut told)
        .map_err(|source| Error::NotUnderstood {
            source: Box::new(source),
        })?;

    let Told {
        heads,
        modes,
        of_heads,
        current,
    } = told;

    Ok(heads
        .into_iter()
        .map(|(raw, screen)| ScreenHere {
            current: current
                .iter()
                .find(|(head, _)| *head == raw)
                .and_then(|(_, mode)| modes.iter().find(|(known, _)| known == mode))
                .map(|(_, mode)| *mode),
            modes: of_heads
                .iter()
                .filter(|(head, _)| *head == raw)
                .filter_map(|(_, mode)| modes.iter().find(|(known, _)| known == mode))
                .map(|(_, mode)| *mode)
                .collect(),
            ..screen
        })
        .collect())
}

impl Dispatch<WlRegistry, Offers> for Told {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_output_manager_v1::Event::Head { head } = event {
            told.heads.push((head, ScreenHere::default()));
        }
    }

    event_created_child!(Told, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for Told {
    fn event(
        told: &mut Self,
        raw: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, screen)) = told.heads.iter_mut().find(|(known, _)| known == raw) else {
            return;
        };

        match event {
            zwlr_output_head_v1::Event::Name { name } => screen.name = name,
            zwlr_output_head_v1::Event::Model { model } => screen.model = model,
            zwlr_output_head_v1::Event::Enabled { enabled } => screen.is_on = enabled != 0,
            zwlr_output_head_v1::Event::Position { x, y } => screen.at = Point { x, y },
            zwlr_output_head_v1::Event::Scale { scale } => screen.scale = scale,
            zwlr_output_head_v1::Event::AdaptiveSync { .. } => screen.may_vary = true,

            zwlr_output_head_v1::Event::Transform {
                transform: WEnum::Value(transform),
            } => {
                screen.turned = match transform {
                    Transform::_90 | Transform::Flipped90 => Turn::Quarter,
                    Transform::_180 | Transform::Flipped180 => Turn::Half,
                    Transform::_270 | Transform::Flipped270 => Turn::ThreeQuarters,
                    _ => Turn::Upright,
                };
            }

            zwlr_output_head_v1::Event::CurrentMode { mode } => {
                told.current.push((raw.clone(), mode));
            }

            zwlr_output_head_v1::Event::Mode { mode } => {
                told.of_heads.push((raw.clone(), mode.clone()));
                told.modes.push((mode, ModeHere::default()));
            }

            _ => {}
        }
    }

    event_created_child!(Told, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for Told {
    fn event(
        told: &mut Self,
        raw: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, mode)) = told.modes.iter_mut().find(|(known, _)| known == raw) else {
            return;
        };

        match event {
            zwlr_output_mode_v1::Event::Size { width, height } => {
                mode.width = width;
                mode.height = height;
            }

            zwlr_output_mode_v1::Event::Refresh { refresh } => mode.millihertz = refresh,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Turn};

    use super::{ModeHere, ScreenHere};

    #[test]
    fn a_screen_covers_as_much_as_the_desktop_gives_it() {
        let covers = |scale, turned| {
            let mode = ModeHere {
                width: 3840,
                height: 2160,
                millihertz: 60_000,
            };

            ScreenHere {
                current: Some(mode),
                scale,
                turned,
                ..ScreenHere::default()
            }
            .area()
        };

        assert_eq!(covers(1.0, Turn::Upright), Rect::new(0, 0, 3840, 2160));
        assert_eq!(covers(1.75, Turn::Upright), Rect::new(0, 0, 2195, 1235));
        assert_eq!(covers(1.75, Turn::Quarter), Rect::new(0, 0, 1235, 2195));
        assert_eq!(covers(0.0, Turn::Upright), Rect::new(0, 0, 3840, 2160));
    }
}
