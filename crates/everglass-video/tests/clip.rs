//! A real file. Each of its pictures is brighter than the one before, and its tone changes after a second.

use everglass_video::read;

const CLIP: &[u8] = include_bytes!("clip.mp4");

// The source behind a `Video` is the crate's own, so it is asked through an app.
use everglass_core::{App, Cx, Drive, El, Env, Fonts, PaintMode, Runtime, SoundDo, Video, VideoEvent, video};

struct Shows(Video);

impl App for Shows {
    type Msg = VideoEvent;
    fn update(&mut self, m: VideoEvent, cx: &mut Cx<VideoEvent>) {
        // Told about the middle, it goes back once.
        if let VideoEvent::At(at) = m
            && (1.45..1.8).contains(&at)
        {
            cx.seek("v", 0.35);
        }
    }
    fn view(&self, _: &Env) -> El<VideoEvent> {
        video(&self.0).key("v").on_video(|e| e)
    }
}

fn bright(app: &mut Runtime<Shows>) -> i32 {
    let image = app.paint(PaintMode::Screen).into_iter().find_map(|op| match op {
        everglass_core::Op::Image { image, .. } => Some(image),
        _ => None,
    });
    image.unwrap().pixels()[0].into()
}

/// How often a tone goes up and down in a second.
fn tone(s: &[f32], rate: u32) -> f64 {
    let ups = s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    ups as f64 * f64::from(rate) / s.len() as f64
}

#[test]
fn every_picture_comes_at_its_time_and_the_sound_with_it() {
    let v = read(CLIP.to_vec()).unwrap();
    assert!((v.seconds() - 3.0).abs() < 0.01, "{}", v.seconds());
    assert_eq!((v.first().width(), v.first().height()), (64, 48));
    let mut app = Runtime::new(Shows(v), Env::default(), Fonts::Bundled);
    app.be_patient(true);
    let mut sound = Vec::new();
    let mut heard = |app: &mut Runtime<Shows>| {
        for d in app.take_sounds() {
            match d {
                SoundDo::Play(_, _, s) => sound.push(s),
                SoundDo::Stop(_) => sound.clear(),
                _ => {}
            }
        }
    };
    app.tick(0.0);
    let (mut back, mut last) = (0, -1);
    for k in 0..240 {
        let now = f64::from(k) / 60.0;
        app.tick(now);
        heard(&mut app);
        // It went back from the first moment after 1.45 that it told of.
        let is = bright(&mut app);
        if is < last - 3 {
            back += 1;
            assert_eq!((is + 4) / 8, 3, "it is at 0.35 then: {is}");
        }
        last = is;
    }
    assert!(back >= 1, "it never went back");
    let rate = sound[0].rate();
    let all: Vec<f32> = sound.iter().flat_map(|s| s.samples().to_vec()).collect();
    let part = |a: f64, b: f64| &all[((a - 0.35) * f64::from(rate)) as usize..((b - 0.35) * f64::from(rate)) as usize];
    assert!((tone(part(0.5, 0.9), rate) - 400.0).abs() < 10.0, "{}", tone(part(0.5, 0.9), rate));
    assert!((tone(part(1.1, 1.4), rate) - 1000.0).abs() < 15.0, "{}", tone(part(1.1, 1.4), rate));
}

#[test]
fn what_is_broken_is_told() {
    assert!(read(b"nothing like a video".to_vec()).is_err());
    // Holes in the middle of the file must neither stop it for ever nor end the app.
    let mut holes = CLIP.to_vec();
    let half = holes.len() / 2;
    holes[half..half + 2000].fill(0xA5);
    let short = CLIP[..CLIP.len() / 2].to_vec();
    for v in [holes, short].into_iter().filter_map(|b| read(b).ok()) {
        let mut app = Runtime::new(Shows(v), Env::default(), Fonts::Bundled);
        app.be_patient(true);
        (0..60).for_each(|k| app.tick(f64::from(k) / 20.0));
    }
}
