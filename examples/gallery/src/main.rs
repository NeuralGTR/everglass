fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Gallery", gallery::Gallery::default())
}
