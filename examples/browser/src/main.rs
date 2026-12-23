fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Browser", browser::Browser::default())
}
