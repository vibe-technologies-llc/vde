use std::{
    cmp::Reverse,
    collections::HashMap,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use vde_core::Rect;
use vde_wm::{Path as Way, Placement, Root, WindowId};
use wayland_server::Resource;

use super::{Shell, arranging::Exception, surface::SurfaceId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stood {
    process: i32,
    pub floating: Rect,
    pub placement: Placement,
    pub is_minimized: bool,
    pub desk: u32,
    app_id: String,
    title: String,
    root: Option<(String, Way)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub floating: Rect,
    pub placement: Placement,
    pub desk: Option<u32>,
    pub is_put_away: bool,
}

#[derive(Debug, Default)]
pub struct Returning {
    kept_at: Option<PathBuf>,
    exceptions: Vec<Exception>,
    kept: Vec<Stood>,
    keeps_at: Option<Duration>,
    awaited: Vec<(usize, Stood)>,
    returned: Vec<(usize, WindowId, bool)>,
    roots: HashMap<usize, WindowId>,
    awaits_until: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoWindow;

impl fmt::Display for Stood {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Rect { origin, size } = self.floating;
        let placement = name_of_a_placement(self.placement);
        let on_one_line = |text: &str| text.replace(['\t', '\n'], " ");

        write!(
            formatter,
            "{}\t{}\t{}\t{}\t{}\t{placement}\t{}\t{}\t{}\t{}",
            self.process,
            origin.x,
            origin.y,
            size.width,
            size.height,
            self.is_minimized,
            self.desk,
            on_one_line(&self.app_id),
            on_one_line(&self.title),
        )?;

        if let Some((screen, way)) = &self.root {
            write!(formatter, "\t{}\t{way}", on_one_line(screen))?;
        }

        Ok(())
    }
}

impl FromStr for Stood {
    type Err = NoWindow;

    fn from_str(line: &str) -> Result<Self, NoWindow> {
        let parts: Vec<&str> = line.split('\t').collect();
        let &[
            process,
            x,
            y,
            width,
            height,
            placement,
            is_minimized,
            desk,
            app_id,
            title,
            ref root @ ..,
        ] = parts.as_slice()
        else {
            return Err(NoWindow);
        };
        let number = |text: &str| text.parse::<i32>().map_err(|_| NoWindow);

        Ok(Self {
            process: number(process)?,
            floating: Rect::new(number(x)?, number(y)?, number(width)?, number(height)?),
            placement: placement_named(placement).ok_or(NoWindow)?,
            is_minimized: is_minimized == "true",
            desk: desk.parse().map_err(|_| NoWindow)?,
            app_id: app_id.to_owned(),
            title: title.to_owned(),
            root: match root {
                [screen, way] => way.parse().ok().map(|way| ((*screen).to_owned(), way)),
                _ => None,
            },
        })
    }
}

impl Shell {
    pub fn keeps_the_windows_at(&mut self, path: PathBuf, now: Duration) {
        const UNTIL_ALL_ARE_BACK: Duration = Duration::from_secs(20);

        let kept = fs::read_to_string(&path).unwrap_or_default();

        self.arranged_otherwise = kept.lines().filter_map(|line| line.parse().ok()).collect();
        self.returning.awaited = kept
            .lines()
            .filter_map(|line| line.parse::<Stood>().ok())
            .enumerate()
            .collect();
        self.keep_room_for_the_awaited();
        self.returning.awaits_until = Some(now + UNTIL_ALL_ARE_BACK);
        self.returning.kept_at = Some(path);
    }

    fn keep_room_for_the_awaited(&mut self) {
        let rooted: Vec<(usize, Root)> = self
            .returning
            .awaited
            .iter()
            .filter_map(|(place, stood)| {
                let (screen, path) = stood.root.clone()?;
                let desk = stood.desk;

                Some((*place, Root { screen, desk, path }))
            })
            .collect();
        let mut roots = Vec::new();

        for (place, root) in rooted {
            let instead = WindowId(self.next_number());

            self.returning.roots.insert(place, instead);
            roots.push((root, instead));
        }

        self.desktop.roots_were(roots);
    }

    pub(super) fn process_of(&self, surface: SurfaceId) -> Option<i32> {
        self.surfaces
            .get(&surface)?
            .raw
            .client()?
            .get_credentials(&self.handle)
            .ok()
            .map(|known| known.pid)
    }

    pub(super) fn comes_back(&mut self, window: WindowId) -> Option<Found> {
        if self.returning.awaited.is_empty() {
            return None;
        }

        let toplevel = self.toplevels.get(&window)?;
        let process = self.process_of(toplevel.surface)?;

        let (at, _) = self
            .returning
            .awaited
            .iter()
            .enumerate()
            .filter(|(_, (_, stood))| stood.process == process)
            .max_by_key(|(at, (_, stood))| {
                (
                    stood.app_id == toplevel.app_id,
                    stood.title == toplevel.title,
                    Reverse(*at),
                )
            })?;
        let (place, stood) = self.returning.awaited.remove(at);
        let is_on_a_screen = self
            .screens
            .iter()
            .any(|screen| screen.area.meets(&stood.floating));

        if let Some(instead) = self.returning.roots.remove(&place) {
            self.desktop.stands_in(instead, window);
        }

        self.returning
            .returned
            .push((place, window, stood.is_minimized));
        self.returning.returned.sort_by_key(|(place, ..)| *place);

        is_on_a_screen.then_some(Found {
            floating: stood.floating,
            placement: stood.placement,
            desk: Some(stood.desk),
            is_put_away: false,
        })
    }

    pub(super) fn lies_as_it_did(&mut self) {
        if self.returning.returned.is_empty() {
            return;
        }

        let order = self
            .returning
            .returned
            .iter()
            .map(|(_, window, is_minimized)| (*window, *is_minimized));

        self.desktop.arrange(order);

        let seen = self
            .returning
            .returned
            .iter()
            .filter(|(.., is_minimized)| !is_minimized)
            .map(|(_, window, _)| *window);

        self.desktop.go_where_these_are(seen);
    }

    pub(super) fn windows_have_moved(&mut self) {
        const ONCE_THEY_REST: Duration = Duration::from_millis(500);

        if self.returning.kept_at.is_some() && self.returning.keeps_at.is_none() {
            self.returning.keeps_at = Some(self.now + ONCE_THEY_REST);
        }
    }

    fn way_to(&self, window: WindowId) -> Option<(String, Way)> {
        self.desktop
            .root_of(window)
            .map(|root| (root.screen, root.path))
    }

    pub(super) fn keeps_the_windows_next(&self) -> Option<Duration> {
        let Returning {
            keeps_at,
            awaits_until,
            ..
        } = self.returning;

        keeps_at.into_iter().chain(awaits_until).min()
    }

    pub(super) fn keep_the_windows(&mut self) {
        let is_due = |at: Option<Duration>| at.is_some_and(|at| at <= self.now);

        if is_due(self.returning.awaits_until) {
            self.returning.awaits_until = None;
            self.returning.awaited.clear();
            self.returning.returned.clear();

            for (_, instead) in self.returning.roots.drain() {
                self.desktop.uproot(instead);
            }
        }

        if !is_due(self.returning.keeps_at) {
            return;
        }

        self.returning.keeps_at = None;

        let stand: Vec<Stood> = self
            .desktop
            .latest_first()
            .into_iter()
            .rev()
            .filter_map(|(id, _)| {
                let window = self.desktop.window(id)?;
                let toplevel = self.toplevels.get(&id)?;

                Some(Stood {
                    process: self.process_of(toplevel.surface)?,
                    floating: window.floating,
                    placement: window.placement,
                    is_minimized: window.is_minimized,
                    desk: self.desktop.desk_of(id).unwrap_or_default(),
                    app_id: toplevel.app_id.clone(),
                    title: toplevel.title.clone(),
                    root: self.way_to(id),
                })
            })
            .chain(self.returning.awaited.iter().map(|(place, stood)| {
                Stood {
                    root: self
                        .returning
                        .roots
                        .get(place)
                        .and_then(|instead| self.way_to(*instead)),
                    ..stood.clone()
                }
            }))
            .collect();

        if let Some(path) = self.returning.kept_at.as_deref().filter(|_| {
            stand != self.returning.kept || self.arranged_otherwise != self.returning.exceptions
        }) {
            if let Err(error) = write(path, &stand, &self.arranged_otherwise) {
                tracing::warn!(
                    path = %path.display(),
                    error = &error as &dyn std::error::Error,
                    "another compositor will not know where the windows were"
                );
            }

            self.returning.kept = stand;
            self.returning
                .exceptions
                .clone_from(&self.arranged_otherwise);
        }
    }
}

pub(super) fn name_of_a_placement(placement: Placement) -> String {
    match placement {
        Placement::Floating => "floating".to_owned(),
        Placement::Tiled(tile) => tile.to_string(),
        Placement::Arranged => "arranged".to_owned(),
        Placement::Maximized => "maximized".to_owned(),
        Placement::Fullscreen => "fullscreen".to_owned(),
    }
}

pub(super) fn placement_named(name: &str) -> Option<Placement> {
    match name {
        "floating" => Some(Placement::Floating),
        "arranged" => Some(Placement::Arranged),
        "maximized" => Some(Placement::Maximized),
        "fullscreen" => Some(Placement::Fullscreen),
        tile => tile.parse().ok().map(Placement::Tiled),
    }
}

fn write(path: &Path, stand: &[Stood], exceptions: &[Exception]) -> io::Result<()> {
    const ONLY_THE_OWNER: u32 = 0o600;

    let next = path.with_added_extension("new");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(ONLY_THE_OWNER)
        .open(&next)?;
    let lines: String = stand
        .iter()
        .map(|stood| format!("{stood}\n"))
        .chain(exceptions.iter().map(|exception| format!("{exception}\n")))
        .collect();

    file.write_all(lines.as_bytes())?;
    fs::rename(next, path)
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;
    use vde_wm::Placement;

    use super::{NoWindow, Stood};

    #[test]
    fn where_a_window_stood_is_read_as_it_was_written() {
        let stood = Stood {
            process: 7,
            floating: Rect::new(-3, 4, 500, 600),
            placement: Placement::Maximized,
            is_minimized: true,
            desk: 2,
            app_id: "program".to_owned(),
            title: "A title\twith a gap".to_owned(),
            root: Some(("DP-1".to_owned(), "u50000<l25000>".parse().unwrap())),
        };

        assert_eq!(
            stood.to_string().parse(),
            Ok(Stood {
                title: "A title with a gap".to_owned(),
                ..stood
            })
        );
        assert_eq!("7\t1".parse::<Stood>(), Err(NoWindow));

        let of_an_older_one = "7\t1\t2\t3\t4\tfloating\tfalse\t0\tprogram\tA title";

        assert_eq!(of_an_older_one.parse::<Stood>().unwrap().root, None);
    }
}
