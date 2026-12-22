//! Where things end up.

use everglass::prelude::*;

struct Page;

impl App for Page {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let cell = |k: &str| row().key(k).h(20.0);
        col()
            .w(400.0)
            .h(400.0)
            .align(Align::Stretch)
            .child(
                grid_of(&[Track::Px(50.0), Track::Share(1.0), Track::Share(2.0), Track::Fit])
                    .fixed()
                    .child(cell("a"))
                    .child(cell("b"))
                    .child(cell("c"))
                    .child(cell("d").w(20.0)),
            )
            .child(row().fixed().h(40.0).w_full().child(cell("half").w_part(0.5)).child(cell("rest").share(1.0)))
            .child(
                row()
                    .key("box")
                    .fixed()
                    .h(50.0)
                    .ps(30.0)
                    .pe(5.0)
                    .child(cell("in").w(10.0).margin(0.0, 0.0, 0.0, 7.0))
                    .child(cell("next").w(10.0)),
            )
            .child(row().fixed().h(20.0).child(cell("one").share(1.0)).child(cell("three").share(3.0)))
    }
}

#[test]
fn shares_columns_and_sides() {
    let mut s = everglass::test(Page);
    for (rtl, set) in [(false, "size 400x400"), (true, "rtl")] {
        s.set(set).unwrap();
        let mut at = |k: &str| {
            let r = s.find(&format!("#{k}")).unwrap().rect;
            // From the side reading starts.
            let x = if rtl { 400.0 - r.x1 } else { r.x0 };
            (x, r.width())
        };
        assert_eq!([at("a"), at("b"), at("c"), at("d")], [(0.0, 50.0), (50.0, 110.0), (160.0, 220.0), (380.0, 20.0)], "{rtl}");
        assert_eq!([at("half"), at("rest")], [(0.0, 200.0), (200.0, 200.0)], "{rtl}");
        assert_eq!([at("in"), at("next")], [(37.0, 10.0), (47.0, 10.0)], "{rtl}");
        assert_eq!([at("one"), at("three")], [(0.0, 100.0), (100.0, 300.0)], "{rtl}");
    }
}
