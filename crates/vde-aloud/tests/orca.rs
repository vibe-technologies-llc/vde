use std::{
    collections::HashMap,
    env, fs,
    future::poll_fn,
    io::{BufRead, BufReader},
    num::NonZeroUsize,
    path::PathBuf,
    pin::Pin,
    process::{self, Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_aloud::{
    Act, Aloud, Amount, CellInfo, Landmark, Node, Program, RelationKind, Role, State, TableInfo,
    TableSheet, Urgency, Voice,
};
use zbus::{
    Connection, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant, block_on,
    connection::Builder,
    export::serde::{Deserialize, Serialize},
    message::Type,
};

const PATIENCE: Duration = Duration::from_secs(20);
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const NULL_PATH: &str = "/org/a11y/atspi/null";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const TABLE: &str = "org.a11y.atspi.Table";
const TABLE_CELL: &str = "org.a11y.atspi.TableCell";
const COLLECTION: &str = "org.a11y.atspi.Collection";
const HYPERLINK: &str = "org.a11y.atspi.Hyperlink";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

const MATCH_ALL: i32 = 1;
const MATCH_ANY: i32 = 2;
const SORT_CANONICAL: u32 = 1;
const SORT_REVERSE_CANONICAL: u32 = 4;

type WireRule = (
    Vec<i32>,
    i32,
    HashMap<String, String>,
    i32,
    Vec<i32>,
    i32,
    Vec<String>,
    i32,
    bool,
);

struct Daemon {
    folder: PathBuf,
    address: String,
    child: Child,
}

impl Daemon {
    fn started(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-aloud-orca-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let socket = folder.join("bus").display().to_string();
        let rules = folder.join("bus.conf");

        fs::write(
            &rules,
            format!(
                "<busconfig><type>session</type><listen>unix:path={socket}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                 </policy></busconfig>"
            ),
        )
        .unwrap();

        let mut child = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", rules.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            folder,
            address: address.trim().to_owned(),
            child,
        }
    }

    fn connected(&self) -> Connection {
        let many = NonZeroUsize::new(100_000).unwrap();

        block_on(
            Builder::address(self.address.as_str())
                .max_queued(many)
                .build(),
        )
        .unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

async fn next(messages: &mut MessageStream) -> Option<Message> {
    poll_fn(|context| Pin::new(&mut *messages).poll_next(context))
        .await
        .and_then(Result::ok)
}

type SignalRecord = (String, String, i32, String);

struct Bus {
    program: Arc<Mutex<String>>,
    signals: Arc<Mutex<Vec<SignalRecord>>>,
    reader: Connection,
    _aloud: Aloud,
    _daemon: Daemon,
}

impl Bus {
    fn started(name: &str) -> (Self, Voice) {
        let daemon = Daemon::started(name);
        let monitor = daemon.connected();
        let signals = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&signals);
        let mut stream = MessageStream::from(&monitor);
        let empty: Vec<&str> = Vec::new();

        block_on(monitor.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus.Monitoring"),
            "BecomeMonitor",
            &(empty, 0_u32),
        ))
        .unwrap();

        thread::spawn(move || {
            block_on(async {
                while let Some(message) = next(&mut stream).await {
                    let header = message.header();

                    if header.message_type() == Type::Signal
                        && let Some(member) = header.member()
                        && let Ok((detail, first, _, any, _)) = message.body().deserialize::<(
                            String,
                            i32,
                            i32,
                            OwnedVariant,
                            HashMap<String, OwnedVariant>,
                        )>(
                        )
                    {
                        let text = String::try_from(any).unwrap_or_default();

                        kept.lock().push((member.to_string(), detail, first, text));
                    }
                }
            });
        });

        let registry = daemon.connected();
        let program = Arc::new(Mutex::new(String::new()));
        let embedded = Arc::clone(&program);
        let address = daemon.address.clone();
        let (ready, is_ready) = channel();

        thread::spawn(move || {
            block_on(async move {
                let mut calls = MessageStream::from(&registry);

                registry.request_name("org.a11y.Bus").await.unwrap();
                registry
                    .request_name("org.a11y.atspi.Registry")
                    .await
                    .unwrap();
                ready.send(()).unwrap();

                while let Some(call) = next(&mut calls).await {
                    let header = call.header();

                    if header.message_type() != Type::MethodCall {
                        continue;
                    }

                    match header.member().map(|member| member.as_str()) {
                        Some("GetAddress") => registry.reply(&header, &address).await.unwrap(),

                        Some("GetAll") => {
                            let status = HashMap::from([
                                ("IsEnabled", Variant::from(true)),
                                ("ScreenReaderEnabled", Variant::from(true)),
                            ]);

                            registry.reply(&header, &status).await.unwrap();
                        }

                        Some("Embed") => {
                            let ((who, _),): ((String, OwnedObjectPath),) =
                                call.body().deserialize().unwrap();
                            let desktop = (
                                "org.a11y.atspi.Registry",
                                OwnedObjectPath::try_from(ROOT).unwrap(),
                            );

                            *embedded.lock() = who;
                            registry.reply(&header, &(desktop,)).await.unwrap();
                        }

                        _ => {}
                    }
                }
            });
        });
        is_ready.recv().unwrap();

        let reader = daemon.connected();
        let aloud = Aloud::on_the_bus_at(
            daemon.address.clone(),
            Program {
                name: "test".to_owned(),
                toolkit: "vde-toolkit".to_owned(),
                version: "1".to_owned(),
                locale: "en".to_owned(),
            },
        )
        .unwrap();
        let voice = aloud.window(|| {});

        let bus = Self {
            program,
            signals,
            reader,
            _aloud: aloud,
            _daemon: daemon,
        };

        let began = Instant::now();

        while !voice.is_heard() || bus.who().is_empty() {
            assert!(began.elapsed() < PATIENCE, "never embedded");

            thread::sleep(Duration::from_millis(5));
        }

        (bus, voice)
    }

    fn who(&self) -> String {
        self.program.lock().clone()
    }

    fn call<B>(&self, path: &str, interface: &str, member: &str, body: &B) -> zbus::Result<Message>
    where
        B: Serialize + zbus::DynamicType,
    {
        block_on(self.reader.call_method(
            Some(self.who().as_str()),
            path,
            Some(interface),
            member,
            body,
        ))
    }

    fn asked<T>(&self, path: &str, interface: &str, member: &str) -> T
    where
        T: for<'a> Deserialize<'a> + zbus::Type,
    {
        self.call(path, interface, member, &())
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn prop<T>(&self, path: &str, interface: &str, name: &str) -> T
    where
        T: TryFrom<OwnedVariant>,
        <T as TryFrom<OwnedVariant>>::Error: std::fmt::Debug,
    {
        let value: OwnedVariant = self
            .call(path, PROPERTIES, "Get", &(interface, name))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();

        T::try_from(value).unwrap()
    }

    fn window_path(&self) -> String {
        let began = Instant::now();

        loop {
            let children: Vec<(String, OwnedObjectPath)> =
                self.asked(ROOT, ACCESSIBLE, "GetChildren");

            if let Some((_, path)) = children.into_iter().next() {
                return path.to_string();
            }

            assert!(began.elapsed() < PATIENCE, "window never appeared");

            thread::sleep(Duration::from_millis(5));
        }
    }
}

fn bitmask(bits: &[u32]) -> Vec<i32> {
    let mut words = vec![0_u32; 5];

    for &bit in bits {
        let word = (bit / 32) as usize;

        if word < words.len() {
            words[word] |= 1 << (bit % 32);
        }
    }

    words.into_iter().map(u32::cast_signed).collect()
}

fn empty_rule() -> WireRule {
    (
        Vec::new(),
        0,
        HashMap::new(),
        0,
        Vec::new(),
        0,
        Vec::new(),
        0,
        false,
    )
}

#[derive(Debug)]
struct BigSheet {
    rows: usize,
    columns: usize,
    selected: usize,
    reads: Arc<AtomicUsize>,
}

impl TableSheet for BigSheet {
    fn rows(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.columns
    }

    fn cell_name(&self, row: usize, column: usize) -> Option<String> {
        self.reads.fetch_add(1, Ordering::Relaxed);

        if row >= self.rows || column >= self.columns {
            return None;
        }

        Some(match column {
            0 => format!("File {row}"),
            1 => format!("{row} KB"),
            _ => format!("Kind {row}"),
        })
    }

    fn is_row_selected(&self, row: usize) -> bool {
        row == self.selected
    }

    fn selected_rows(&self) -> Vec<usize> {
        vec![self.selected]
    }

    fn selected_row_count(&self) -> usize {
        1
    }

    fn row_is_expandable(&self, row: usize) -> bool {
        row % 2 == 0
    }

    fn row_is_expanded(&self, row: usize) -> bool {
        row == 0
    }

    fn row_level(&self, row: usize) -> Option<u8> {
        Some(if row % 2 == 0 { 1 } else { 2 })
    }
}

fn big_table_tree(total_rows: usize, reads: Arc<AtomicUsize>) -> Node {
    let head_name = Node::of(10, Role::ColumnHeader).named("Name");
    let head_size = Node::of(11, Role::ColumnHeader).named("Size");
    let head_kind = Node::of(12, Role::ColumnHeader).named("Kind");

    let drawn_rows: Vec<Node> = (0..10)
        .map(|row| {
            let mut row_node = Node::of(100 + row as u64, Role::TableRow)
                .named(format!("File {row}"))
                .holding(vec![
                    {
                        let mut cell = Node::of(1000 + row as u64 * 3, Role::TableCell)
                            .named(format!("File {row}"));

                        cell.cell = Some(CellInfo {
                            table: 20,
                            row,
                            column: 0,
                            row_span: 1,
                            column_span: 1,
                        });
                        cell
                    },
                    {
                        let mut cell = Node::of(1000 + row as u64 * 3 + 1, Role::TableCell)
                            .named(format!("{row} KB"));

                        cell.cell = Some(CellInfo {
                            table: 20,
                            row,
                            column: 1,
                            row_span: 1,
                            column_span: 1,
                        });
                        cell
                    },
                    {
                        let mut cell = Node::of(1000 + row as u64 * 3 + 2, Role::TableCell)
                            .named(format!("Kind {row}"));

                        cell.cell = Some(CellInfo {
                            table: 20,
                            row,
                            column: 2,
                            row_span: 1,
                            column_span: 1,
                        });
                        cell
                    },
                ]);

            row_node.place = Some((row + 1, total_rows));
            row_node.level = Some(if row % 2 == 0 { 1 } else { 2 });

            if row % 2 == 0 {
                row_node.states = row_node
                    .states
                    .with(State::Expandable)
                    .with_if(row == 0, State::Expanded)
                    .with_if(row != 0, State::Collapsed);
            }

            if row == 5 {
                row_node.states = row_node.states.with(State::Selected);
            }

            row_node
        })
        .collect();

    let mut table = Node::of(20, Role::Table).named("Files").holding(drawn_rows);

    table.table = Some(TableInfo {
        rows: total_rows,
        columns: 3,
        headers: vec![10, 11, 12],
        header_names: vec!["Name".to_owned(), "Size".to_owned(), "Kind".to_owned()],
        selected_rows: Vec::new(),
        sheet: Some(Arc::new(BigSheet {
            rows: total_rows,
            columns: 3,
            selected: 5,
            reads,
        })),
    });

    Node::of(0, Role::Window)
        .named("Files")
        .in_state(State::Active)
        .holding(vec![head_name, head_size, head_kind, table])
}

#[test]
fn orca_reads_tables_headers_selection_unfolding_and_undrawn_cells_of_100_000_rows() {
    let (bus, voice) = Bus::started("table");
    let reads = Arc::new(AtomicUsize::new(0));

    let t_small = Instant::now();
    let small_tree = big_table_tree(100, Arc::clone(&reads));
    let small_elapsed = t_small.elapsed();

    let t_large = Instant::now();
    let large_tree = big_table_tree(100_000, Arc::clone(&reads));
    let large_elapsed = t_large.elapsed();

    assert_eq!(reads.load(Ordering::Relaxed), 0);
    assert_eq!(small_tree.children.len(), large_tree.children.len());
    assert!(
        large_elapsed < small_elapsed * 20 + Duration::from_millis(5),
        "100k tree cost grew: small={small_elapsed:?}, large={large_elapsed:?}"
    );

    voice.shows(large_tree);

    let win = bus.window_path();
    let win_prefix = win.strip_suffix("/0").unwrap();
    let table_path = format!("{win_prefix}/20");

    assert_eq!(reads.load(Ordering::Relaxed), 0);

    let n_rows: i32 = bus.prop(&table_path, TABLE, "NRows");
    let n_cols: i32 = bus.prop(&table_path, TABLE, "NColumns");
    let n_selected: i32 = bus.prop(&table_path, TABLE, "NSelectedRows");

    assert_eq!(n_rows, 100_000);
    assert_eq!(n_cols, 3);
    assert_eq!(n_selected, 1);

    let col_desc: String = bus
        .call(&table_path, TABLE, "GetColumnDescription", &(1_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(col_desc, "Size");

    let (_, header_path): (String, OwnedObjectPath) = bus
        .call(&table_path, TABLE, "GetColumnHeader", &(1_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    let header_name: String = bus.prop(header_path.as_str(), ACCESSIBLE, "Name");

    assert_eq!(header_name, "Size");

    let (_, drawn_cell): (String, OwnedObjectPath) = bus
        .call(&table_path, TABLE, "GetAccessibleAt", &(2_i32, 1_i32))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(
        bus.prop::<String>(drawn_cell.as_str(), ACCESSIBLE, "Name"),
        "2 KB"
    );

    let span: (bool, i32, i32, i32, i32) =
        bus.asked(drawn_cell.as_str(), TABLE_CELL, "GetRowColumnSpan");

    assert_eq!(span, (true, 2, 1, 1, 1));

    let headers: Vec<(String, OwnedObjectPath)> =
        bus.asked(drawn_cell.as_str(), TABLE_CELL, "GetColumnHeaderCells");

    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].1, header_path);

    let (_, far_cell): (String, OwnedObjectPath) = bus
        .call(&table_path, TABLE, "GetAccessibleAt", &(50_000_i32, 0_i32))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(
        bus.prop::<String>(far_cell.as_str(), ACCESSIBLE, "Name"),
        "File 50000"
    );
    assert_eq!(reads.load(Ordering::Relaxed), 1);

    let far_span: (bool, i32, i32, i32, i32) =
        bus.asked(far_cell.as_str(), TABLE_CELL, "GetRowColumnSpan");

    assert_eq!(far_span, (true, 50_000, 0, 1, 1));

    let scrolled: bool = bus
        .call(far_cell.as_str(), COMPONENT, "ScrollTo", &(0_u32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert!(scrolled);

    let began = Instant::now();
    let mut got_scroll = false;

    while began.elapsed() < PATIENCE {
        for asked in voice.asked() {
            if asked.node == 20 && asked.act == Act::ScrollToRow(50_000) {
                got_scroll = true;
            }
        }

        if got_scroll {
            break;
        }

        thread::sleep(Duration::from_millis(5));
    }

    assert!(
        got_scroll,
        "ScrollTo on undrawn cell never asked ScrollToRow"
    );

    let selected: Vec<i32> = bus.asked(&table_path, TABLE, "GetSelectedRows");

    assert_eq!(selected, [5]);

    let is_row_5: bool = bus
        .call(&table_path, TABLE, "IsRowSelected", &(5_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert!(is_row_5);

    let extents: (bool, i32, i32, i32, i32, bool) = bus
        .call(&table_path, TABLE, "GetRowColumnExtentsAtIndex", &(16_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(extents, (true, 5, 1, 1, 1, true));

    let added: bool = bus
        .call(&table_path, TABLE, "AddRowSelection", &(7_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    let removed: bool = bus
        .call(&table_path, TABLE, "RemoveRowSelection", &(5_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert!(added);
    assert!(removed);

    let began = Instant::now();
    let mut got_add = false;
    let mut got_remove = false;

    while began.elapsed() < PATIENCE && !(got_add && got_remove) {
        for asked in voice.asked() {
            if asked.node == 20 && asked.act == Act::AddRowSelection(7) {
                got_add = true;
            }

            if asked.node == 20 && asked.act == Act::RemoveRowSelection(5) {
                got_remove = true;
            }
        }

        thread::sleep(Duration::from_millis(5));
    }

    assert!(got_add && got_remove);
}

#[test]
fn orca_structural_navigation_finds_headings_landmarks_links_relations_and_live_regions() {
    let (bus, voice) = Bus::started("nav");

    let mut heading1 = Node::of(1, Role::Heading).named("Settings");

    heading1.level = Some(1);

    let mut heading2 = Node::of(2, Role::Heading).named("Network");

    heading2.level = Some(2);

    let mut link = Node::of(3, Role::Link)
        .named("Open website")
        .in_state(State::Focusable)
        .linked_to("https://example.org");

    link.acts.press = true;

    let label = Node::of(4, Role::Label).named("Hostname");
    let description = Node::of(5, Role::Paragraph).named("Used on the local network");
    let mut error = Node::of(6, Role::Paragraph).named("Hostname cannot be empty");

    error.speaks = Some(Urgency::Urgent);

    let field = Node::of(7, Role::Entry)
        .named("Hostname")
        .in_state(State::Focusable)
        .in_state(State::InvalidEntry)
        .related(RelationKind::LabelledBy, 4)
        .related(RelationKind::DescribedBy, 5)
        .related(RelationKind::ErrorMessage, 6);

    let mut notice = Node::of(8, Role::StatusBar).named("Saved");

    notice.speaks = Some(Urgency::Polite);

    let sidebar = Node::of(9, Role::Landmark)
        .named("Sidebar")
        .with_landmark(Landmark::Navigation);
    let search = Node::of(10, Role::Landmark)
        .named("Search")
        .with_landmark(Landmark::Search);
    let main = Node::of(11, Role::Landmark)
        .with_landmark(Landmark::Main)
        .holding(vec![
            heading1,
            heading2,
            link,
            label,
            description,
            field,
            error,
            notice,
        ]);

    let mut list = Node::of(12, Role::List).named("Items");

    list.set_size = Some(100_000);

    let mut item = Node::of(13, Role::ListItem).named("Seventh");

    item.place = Some((7, 100_000));
    list.children.push(item);

    let window = Node::of(0, Role::Window)
        .named("Demo")
        .in_state(State::Active)
        .holding(vec![sidebar, search, main, list]);

    voice.shows(window);

    let win = bus.window_path();
    let prefix = win.strip_suffix("/0").unwrap();

    let mut rule = empty_rule();

    rule.4 = bitmask(&[Role::Heading.number()]);
    rule.5 = MATCH_ANY;

    let headings: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatches",
            &(rule, SORT_CANONICAL, 0_i32, true),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(headings.len(), 2);

    let mut level2_rule = empty_rule();

    level2_rule.4 = bitmask(&[Role::Heading.number()]);
    level2_rule.5 = MATCH_ALL;
    level2_rule.2.insert("level".to_owned(), "2".to_owned());
    level2_rule.3 = MATCH_ALL;

    let level2: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatches",
            &(level2_rule, SORT_CANONICAL, 0_i32, true),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(level2.len(), 1);
    assert_eq!(level2[0].1.as_str(), format!("{prefix}/2"));

    let mut landmark_rule = empty_rule();

    landmark_rule.4 = bitmask(&[Role::Landmark.number()]);
    landmark_rule.5 = MATCH_ANY;

    let landmarks: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatches",
            &(landmark_rule, SORT_CANONICAL, 0_i32, true),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(landmarks.len(), 3);

    let mut link_rule = empty_rule();

    link_rule.4 = bitmask(&[Role::Link.number()]);
    link_rule.5 = MATCH_ANY;
    link_rule.0 = bitmask(&[State::Focusable.bit()]);
    link_rule.1 = MATCH_ALL;

    let links: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatches",
            &(link_rule, SORT_CANONICAL, 0_i32, true),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(links.len(), 1);

    let uri: String = bus
        .call(links[0].1.as_str(), HYPERLINK, "GetURI", &(0_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(uri, "https://example.org");
    assert!(bus.asked::<bool>(links[0].1.as_str(), HYPERLINK, "IsValid"));

    let mut live_rule = empty_rule();

    live_rule.2.insert(
        "container-live".to_owned(),
        "off:polite:assertive".to_owned(),
    );
    live_rule.3 = MATCH_ANY;

    let live: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatches",
            &(live_rule, SORT_CANONICAL, 0_i32, true),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(live.len(), 2);

    let field_path = format!("{prefix}/7");
    let relations: Vec<(u32, Vec<(String, OwnedObjectPath)>)> =
        bus.asked(&field_path, ACCESSIBLE, "GetRelationSet");
    let rel_kinds: Vec<u32> = relations.iter().map(|(kind, _)| *kind).collect();

    assert_eq!(
        rel_kinds,
        [
            RelationKind::LabelledBy.number(),
            RelationKind::DescribedBy.number(),
            RelationKind::ErrorMessage.number()
        ]
    );

    let label_relations: Vec<(u32, Vec<(String, OwnedObjectPath)>)> =
        bus.asked(&format!("{prefix}/4"), ACCESSIBLE, "GetRelationSet");

    assert_eq!(label_relations[0].0, RelationKind::LabelFor.number());
    assert_eq!(label_relations[0].1[0].1.as_str(), field_path);

    let list_attrs: HashMap<String, String> =
        bus.asked(&format!("{prefix}/12"), ACCESSIBLE, "GetAttributes");
    let item_attrs: HashMap<String, String> =
        bus.asked(&format!("{prefix}/13"), ACCESSIBLE, "GetAttributes");
    let list_states: Vec<u32> = bus.asked(&format!("{prefix}/12"), ACCESSIBLE, "GetState");

    assert_eq!(
        list_attrs.get("setsize").map(String::as_str),
        Some("100000")
    );
    assert_eq!(item_attrs.get("posinset").map(String::as_str), Some("7"));
    assert_eq!(
        item_attrs.get("setsize").map(String::as_str),
        Some("100000")
    );
    assert_eq!(list_states[0] & (1 << 31), 0);

    let mut rev_rule = empty_rule();

    rev_rule.4 = bitmask(&[Role::Heading.number()]);
    rev_rule.5 = MATCH_ANY;

    let reversed: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatches",
            &(rev_rule, SORT_REVERSE_CANONICAL, 0_i32, true),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(reversed[0].1.as_str(), format!("{prefix}/2"));
    assert_eq!(reversed[1].1.as_str(), format!("{prefix}/1"));

    let mut any_heading = empty_rule();

    any_heading.4 = bitmask(&[Role::Heading.number()]);
    any_heading.5 = MATCH_ANY;

    let heading1_path = OwnedObjectPath::try_from(format!("{prefix}/1")).unwrap();
    let heading2_path = OwnedObjectPath::try_from(format!("{prefix}/2")).unwrap();

    let after_first: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatchesTo",
            &(
                heading1_path,
                any_heading.clone(),
                SORT_CANONICAL,
                2_u32,
                false,
                0_i32,
                true,
            ),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(after_first.len(), 1);
    assert_eq!(after_first[0].1.as_str(), format!("{prefix}/2"));

    let before_second: Vec<(String, OwnedObjectPath)> = bus
        .call(
            &win,
            COLLECTION,
            "GetMatchesFrom",
            &(
                heading2_path,
                any_heading,
                SORT_CANONICAL,
                2_u32,
                0_i32,
                true,
            ),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(before_second.len(), 1);
    assert_eq!(before_second[0].1.as_str(), format!("{prefix}/1"));
}

#[test]
fn hostile_questions_are_bounded_and_refused_without_crashing() {
    let (bus, voice) = Bus::started("hostile");
    let reads = Arc::new(AtomicUsize::new(0));

    voice.shows(big_table_tree(50, reads));

    let win = bus.window_path();
    let prefix = win.strip_suffix("/0").unwrap();
    let table_path = format!("{prefix}/20");

    for (row, col) in [(-1_i32, 0_i32), (0, -1), (50, 0), (0, 3), (i32::MAX, 0)] {
        let (_, path): (String, OwnedObjectPath) = bus
            .call(&table_path, TABLE, "GetAccessibleAt", &(row, col))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();

        assert_eq!(path.as_str(), NULL_PATH);

        let index: i32 = bus
            .call(&table_path, TABLE, "GetIndexAt", &(row, col))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();

        assert_eq!(index, -1);

        let extent: i32 = bus
            .call(&table_path, TABLE, "GetRowExtentAt", &(row, col))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();

        assert_eq!(extent, 0);
    }

    let neg_row: i32 = bus
        .call(&table_path, TABLE, "GetRowAtIndex", &(-5_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(neg_row, -1);

    let bad_header: (String, OwnedObjectPath) = bus
        .call(&table_path, TABLE, "GetColumnHeader", &(-1_i32,))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(bad_header.1.as_str(), NULL_PATH);

    let mut endless = empty_rule();

    endless.4 = vec![0; 10_000];
    endless.5 = MATCH_ANY;

    assert!(
        bus.call(
            &win,
            COLLECTION,
            "GetMatches",
            &(endless, SORT_CANONICAL, 0_i32, true)
        )
        .is_err()
    );

    let mut endless_attrs = empty_rule();

    for i in 0..200 {
        endless_attrs.2.insert(format!("k{i}"), format!("v{i}"));
    }

    endless_attrs.3 = MATCH_ANY;

    assert!(
        bus.call(
            &win,
            COLLECTION,
            "GetMatches",
            &(endless_attrs, SORT_CANONICAL, 0_i32, true),
        )
        .is_err()
    );

    assert!(
        bus.call(&format!("{prefix}/999999"), ACCESSIBLE, "GetRole", &(),)
            .is_err()
    );

    assert!(
        bus.call(
            &format!("{prefix}/20/cell/999999/0"),
            ACCESSIBLE,
            "GetRole",
            &(),
        )
        .is_err()
    );

    drop(voice);

    let began = Instant::now();

    while began.elapsed() < PATIENCE {
        if bus.call(&win, ACCESSIBLE, "GetRole", &()).is_err() {
            return;
        }

        thread::sleep(Duration::from_millis(10));
    }

    panic!("closed window was still answered");
}

#[test]
fn progress_is_told_at_most_once_a_second_and_immediately_at_its_end() {
    let (bus, voice) = Bus::started("progress");
    let frame = |now: f64| {
        let mut bar = Node::of(1, Role::ProgressBar).named("Download");

        bar.amount = Some(Amount {
            now,
            least: 0.0,
            most: 100.0,
            step: 1.0,
            told: format!("{now:.0}%"),
        });

        Node::of(0, Role::Window)
            .named("Downloads")
            .in_state(State::Active)
            .holding(vec![bar])
    };

    voice.shows(frame(10.0));

    let _ = bus.window_path();

    voice.shows(frame(20.0));
    voice.shows(frame(30.0));
    voice.shows(frame(40.0));
    thread::sleep(Duration::from_millis(150));

    let mid: Vec<&str> = {
        let signals = bus.signals.lock();

        assert!(
            !signals.iter().any(|(member, ..)| member == "Announcement"),
            "progress bar must not emit duplicate Announcement signals: {signals:?}"
        );
        signals
            .iter()
            .filter(|(member, detail, ..)| {
                member == "PropertyChange" && detail == "accessible-value"
            })
            .map(|_| "value")
            .collect()
    };

    assert!(
        mid.is_empty(),
        "sub-second progress updates were not throttled"
    );

    voice.shows(frame(100.0));
    voice.shows(frame(100.0));

    let began = Instant::now();

    while began.elapsed() < PATIENCE {
        let signals = bus.signals.lock();
        let value_changes = signals
            .iter()
            .filter(|(member, detail, ..)| {
                member == "PropertyChange" && detail == "accessible-value"
            })
            .count();

        if value_changes >= 1 {
            assert_eq!(value_changes, 1);
            assert!(!signals.iter().any(|(member, ..)| member == "Announcement"));

            return;
        }

        drop(signals);
        thread::sleep(Duration::from_millis(10));
    }

    panic!("100% progress accessible-value was never emitted at its end");
}
