//! Which part of a window looks different from one drawing to the next.

use std::ops::Range;

use everglass_core::{Drawing, Op, Rect};
use kurbo::Affine;

/// How far around a glass box what is behind it shows in it, for its blur.
pub(crate) fn reach(blur: f64, scale: f64) -> f64 {
    blur / 2.0 * scale * 3.0
}

/// The box around everything that differs, in whole pixels. All that is drawn outside of it is the same in both. Nothing when they
/// look the same.
pub fn changed(old: &Drawing, new: &Drawing, scale: f64) -> Option<Rect> {
    let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let most = old.len().min(new.len()) - first;
    let last = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let mut all: Option<Rect> = None;
    for ops in [old, new] {
        around(ops, first..ops.len() - last, scale, |r| all = Some(all.map_or(r, |a| a.union(r))));
    }
    let mut all = all?;
    // Glass shows what is around it as well, and is drawn from all of that.
    let glass: Vec<Rect> = glass(new, scale);
    while let Some(g) = glass.iter().find(|g| g.intersect(all).area() > 0.0 && g.union(all) != all) {
        all = all.union(*g);
    }
    // A blur is made on a coarser grid. Where that begins has to be the same as in the whole.
    const GRID: f64 = 16.0;
    let down = |v: f64| (v / GRID).floor() * GRID;
    Some(Rect::new(down(all.x0), down(all.y0), all.x1.ceil(), all.y1.ceil()))
}

/// Goes through a drawing with where each thing of it is.
fn walk(ops: &Drawing, scale: f64, mut each: impl FnMut(usize, &Op, Affine, Rect)) {
    let everywhere = Rect::new(-1e9, -1e9, 1e9, 1e9);
    let (mut to, mut clip) = (Affine::scale(scale), everywhere);
    let mut open = Vec::new();
    for (k, op) in ops.iter().enumerate() {
        each(k, op, to, clip);
        match op {
            Op::PushClip { rect, .. } => {
                open.push((to, clip));
                clip = clip.intersect(to.transform_rect_bbox(*rect));
            }
            Op::PushMove(by) => {
                open.push((to, clip));
                to *= *by;
            }
            Op::PushOpacity(_) => open.push((to, clip)),
            Op::Pop => (to, clip) = open.pop().unwrap_or((Affine::scale(scale), everywhere)),
            _ => {}
        }
    }
}

/// Gives the box of everything in this part of a drawing, and of what is inside of what begins there.
fn around(ops: &Drawing, part: Range<usize>, scale: f64, mut found: impl FnMut(Rect)) {
    // How deep it is, and at which depth something changed that all inside of it depends on.
    let (mut depth, mut from) = (0_usize, None);
    walk(ops, scale, |k, op, to, clip| match op {
        Op::PushClip { .. } | Op::PushMove(_) | Op::PushOpacity(_) => {
            depth += 1;
            if part.contains(&k) && from.is_none() {
                from = Some(depth);
            }
        }
        Op::Pop => {
            if from == Some(depth) {
                from = None;
            }
            depth = depth.saturating_sub(1);
        }
        _ if part.contains(&k) || from.is_some() => {
            let Some(b) = op.bounds() else { return };
            // Letters are moved to whole pixels, and edges are soft.
            let b = to.transform_rect_bbox(b).inflate(2.0, 2.0);
            let b = b.intersect(clip.inflate(1.0, 1.0));
            if b.width() > 0.0 && b.height() > 0.0 {
                found(b);
            }
        }
        _ => {}
    });
}

fn glass(ops: &Drawing, scale: f64) -> Vec<Rect> {
    let mut out = Vec::new();
    walk(ops, scale, |_, op, to, _| {
        if let Op::Glass { rect, blur, .. } = op {
            let far = reach(*blur, scale) + 2.0;
            out.push(to.transform_rect_bbox(*rect).inflate(far, far));
        }
    });
    out
}
