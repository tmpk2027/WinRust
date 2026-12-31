//! Whiteboard strokes and undo, free of Windows calls so the rules are host-tested.
//! SnowAir's demo board was the idea only (its Ling dependency is unpublished): this is own code.

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Stroke {
    pub color: u32,
    pub width: i32,
    pub pts: Vec<(i32, i32)>,
}

impl Stroke {
    /// Bounding box inflated by the pen radius: what a repaint of this stroke must cover.
    pub fn bbox(&self) -> (i32, i32, i32, i32) {
        let r = self.width / 2 + 2;
        let (mut l, mut t, mut ri, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in &self.pts {
            l = l.min(x - r);
            t = t.min(y - r);
            ri = ri.max(x + r + 1);
            b = b.max(y + r + 1);
        }
        if self.pts.is_empty() { (0, 0, 0, 0) } else { (l, t, ri, b) }
    }

    fn near(&self, p: (i32, i32), radius: i32) -> bool {
        let reach = (radius + self.width / 2) as f32;
        if self.pts.len() == 1 {
            return dist(p, self.pts[0]) <= reach;
        }
        self.pts.windows(2).any(|s| seg_dist(p, s[0], s[1]) <= reach)
    }
}

fn dist(a: (i32, i32), b: (i32, i32)) -> f32 {
    let (dx, dy) = ((a.0 - b.0) as f32, (a.1 - b.1) as f32);
    (dx * dx + dy * dy).sqrt()
}

fn seg_dist(p: (i32, i32), a: (i32, i32), b: (i32, i32)) -> f32 {
    let (vx, vy) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
    let len2 = vx * vx + vy * vy;
    if len2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) as f32 * vx + (p.1 - a.1) as f32 * vy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + (vx * t) as i32, a.1 + (vy * t) as i32))
}

/// One undoable change. Erasing removes whole strokes (never paints over the background,
/// so a transparent or picture background stays intact under the eraser).
#[derive(PartialEq, Debug)]
pub(super) enum Op {
    Added,
    Restore(Vec<Stroke>), // the strokes as they were before an erase drag or a clear
}

#[derive(Default)]
pub(super) struct Board {
    pub strokes: Vec<Stroke>,
    pub undo: Vec<Op>,
}

impl Board {
    pub fn add(&mut self, s: Stroke) {
        if s.pts.is_empty() {
            return;
        }
        self.strokes.push(s);
        self.undo.push(Op::Added);
    }

    /// Erase every stroke the eraser circle touches; returns their boxes for a partial repaint.
    /// The caller groups one drag into one undo step with `commit_erase`.
    pub fn erase_at(&mut self, p: (i32, i32), radius: i32) -> Vec<(i32, i32, i32, i32)> {
        let mut boxes = Vec::new();
        self.strokes.retain(|s| {
            let hit = s.near(p, radius);
            if hit {
                boxes.push(s.bbox());
            }
            !hit
        });
        boxes
    }

    /// One erase drag is one undo step: `before` is the stroke list at the drag's start,
    /// kept only when the drag actually removed something.
    pub fn commit_erase(&mut self, before: Vec<Stroke>) {
        if before.len() != self.strokes.len() {
            self.undo.push(Op::Restore(before));
        }
    }

    pub fn clear(&mut self) {
        if self.strokes.is_empty() {
            return;
        }
        self.undo.push(Op::Restore(std::mem::take(&mut self.strokes)));
    }

    /// Undo one step; false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            None => false,
            Some(Op::Added) => {
                self.strokes.pop();
                true
            }
            Some(Op::Restore(all)) => {
                self.strokes = all;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x: i32) -> Stroke {
        Stroke { color: 1, width: 4, pts: vec![(x, 0), (x, 100)] }
    }

    #[test]
    fn eraser_takes_whole_strokes_and_undo_restores_order() {
        let mut b = Board::default();
        for x in [0, 50, 100] {
            b.add(line(x));
        }
        let before = b.strokes.clone();
        let boxes = b.erase_at((50, 50), 10);
        assert_eq!(boxes.len(), 1);
        assert_eq!(b.strokes.len(), 2);
        b.commit_erase(before);
        assert!(b.undo());
        assert_eq!(b.strokes.iter().map(|s| s.pts[0].0).collect::<Vec<_>>(), [0, 50, 100]);
    }

    #[test]
    fn erase_miss_and_empty_undo_change_nothing() {
        let mut b = Board::default();
        assert!(!b.undo());
        b.add(line(0));
        let before = b.strokes.clone();
        assert!(b.erase_at((500, 500), 8).is_empty());
        b.commit_erase(before);
        assert_eq!(b.undo.len(), 1); // only the Added step
        b.clear();
        assert!(b.strokes.is_empty());
        assert!(b.undo());
        assert_eq!(b.strokes.len(), 1);
    }

    #[test]
    fn bbox_covers_the_pen_radius() {
        let s = Stroke { color: 0, width: 10, pts: vec![(100, 100)] };
        assert_eq!(s.bbox(), (93, 93, 108, 108));
    }
}
