mod above;
mod across;
mod arrow;
mod captures;
mod doctor;
mod dusk;
mod error;
mod fineness;
mod graphics;
mod headsets;
mod images;
mod lens;
mod lights;
mod measured;
mod measures;
mod monitor;
mod outside;
mod planned;
mod raised;
mod rhythm;
mod ring;
mod rules;
mod screen;
mod serve;
mod shapes;
mod shell;
mod speaking;
mod stage;
mod titles;
mod trouble;
mod wayland;
mod words;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::error::Result;

#[derive(Debug, Parser)]
#[command(about = "The Wayland compositor of VDE")]
struct Arguments {
    #[command(subcommand)]
    task: Task,
}

#[derive(Clone, Copy, Debug, Subcommand)]
enum Task {
    #[command(about = "Serve the Wayland socket given as standard input, as vde-session does")]
    Serve,
    #[command(about = "Say what this machine offers the desktop")]
    Doctor,
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    vde_core::outcome("vde-compositor", done(Arguments::parse().task))
}

fn done(task: Task) -> Result<()> {
    match task {
        Task::Serve => serve::served(),
        Task::Doctor => doctor::report(),
    }
}
