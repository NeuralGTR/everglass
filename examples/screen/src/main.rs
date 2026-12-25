//! `cargo run -p screen`. It starts itself a second time, as the program whose picture it shows.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--draw") {
        return Ok(screen::other::run()?);
    }
    everglass::run("Screen", screen::Screen::with(std::env::current_exe()?))
}
