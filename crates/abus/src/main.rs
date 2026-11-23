use clap::{CommandFactory, Parser};

#[derive(Parser, Debug)]
#[command(
    name = "abus",
    version,
    about = "AgentBus CLI — Phase 1 stub (Phase 2 implements apps/call/inspect/events)"
)]
struct Args {
    #[arg(long)]
    help_all: bool,
}

fn main() {
    let mut cmd = <Args as CommandFactory>::command();
    // Phase 1 stub: print help. Real subcommands (apps ls, inspect, call, events tail) land in Phase 2.
    cmd.print_help().unwrap();
    println!();
}
