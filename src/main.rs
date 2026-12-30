use clap::Parser;

fn main() {
    benzaiten::completion::answer();
    if let Err(err) = benzaiten::run(benzaiten::Args::parse()) {
        benzaiten::say(&format!("error: {err:#}"));
        std::process::exit(1);
    }
}
