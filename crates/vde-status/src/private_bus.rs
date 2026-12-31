use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
};

use zbus::{Connection, block_on, connection::Builder};

pub struct Bus {
    daemon: Child,
    pub address: String,
    folder: PathBuf,
}

impl Bus {
    pub fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .arg(format!("--address=unix:path={}/bus", folder.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            daemon,
            address: address.trim().to_owned(),
            folder,
        }
    }

    pub fn joined(&self) -> Connection {
        block_on(Builder::address(self.address.as_str()).build()).unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}
