use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::{Timer, channel, future};
use vde_wayland::{Press as WaylandPress, PressAsk, PressFailed, PressFound, PressReport};
use zbus::{Connection, OwnedObjectPath, block_on, fdo::DBusProxy};

use crate::a11y::{
    A11yHub, A11yLease, ACCESSIBLE, ACTION, COMPONENT, COORD_WINDOW, MOST_NAME, MOST_PATH,
    REGISTRY, ROOT_AT, valid_extents, with_deadline,
};

const NODE_DEADLINE: Duration = Duration::from_millis(80);
const TOTAL_DEADLINE: Duration = Duration::from_millis(1200);
const FIRST_BATCH_BY: Duration = Duration::from_millis(90);
const JUST_ENABLED_GRACE: Duration = Duration::from_millis(50);

const MAX_APPS: usize = 128;
const MAX_NODES: usize = 1500;
const MAX_TARGETS: usize = 700;
const MAX_DEPTH: usize = 32;
const MAX_CHILDREN: usize = 512;
const MAX_ACTIONS: usize = 32;
const FIRST_BATCH_TARGET_COUNT: usize = 20;
const LATER_BATCH_TARGET_COUNT: usize = 32;
const LEAST_SIDE: i32 = 2;

const STATE_ACTIVE: u32 = 1;
const STATE_DEFUNCT: u32 = 6;
const STATE_EDITABLE: u32 = 7;
const STATE_FOCUSABLE: u32 = 11;
const STATE_SELECTABLE: u32 = 22;
const STATE_SENSITIVE: u32 = 24;
const STATE_SHOWING: u32 = 25;
const STATE_CHECKABLE: u32 = 41;

const ROLE_CHECK_BOX: u32 = 7;
const ROLE_CHECK_MENU_ITEM: u32 = 8;
const ROLE_COMBO_BOX: u32 = 11;
const ROLE_DIALOG: u32 = 16;
const ROLE_FRAME: u32 = 23;
const ROLE_LIST_ITEM: u32 = 32;
const ROLE_MENU: u32 = 33;
const ROLE_MENU_ITEM: u32 = 35;
const ROLE_PAGE_TAB: u32 = 37;
const ROLE_PASSWORD_TEXT: u32 = 40;
const ROLE_POPUP_MENU: u32 = 41;
const ROLE_PUSH_BUTTON: u32 = 43;
const ROLE_RADIO_BUTTON: u32 = 44;
const ROLE_RADIO_MENU_ITEM: u32 = 45;
const ROLE_SPIN_BUTTON: u32 = 52;
const ROLE_TABLE_CELL: u32 = 56;
const ROLE_TEXT: u32 = 61;
const ROLE_TOGGLE_BUTTON: u32 = 62;
const ROLE_WINDOW: u32 = 69;
const ROLE_ENTRY: u32 = 79;
const ROLE_LINK: u32 = 88;
const ROLE_TABLE_ROW: u32 = 90;
const ROLE_TREE_ITEM: u32 = 91;
const ROLE_SWITCH: u32 = 130;

pub trait PressSink: Send + Sync + 'static {
    fn target(&self, request: u32, target: u32, x: i32, y: i32, width: i32, height: i32);
    fn batch(&self, request: u32);
    fn done(&self, request: u32, status: PressFound);
    fn pressed(&self, request: u32);
    fn click(&self, request: u32, x: i32, y: i32, width: i32, height: i32, is_secondary: bool);
    fn failed(&self, request: u32, reason: PressFailed);
}

impl PressSink for PressReport {
    fn target(&self, request: u32, target: u32, x: i32, y: i32, width: i32, height: i32) {
        PressReport::target(self, request, target, x, y, width, height);
    }

    fn batch(&self, request: u32) {
        PressReport::batch(self, request);
    }

    fn done(&self, request: u32, status: PressFound) {
        PressReport::done(self, request, status);
    }

    fn pressed(&self, request: u32) {
        PressReport::pressed(self, request);
    }

    fn click(&self, request: u32, x: i32, y: i32, width: i32, height: i32, is_secondary: bool) {
        PressReport::click(self, request, x, y, width, height, is_secondary);
    }

    fn failed(&self, request: u32, reason: PressFailed) {
        PressReport::failed(self, request, reason);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub node_deadline: Duration,
    pub total_deadline: Duration,
    pub first_batch_by: Duration,
    pub max_nodes: usize,
    pub max_targets: usize,
    pub max_depth: usize,
    pub max_children: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            node_deadline: NODE_DEADLINE,
            total_deadline: TOTAL_DEADLINE,
            first_batch_by: FIRST_BATCH_BY,
            max_nodes: MAX_NODES,
            max_targets: MAX_TARGETS,
            max_depth: MAX_DEPTH,
            max_children: MAX_CHILDREN,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Place {
    fn intersect(self, other: Self) -> Option<Self> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self
            .x
            .saturating_add(self.width)
            .min(other.x.saturating_add(other.width));
        let bottom = self
            .y
            .saturating_add(self.height)
            .min(other.y.saturating_add(other.height));

        let width = right.saturating_sub(left);
        let height = bottom.saturating_sub(top);

        (width > 0 && height > 0).then_some(Self {
            x: left,
            y: top,
            width,
            height,
        })
    }

    fn is_same_place(self, other: Self) -> bool {
        (self.x - other.x).abs() <= 2
            && (self.y - other.y).abs() <= 2
            && (self.width - other.width).abs() <= 2
            && (self.height - other.height).abs() <= 2
    }
}

#[derive(Clone, Debug)]
struct FoundTarget {
    id: u32,
    bus: String,
    path: String,
    area: Place,
    depth: usize,
    action: Option<i32>,
    is_field: bool,
    is_focusable: bool,
}

enum Command {
    Press { target: u32, is_secondary: bool },
    Cancel,
}

enum ScanOutcome {
    Finished(PressFound),
    PressedEarly { target: u32, is_secondary: bool },
    Cancelled,
}

struct ScanContext<'a> {
    a11y: &'a Connection,
    lease: &'a A11yLease,
    sink: &'a Arc<dyn PressSink>,
    request: u32,
    process: i32,
    window: Place,
    commands: &'a channel::Receiver<Command>,
    limits: &'a Limits,
}

struct Session {
    request: u32,
    commands: channel::Sender<Command>,
    done: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct State {
    sink: Option<Arc<dyn PressSink>>,
    session: Option<Session>,
}

pub struct Press {
    hub: Arc<A11yHub>,
    state: Mutex<State>,
    limits: Limits,
}

impl Press {
    pub fn over_hub(hub: Arc<A11yHub>) -> Arc<Self> {
        Self::over_hub_with(hub, Limits::default())
    }

    pub(crate) fn over_hub_with(hub: Arc<A11yHub>, limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            hub,
            state: Mutex::default(),
            limits,
        })
    }

    pub fn hears_the_compositor(self: &Arc<Self>) {
        const UNTIL_ANOTHER_IS_THERE: Duration = Duration::from_millis(500);

        let press = Arc::clone(self);

        thread::spawn(move || {
            loop {
                if let Err(error) = WaylandPress::taken().and_then(|wire| press.hears(wire)) {
                    eprintln!("vde-portal: no press-by-letters is heard for now: {error}");
                }

                press.loses_the_compositor();
                thread::sleep(UNTIL_ANOTHER_IS_THERE);
            }
        });
    }

    fn hears(&self, mut wire: WaylandPress) -> vde_wayland::Result<()> {
        let report: Arc<dyn PressSink> = Arc::new(wire.report());

        {
            let mut state = self.state.lock();

            state.sink = Some(report);
        }

        loop {
            for ask in wire.wait()? {
                self.handle(ask);
            }
        }
    }

    fn loses_the_compositor(&self) {
        let session = {
            let mut state = self.state.lock();

            state.sink = None;
            state.session.take()
        };

        stop_session(session);
    }

    pub(crate) fn handle(&self, ask: PressAsk) {
        match ask {
            PressAsk::Find {
                request,
                process,
                width,
                height,
            } => self.start_find(request, process, width, height),

            PressAsk::Press {
                request,
                target,
                is_secondary,
            } => {
                let state = self.state.lock();

                if let Some(session) = state.session.as_ref().filter(|s| s.request == request) {
                    let _ = session.commands.try_send(Command::Press {
                        target,
                        is_secondary,
                    });
                }
            }

            PressAsk::Cancel { request } => {
                let to_stop = {
                    let mut state = self.state.lock();

                    if state
                        .session
                        .as_ref()
                        .is_some_and(|session| session.request == request)
                    {
                        state.session.take()
                    } else {
                        None
                    }
                };

                stop_session(to_stop);
            }
        }
    }

    fn start_find(&self, request: u32, process: i32, width: i32, height: i32) {
        let previous = {
            let mut state = self.state.lock();

            let Some(sink) = state.sink.clone() else {
                return;
            };
            let previous = state.session.take();

            let (tx, rx) = channel::bounded(8);
            let hub = Arc::clone(&self.hub);
            let limits = self.limits;

            let handle = thread::Builder::new()
                .name("press-letters".to_owned())
                .spawn(move || {
                    block_on(run_session(
                        hub,
                        sink,
                        request,
                        process,
                        Place {
                            x: 0,
                            y: 0,
                            width: width.max(0),
                            height: height.max(0),
                        },
                        rx,
                        limits,
                    ));
                })
                .ok();

            if let Some(done) = handle {
                state.session = Some(Session {
                    request,
                    commands: tx,
                    done: Some(done),
                });
            }

            previous
        };

        stop_session(previous);
    }

    #[cfg(test)]
    pub(crate) fn set_sink(&self, sink: Arc<dyn PressSink>) {
        self.state.lock().sink = Some(sink);
    }
}

impl Drop for Press {
    fn drop(&mut self) {
        let session = self.state.lock().session.take();

        stop_session(session);
    }
}

fn stop_session(session: Option<Session>) {
    if let Some(mut session) = session {
        let _ = session.commands.try_send(Command::Cancel);

        if let Some(done) = session.done.take() {
            let _ = done.join();
        }
    }
}

async fn run_session(
    hub: Arc<A11yHub>,
    sink: Arc<dyn PressSink>,
    request: u32,
    process: i32,
    window: Place,
    commands: channel::Receiver<Command>,
    limits: Limits,
) {
    let lease = hub.acquire().await;

    if matches!(commands.try_recv(), Ok(Command::Cancel)) {
        lease.release().await;
        return;
    }

    let Some(a11y) = hub.connect().await else {
        sink.done(request, PressFound::NoAccessibility);
        lease.release().await;
        return;
    };

    let mut targets: HashMap<u32, FoundTarget> = HashMap::new();
    let context = ScanContext {
        a11y: &a11y,
        lease: &lease,
        sink: &sink,
        request,
        process,
        window,
        commands: &commands,
        limits: &limits,
    };

    match scan_window(&context, &mut targets).await {
        ScanOutcome::Cancelled => {}

        ScanOutcome::PressedEarly {
            target,
            is_secondary,
        } => {
            execute_press(
                &a11y,
                &sink,
                request,
                window,
                targets.get(&target),
                is_secondary,
                limits.node_deadline,
            )
            .await;
        }

        ScanOutcome::Finished(status) => {
            sink.done(request, status);

            if !targets.is_empty()
                && let Ok(Command::Press {
                    target,
                    is_secondary,
                }) = commands.recv().await
            {
                execute_press(
                    &a11y,
                    &sink,
                    request,
                    window,
                    targets.get(&target),
                    is_secondary,
                    limits.node_deadline,
                )
                .await;
            }
        }
    }

    drop(a11y);
    lease.release().await;
}

fn check_command(commands: &channel::Receiver<Command>) -> Option<ScanOutcome> {
    match commands.try_recv() {
        Ok(Command::Cancel) => Some(ScanOutcome::Cancelled),

        Ok(Command::Press {
            target,
            is_secondary,
        }) => Some(ScanOutcome::PressedEarly {
            target,
            is_secondary,
        }),

        Err(_) => None,
    }
}

async fn scan_window(
    ctx: &ScanContext<'_>,
    targets: &mut HashMap<u32, FoundTarget>,
) -> ScanOutcome {
    if ctx.process <= 0 || ctx.window.width < LEAST_SIDE || ctx.window.height < LEAST_SIDE {
        return ScanOutcome::Finished(PressFound::Ok);
    }

    let started = Instant::now();
    let mut apps = matching_apps(ctx.a11y, ctx.process, ctx.limits.node_deadline).await;

    if let Some(early) = check_command(ctx.commands) {
        return early;
    }

    if apps.is_empty() && ctx.lease.was_just_enabled() {
        Timer::after(JUST_ENABLED_GRACE).await;

        if let Some(early) = check_command(ctx.commands) {
            return early;
        }

        apps = matching_apps(ctx.a11y, ctx.process, ctx.limits.node_deadline).await;

        if apps.is_empty() {
            return ScanOutcome::Finished(PressFound::JustEnabled);
        }
    }

    if apps.is_empty() {
        return ScanOutcome::Finished(PressFound::NoAccessibility);
    }

    let roots = active_roots(
        ctx.a11y,
        &apps,
        ctx.limits.node_deadline,
        ctx.limits.max_children,
    )
    .await;

    if let Some(early) = check_command(ctx.commands) {
        return early;
    }

    if roots.is_empty() {
        return ScanOutcome::Finished(PressFound::Ok);
    }

    let mut visited: HashSet<(String, String)> = HashSet::new();
    let mut stack: Vec<(String, String, usize, Place)> = roots
        .into_iter()
        .rev()
        .map(|(bus, path)| (bus, path, 0, ctx.window))
        .collect();

    let mut sent_order: Vec<u32> = Vec::new();
    let mut pending_batch: Vec<FoundTarget> = Vec::new();
    let mut first_batch_sent = false;
    let mut next_id: u32 = 1;
    let mut visited_count: usize = 0;
    let mut hit_limit = false;

    while let Some((bus, path, depth, clip)) = stack.pop() {
        if let Some(early) = check_command(ctx.commands) {
            return early;
        }

        if started.elapsed() >= ctx.limits.total_deadline || visited_count >= ctx.limits.max_nodes {
            hit_limit = true;
            break;
        }

        if depth > ctx.limits.max_depth || !valid_object(&bus, &path) {
            continue;
        }

        if !visited.insert((bus.clone(), path.clone())) {
            continue;
        }

        visited_count += 1;

        let Some(info) = inspect_node(ctx.a11y, &bus, &path, ctx.limits.node_deadline).await else {
            continue;
        };

        if let Some(early) = check_command(ctx.commands) {
            return early;
        }

        if has_state(&info.states, STATE_DEFUNCT) {
            continue;
        }

        let is_popup_root = matches!(
            info.role,
            ROLE_MENU | ROLE_POPUP_MENU | ROLE_DIALOG | ROLE_WINDOW
        );
        let effective_clip = if is_popup_root { ctx.window } else { clip };

        let child_clip = if info.extents.is_some()
            && !is_popup_root
            && depth > 0
            && is_clipping_container(info.role)
        {
            info.extents
                .and_then(|ext| ext.intersect(effective_clip))
                .unwrap_or(effective_clip)
        } else {
            effective_clip
        };

        let is_showing = has_state(&info.states, STATE_SHOWING);
        let is_sensitive = has_state(&info.states, STATE_SENSITIVE);

        if is_showing
            && is_sensitive
            && let Some(extents) = info.extents
            && let Some(visible) = extents.intersect(effective_clip)
            && visible.width >= LEAST_SIDE
            && visible.height >= LEAST_SIDE
            && let Some((action, is_field)) = classify_node(&info)
        {
            let candidate = FoundTarget {
                id: next_id,
                bus: bus.clone(),
                path: path.clone(),
                area: visible,
                depth,
                action,
                is_field,
                is_focusable: has_state(&info.states, STATE_FOCUSABLE),
            };

            if let Some(existing_id) = find_same_place(&sent_order, targets, visible) {
                if should_replace(targets.get(&existing_id), &candidate) {
                    let mut updated = candidate;

                    updated.id = existing_id;
                    targets.insert(existing_id, updated);
                }
            } else if let Some(slot) = pending_batch
                .iter_mut()
                .find(|other| other.area.is_same_place(visible))
            {
                if should_replace(Some(slot), &candidate) {
                    let kept_id = slot.id;

                    *slot = candidate;
                    slot.id = kept_id;
                }
            } else if targets.len() + pending_batch.len() < ctx.limits.max_targets {
                next_id += 1;
                pending_batch.push(candidate);
            } else {
                hit_limit = true;
                break;
            }
        }

        if depth < ctx.limits.max_depth
            && is_showing
            && let Some(children) = fetch_children(
                ctx.a11y,
                &bus,
                &path,
                ctx.limits.node_deadline,
                ctx.limits.max_children,
            )
            .await
        {
            for (child_bus, child_path) in children.into_iter().rev() {
                if valid_object(&child_bus, &child_path) {
                    stack.push((child_bus, child_path, depth + 1, child_clip));
                }
            }
        }

        let should_flush = if !first_batch_sent {
            !pending_batch.is_empty()
                && (pending_batch.len() >= FIRST_BATCH_TARGET_COUNT
                    || started.elapsed() >= ctx.limits.first_batch_by)
        } else {
            pending_batch.len() >= LATER_BATCH_TARGET_COUNT
        };

        if should_flush {
            flush_batch(
                ctx.sink,
                ctx.request,
                &mut pending_batch,
                &mut sent_order,
                targets,
            );
            first_batch_sent = true;
        }
    }

    if let Some(early) = check_command(ctx.commands) {
        return early;
    }

    if !pending_batch.is_empty() {
        flush_batch(
            ctx.sink,
            ctx.request,
            &mut pending_batch,
            &mut sent_order,
            targets,
        );
    }

    ScanOutcome::Finished(if hit_limit {
        PressFound::TimedOut
    } else {
        PressFound::Ok
    })
}

fn flush_batch(
    sink: &Arc<dyn PressSink>,
    request: u32,
    pending: &mut Vec<FoundTarget>,
    sent_order: &mut Vec<u32>,
    targets: &mut HashMap<u32, FoundTarget>,
) {
    for target in pending.drain(..) {
        sink.target(
            request,
            target.id,
            target.area.x,
            target.area.y,
            target.area.width,
            target.area.height,
        );
        sent_order.push(target.id);
        targets.insert(target.id, target);
    }

    sink.batch(request);
}

fn find_same_place(
    sent_order: &[u32],
    targets: &HashMap<u32, FoundTarget>,
    area: Place,
) -> Option<u32> {
    sent_order.iter().copied().find(|id| {
        targets
            .get(id)
            .is_some_and(|existing| existing.area.is_same_place(area))
    })
}

fn should_replace(existing: Option<&FoundTarget>, candidate: &FoundTarget) -> bool {
    let Some(existing) = existing else {
        return true;
    };

    match (existing.action.is_some(), candidate.action.is_some()) {
        (false, true) => true,
        (true, false) => false,
        _ => candidate.depth > existing.depth,
    }
}

struct NodeInfo {
    states: Vec<u32>,
    role: u32,
    extents: Option<Place>,
    actions: Vec<String>,
}

async fn inspect_node(
    a11y: &Connection,
    bus: &str,
    path: &str,
    deadline: Duration,
) -> Option<NodeInfo> {
    let states_fut = async {
        let reply = a11y
            .call_method(Some(bus), path, Some(ACCESSIBLE), "GetState", &())
            .await
            .ok()?;

        reply.body().deserialize::<Vec<u32>>().ok()
    };
    let role_fut = async {
        let reply = a11y
            .call_method(Some(bus), path, Some(ACCESSIBLE), "GetRole", &())
            .await
            .ok()?;

        reply.body().deserialize::<u32>().ok()
    };
    let extents_fut = async {
        let reply = a11y
            .call_method(
                Some(bus),
                path,
                Some(COMPONENT),
                "GetExtents",
                &COORD_WINDOW,
            )
            .await
            .ok()?;
        let raw: (i32, i32, i32, i32) = reply.body().deserialize().ok()?;
        let (x, y, width, height) = valid_extents(raw)?;

        Some(Place {
            x,
            y,
            width,
            height,
        })
    };
    let actions_fut = async {
        let reply = a11y
            .call_method(Some(bus), path, Some(ACTION), "GetActions", &())
            .await
            .ok()?;
        let raw: Vec<(String, String, String)> = reply.body().deserialize().ok()?;

        Some(
            raw.into_iter()
                .take(MAX_ACTIONS)
                .map(|(name, ..)| name)
                .collect::<Vec<_>>(),
        )
    };

    let ((states, role), (extents, actions)) = with_deadline(
        deadline,
        future::zip(
            future::zip(states_fut, role_fut),
            future::zip(extents_fut, actions_fut),
        ),
    )
    .await?;

    Some(NodeInfo {
        states: states?,
        role: role?,
        extents,
        actions: actions.unwrap_or_default(),
    })
}

async fn fetch_children(
    a11y: &Connection,
    bus: &str,
    path: &str,
    deadline: Duration,
    max_children: usize,
) -> Option<Vec<(String, String)>> {
    let reply = with_deadline(
        deadline,
        a11y.call_method(Some(bus), path, Some(ACCESSIBLE), "GetChildren", &()),
    )
    .await?
    .ok()?;
    let raw: Vec<(String, OwnedObjectPath)> = reply.body().deserialize().ok()?;

    Some(
        raw.into_iter()
            .take(max_children)
            .map(|(child_bus, child_path)| (child_bus, child_path.as_str().to_owned()))
            .collect(),
    )
}

async fn matching_apps(
    a11y: &Connection,
    process: i32,
    deadline: Duration,
) -> Vec<(String, String)> {
    let Some(children) = fetch_children(a11y, REGISTRY, ROOT_AT, deadline, MAX_APPS).await else {
        return Vec::new();
    };
    let Ok(daemon) = DBusProxy::new(a11y).await else {
        return Vec::new();
    };

    let mut pids: HashMap<String, Option<i32>> = HashMap::new();
    let mut matched = Vec::new();

    for (bus, path) in children {
        if !valid_object(&bus, &path) {
            continue;
        }

        let owner_pid = if let Some(cached) = pids.get(&bus) {
            *cached
        } else {
            let pid = match bus.as_str().try_into() {
                Ok(name) => with_deadline(deadline, daemon.get_connection_unix_process_id(name))
                    .await
                    .and_then(Result::ok)
                    .and_then(|value| i32::try_from(value).ok()),
                Err(_) => None,
            };

            pids.insert(bus.clone(), pid);
            pid
        };

        if owner_pid == Some(process) {
            matched.push((bus, path));
        }
    }

    matched
}

async fn active_roots(
    a11y: &Connection,
    apps: &[(String, String)],
    deadline: Duration,
    max_children: usize,
) -> Vec<(String, String)> {
    let mut active = Vec::new();
    let mut menus = Vec::new();
    let mut showing = Vec::new();

    for (bus, path) in apps {
        let Some(windows) = fetch_children(a11y, bus, path, deadline, max_children).await else {
            continue;
        };

        for (win_bus, win_path) in windows {
            if !valid_object(&win_bus, &win_path) {
                continue;
            }

            let Some(info) = inspect_node(a11y, &win_bus, &win_path, deadline).await else {
                continue;
            };

            if has_state(&info.states, STATE_DEFUNCT) || !has_state(&info.states, STATE_SHOWING) {
                continue;
            }

            if matches!(info.role, ROLE_MENU | ROLE_POPUP_MENU) {
                menus.push((win_bus, win_path));
            } else if has_state(&info.states, STATE_ACTIVE) {
                active.push((win_bus, win_path));
            } else {
                showing.push((win_bus, win_path));
            }
        }
    }

    if !active.is_empty() {
        active.extend(menus);
        active
    } else if !showing.is_empty() {
        showing.extend(menus);
        showing
    } else {
        menus
    }
}

enum CallResult {
    Accepted,
    Refused,
    StillRunning,
}

async fn call_bool_without_cancelling(
    a11y: &Connection,
    bus: &str,
    path: &str,
    interface: &'static str,
    method: &'static str,
    body: Option<i32>,
    deadline: Duration,
) -> CallResult {
    let (tx, rx) = channel::bounded(1);
    let conn = a11y.clone();
    let bus = bus.to_owned();
    let path = path.to_owned();

    smol::spawn(async move {
        let reply = match body {
            Some(index) => {
                conn.call_method(
                    Some(bus.as_str()),
                    path.as_str(),
                    Some(interface),
                    method,
                    &index,
                )
                .await
            }

            None => {
                conn.call_method(
                    Some(bus.as_str()),
                    path.as_str(),
                    Some(interface),
                    method,
                    &(),
                )
                .await
            }
        };
        let accepted = reply
            .ok()
            .and_then(|msg| msg.body().deserialize::<bool>().ok())
            .unwrap_or(false);
        let _ = tx.try_send(accepted);
    })
    .detach();

    match with_deadline(deadline, rx.recv()).await {
        Some(Ok(true)) => CallResult::Accepted,
        Some(Ok(false) | Err(_)) => CallResult::Refused,
        None => CallResult::StillRunning,
    }
}

async fn execute_press(
    a11y: &Connection,
    sink: &Arc<dyn PressSink>,
    request: u32,
    window: Place,
    target: Option<&FoundTarget>,
    is_secondary: bool,
    deadline: Duration,
) {
    let Some(target) = target else {
        sink.failed(request, PressFailed::Gone);
        return;
    };

    let Some(fresh) = recheck_target(a11y, target, window, deadline).await else {
        sink.failed(request, PressFailed::Gone);
        return;
    };

    if is_secondary {
        sink.click(request, fresh.x, fresh.y, fresh.width, fresh.height, true);
        return;
    }

    if let Some(action_index) = target.action {
        match call_bool_without_cancelling(
            a11y,
            &target.bus,
            &target.path,
            ACTION,
            "DoAction",
            Some(action_index),
            deadline,
        )
        .await
        {
            CallResult::Accepted | CallResult::StillRunning => {
                sink.pressed(request);
                return;
            }

            CallResult::Refused => {}
        }
    }

    if target.is_field || target.is_focusable && target.action.is_none() {
        match call_bool_without_cancelling(
            a11y,
            &target.bus,
            &target.path,
            COMPONENT,
            "GrabFocus",
            None,
            deadline,
        )
        .await
        {
            CallResult::Accepted | CallResult::StillRunning if target.is_field => {
                sink.pressed(request);
                return;
            }

            CallResult::Accepted | CallResult::StillRunning | CallResult::Refused => {}
        }
    }

    sink.click(request, fresh.x, fresh.y, fresh.width, fresh.height, false);
}

async fn recheck_target(
    a11y: &Connection,
    target: &FoundTarget,
    window: Place,
    deadline: Duration,
) -> Option<Place> {
    let states_fut = async {
        let reply = a11y
            .call_method(
                Some(target.bus.as_str()),
                target.path.as_str(),
                Some(ACCESSIBLE),
                "GetState",
                &(),
            )
            .await
            .ok()?;

        reply.body().deserialize::<Vec<u32>>().ok()
    };
    let extents_fut = async {
        let reply = a11y
            .call_method(
                Some(target.bus.as_str()),
                target.path.as_str(),
                Some(COMPONENT),
                "GetExtents",
                &COORD_WINDOW,
            )
            .await
            .ok()?;
        let raw: (i32, i32, i32, i32) = reply.body().deserialize().ok()?;
        let (x, y, width, height) = valid_extents(raw)?;

        Some(Place {
            x,
            y,
            width,
            height,
        })
    };

    let (states, extents) = with_deadline(deadline, future::zip(states_fut, extents_fut)).await?;
    let states = states?;
    let extents = extents?;

    if has_state(&states, STATE_DEFUNCT)
        || !has_state(&states, STATE_SHOWING)
        || !has_state(&states, STATE_SENSITIVE)
    {
        return None;
    }

    let visible = extents.intersect(window)?;

    (visible.width >= LEAST_SIDE && visible.height >= LEAST_SIDE).then_some(visible)
}

fn classify_node(info: &NodeInfo) -> Option<(Option<i32>, bool)> {
    let action = primary_action_index(&info.actions);
    let is_field = has_state(&info.states, STATE_EDITABLE)
        || matches!(
            info.role,
            ROLE_ENTRY | ROLE_PASSWORD_TEXT | ROLE_TEXT | ROLE_SPIN_BUTTON
        );

    if is_field {
        return Some((action, true));
    }

    if action.is_some() {
        return Some((action, false));
    }

    if has_state(&info.states, STATE_CHECKABLE) || has_state(&info.states, STATE_SELECTABLE) {
        return Some((None, false));
    }

    let is_interactive_role = matches!(
        info.role,
        ROLE_PUSH_BUTTON
            | ROLE_TOGGLE_BUTTON
            | ROLE_CHECK_BOX
            | ROLE_RADIO_BUTTON
            | ROLE_SWITCH
            | ROLE_LINK
            | ROLE_PAGE_TAB
            | ROLE_MENU_ITEM
            | ROLE_CHECK_MENU_ITEM
            | ROLE_RADIO_MENU_ITEM
            | ROLE_COMBO_BOX
            | ROLE_LIST_ITEM
            | ROLE_TABLE_ROW
            | ROLE_TREE_ITEM
    ) || (info.role == ROLE_TABLE_CELL
        && has_state(&info.states, STATE_FOCUSABLE));

    is_interactive_role.then_some((None, false))
}

fn primary_action_index(actions: &[String]) -> Option<i32> {
    let preferred = [
        "press",
        "click",
        "activate",
        "open",
        "toggle",
        "push",
        "jump",
        "select",
        "expand or contract",
    ];

    for want in preferred {
        if let Some(index) = actions
            .iter()
            .position(|name| name.eq_ignore_ascii_case(want))
        {
            return i32::try_from(index).ok();
        }
    }

    actions
        .iter()
        .position(|name| {
            !name.is_empty()
                && !name.eq_ignore_ascii_case("menu")
                && !name.eq_ignore_ascii_case("show-context-menu")
                && !name.eq_ignore_ascii_case("focus")
        })
        .and_then(|index| i32::try_from(index).ok())
}

const fn is_clipping_container(role: u32) -> bool {
    !matches!(role, ROLE_FRAME | ROLE_WINDOW | ROLE_DIALOG)
}

fn has_state(states: &[u32], bit: u32) -> bool {
    let word = (bit / 32) as usize;
    let mask = 1u32 << (bit % 32);

    states.get(word).is_some_and(|bits| bits & mask != 0)
}

fn valid_object(bus: &str, path: &str) -> bool {
    !bus.is_empty() && bus.len() <= MOST_NAME && !path.is_empty() && path.len() <= MOST_PATH
}

#[cfg(test)]
mod tests;
