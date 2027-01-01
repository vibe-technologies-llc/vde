use std::{
    fs::{self, File},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use vde_picture::write_a_png;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer};

use crate::{app::Terminals, asked::Start};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/cells");
const SCALES: [u32; 4] = [100, 125, 150, 200];
const WIDE_AND_TALL: (u32, u32) = (620, 560);
const SIGNS: &str = "\
╭────┬────┬────┬────┬────┬────┬────┬────╮
│ 👋🏽 │ 👩🏽\u{200d}🚀 │ 👨\u{200d}👩\u{200d}👧\u{200d}👦 │ ❤\u{fe0f} │ 🏳\u{fe0f}\u{200d}🌈 │ 🇵🇱 │ 1\u{fe0f}\u{20e3} │ 🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f} │
├────┼────┼────┼────┼────┼────┼────┼────┤
│ 漢 │ か\u{3099} │ 한 │ \u{1112}\u{1161}\u{11ab} │ Ａ │ क्ष │ \x1b[1m漢\x1b[m │ \x1b[3m漢\x1b[m │
├──┬─┴──┬─┴──┬─┴──┬─┴──┬─┴──┬─┴──┬─┴──┬─┤
│❤ │ ❤\u{fe0e} ⌚\u{fe0e}│ e\u{301} ñ│ ① →│ α Ж│ ש ب│ ก\u{e48} ✓│ ★ ■│±│
╰──┴────┴────┴────┴────┴────┴────┴────┴─╯
┏━┳━┓ ╔═╦═╗ ╒═╤═╕ ┎─┰─┒ ┌┄┬┄┐ ┏┅┳┅┓ ╭╌╮ ╱╲╳
┃ ┃ ┃ ║ ║ ║ │ │ │ ┃ ┃ ┃ ┆ ┆ ┆ ┇ ┇ ┇ ╎ ╎ ╲╱
┣━╋━┫ ╠═╬═╣ ╞═╪═╡ ┠─╂─┨ ├┄┼┄┤ ┣┅╋┅┫ ├╌┤ ╱╲
┗━┻━┛ ╚═╩═╝ ╘═╧═╛ ┖─┸─┚ └┄┴┄┘ ┗┅┻┅┛ ╰╌╯ ╳╳
▁▂▃▄▅▆▇█▉▊▋▌▍▎▏▐▕▔ ▖▗▘▙▚▛▜▝▞▟ ░▒▓ ██▀▄██
█▇▆▅▄▃▂▁ ▚▞▚▞ 🬀🬂🬎🬞🬭🬹 𜴀𜴁𜴉𜷥 🮇🮈🮉🮊🮋 🭼🭽🭾🭿🭶🭺
🭇🬼 🭉🬾 🭋🭀 🭨🭬 🭪🭮 🮚🮛 🮌🮍🮎🮏🮐🮑🮒🮔 ⠋⠙⠹⠸⠼⣿⣿⡇⢸⣀⠉
\x1b[44m main \x1b[34;42m\u{e0b0}\x1b[30m src \x1b[32;49m\u{e0b0}\x1b[m \x1b[33m\u{e0b2}\x1b[30;43m ok \x1b[m \x1b[35m\u{e0b6}\x1b[30;45m round \x1b[35;49m\u{e0b4}\x1b[m \u{e0b1}\u{e0b3}\u{e0b5}\u{e0b7} \u{e0b8}\u{e0ba}\u{e0bc}\u{e0be}
\x1b[4monce gjp 漢\x1b[m \x1b[4:2mtwice gjp 漢\x1b[m \x1b[4:3mwavy gjp 漢\x1b[m
\x1b[4:4mdotted gjp 漢\x1b[m \x1b[4:5mdashed gjp 漢\x1b[m \x1b[53mover\x1b[m \x1b[9mstruck 漢\x1b[m
plain \x1b[1mbold\x1b[m \x1b[3mitalic\x1b[m \x1b[1;3mboth\x1b[m Ж\x1b[1mЖ\x1b[m\x1b[3mЖ\x1b[m x漢x한xあx👋x\x1b[7m漢\x1b[m";

#[test]
#[ignore = "draws pictures to look at"]
fn what_stands_in_the_cells_is_drawn_at_every_scale_to_be_looked_at() {
    let said = Path::new(INTO).join("signs.txt");
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    fs::write(&said, SIGNS).unwrap();

    for scale in SCALES {
        let mut settings = Settings::default();

        settings.terminal.zoom = scale;

        let start = Start {
            folder: None,
            command: vec![
                "/bin/sh".into(),
                "-c".into(),
                "cat \"$0\"; read word".into(),
                said.clone().into(),
            ],
            ..Start::default()
        };
        let measure = Offscreen::<Terminals>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Terminals::starting(start), &settings, measure);
        let begun = Instant::now();
        let (wide, tall) = WIDE_AND_TALL;

        window.is_sized(wide * scale / 100, tall * scale / 100);

        while begun.elapsed() < Duration::from_millis(600) {
            window.hears_what_is_posted();
            thread::sleep(Duration::from_millis(5));
        }

        let pixels = window.pictured(&renderer).unwrap();
        let into = Path::new(INTO).join(format!("{scale}.png"));

        write_a_png(&pixels, File::create(into).unwrap()).unwrap();
    }
}
