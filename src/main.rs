fn main() {
    if let Err(e) = hearsay::cli::main() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
