fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Chat", chat::Chat::default())
}
