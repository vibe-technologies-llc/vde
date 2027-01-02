use vde_render::CellCursor;
use vde_widgets::{Lettered, Rect, Shape, Word, named};

use super::{Bar, BarOf, Deed, LANE, Pen, Region};
use crate::{
    grid::{Grid, GridLaid, LaidGrid},
    heard::Label,
};

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_grid(&mut self, grid: &Grid<M>, rect: Rect) {
        let who = named(("grid", &grid.key));
        let letters = self.on.measure.cells_of(&grid.cells.lettered);
        let cell = (letters.width.max(1.0), letters.height.max(1.0));
        let (across, down) = (self.on.of(grid.around.0), self.on.of(grid.around.1));

        let gives_way = self
            .on
            .of(grid.down.by)
            .min(grid.down.free_rows.max(0.0) * cell.1);

        let area = Rect::new(
            (rect.x + across).round(),
            (rect.y + down + gives_way).round(),
            (rect.width - 2.0 * across).max(cell.0),
            (rect.height - 2.0 * down).max(cell.1),
        );
        let laid = LaidGrid {
            who,
            key: grid.key.clone(),
            area,
            cell,
            region: None,
            placed: vde_render::PlacedCells {
                place: grid.place.clone(),
                cells: grid.cells.clone(),
            },
        };
        let fit = laid.fit();

        let written = Rect {
            width: f32::from(fit.columns) * cell.0,
            height: f32::from(fit.rows) * cell.1,
            ..area
        };

        let told = GridLaid {
            whole: rect,
            rows: written,
            cell,
            shift: grid.cells.shift,
            has_its_menu_open: self.look.marked.is_some_and(|marked| marked.who == who),
        };

        self.on.fill(rect, grid.ground, 0.0);

        let clip = self.on.clip_within(rect);

        if let Some(draw) = &grid.beneath {
            draw(told, self.on);
        }

        let outer = self.on.clip_within(Rect {
            x: rect.x,
            width: rect.width,
            ..written
        });

        self.on.shapes.push(Shape::Picture {
            rect: written,
            picture: grid.place.picture().clone(),
            opacity: 1.0,
        });

        if let Some(cursor) = &grid.cells.cursor {
            self.write_what_is_composed(grid, cursor, (written, cell), who);
        }

        self.on.clip_to(outer);

        if let Some(draw) = &grid.over {
            draw(told, self.on);
        }

        self.on.clip_to(clip);

        let region = self.draw_the_bar_of(grid, rect, cell.1);

        self.grids.push(LaidGrid { region, ..laid });
        self.call(who, || {
            let label = Label::named(grid.name.clone());

            match &grid.aloud {
                Some(aloud) => {
                    let shown = written.moved(0.0, -grid.cells.shift);

                    label.written_in_cells(&aloud(), (shown, cell), rect)
                }

                None => label,
            }
        });
        self.target(who, rect, Deed::Cells, grid.menu.clone());

        if grid.takes_the_keys {
            self.ring(who, rect);
        } else if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
    }

    fn write_what_is_composed(
        &mut self,
        grid: &Grid<M>,
        cursor: &CellCursor,
        (area, (wide, tall)): (Rect, (f32, f32)),
        who: u64,
    ) {
        const PARTS_OF_A_LINE: f32 = 12.0;

        if self.look.focused != Some(who) {
            return;
        }

        let at = Rect::new(
            area.x + f32::from(cursor.columns.start) * wide,
            area.y + f32::from(cursor.row) * tall - grid.cells.shift,
            wide,
            tall,
        );

        self.on.typed_at = Some(at);

        let composing = self.on.composing;

        if composing.is_empty() {
            return;
        }

        let columns: usize = composing.chars().map(vde_core::columns).sum();
        let width = columns as f32 * wide;
        let from = at.x.min((area.right() - width).max(area.x));

        let thin = (tall / PARTS_OF_A_LINE).round().max(1.0);
        let lettered = &grid.cells.lettered;
        let scale = self.on.measure.scale;

        self.on
            .fill(Rect::new(from, at.y, width, tall), grid.ground, 0.0);
        self.on.shapes.push(Shape::Specimen {
            rect: Rect::new(from, at.y, width, 0.0),
            words: vec![Word {
                row: 0,
                column: 0,
                text: composing.to_owned(),
                colour: cursor.colour,
                is_bold: false,
            }],
            lettered: Lettered {
                letter_spacing: lettered.letter_spacing * scale,
                line_spacing: lettered.line_spacing * scale,
                ..lettered.clone()
            },
            behind: grid.ground,
            opacity: 1.0,
        });
        self.on.fill(
            Rect::new(from, at.bottom() - thin, width, thin),
            cursor.colour,
            0.0,
        );
    }

    fn draw_the_bar_of(&mut self, grid: &Grid<M>, rect: Rect, tall: f32) -> Option<usize> {
        let most = grid.scroll.kept * tall;

        if most <= 0.0 {
            return None;
        }

        let place = self.regions.len();
        let scrolled = (grid.scroll.kept - grid.scroll.above).max(0.0) * tall;
        let wide = self.on.of(LANE);
        let lane = Rect {
            x: rect.right() - wide,
            width: wide,
            ..rect
        };

        let bar = Bar::drawn(
            BarOf::Region(place),
            rect,
            lane,
            (scrolled, most),
            self.look,
            self.on,
        );

        self.regions.push(Region {
            key: format!("grid {}", grid.key),
            view: rect,
            scrolled,
            most,
            bar,
            is_beside_the_page: true,
            is_sideways: false,
            within: self.region,
        });
        Some(place)
    }
}
