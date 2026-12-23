fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Voice", voice::Voice::default())
}
