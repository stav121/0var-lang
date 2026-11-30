//! `zvar` command-line entry point.

use clap::Parser;
use zvar_lang::cli::{self, Cli};

fn main() {
    let status = cli::run(Cli::parse());
    std::process::exit(status);
}
