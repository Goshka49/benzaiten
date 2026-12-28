use clap::Parser;

fn main() {
    md2pdf::completion::answer();
    if let Err(err) = md2pdf::run(md2pdf::Args::parse_from(arguments())) {
        md2pdf::say(&format!("error: {err:#}"));
        std::process::exit(1);
    }
}

/// Arguments of the command line. The shells of Windows do not replace `*.md` with
/// the names of the files, so it is done here, except between double quotes.
#[cfg(windows)]
fn arguments() -> impl Iterator<Item = std::ffi::OsString> {
    wild::args_os()
}

#[cfg(not(windows))]
fn arguments() -> impl Iterator<Item = std::ffi::OsString> {
    std::env::args_os()
}
