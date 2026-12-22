fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Notes", notes::Notes::default())
}
