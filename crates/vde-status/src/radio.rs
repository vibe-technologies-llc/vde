use std::{fs, path::Path};

pub fn lets_bluetooth_go() -> bool {
    lets_go(Path::new("/dev/rfkill"))
}

fn lets_go(switch: &Path) -> bool {
    const EVERY_ONE: u32 = 0;
    const OF_BLUETOOTH: u8 = 2;
    const CHANGE_ALL: u8 = 3;

    let [a, b, c, d] = EVERY_ONE.to_ne_bytes();
    let is_blocked = 0;

    fs::OpenOptions::new()
        .write(true)
        .open(switch)
        .and_then(|mut switch| {
            std::io::Write::write_all(
                &mut switch,
                &[a, b, c, d, OF_BLUETOOTH, CHANGE_ALL, is_blocked, 0],
            )
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::lets_go;

    #[test]
    fn the_block_of_every_bluetooth_radio_is_lifted_by_one_event_of_the_kernel() {
        let switch = env::temp_dir().join(format!("vde-radio-{}", process::id()));

        assert!(!lets_go(&switch));

        fs::write(&switch, []).unwrap();

        assert!(lets_go(&switch));
        assert_eq!(fs::read(&switch).unwrap(), [0, 0, 0, 0, 2, 3, 0, 0]);

        fs::remove_file(switch).unwrap();
    }
}
