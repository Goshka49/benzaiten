//! Shapes that DrawingML knows by their name: those of the drawings of Word, and
//! of SmartArt.

use super::model::{Point, Segment, Shape};

/// Outline of a shape. `adjust` gives the value of a handle, from 0 to 1. `None`
/// for a shape that has no outline here.
pub fn outline(
    name: &str,
    adjust: impl Fn(&str) -> Option<f64>,
    width: f64,
    height: f64,
) -> Option<Shape> {
    if !(width > 0.0 && height > 0.0) {
        return None;
    }
    let side = width.min(height);
    // Handles follow the smallest side, whatever the axis.
    let (sx, sy) = (side / width, side / height);
    let get = |key: &str, usual: f64| adjust(key).unwrap_or(usual).clamp(0.0, 10.0);
    let first = |usual: f64| adjust("adj").or_else(|| adjust("adj1")).unwrap_or(usual);
    let half = |usual: f64| first(usual).clamp(0.0, 0.5);
    let arrow = || {
        let shaft = get("adj1", 0.5).min(1.0);
        ((1.0 - shaft) / 2.0, (1.0 + shaft) / 2.0, get("adj2", 0.5))
    };
    // From an arrow to the right, those to the other sides.
    let right = |points: &[Point]| polygon(points.iter().copied());
    let left = |points: &[Point]| polygon(points.iter().map(|(x, y)| (1.0 - x, *y)));
    let down = |points: &[Point]| polygon(points.iter().map(|(x, y)| (*y, *x)));
    let up = |points: &[Point]| polygon(points.iter().map(|(x, y)| (*y, 1.0 - x)));
    let single = |head: f64| {
        let (top, bottom, _) = arrow();
        let neck = 1.0 - head.min(1.0);
        [
            (0.0, top),
            (neck, top),
            (neck, 0.0),
            (1.0, 0.5),
            (neck, 1.0),
            (neck, bottom),
            (0.0, bottom),
        ]
    };
    let double = |head: f64| {
        let (top, bottom, _) = arrow();
        let head = head.min(0.5);
        [
            (0.0, 0.5),
            (head, 0.0),
            (head, top),
            (1.0 - head, top),
            (1.0 - head, 0.0),
            (1.0, 0.5),
            (1.0 - head, 1.0),
            (1.0 - head, bottom),
            (head, bottom),
            (head, 1.0),
        ]
    };
    // Corners: top left, top right, bottom right, bottom left.
    let corners = |cuts: [f64; 4], round: bool| cut_corners(cuts, (sx, sy), round);
    let (one, two) = (get("adj1", 1.0 / 6.0), get("adj2", 0.0));
    let angle = |key: &str, usual: f64| adjust(key).map_or(usual, |v| v * 100_000.0 / 60_000.0);
    Some(match name {
        "roundRect" => Shape::Round(side * half(1.0 / 6.0)),
        "flowChartProcess" => Shape::Rect,
        "flowChartAlternateProcess" => Shape::Round(side / 6.0),
        "flowChartTerminator" => Shape::Round(side / 2.0),
        "flowChartConnector" => Shape::Ellipse,
        "flowChartDecision" => right(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        "triangle" => right(&[(first(0.5).clamp(0.0, 1.0), 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "homePlate" => {
            let neck = 1.0 - (first(0.5) * sx).clamp(0.0, 1.0);
            right(&[(0.0, 0.0), (neck, 0.0), (1.0, 0.5), (neck, 1.0), (0.0, 1.0)])
        }
        "chevron" => {
            let deep = (first(0.5) * sx).clamp(0.0, 1.0);
            right(&[
                (0.0, 0.0),
                (1.0 - deep, 0.0),
                (1.0, 0.5),
                (1.0 - deep, 1.0),
                (0.0, 1.0),
                (deep, 0.5),
            ])
        }
        "rightArrow" => right(&single(arrow().2 * sx)),
        "leftArrow" => left(&single(arrow().2 * sx)),
        "downArrow" => down(&single(arrow().2 * sy)),
        "upArrow" => up(&single(arrow().2 * sy)),
        "leftRightArrow" => right(&double(arrow().2 * sx)),
        "upDownArrow" => down(&double(arrow().2 * sy)),
        "parallelogram" | "flowChartInputOutput" => {
            let deep = (first(0.25) * sx).clamp(0.0, 1.0);
            right(&[(deep, 0.0), (1.0, 0.0), (1.0 - deep, 1.0), (0.0, 1.0)])
        }
        "trapezoid" => {
            let deep = (first(0.25) * sx).clamp(0.0, 0.5);
            right(&[(deep, 0.0), (1.0 - deep, 0.0), (1.0, 1.0), (0.0, 1.0)])
        }
        "nonIsoscelesTrapezoid" | "flowChartManualOperation" => {
            right(&[(0.0, 0.0), (1.0, 0.0), (0.8, 1.0), (0.2, 1.0)])
        }
        "hexagon" | "flowChartPreparation" => {
            let deep = (first(0.25) * sx).clamp(0.0, 0.5);
            right(&[
                (deep, 0.0),
                (1.0 - deep, 0.0),
                (1.0, 0.5),
                (1.0 - deep, 1.0),
                (deep, 1.0),
                (0.0, 0.5),
            ])
        }
        "pentagon" => right(&[
            (0.5, 0.0),
            (1.0, 0.382),
            (0.809, 1.0),
            (0.191, 1.0),
            (0.0, 0.382),
        ]),
        "octagon" => corners([half(0.29289); 4], false),
        "snip1Rect" => corners([0.0, half(1.0 / 6.0), 0.0, 0.0], false),
        "snip2SameRect" => corners([one, one, two, two], false),
        "snip2DiagRect" => {
            let (one, two) = (get("adj1", 0.0), get("adj2", 1.0 / 6.0));
            corners([one, two, one, two], false)
        }
        "round1Rect" => corners([0.0, half(1.0 / 6.0), 0.0, 0.0], true),
        "round2SameRect" => corners([one, one, two, two], true),
        "round2DiagRect" => corners([one, two, one, two], true),
        "plus" | "mathPlus" => {
            let deep = if name == "plus" { half(0.25) } else { 0.38 };
            let (x, y) = (deep * sx, deep * sy);
            right(&[
                (x, 0.0),
                (1.0 - x, 0.0),
                (1.0 - x, y),
                (1.0, y),
                (1.0, 1.0 - y),
                (1.0 - x, 1.0 - y),
                (1.0 - x, 1.0),
                (x, 1.0),
                (x, 1.0 - y),
                (0.0, 1.0 - y),
                (0.0, y),
                (x, y),
            ])
        }
        "bentConnector3" => {
            let at = first(0.5).clamp(-1.0, 2.0);
            Shape::Path(vec![
                Segment::Move((0.0, 0.0)),
                Segment::Line((at, 0.0)),
                Segment::Line((at, 1.0)),
                Segment::Line((1.0, 1.0)),
            ])
        }
        "bentConnector2" => Shape::Path(vec![
            Segment::Move((0.0, 0.0)),
            Segment::Line((1.0, 0.0)),
            Segment::Line((1.0, 1.0)),
        ]),
        "donut" => {
            let ring = half(0.25);
            let mut path = Vec::new();
            arc(&mut path, (0.5, 0.5), 0.0, 360.0);
            path.push(Segment::Close);
            let inner = (0.5 - ring * sx, 0.5 - ring * sy);
            let start = path.len();
            arc(&mut path, inner, 360.0, 0.0);
            if let Some(Segment::Line(p)) = path.get(start).cloned() {
                path[start] = Segment::Move(p);
            }
            path.push(Segment::Close);
            Shape::Path(path)
        }
        "pie" | "chord" | "arc" => {
            let (from, to) = match name {
                "pie" => (angle("adj1", 0.0), angle("adj2", 270.0)),
                "chord" => (angle("adj1", 45.0), angle("adj2", 270.0)),
                _ => (angle("adj1", 270.0), angle("adj2", 0.0)),
            };
            let mut path = Vec::new();
            arc(&mut path, (0.5, 0.5), from, after(from, to));
            if name == "pie" {
                path.push(Segment::Line((0.5, 0.5)));
            }
            if name != "arc" {
                path.push(Segment::Close);
            }
            Shape::Path(path)
        }
        "blockArc" => {
            let (from, to) = (angle("adj1", 180.0), angle("adj2", 0.0));
            let ring = get("adj3", 0.25).min(0.5);
            let to = after(from, to);
            let mut path = Vec::new();
            arc(&mut path, (0.5, 0.5), from, to);
            arc(&mut path, (0.5 - ring * sx, 0.5 - ring * sy), to, from);
            path.push(Segment::Close);
            Shape::Path(path)
        }
        "circularArrow" => {
            let thick = get("adj1", 0.125).min(0.5);
            let head = angle("adj2", 19.0).clamp(0.0, 90.0);
            let (to, from) = (angle("adj3", 340.8), angle("adj4", 180.0));
            let wide = get("adj5", 0.125).min(0.25);
            // The middle of the arrow, then its two sides.
            let ring = |away: f64| (0.5 - (wide - away) * sx, 0.5 - (wide - away) * sy);
            let to = after(from, to);
            let mut path = Vec::new();
            arc(&mut path, ring(thick / 2.0), from, to);
            path.push(Segment::Line(on_ellipse(ring(wide), to)));
            path.push(Segment::Line(on_ellipse(ring(0.0), to + head)));
            path.push(Segment::Line(on_ellipse(ring(-wide), to)));
            arc(&mut path, ring(-thick / 2.0), to, from);
            path.push(Segment::Close);
            Shape::Path(path)
        }
        _ => return None,
    })
}

fn polygon(points: impl Iterator<Item = Point>) -> Shape {
    let mut path: Vec<Segment> = points.map(Segment::Line).collect();
    if let Some(Segment::Line(first)) = path.first().cloned() {
        path[0] = Segment::Move(first);
    }
    path.push(Segment::Close);
    Shape::Path(path)
}

/// Rectangle whose corners are cut, or round.
fn cut_corners(cuts: [f64; 4], (sx, sy): (f64, f64), round: bool) -> Shape {
    /// Handles of a quarter of circle.
    const CURVE: f64 = 0.5523;
    let [a, b, c, d] = cuts.map(|cut| cut.clamp(0.0, 0.5));
    // Before each corner, the corner, after it.
    let corners = [
        ((0.0, a * sy), (0.0, 0.0), (a * sx, 0.0), a),
        ((1.0 - b * sx, 0.0), (1.0, 0.0), (1.0, b * sy), b),
        ((1.0, 1.0 - c * sy), (1.0, 1.0), (1.0 - c * sx, 1.0), c),
        ((d * sx, 1.0), (0.0, 1.0), (0.0, 1.0 - d * sy), d),
    ];
    let mut path = Vec::new();
    for (i, (from, corner, to, cut)) in corners.into_iter().enumerate() {
        path.push(if i == 0 {
            Segment::Move(from)
        } else {
            Segment::Line(from)
        });
        let toward = |p: Point| {
            (
                p.0 + (corner.0 - p.0) * CURVE,
                p.1 + (corner.1 - p.1) * CURVE,
            )
        };
        if cut > 0.0 {
            path.push(if round {
                Segment::Cubic(toward(from), toward(to), to)
            } else {
                Segment::Line(to)
            });
        }
    }
    path.push(Segment::Close);
    Shape::Path(path)
}

/// End angle of an arc that turns clockwise from another angle.
fn after(from: f64, to: f64) -> f64 {
    from + (to - from).rem_euclid(360.0)
}

/// Point of an ellipse in the middle of the box, for an angle in degrees,
/// clockwise from the right.
fn on_ellipse((rx, ry): (f64, f64), angle: f64) -> Point {
    let (sin, cos) = angle.to_radians().sin_cos();
    (0.5 + rx * cos, 0.5 + ry * sin)
}

/// Adds an arc, after a line to its start.
fn arc(path: &mut Vec<Segment>, radius: (f64, f64), from: f64, to: f64) {
    let start = on_ellipse(radius, from);
    path.push(if path.is_empty() {
        Segment::Move(start)
    } else {
        Segment::Line(start)
    });
    let count = ((to - from).abs() / 90.0).ceil().clamp(1.0, 8.0);
    let step = (to - from) / count;
    let handle = 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
    for i in 0..count as usize {
        let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
        let tangent = |angle: f64, sign: f64| {
            let point = on_ellipse(radius, angle);
            let (sin, cos) = angle.to_radians().sin_cos();
            (
                point.0 - sign * handle * radius.0 * sin,
                point.1 + sign * handle * radius.1 * cos,
            )
        };
        path.push(Segment::Cubic(
            tangent(a, 1.0),
            tangent(b, -1.0),
            on_ellipse(radius, b),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the handles, the points stay close to the box.
    #[test]
    fn outlines_stay_in_their_box() {
        let names = [
            "roundRect",
            "triangle",
            "homePlate",
            "chevron",
            "rightArrow",
            "leftArrow",
            "downArrow",
            "upArrow",
            "leftRightArrow",
            "upDownArrow",
            "parallelogram",
            "trapezoid",
            "hexagon",
            "pentagon",
            "octagon",
            "snip1Rect",
            "snip2SameRect",
            "snip2DiagRect",
            "round1Rect",
            "round2SameRect",
            "round2DiagRect",
            "plus",
            "donut",
            "pie",
            "chord",
            "arc",
            "blockArc",
            "circularArrow",
            "bentConnector3",
        ];
        for name in names {
            for value in [None, Some(-9.0), Some(0.0), Some(0.3), Some(1e9)] {
                for (width, height) in [(100.0, 10.0), (10.0, 100.0)] {
                    let shape = outline(name, |_| value, width, height).unwrap();
                    let Shape::Path(path) = shape else { continue };
                    let inside = |p: &Point| [p.0, p.1].iter().all(|v| (-1.1..=2.1).contains(v));
                    for segment in &path {
                        let fine = match segment {
                            Segment::Move(p) | Segment::Line(p) => inside(p),
                            Segment::Cubic(a, b, c) => [a, b, c].into_iter().all(inside),
                            Segment::Close => true,
                        };
                        assert!(fine, "{name} {value:?}: {segment:?}");
                    }
                }
            }
        }
        assert_eq!(outline("rightArrow", |_| None, 0.0, 1.0), None);
        assert_eq!(outline("cloud", |_| None, 1.0, 1.0), None);
    }
}
