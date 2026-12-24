//! How long the pictures of a file take: `cargo run --release -p everglass-video --example speed -- film.mp4`.

use std::time::Instant;

use everglass_core::{App, Cx, Drive, El, Env, Fonts, Runtime, Video, video};

struct Shows(Video);

impl App for Shows {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        video(&self.0).key("v")
    }
}

fn main() -> Result<(), String> {
    let file = std::env::args().nth(1).ok_or("Name an MP4 file.")?;
    let begin = Instant::now();
    let v = everglass_video::open(file)?;
    let (long, first) = (v.seconds(), begin.elapsed());
    println!("{}x{}, {long:.1} seconds, first picture after {first:.0?}", v.first().width(), v.first().height());
    let mut app = Runtime::new(Shows(v), Env::default(), Fonts::Bundled);
    app.be_patient(true);
    let begin = Instant::now();
    let mut at = 0.0;
    while at < long {
        app.tick(at);
        at += 0.01;
    }
    let took = begin.elapsed().as_secs_f64();
    println!("All of it in {took:.2} seconds: {:.1} times as fast as it plays", long / took);
    Ok(())
}
