use vde_config::{BEHIND_A_PANE, hidden_by_a_pane, light_of};
use vde_core::Rgb;
use vde_widgets::{Rect, Shape, Tint};

const SOLID: f32 = 0.999;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub rect: Rect,
    pub radius: f32,
}

#[derive(Debug, Default)]
pub struct Glazed {
    pub shapes: Vec<Shape>,
    pub panes: Vec<Pane>,
}

#[derive(Clone, Copy)]
struct Ground {
    rect: Rect,
    colour: Option<Rgb>,
    appears: [f32; 3],
}

impl Ground {
    const fn of_a_picture(rect: Rect) -> Self {
        Self {
            rect,
            colour: None,
            appears: [0.0; 3],
        }
    }

    fn solid(rect: Rect, colour: Rgb) -> Self {
        Self {
            rect,
            colour: Some(colour),
            appears: channels(colour).map(light_of),
        }
    }

    fn wears(&self, tint: Tint) -> (Tint, [f32; 3]) {
        const TOO_MUCH_FOR_A_VEIL: f32 = 0.42;

        let plain = channels(tint.colour);
        let solid = (tint, plain.map(light_of));
        let Some(ground) = self.colour.map(channels) else {
            return solid;
        };

        let shares = [0, 1, 2].map(|at| {
            let by = plain[at] - ground[at];
            let room = if by > 0.0 {
                1.0 - ground[at]
            } else {
                ground[at]
            };

            if room > 0.0 { by.abs() / room } else { 0.0 }
        });
        let led_by = if shares[0] >= shares[1] && shares[0] >= shares[2] {
            0
        } else if shares[1] >= shares[2] {
            1
        } else {
            2
        };

        let share = shares[led_by];

        if share > TOO_MUCH_FOR_A_VEIL {
            return solid;
        }

        if share <= 0.0 {
            return (tint.faded(0.0), self.appears);
        }

        let veil =
            [0, 1, 2].map(|at| (ground[at] + (plain[at] - ground[at]) / share).clamp(0.0, 1.0));
        let was = self.appears[led_by];

        let wanted = shown_of(was) + share * (veil[led_by] - shown_of(was));
        let opacity = ((light_of(wanted) - was) / (light_of(veil[led_by]) - was)).clamp(0.0, 1.0);
        let appears = [0, 1, 2]
            .map(|at| self.appears[at] + opacity * (light_of(veil[at]) - self.appears[at]));

        (
            Tint {
                colour: of_channels(veil),
                opacity: tint.opacity * opacity,
                finish: tint.finish,
            },
            appears,
        )
    }
}

pub fn glazed(shapes: &[Shape], seen_through: f32) -> Glazed {
    let mut glazed = Glazed {
        shapes: Vec::with_capacity(shapes.len()),
        panes: Vec::new(),
    };
    let mut grounds: Vec<Ground> = Vec::new();
    let mut shown_within = None;
    let mut casts_a_shadow = None;

    for shape in shapes {
        let is_raised = |rect: &Rect| casts_a_shadow == Some(*rect);

        let shape = match shape {
            Shape::Fill { rect, tint, radius } => {
                let Some(seen) = seen_of(*rect, shown_within) else {
                    continue;
                };

                let tint = match under(&grounds, seen) {
                    Some(_) if is_raised(rect) => {
                        grounds.push(Ground::solid(seen, tint.colour));
                        *tint
                    }

                    Some(ground) => {
                        let (worn, appears) = ground.wears(*tint);

                        if tint.opacity >= SOLID {
                            grounds.push(Ground {
                                rect: seen,
                                colour: Some(tint.colour),
                                appears,
                            });
                        }

                        worn
                    }

                    None => {
                        let (pane, appears) = pane_of(tint.colour, seen_through);

                        glazed.panes.extend(panes_of(*rect, seen, *radius));
                        grounds.push(Ground {
                            rect: seen,
                            colour: Some(tint.colour),
                            appears,
                        });
                        pane.faded(tint.opacity).finished(tint.finish)
                    }
                };

                Shape::Fill {
                    rect: *rect,
                    tint,
                    radius: *radius,
                }
            }

            Shape::Border {
                rect,
                tint,
                radius,
                width,
            } => Shape::Border {
                rect: *rect,
                tint: seen_of(*rect, shown_within)
                    .and_then(|seen| under(&grounds, seen))
                    .map_or(*tint, |ground| ground.wears(*tint).0),
                radius: *radius,
                width: *width,
            },

            Shape::Picture { rect, .. } => {
                grounds.extend(seen_of(*rect, shown_within).map(Ground::of_a_picture));
                shape.clone()
            }

            Shape::ClipTo(within) => {
                shown_within = *within;
                shape.clone()
            }

            _ => shape.clone(),
        };

        casts_a_shadow = match &shape {
            Shape::Shadow { rect, .. } => Some(*rect),
            _ => None,
        };

        if !is_unseen(&shape) {
            glazed.shapes.push(shape);
        }
    }

    glazed
}

const fn is_unseen(shape: &Shape) -> bool {
    matches!(shape, Shape::Fill { tint, .. } | Shape::Border { tint, .. } if tint.opacity <= 0.0)
}

fn seen_of(rect: Rect, within: Option<Rect>) -> Option<Rect> {
    let seen = within.map_or(rect, |within| rect.shared_with(&within));

    (seen.width > 0.0 && seen.height > 0.0).then_some(seen)
}

fn panes_of(whole: Rect, seen: Rect, radius: f32) -> impl Iterator<Item = Pane> {
    const HARDLY: f32 = 0.5;

    let around = radius.min(seen.width).min(seen.height);
    let cut = [
        (
            whole.x < seen.x - HARDLY,
            Rect {
                width: around,
                ..seen
            },
        ),
        (
            whole.right() > seen.right() + HARDLY,
            Rect {
                x: seen.right() - around,
                width: around,
                ..seen
            },
        ),
        (
            whole.y < seen.y - HARDLY,
            Rect {
                height: around,
                ..seen
            },
        ),
        (
            whole.bottom() > seen.bottom() + HARDLY,
            Rect {
                y: seen.bottom() - around,
                height: around,
                ..seen
            },
        ),
    ];
    let square = cut
        .into_iter()
        .filter(move |(is_cut, _)| *is_cut && radius > 0.0)
        .map(|(_, rect)| Pane { rect, radius: 0.0 });

    std::iter::once(Pane { rect: seen, radius }).chain(square)
}

fn under(grounds: &[Ground], rect: Rect) -> Option<&Ground> {
    const HARDLY: f32 = 1.0;

    let (across, down) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);

    grounds.iter().rev().find(|ground| {
        let has_room =
            ground.rect.width + HARDLY >= rect.width && ground.rect.height + HARDLY >= rect.height;

        has_room && ground.rect.holds(across, down)
    })
}

fn pane_of(colour: Rgb, seen_through: f32) -> (Tint, [f32; 3]) {
    const LEAST: f32 = 0.05;
    const OF_A_BRIGHT_ONE: f32 = 0.6;

    let plain = channels(colour);
    let brightness = 0.2126 * plain[0] + 0.7152 * plain[1] + 0.0722 * plain[2];
    let behind = light_of(BEHIND_A_PANE);
    let share = if brightness > BEHIND_A_PANE {
        seen_through * OF_A_BRIGHT_ONE
    } else {
        seen_through
    };

    let opacity = hidden_by_a_pane(brightness, share);
    let own = opacity.clamp(LEAST, 1.0);

    let light = plain.map(|channel| light_of(channel) * opacity / own);

    (
        Tint::solid(of_channels(light.map(shown_of))).faded(own),
        plain.map(|channel| light_of(channel) * opacity + behind * (1.0 - opacity)),
    )
}

fn channels(colour: Rgb) -> [f32; 3] {
    [colour.red, colour.green, colour.blue].map(|channel| f32::from(channel) / 255.0)
}

fn of_channels(shown: [f32; 3]) -> Rgb {
    let [red, green, blue] = shown.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);

    Rgb::new(red, green, blue)
}

fn shown_of(light: f32) -> f32 {
    let light = light.clamp(0.0, 1.0);

    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;
    use vde_theme::{Appearance, Theme, Wear, contrast};
    use vde_widgets::{Rect, Shape, Tint};

    use super::{Glazed, Pane, channels, glazed, light_of, of_channels, shown_of};

    const CARD: Rect = Rect::new(10.0, 10.0, 300.0, 200.0);
    const ROW: Rect = Rect::new(20.0, 40.0, 280.0, 30.0);

    fn fill(rect: Rect, colour: Rgb) -> Shape {
        Shape::Fill {
            rect,
            tint: Tint::solid(colour),
            radius: 8.0,
        }
    }

    fn tints(glazed: &Glazed) -> Vec<Tint> {
        glazed
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Fill { tint, .. } | Shape::Border { tint, .. } => Some(*tint),
                _ => None,
            })
            .collect()
    }

    fn seen_over(behind: Rgb, tints: &[Tint]) -> Rgb {
        let light = tints
            .iter()
            .fold(channels(behind).map(light_of), |light, tint| {
                let own = channels(tint.colour).map(light_of);

                [0, 1, 2].map(|at| light[at] + tint.opacity * (own[at] - light[at]))
            });

        of_channels(light.map(shown_of))
    }

    #[test]
    fn the_card_lets_what_lies_behind_through_and_words_on_it_stay_legible() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = Wear::of(Theme::of(appearance));
            let seen = glazed(&[fill(CARD, wear.ground)], 0.25);

            assert_eq!(
                seen.panes,
                [Pane {
                    rect: CARD,
                    radius: 8.0
                }]
            );

            for behind in [Rgb::new(0, 0, 0), Rgb::new(255, 255, 255)] {
                let ground = seen_over(behind, &tints(&seen));

                assert!(contrast(wear.text, ground) >= 4.5, "{ground:?}");
            }

            assert_ne!(
                seen_over(Rgb::new(0, 0, 0), &tints(&seen)),
                seen_over(Rgb::new(255, 255, 255), &tints(&seen))
            );
        }
    }

    #[test]
    fn a_row_is_told_apart_from_its_card_over_anything() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = Wear::of(Theme::of(appearance));
            let seen = tints(&glazed(
                &[fill(CARD, wear.ground), fill(ROW, wear.lifted)],
                0.3,
            ));

            assert!(seen[1].opacity < 0.5);

            for behind in [0, 90, 180, 255].map(|grey| Rgb::new(grey, grey, grey)) {
                let (card, row) = (seen_over(behind, &seen[..1]), seen_over(behind, &seen));

                assert!(
                    contrast(card, row) > 1.08,
                    "{appearance:?} {behind:?}: {card:?} {row:?}"
                );
            }
        }
    }

    #[test]
    fn what_is_strong_stays_solid_and_what_is_of_the_ground_is_left_out() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let seen = tints(&glazed(
            &[
                fill(CARD, wear.ground),
                fill(ROW, wear.accent),
                fill(ROW.moved(0.0, 40.0), wear.ground),
            ],
            0.3,
        ));

        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1], Tint::solid(wear.accent));
    }

    #[test]
    fn a_card_that_peeks_out_from_behind_another_is_glass_of_its_own() {
        let ground = Rgb::new(20, 20, 22);
        let behind = Rect::new(20.0, 2.0, 260.0, 22.0);
        let before = Rect::new(10.0, 10.0, 280.0, 22.0);

        let seen = glazed(&[fill(behind, ground), fill(before, ground)], 0.3);

        assert_eq!(seen.panes.len(), 2);
        assert_eq!(tints(&seen)[0], tints(&seen)[1]);
    }

    #[test]
    fn a_menu_raised_on_glass_hides_what_lies_below_it() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = Wear::of(Theme::of(appearance));
            let shadow = Shape::Shadow {
                rect: ROW,
                reach: 20.0,
                tint: Tint::solid(Rgb::new(0, 0, 0)).faded(0.4),
            };

            let seen = glazed(
                &[fill(CARD, wear.ground), shadow, fill(ROW, wear.ground)],
                0.3,
            );

            assert_eq!(seen.panes.len(), 1);
            assert_eq!(tints(&seen)[1], Tint::solid(wear.ground));
        }
    }

    #[test]
    fn a_row_that_is_scrolled_out_of_its_list_is_no_glass_beside_the_card() {
        let wear = Wear::of(Theme::of(Appearance::Light));
        let list = Rect::new(20.0, 40.0, 280.0, 160.0);
        let half_out = ROW.moved(0.0, 150.0);
        let wholly_out = ROW.moved(0.0, 175.0);

        let seen = glazed(
            &[
                fill(CARD, wear.ground),
                Shape::ClipTo(Some(list)),
                fill(half_out, wear.lifted),
                fill(wholly_out, wear.lifted),
                Shape::ClipTo(None),
            ],
            0.3,
        );

        assert_eq!(seen.panes.len(), 1);
        assert_eq!(tints(&seen).len(), 2);
    }

    #[test]
    fn on_a_picture_nothing_is_seen_through() {
        let picture = Shape::Picture {
            rect: CARD,
            picture: vde_core::Pixels::clear(vde_core::Size {
                width: 1,
                height: 1,
            })
            .into(),
            opacity: 1.0,
        };
        let bar = Rgb::new(20, 20, 20);

        let seen = glazed(&[picture, fill(ROW, bar)], 0.3);

        assert!(seen.panes.is_empty());
        assert_eq!(tints(&seen), [Tint::solid(bar)]);
    }
}
