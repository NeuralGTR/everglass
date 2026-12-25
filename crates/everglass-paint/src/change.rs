//! Which parts of a window look different from one drawing to the next.

use everglass_core::{Drawing, Op, Rect};
use kurbo::Affine;

/// How far around a glass box what is behind it shows in it, for its blur.
pub(crate) fn reach(blur: f64, scale: f64) -> f64 {
    blur / 2.0 * scale * 3.0
}

/// So many boxes are given at most. Each is drawn on its own, which has a price too.
const MOST: usize = 4;
/// Two boxes become one when that adds no more than this many pixels to draw.
const LITTLE: f64 = 128.0 * 128.0;

/// Boxes around everything that differs, in whole pixels. All that is drawn outside of them is the same in both. None when they
/// look the same.
pub fn changed(old: &Drawing, new: &Drawing, scale: f64) -> Vec<Rect> {
    let mut all: Vec<Rect> = Vec::new();
    different(old, new, scale, |r| {
        let more = |a: &Rect| a.union(r).area() - a.area() - r.area();
        let near = (0..all.len()).map(|k| (more(&all[k]), k)).min_by(|a, b| a.0.total_cmp(&b.0));
        match near {
            Some((more, k)) if more <= LITTLE || all.len() == MOST => all[k] = all[k].union(r),
            _ => all.push(r),
        }
    });
    if all.is_empty() {
        return all;
    }
    let glass = glass(new, scale);
    // Glass shows what is around it as well, and is drawn from all of that. A box that grew may touch another.
    loop {
        for a in &mut all {
            while let Some(g) = glass.iter().find(|g| g.intersect(*a).area() > 0.0 && g.union(*a) != *a) {
                *a = a.union(*g);
            }
        }
        let close = |a: &Rect, b: &Rect| a.union(*b).area() - a.area() - b.area() <= LITTLE;
        let two = (1..all.len()).find_map(|b| (0..b).find(|a| close(&all[*a], &all[b])).map(|a| (a, b)));
        let Some((a, b)) = two else { break };
        let b = all.swap_remove(b);
        all[a] = all[a].union(b);
    }
    // A blur is made on a coarser grid. Where that begins has to be the same as in the whole.
    const GRID: f64 = 16.0;
    let down = |v: f64| (v / GRID).floor() * GRID;
    all.iter().map(|r| Rect::new(down(r.x0), down(r.y0), r.x1.ceil(), r.y1.ceil())).collect()
}

/// Which thing of the new drawing each of the old one is, in the same order. What has no partner is new, gone or different.
fn partners(old: &Drawing, new: &Drawing) -> Vec<Option<usize>> {
    /// How far ahead it looks for where both go on alike.
    const FAR: usize = 48;
    let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let most = old.len().min(new.len()) - first;
    let last = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let (old_end, new_end) = (old.len() - last, new.len() - last);
    let mut out: Vec<Option<usize>> = (0..first).map(Some).collect();
    out.resize(old_end, None);
    out.extend((new_end..new.len()).map(Some));
    let (mut i, mut j) = (first, first);
    // Where all is different there is nothing to find, and looking for it costs more than drawing it.
    let mut looks = 4 * (old_end - i + new_end - j) + 256;
    while i < old_end && j < new_end {
        if old[i] == new[j] {
            out[i] = Some(j);
            (i, j) = (i + 1, j + 1);
        } else if old_end - i == new_end - j {
            // As many are left in both: one stands where the other stood.
            (i, j) = (i + 1, j + 1);
        } else {
            let mut ahead = (1..=FAR).flat_map(|d| (0..=d).map(move |a| (i + a, j + d - a)));
            let found = ahead.find(|&(i, j)| {
                looks = looks.saturating_sub(1);
                // The end of one thing looks like the end of any other.
                looks == 0 || (i < old_end && j < new_end && old[i] != Op::Pop && old[i] == new[j])
            });
            match found {
                Some(at) if looks > 0 => (i, j) = at,
                _ => break,
            }
        }
    }
    out
}

/// Gives the box of each thing that is in one drawing only, or is inside of something that differs.
fn different(old: &Drawing, new: &Drawing, scale: f64, mut found: impl FnMut(Rect)) {
    let partners = partners(old, new);
    let begins = |op: &Op| matches!(op, Op::PushClip { .. } | Op::PushMove(_) | Op::PushOpacity(_));
    // What each thing of the new drawing is inside of: the number of what began last, or 0.
    let mut inside = Vec::with_capacity(new.len());
    let mut open = Vec::new();
    for (j, op) in new.iter().enumerate() {
        inside.push(open.last().copied().unwrap_or(0));
        if begins(op) {
            open.push(j + 1);
        } else if *op == Op::Pop {
            open.pop();
        }
    }
    let mut same = vec![false; new.len()];
    open.clear();
    walk(old, scale, |i, op, to, clip| {
        let within = open.last().copied().unwrap_or(0);
        let partner = partners[i].filter(|j| inside[*j] == within);
        if begins(op) {
            // Without a partner it gets a number that nothing in the new drawing has.
            open.push(partner.map_or(new.len() + 1 + i, |j| j + 1));
        } else if *op == Op::Pop {
            open.pop();
        } else if let Some(j) = partner {
            same[j] = true;
        } else if let Some(b) = place(op, to, clip) {
            found(b);
        }
    });
    walk(new, scale, |j, op, to, clip| {
        if !same[j]
            && let Some(b) = place(op, to, clip)
        {
            found(b);
        }
    });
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

/// Where something is seen, in pixels.
fn place(op: &Op, to: Affine, clip: Rect) -> Option<Rect> {
    // Letters are moved to whole pixels, and edges are soft.
    let b = to.transform_rect_bbox(op.bounds()?).inflate(2.0, 2.0);
    let b = b.intersect(clip.inflate(1.0, 1.0));
    (b.width() > 0.0 && b.height() > 0.0).then_some(b)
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
