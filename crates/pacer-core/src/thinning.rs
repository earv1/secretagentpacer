use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

impl Point2D {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect2D {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect2D {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    pub fn min_x(&self) -> f64 {
        self.x
    }

    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn min_y(&self) -> f64 {
        self.y
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    pub fn contains(&self, p: Point2D) -> bool {
        p.x >= self.min_x() && p.x <= self.max_x() && p.y >= self.min_y() && p.y <= self.max_y()
    }

    pub fn intersects(&self, other: &Rect2D) -> bool {
        self.min_x() < other.max_x()
            && self.max_x() > other.min_x()
            && self.min_y() < other.max_y()
            && self.max_y() > other.min_y()
    }

    pub fn inset_by(&self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            width: self.width - 2.0 * dx,
            height: self.height - 2.0 * dy,
        }
    }
}

/// Thins dense measurement runs evenly by arc length so dots stay uniformly spaced right up to
/// the final point without leaving an artificial gap before the end, while preserving sparse points.
pub fn thin_points(points: &[Point2D], target_spacing: f64, min_gap: f64) -> Vec<Point2D> {
    if points.len() <= 2 {
        return points.to_vec();
    }

    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut run_start = 0;
    for i in 1..points.len() {
        let dist = (points[i].x - points[i - 1].x).hypot(points[i].y - points[i - 1].y);
        if dist >= target_spacing {
            runs.push((run_start, i - 1));
            run_start = i;
        }
    }
    runs.push((run_start, points.len() - 1));

    let mut out = Vec::with_capacity(points.len());
    for (start, end) in runs {
        if start == end {
            out.push(points[start]);
            continue;
        }

        let mut cum = Vec::with_capacity(end - start + 1);
        cum.push(0.0_f64);
        for i in (start + 1)..=end {
            let step = (points[i].x - points[i - 1].x).hypot(points[i].y - points[i - 1].y);
            cum.push(cum[cum.len() - 1] + step);
        }
        let total = cum[cum.len() - 1];

        if total < min_gap * 0.75 {
            if end == points.len() - 1 {
                if start == 0 {
                    out.push(points[start]);
                }
                out.push(points[end]);
            } else {
                out.push(points[start]);
            }
            continue;
        }

        let mut k = (total / target_spacing).round().max(1.0) as usize;
        while k > 1 && (total / (k as f64)) < min_gap {
            k -= 1;
        }
        let step = total / (k as f64);

        let mut run_indices = Vec::with_capacity(k + 1);
        run_indices.push(start);
        if k > 1 {
            for m in 1..k {
                let goal = (m as f64) * step;
                let search_start = run_indices[run_indices.len() - 1] + 1;
                if search_start >= end {
                    break;
                }
                let mut best_idx = search_start;
                let mut best_err = f64::MAX;
                for idx in search_start..end {
                    let err = (cum[idx - start] - goal).abs();
                    if err < best_err {
                        best_err = err;
                        best_idx = idx;
                    }
                }
                run_indices.push(best_idx);
            }
        }
        run_indices.push(end);

        for idx in run_indices {
            out.push(points[idx]);
        }
    }
    out
}

/// Liang-Barsky segment-vs-AABB intersection check.
pub fn segment_intersects_rect(p0: Point2D, p1: Point2D, rect: Rect2D) -> bool {
    if rect.contains(p0) || rect.contains(p1) {
        return true;
    }
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let p = [-dx, dx, -dy, dy];
    let q = [
        p0.x - rect.min_x(),
        rect.max_x() - p0.x,
        p0.y - rect.min_y(),
        rect.max_y() - p0.y,
    ];
    let mut u1 = 0.0_f64;
    let mut u2 = 1.0_f64;
    for i in 0..4 {
        if p[i].abs() < 1e-6 {
            if q[i] < 0.0 {
                return false;
            }
        } else {
            let t = q[i] / p[i];
            if p[i] < 0.0 {
                if t > u2 {
                    return false;
                }
                if t > u1 {
                    u1 = t;
                }
            } else {
                if t < u1 {
                    return false;
                }
                if t < u2 {
                    u2 = t;
                }
            }
        }
    }
    u1 <= u2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_points_preserves_endpoints_and_thins_dense_runs() {
        let pts: Vec<Point2D> = (0..=20).map(|i| Point2D::new(i as f64 * 2.0, 10.0)).collect();
        let thinned = thin_points(&pts, 9.5, 7.2);
        assert_eq!(thinned.first().copied(), pts.first().copied());
        assert_eq!(thinned.last().copied(), pts.last().copied());
        assert!(thinned.len() < pts.len());
        assert!(thinned.len() >= 4);
    }

    #[test]
    fn segment_intersects_rect_checks_crossing_and_miss() {
        let rect = Rect2D::new(10.0, 10.0, 20.0, 20.0);
        assert!(segment_intersects_rect(
            Point2D::new(0.0, 0.0),
            Point2D::new(40.0, 40.0),
            rect
        ));
        assert!(!segment_intersects_rect(
            Point2D::new(0.0, 0.0),
            Point2D::new(5.0, 40.0),
            rect
        ));
    }
}
