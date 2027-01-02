use std::{
    env, fs,
    os::unix::fs::symlink,
    path::PathBuf,
    process,
    time::{Duration, Instant},
};

use super::{Load, Reader, Wants};
use crate::{belongs::Belongs, graphics::Engine, machine::Flow, process::Process};

struct Made {
    root: PathBuf,
    reader: Reader,
    begun: Instant,
}

impl Made {
    fn new(name: &str) -> Self {
        let root = env::temp_dir().join(format!("vde-load-{name}-{}", process::id()));

        let _ = fs::remove_dir_all(&root);

        fs::create_dir_all(root.join("proc")).unwrap();
        fs::create_dir_all(root.join("sys")).unwrap();

        let mut made = Self {
            reader: Reader::below(["proc", "sys", "share"].map(|name| root.join(name))),
            root,
            begun: Instant::now(),
        };

        made.puts("sys/block/sda/device/model", "disk");
        made.puts("sys/class/net/eth0/device/vendor", "card");
        made.puts("proc/meminfo", "MemTotal: 100 kB\nMemAvailable: 40 kB\n");
        made.has_worked_for(0, 0);
        made
    }

    fn puts(&mut self, at: &str, text: &str) {
        let path = self.root.join(at);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn has_worked_for(&mut self, busy: u64, idle: u64) {
        self.puts(
            "proc/stat",
            &format!("cpu {busy} 0 0 {idle}\ncpu0 {busy} 0 0 {idle}\n"),
        );
    }

    fn has_a_card(&mut self, name: &str, address: &str) {
        let (card, device) = (
            self.root.join("sys/class/drm").join(name),
            self.root.join("sys/devices").join(address),
        );

        fs::create_dir_all(&card).unwrap();
        fs::create_dir_all(&device).unwrap();
        symlink(device, card.join("device")).unwrap();
    }

    fn has_a_process(&mut self, pid: u32, name: &str, ticks: u64) {
        self.puts(
            &format!("proc/{pid}/stat"),
            &format!(
                "{pid} ({name}) S 1 1 1 0 -1 0 0 0 0 0 {ticks} 0 0 0 20 0 2 0 {} 0 0\n",
                pid * 10
            ),
        );
        self.puts(&format!("proc/{pid}/statm"), "900 30 20 1 0 1 0\n");
    }

    fn read_after(&mut self, seconds: u64) -> Load {
        self.reads_only(seconds, Wants::EVERYTHING)
    }

    fn reads_only(&mut self, seconds: u64, wants: Wants) -> Load {
        self.reader
            .read(self.begun + Duration::from_secs(seconds), wants)
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn of(load: &Load, pid: u32) -> &Process {
    load.processes
        .iter()
        .find(|process| process.who.pid == pid)
        .unwrap()
}

#[test]
fn work_is_told_as_a_share_of_the_whole_machine_since_the_last_look() {
    let mut made = Made::new("work");

    made.has_a_process(5, "worker", 1_000);
    made.has_worked_for(2_000, 0);

    let first = made.read_after(0);

    assert_eq!(first.machine.processor, 0.0);
    assert_eq!(of(&first, 5).processor, 0.0);
    assert_eq!(first.machine.memory.used, 60 << 10);

    made.has_a_process(5, "worker", 1_050);
    made.has_a_process(6, "newcomer", 25);
    made.has_worked_for(2_100, 100);

    let second = made.read_after(1);

    assert_eq!(second.machine.processor, 0.5);
    assert_eq!(second.machine.cores, [0.5]);
    assert_eq!(of(&second, 5).processor, 0.25);
    assert_eq!(of(&second, 6).processor, 0.125);
    assert_eq!(of(&second, 5).memory, 10 * made.reader.page);
}

#[test]
fn who_a_process_is_is_looked_at_again_once_it_has_become_another_program() {
    let mut made = Made::new("becomes");

    made.has_a_process(5, "sh", 0);
    made.puts("proc/5/cmdline", "sh\0run");
    made.puts("proc/5/cgroup", "0::/user.slice/session-2.scope\n");

    let first = made.read_after(0);

    assert_eq!(*of(&first, 5).command, ["sh", "run"]);
    assert_eq!(*of(&first, 5).belongs, Belongs::Loose);

    made.read_after(1);
    made.puts("proc/5/cmdline", "mail\0");
    made.puts("proc/5/cgroup", "0::/app.slice/app-VDE-mail-7.scope\n");

    assert_eq!(*of(&made.read_after(2), 5).command, ["sh", "run"]);

    made.has_a_process(5, "mail", 0);

    let last = made.read_after(3);

    assert_eq!(&*of(&last, 5).name, "mail");
    assert_eq!(*of(&last, 5).command, ["mail"]);
    assert_eq!(
        *of(&last, 5).belongs,
        Belongs::Program {
            id: "mail".to_owned(),
            group: "/app.slice/app-VDE-mail-7.scope".to_owned(),
        }
    );
}

#[test]
fn what_goes_through_disks_and_networks_is_told_for_each_second() {
    let mut made = Made::new("flows");
    let moves = |made: &mut Made, much: u64| {
        made.puts(
            "proc/diskstats",
            &format!(" 8 0 sda 1 0 {much} 0 1 0 {much} 0\n 7 0 loop0 1 0 999 0 1 0 999 0\n"),
        );
        made.puts(
            "proc/net/dev",
            &format!("h\nh\n eth0: {much} 0 0 0 0 0 0 0 {much} 0 0 0 0 0 0 0\n"),
        );
        made.puts(
            "proc/5/io",
            &format!("rchar: 9\nread_bytes: {much}\nwrite_bytes: 0\n"),
        );
    };

    made.has_a_process(5, "copies", 0);
    moves(&mut made, 0);

    let first = made.read_after(0);

    assert_eq!(of(&first, 5).disk, Some(Flow::default()));

    moves(&mut made, 100);

    let second = made.read_after(2);

    assert_eq!(second.machine.disk.inward, 100.0 * 512.0 / 2.0);
    assert_eq!(second.machine.network.outward, 50.0);
    assert_eq!(of(&second, 5).disk.unwrap().inward, 50.0);
}

#[test]
fn what_a_program_draws_is_found_a_moment_after_it_is_first_seen() {
    let mut made = Made::new("draws");
    let draws = |made: &mut Made, spent: u64| {
        made.puts(
            "proc/5/fdinfo/9",
            &format!(
                "drm-client-id: 4\ndrm-pdev: 0000:03:00.0\ndrm-resident-vram: 8 KiB\ndrm-engine-gfx: {spent} ns\n"
            ),
        );
    };

    made.has_a_process(5, "game", 0);
    draws(&mut made, 0);
    fs::create_dir_all(made.root.join("proc/5/fd")).unwrap();
    symlink("/dev/dri/renderD128", made.root.join("proc/5/fd/9")).unwrap();
    symlink("/dev/null", made.root.join("proc/5/fd/0")).unwrap();
    made.has_a_card("card1", "0000:03:00.0");
    made.puts("sys/devices/0000:03:00.0/mem_info_vram_used", "7\n");
    made.puts("sys/devices/0000:03:00.0/mem_info_vram_total", "70\n");
    made.puts(
        "sys/class/drm/card1-DP-1/device/mem_info_vram_total",
        "900\n",
    );

    assert_eq!(of(&made.read_after(0), 5).graphics, None);
    assert_eq!(of(&made.read_after(1), 5).graphics.unwrap().memory, 8 << 10);

    draws(&mut made, 250_000_000);

    let load = made.read_after(2);

    assert_eq!(of(&load, 5).graphics.unwrap().busy, 0.25);

    let [card] = &load.machine.graphics[..] else {
        panic!("{:?}", load.machine.graphics);
    };

    assert_eq!(
        (card.busy, card.used, card.total),
        (Some(0.25), Some(7), Some(70))
    );
    assert_eq!(card.engines[0], (Engine::Drawing, 0.25));
    assert_eq!(card.engines.len(), Engine::ALL.len());
}

#[test]
fn a_card_tells_its_warmth_and_one_that_sleeps_is_not_woken_to_be_asked() {
    let mut made = Made::new("cards");

    made.has_a_card("card0", "0000:01:00.0");
    made.has_a_card("card1", "0000:03:00.0");
    made.puts("sys/devices/0000:01:00.0/vendor", "0x10de\n");
    made.puts(
        "sys/devices/0000:01:00.0/power/runtime_status",
        "suspended\n",
    );
    made.puts("sys/devices/0000:01:00.0/mem_info_vram_total", "900\n");
    made.puts("sys/devices/0000:03:00.0/vendor", "0x1002\n");
    made.puts("sys/devices/0000:03:00.0/device", "0x7480\n");
    made.puts("sys/devices/0000:03:00.0/revision", "0xcf\n");
    made.puts("sys/devices/0000:03:00.0/gpu_busy_percent", "40\n");
    made.puts("sys/devices/0000:03:00.0/mem_info_vram_total", "70\n");
    made.puts(
        "sys/devices/0000:03:00.0/hwmon/hwmon4/temp1_input",
        "43000\n",
    );
    made.puts(
        "sys/devices/0000:03:00.0/hwmon/hwmon4/power1_average",
        "22500000\n",
    );
    made.puts(
        "sys/devices/0000:03:00.0/hwmon/hwmon4/freq1_input",
        "2400000000\n",
    );
    made.puts(
        "share/libdrm/amdgpu.ids",
        "7480,\tCF,\tAMD Radeon RX 7600\n",
    );

    let cards = made.read_after(0).machine.graphics;

    assert_eq!(&*cards[0].name, "AMD Radeon RX 7600");
    assert_eq!(cards[0].busy, Some(0.4));
    assert_eq!(cards[0].warmth, Some(43.0));
    assert_eq!(cards[0].power, Some(22.5));
    assert_eq!(cards[0].clock, Some(2_400_000_000));
    assert_eq!(&*cards[1].name, "NVIDIA");
    assert!(cards[1].is_asleep);
    assert_eq!(cards[1].total, None);
}

#[test]
fn a_processor_tells_how_fast_and_how_warm_it_is() {
    let mut made = Made::new("chip");

    made.puts(
        "proc/cpuinfo",
        "model name\t: AMD Ryzen 7 7800X3D 8-Core Processor\n",
    );
    made.puts(
        "sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
        "4200000\n",
    );
    made.puts("sys/class/hwmon/hwmon1/name", "nvme\n");
    made.puts("sys/class/hwmon/hwmon2/name", "k10temp\n");
    made.puts("sys/class/hwmon/hwmon2/temp1_input", "51250\n");

    let machine = made.read_after(0).machine;

    assert_eq!(&*machine.processor_name, "AMD Ryzen 7 7800X3D");
    assert_eq!(machine.clock, Some(4_200_000_000));
    assert_eq!(machine.warmth, Some(51.25));
}

#[test]
fn what_was_swapped_out_belongs_to_the_program_that_holds_it() {
    let mut made = Made::new("swapped");

    made.has_a_process(7, "held", 0);
    made.puts(
        "proc/7/status",
        "Name:\theld\nVmRSS:\t     90 kB\nRssAnon:\t      40 kB\nVmSwap:\t     300 kB\n",
    );

    let page = made.reader.page;
    let memory = |load: &Load| load.processes[0].memory;

    assert_eq!(memory(&made.read_after(0)), 10 * page);

    made.puts(
        "proc/meminfo",
        "MemTotal: 100 kB\nMemAvailable: 40 kB\nSwapTotal: 800 kB\nSwapFree: 500 kB\n",
    );

    assert_eq!(memory(&made.read_after(1)), 340 << 10);
}

#[test]
fn a_process_that_ended_is_forgotten_and_its_number_begins_anew() {
    let mut made = Made::new("anew");

    made.has_a_process(5, "first", 900);
    made.read_after(0);
    fs::remove_dir_all(made.root.join("proc/5")).unwrap();

    assert!(made.read_after(1).processes.is_empty());
    assert!(made.reader.known.is_empty());

    made.has_a_process(5, "second", 3);
    made.has_worked_for(10, 90);

    assert_eq!(of(&made.read_after(2), 5).processor, 0.03);
}

#[test]
fn this_very_process_is_found_on_this_very_machine() {
    let mut reader = Reader::of_this_machine();

    reader.read(Instant::now(), Wants::EVERYTHING);

    let load = reader.read(Instant::now() + Duration::from_secs(1), Wants::EVERYTHING);
    let own = of(&load, process::id());

    assert!(own.memory > 0);
    assert!(own.threads > 0);
    assert!(own.disk.is_some());
    assert!(own.command[0].contains("vde_load"));
    assert!(load.machine.memory.total > load.machine.memory.used);
    assert!(!load.machine.cores.is_empty());
}

#[test]
#[ignore = "measures this machine and is looked at by a person"]
fn a_look_at_everything_that_runs_is_quick() {
    let mut reader = Reader::of_this_machine();

    for look in 0..20 {
        let begun = Instant::now();
        let load = reader.read(begun, Wants::EVERYTHING);

        println!(
            "look {look}: {:?}, {} processes, processor {:.2}, graphics {:?}",
            begun.elapsed(),
            load.processes.len(),
            load.machine.processor,
            load.machine.graphics,
        );

        if look == 19 {
            let mut all = load.processes;

            all.sort_by_key(|process| std::cmp::Reverse(process.memory));

            for process in all.iter().take(12) {
                println!(
                    "{:>6} {:<16} {:>5} MiB {:.3} {:?} {:?}",
                    process.who.pid,
                    process.name,
                    process.memory >> 20,
                    process.processor,
                    process.graphics,
                    process.belongs
                );
            }
        }

        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn what_nobody_asks_for_is_not_read_and_told_as_it_was_last() {
    let mut made = Made::new("wants");
    let only_the_processor = Wants {
        processes: true,
        ..Wants::default()
    };

    made.has_a_process(5, "worker", 1_000);
    made.puts("proc/5/io", "read_bytes: 0\nwrite_bytes: 0\n");
    made.has_worked_for(1_000, 0);
    made.read_after(0);
    made.puts("proc/5/io", "read_bytes: 100\nwrite_bytes: 0\n");

    let full = made.read_after(1);

    assert!(full.is_measured);
    assert_eq!(of(&full, 5).disk.unwrap().inward, 100.0);

    made.puts("proc/5/io", "read_bytes: 9000\nwrite_bytes: 0\n");
    made.puts("proc/5/statm", "900 500 20 1 0 1 0\n");

    let less = made.reads_only(2, only_the_processor);

    assert!(less.is_measured);
    assert_eq!(of(&less, 5).disk.unwrap().inward, 100.0);
    assert_eq!(of(&less, 5).memory, of(&full, 5).memory);

    let none = made.reads_only(3, Wants::default());

    assert!(none.processes.is_empty());
    assert_eq!(none.machine.memory.used, 60 << 10);
}

#[test]
fn what_is_asked_for_again_counts_from_then_and_not_from_when_it_was_last_read() {
    let mut made = Made::new("again");

    made.has_a_process(5, "worker", 1_000);
    made.puts("proc/5/io", "read_bytes: 0\nwrite_bytes: 0\n");
    made.has_worked_for(1_000, 0);
    made.read_after(0);
    made.reads_only(1, Wants::default());
    made.has_a_process(5, "worker", 9_000);
    made.puts("proc/5/io", "read_bytes: 9000\nwrite_bytes: 0\n");
    made.has_worked_for(1_100, 0);

    let first = made.read_after(2);

    assert!(!first.is_measured);
    assert_eq!(of(&first, 5).processor, 0.0);
    assert_eq!(of(&first, 5).disk.unwrap().inward, 0.0);

    made.has_a_process(5, "worker", 9_050);
    made.puts("proc/5/io", "read_bytes: 9100\nwrite_bytes: 0\n");
    made.has_worked_for(1_200, 0);

    let second = made.read_after(3);

    assert!(second.is_measured);
    assert_eq!(of(&second, 5).processor, 0.5);
    assert_eq!(of(&second, 5).disk.unwrap().inward, 100.0);
}

#[test]
fn each_drive_and_each_card_is_told_by_its_name_with_what_goes_through_it() {
    let mut made = Made::new("each");
    let moves = |made: &mut Made, much: u64| {
        made.puts(
            "proc/diskstats",
            &format!(" 8 0 sda 1 0 {much} 0 1 0 0 0 0 {much} 0\n 8 16 sdb 1 0 0 0 1 0 0 0 0 0 0\n"),
        );
        made.puts(
            "proc/net/dev",
            &format!("h\nh\n eth0: {much} 0 0 0 0 0 0 0 0 0\n wlan0: 0 0 0 0 0 0 0 0 {much} 0\n"),
        );
    };

    made.puts("sys/block/sda/size", "2000\n");
    made.puts("sys/block/sdb/device/vendor", "none\n");
    made.puts("sys/class/net/wlan0/device/vendor", "card");
    made.puts("sys/class/net/wlan0/wireless/status", "");
    made.puts("sys/class/net/eth0/speed", "2500\n");
    moves(&mut made, 0);
    made.read_after(0);
    moves(&mut made, 500);

    let machine = made.read_after(1).machine;
    let [first, second] = &machine.drives[..] else {
        panic!("{:?}", machine.drives);
    };
    let [wired, wireless] = &machine.links[..] else {
        panic!("{:?}", machine.links);
    };

    assert_eq!((&*first.name, &*second.name), ("disk", "sdb"));
    assert_eq!((first.size, first.busy), (2000 * 512, 0.5));
    assert_eq!((first.flow.inward, second.flow.inward), (256_000.0, 0.0));
    assert_eq!((wired.is_wireless, wired.megabits), (false, Some(2500)));
    assert_eq!((wireless.is_wireless, wireless.megabits), (true, None));
    assert_eq!((wired.flow.inward, wireless.flow.outward), (500.0, 500.0));
    assert_eq!(machine.disk.inward, 256_000.0);
}

#[test]
#[ignore = "times looks at the processes of this computer and changes nothing"]
fn what_a_look_costs() {
    for (name, wants) in [
        ("everything", Wants::EVERYTHING),
        (
            "processor and memory",
            Wants {
                processes: true,
                memory: true,
                ..Wants::default()
            },
        ),
        ("no processes", Wants::default()),
    ] {
        let mut reader = Reader::of_this_machine();
        let begun = Instant::now();

        let mut took: Vec<Duration> = (0..40)
            .map(|nth| {
                let began = Instant::now();

                reader.read(begun + Duration::from_millis(100 * nth), wants);
                began.elapsed()
            })
            .skip(8)
            .collect();

        took.sort();
        println!("a look at {name}: median {:?}", took[took.len() / 2]);
    }
}
