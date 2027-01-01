mod app;
mod backend;
mod config;
mod error;
mod fsutil;
mod path;
mod project;
mod ssh;
mod state;
mod transfer;
mod ui;
mod wapi;

fn main() {
    app::main();
}
