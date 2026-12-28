//! Draws a chart as SVG. The widths of the texts are estimated: the fonts are only
//! known when the document is converted.

use std::f64::consts::PI;
use std::fmt::Write;

use super::format::{number, signs};
use super::*;
use crate::office::metafile::{escape, families};

/// Space around the parts of a chart.
const GAP: f64 = 5.0;
/// Divisions of an axis. More than that cannot be read.
const MAX_TICKS: usize = 50;
/// Texts written on the points: each one takes time to place.
const MAX_LABELS: usize = 1000;
/// Entries of a legend.
const MAX_ENTRIES: usize = 60;

pub fn svg(chart: &Chart, (width, height): (f64, f64), lang: &str) -> Vec<u8> {
    let (width, height) = (width.clamp(20.0, 5000.0), height.clamp(20.0, 5000.0));
    let mut sheet = Sheet {
        out: format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.2}pt\" \
             height=\"{height:.2}pt\" viewBox=\"0 0 {width:.2} {height:.2}\">\n"
        ),
        signs: signs(lang),
        labels: 0,
    };
    let fill = chart.fill.as_deref().unwrap_or("#ffffff");
    let edge = chart.outline.as_ref().map_or(0.0, |(w, _)| w / 2.0);
    sheet.rect(
        [edge, edge, width - edge, height - edge],
        fill,
        &chart.outline,
    );
    let mut area = [GAP, GAP, width - GAP, height - GAP];
    if let Some((text, style)) = &chart.title {
        let size = size_of(style);
        for line in wrap(text, area[2] - area[0], size, 3) {
            sheet.text(&line, width / 2.0, area[1] + size, "middle", style, 0.0);
            area[1] += size * 1.25;
        }
        area[1] += GAP;
    }
    if let Some((side, style)) = &chart.legend {
        legend(&mut sheet, chart, *side, style, &mut area);
    }
    if area[2] - area[0] > 10.0 && area[3] - area[1] > 10.0 {
        plots(&mut sheet, chart, area);
    }
    sheet.out.push_str("</svg>\n");
    sheet.out.into_bytes()
}

struct Sheet {
    out: String,
    signs: (char, char),
    /// Texts written on the points so far.
    labels: usize,
}

fn size_of(style: &TextStyle) -> f64 {
    style.size.unwrap_or(10.0).clamp(1.0, 200.0)
}

/// Estimated width of a text.
fn width_of(text: &str, size: f64) -> f64 {
    let width = |c: char| match c {
        'i' | 'j' | 'l' | 't' | 'f' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' => 0.3,
        ' ' | '\u{a0}' | '(' | ')' | '-' | 'r' | '/' => 0.35,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.88,
        'A'..='Z' => 0.66,
        // Characters of Asia are as wide as high.
        '\u{1100}'.. => 1.0,
        _ => 0.54,
    };
    text.chars().map(width).sum::<f64>() * size
}

/// Lines of a text that fit in a width. The last one is cut.
fn wrap(text: &str, width: f64, size: f64, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line) if width_of(line, size) + width_of(word, size) + 0.35 * size <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    let more = lines.len() > most;
    lines.truncate(most);
    for (i, line) in lines.iter_mut().enumerate() {
        if width_of(line, size) > width || (more && i + 1 == most) {
            while width_of(line, size) + size > width && line.chars().count() > 1 {
                line.pop();
            }
            line.push('…');
        }
    }
    lines
}

impl Sheet {
    fn paint(&mut self, fill: &str, stroke: &Stroke) {
        let _ = write!(self.out, " fill=\"{fill}\"");
        if let Some((width, color)) = stroke {
            let _ = write!(self.out, " stroke=\"{color}\" stroke-width=\"{width:.2}\"");
        }
        self.out.push_str("/>\n");
    }

    /// Left, top, right, bottom.
    fn rect(&mut self, [left, top, right, bottom]: [f64; 4], fill: &str, stroke: &Stroke) {
        let _ = write!(
            self.out,
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"",
            left.min(right),
            top.min(bottom),
            (right - left).abs(),
            (bottom - top).abs()
        );
        self.paint(fill, stroke);
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), stroke: &Stroke) {
        if stroke.is_some() {
            let path = format!("M{:.2} {:.2}L{:.2} {:.2}", from.0, from.1, to.0, to.1);
            self.path(&path, "none", stroke);
        }
    }

    fn path(&mut self, path: &str, fill: &str, stroke: &Stroke) {
        let _ = write!(self.out, "<path stroke-linejoin=\"round\" d=\"{path}\"");
        self.paint(fill, stroke);
    }

    fn circle(&mut self, (x, y): (f64, f64), radius: f64, fill: &str) {
        let _ = write!(
            self.out,
            "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{radius:.2}\""
        );
        self.paint(fill, &None);
    }

    /// Text on a baseline, turned by an angle in degrees.
    fn text(&mut self, text: &str, x: f64, y: f64, anchor: &str, style: &TextStyle, turn: f64) {
        if text.is_empty() {
            return;
        }
        let _ = write!(
            self.out,
            "<text x=\"{x:.2}\" y=\"{y:.2}\" font-size=\"{:.2}\" fill=\"{}\" font-family=\"{}\"",
            size_of(style),
            style.color.as_deref().unwrap_or("#000000"),
            families(style.font.as_deref().unwrap_or("")).replace('"', "")
        );
        if anchor != "start" {
            let _ = write!(self.out, " text-anchor=\"{anchor}\"");
        }
        if style.bold == Some(true) {
            self.out.push_str(" font-weight=\"700\"");
        }
        if style.italic == Some(true) {
            self.out.push_str(" font-style=\"italic\"");
        }
        if turn != 0.0 {
            let _ = write!(self.out, " transform=\"rotate({turn} {x:.2} {y:.2})\"");
        }
        self.out.push('>');
        escape(&mut self.out, text);
        self.out.push_str("</text>\n");
    }

    fn number(&self, value: f64, code: &str) -> String {
        number(value, code, self.signs)
    }

    /// Text of a point, centered on a place.
    fn label(&mut self, labels: &Labels, text: &str, (x, y): (f64, f64)) {
        self.labels += 1;
        if self.labels <= MAX_LABELS {
            let middle = y + size_of(&labels.text) * 0.35;
            self.text(text, x, middle, "middle", &labels.text, 0.0);
        }
    }
}

/// Text of a point. `share` is its part of the total.
fn label_text(sheet: &Sheet, s: &Series, labels: &Labels, i: usize, share: f64) -> String {
    let mut parts = Vec::new();
    if labels.series {
        parts.push(s.name.clone());
    }
    if labels.category {
        parts.extend(s.categories.get(i).cloned());
    }
    let shares = labels.format.contains('%');
    if let (true, Some(Some(value))) = (labels.value, s.values.get(i)) {
        let code = if shares && labels.percent {
            ""
        } else {
            &labels.format
        };
        parts.push(sheet.number(*value, code));
    }
    if labels.percent {
        let code = if shares { &labels.format } else { "0%" };
        parts.push(sheet.number(share, code));
    }
    parts.join("; ")
}

/// Name and color of the entries, and whether each one is a line.
fn entries(chart: &Chart) -> Vec<(String, String, bool, bool)> {
    let mut out = Vec::new();
    for plot in &chart.plots {
        let only = plot.series.len() == 1;
        if matches!(plot.kind, Kind::Pie(_)) || (plot.varied && only && plot.kind == Kind::Bar) {
            let Some(first) = plot.series.first() else {
                continue;
            };
            for i in 0..first.values.len().min(MAX_ENTRIES) {
                let color = first.colors.get(&i).unwrap_or(&first.color).clone();
                let name = first.categories.get(i).cloned();
                let name = name.filter(|n| !n.is_empty());
                let name = name.unwrap_or_else(|| (i + 1).to_string());
                out.push((name, color, false, false));
            }
            continue;
        }
        let is_line = matches!(plot.kind, Kind::Line | Kind::Points | Kind::Radar);
        for (i, s) in plot.series.iter().enumerate() {
            let name = if s.name.is_empty() {
                (i + 1).to_string()
            } else {
                s.name.clone()
            };
            let line = is_line && s.line.is_some();
            out.push((name, s.color.clone(), line, is_line && s.markers));
        }
    }
    out.truncate(MAX_ENTRIES);
    out
}

/// Draws the legend and removes its place from the area.
fn legend(sheet: &mut Sheet, chart: &Chart, side: Side, style: &TextStyle, area: &mut [f64; 4]) {
    let size = size_of(style);
    let row = size * 1.35;
    let has_lines = entries(chart).iter().any(|e| e.2);
    let mark = if has_lines { size * 2.0 } else { size * 0.7 };
    let before = mark + size * 0.4;
    let mut entries = entries(chart);
    if entries.is_empty() {
        return;
    }
    let (width, height) = (area[2] - area[0], area[3] - area[1]);
    let mut draw = |(name, color, line, marker): &(String, String, bool, bool), x: f64, y: f64| {
        let middle = y + row / 2.0;
        if *line {
            let stroke = Some((size * 0.2, color.clone()));
            sheet.line((x, middle), (x + mark, middle), &stroke);
        }
        if *marker {
            sheet.circle((x + mark / 2.0, middle), size * 0.3, color);
        } else if !line {
            let half = size * 0.35;
            sheet.rect(
                [x, middle - half, x + half * 2.0, middle + half],
                color,
                &None,
            );
        }
        sheet.text(name, x + before, middle + size * 0.35, "start", style, 0.0);
    };
    if matches!(side, Side::Left | Side::Right) {
        // The bars of a stack are in this order, from the bottom.
        let stacked = |p: &Plot| p.kind == Kind::Bar && p.stacking != Stacking::None;
        if chart.plots.iter().all(stacked) {
            entries.reverse();
        }
        let most = (width * 0.4 - before).max(size);
        let mut lines = Vec::new();
        for (name, color, line, marker) in &entries {
            let name = wrap(name, most, size, 1).swap_remove(0);
            lines.push((name, color.clone(), *line, *marker));
        }
        lines.truncate(((height / row) as usize).max(1));
        let widest = lines.iter().map(|l| width_of(&l.0, size));
        let widest = widest.fold(0.0, f64::max) + before;
        let x = if side == Side::Right {
            area[2] -= widest + GAP;
            area[2] + GAP
        } else {
            area[0] += widest + GAP;
            area[0] - widest - GAP
        };
        let top = area[1] + (height - row * lines.len() as f64).max(0.0) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            draw(line, x, top + row * i as f64);
        }
        return;
    }
    // In rows, each one centered.
    let mut rows: Vec<(f64, Vec<usize>)> = vec![(0.0, Vec::new())];
    let gap = size;
    for (i, entry) in entries.iter_mut().enumerate() {
        entry.0 = wrap(&entry.0, width - before, size, 1).swap_remove(0);
        let wide = before + width_of(&entry.0, size) + gap;
        let last = rows.len() - 1;
        if !rows[last].1.is_empty() && rows[last].0 + wide > width + gap {
            rows.push((0.0, Vec::new()));
        }
        if let Some((total, items)) = rows.last_mut() {
            *total += wide;
            items.push(i);
        }
    }
    rows.truncate(((height * 0.4 / row) as usize).max(1));
    let tall = row * rows.len() as f64;
    let top = if side == Side::Top {
        area[1] += tall + GAP;
        area[1] - tall - GAP
    } else {
        area[3] -= tall + GAP;
        area[3] + GAP
    };
    let left = area[0];
    for (at, (total, items)) in rows.iter().enumerate() {
        let mut x = left + (width - (total - gap)) / 2.0;
        for entry in items.iter().map(|i| &entries[*i]) {
            draw(entry, x, top + row * at as f64);
            x += before + width_of(&entry.0, size) + gap;
        }
    }
}

/// Values of an axis, and the place of each one from 0 to 1.
#[derive(Clone)]
struct Scale {
    min: f64,
    max: f64,
    ticks: Vec<f64>,
    log: bool,
    reversed: bool,
}

impl Scale {
    fn at(&self, value: f64) -> f64 {
        let place = |v: f64| {
            if self.log {
                v.max(1e-90).log10()
            } else {
                v
            }
        };
        let (min, max) = (place(self.min), place(self.max));
        let share = ((place(value) - min) / (max - min)).clamp(0.0, 1.0);
        let share = if share.is_finite() { share } else { 0.0 };
        if self.reversed {
            1.0 - share
        } else {
            share
        }
    }

    /// Where the bars and areas start.
    fn base(&self) -> f64 {
        if self.log {
            self.min
        } else {
            0f64.clamp(self.min, self.max)
        }
    }
}

/// Round step that gives at most `count` divisions.
fn round_step(range: f64, count: f64) -> f64 {
    let raw = range / count.max(1.0);
    let power = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|n| n * power)
        .find(|s| *s >= raw * 0.999);
    let step = step.unwrap_or(power * 10.0);
    if step.is_finite() && step > 0.0 {
        step
    } else {
        1.0
    }
}

/// Chooses the ends of an axis as office suites do. `room` is how many labels fit.
fn scale(axis: &Axis, values: impl Iterator<Item = f64>, zero: bool, room: f64) -> Scale {
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for value in values {
        low = low.min(value);
        high = high.max(value);
    }
    if low > high {
        (low, high) = (0.0, 1.0);
    }
    let reversed = axis.reversed;
    if axis.log {
        let first = axis.min.filter(|v| *v > 0.0).unwrap_or(low.max(1e-6));
        let last = axis
            .max
            .filter(|v| *v > first)
            .unwrap_or(high.max(first * 10.0));
        let (from, to) = (first.log10().floor() as i32, last.log10().ceil() as i32);
        let to = to.max(from + 1);
        let every = ((to - from) as usize).div_ceil(MAX_TICKS.min(room.max(1.0) as usize).max(1));
        let ticks: Vec<f64> = (from..=to).step_by(every).map(|p| 10f64.powi(p)).collect();
        return Scale {
            min: 10f64.powi(from),
            max: 10f64.powi(to),
            ticks,
            log: true,
            reversed,
        };
    }
    // Close values are shown without zero.
    let spread = high - low;
    if zero || spread > low.abs().min(high.abs()) * 0.2 || spread == 0.0 {
        low = low.min(0.0);
        high = high.max(0.0);
    }
    if low == high {
        high = low + 1.0;
    }
    let (min, max) = (axis.min.unwrap_or(low), axis.max.unwrap_or(high));
    let (min, max) = if min < max { (min, max) } else { (low, high) };
    let room = room.clamp(1.0, 10.0);
    let step = axis.step.filter(|s| (max - min) / s <= MAX_TICKS as f64);
    let step = step.unwrap_or_else(|| round_step(max - min, room));
    let margin = (max - min) * 0.05;
    let min = match axis.min {
        Some(own) if own == min => min,
        _ if min == 0.0 => 0.0,
        _ => ((min - if min < 0.0 { margin } else { 0.0 }) / step).floor() * step,
    };
    let max = match axis.max {
        Some(own) if own == max => max,
        _ if max == 0.0 => 0.0,
        _ => ((max + margin) / step).ceil() * step,
    };
    let count = (((max - min) / step + 1e-6).floor() as usize).min(MAX_TICKS * 2);
    let ticks = (0..=count).map(|i| {
        let tick = min + step * i as f64;
        // 0.30000000000000004, and -0.
        let round = (tick / step).round() * step;
        if (round - tick).abs() < step * 1e-6 {
            round + 0.0
        } else {
            tick
        }
    });
    Scale {
        min,
        max,
        ticks: ticks.collect(),
        log: false,
        reversed,
    }
}

/// Bottom and top of each point of the series of a plot, once stacked.
fn stacks(plot: &Plot) -> Vec<Vec<Option<(f64, f64)>>> {
    let count = plot.series.iter().map(|s| s.values.len()).max();
    let count = count.unwrap_or(0);
    let mut ups = vec![0.0; count];
    let mut downs = vec![0.0; count];
    let mut totals = vec![0.0; count];
    if plot.stacking == Stacking::Percent {
        for s in &plot.series {
            for (total, value) in totals.iter_mut().zip(&s.values) {
                *total += value.unwrap_or(0.0).abs();
            }
        }
    }
    // The values of an area or a line add up, whatever their sign.
    let bars = matches!(plot.kind, Kind::Bar | Kind::FlatBar);
    let one = |s: &Series| {
        let points = s.values.iter().enumerate().map(|(i, value)| {
            if plot.stacking == Stacking::None {
                return value.map(|v| (f64::NAN, v));
            }
            let mut value = match value {
                Some(value) => *value,
                None if bars => return None,
                None => 0.0,
            };
            if plot.stacking == Stacking::Percent {
                value = if totals[i] > 0.0 {
                    value / totals[i]
                } else {
                    0.0
                };
            }
            let from = if value < 0.0 && bars {
                &mut downs[i]
            } else {
                &mut ups[i]
            };
            let start = *from;
            *from += value;
            Some((start, *from))
        });
        points.collect()
    };
    plot.series.iter().map(one).collect()
}

fn plots(sheet: &mut Sheet, chart: &Chart, area: [f64; 4]) {
    if let Some(plot) = chart.plots.iter().find(|p| matches!(p.kind, Kind::Pie(_))) {
        return pie(sheet, plot, area);
    }
    if let Some(plot) = chart.plots.iter().find(|p| p.kind == Kind::Radar) {
        return radar(sheet, chart, plot, area);
    }
    let flat = chart.plots.iter().any(|p| p.kind == Kind::FlatBar);
    let points = chart.plots.iter().any(|p| p.kind == Kind::Points);
    let named = chart.plots.iter().flat_map(|p| &p.series);
    let categories = (named.clone().map(|s| &s.categories)).find(|c| !c.is_empty());
    let categories = categories.cloned().unwrap_or_default();
    let count = named.map(|s| s.values.len()).max().unwrap_or(0);
    let count = count.max(1).max(categories.len().min(MAX_POINTS));

    let [mut left, mut top, mut right, mut bottom] = area;
    // The axis of the values is on the left, or at the bottom of flat bars.
    let (across, along) = if flat {
        (&chart.y, &chart.x)
    } else {
        (&chart.x, &chart.y)
    };
    if let Some((text, style)) = &across.title {
        let size = size_of(style);
        let text = &wrap(text, right - left, size, 1)[0];
        let x = (left + right) / 2.0;
        sheet.text(text, x, bottom - size * 0.3, "middle", style, 0.0);
        bottom -= size * 1.4;
    }
    for (axis, start) in [(along, true), (&chart.second, false)] {
        if let Some((text, style)) = &axis.title {
            let size = size_of(style);
            let text = &wrap(text, bottom - top, size, 1)[0];
            let y = (top + bottom) / 2.0;
            let x = if start {
                left += size * 1.4;
                left - size * 0.5
            } else {
                right -= size * 1.4;
                right + size * 1.1
            };
            sheet.text(text, x, y, "middle", style, -90.0);
        }
    }

    let stacked: Vec<_> = chart.plots.iter().map(stacks).collect();
    let values = |second: bool| {
        let plots = chart.plots.iter().zip(&stacked);
        let plots = plots.filter(move |(p, _)| p.second == second);
        plots.flat_map(|(p, series)| {
            let points = series.iter().flatten().flatten();
            points.flat_map(move |(a, b)| {
                let start = (p.stacking != Stacking::None).then_some(*a);
                start.into_iter().chain([*b])
            })
        })
    };
    let zero = |second: bool| {
        let mut plots = chart.plots.iter().filter(|p| p.second == second);
        plots.any(|p| matches!(p.kind, Kind::Bar | Kind::FlatBar | Kind::Area))
    };
    let percent = chart.plots.iter().any(|p| p.stacking == Stacking::Percent);
    let percent_axis = |axis: &Axis| {
        let mut axis = axis.clone();
        if percent {
            axis.max = axis.max.filter(|v| *v <= 1.0).or(Some(1.0));
            axis.step = axis.step.filter(|v| *v <= 1.0);
            if !axis.format.contains('%') {
                axis.format = "0%".to_string();
            }
        }
        axis
    };
    let value_axis = percent_axis(&chart.y);
    let second_axis = percent_axis(&chart.second);
    let value_size = size_of(&value_axis.text);
    let x_size = size_of(&chart.x.text);
    let name_width = categories.iter().take(MAX_POINTS);
    let name_width = name_width.map(|c| width_of(c, x_size)).fold(0.0, f64::max);
    // How many labels fit along the axis of the values.
    let room = if flat {
        let values = values(false).chain([0.0]);
        let widest = values.map(|v| sheet.number(v.round(), &value_axis.format));
        let widest = widest.map(|text| width_of(&text, value_size));
        let names = name_width.min((right - left) * 0.4);
        (right - left - names) / (widest.fold(0.0, f64::max) + value_size)
    } else {
        let tall = bottom - top;
        let names = if name_width > (right - left) * 0.85 / count as f64 {
            (name_width * 0.71).min(tall * 0.6)
        } else {
            0.0
        };
        (tall - names - x_size * 1.4) / (value_size * 1.7)
    };
    let value_scale = scale(&value_axis, values(false), zero(false), room);
    let has_second = chart.plots.iter().any(|p| p.second) && !flat;
    let second_scale = scale(&second_axis, values(true), zero(true), room);
    let across_points = chart.plots.iter().flat_map(|p| &p.series).flat_map(|s| {
        let place = |i: usize| s.xs.get(i).copied().flatten().unwrap_or(i as f64 + 1.0);
        (0..s.values.len()).map(place)
    });
    let x_room = (right - left) * 0.8 / (x_size * 4.0);
    let x_scale = points.then(|| scale(&chart.x, across_points, false, x_room));

    // Room for the labels of the axes.
    let widest = |sheet: &Sheet, axis: &Axis, scale: &Scale| {
        let widths = scale.ticks.iter().map(|t| {
            let text = sheet.number(*t, &axis.format);
            width_of(&text, size_of(&axis.text))
        });
        widths.fold(0.0, f64::max)
    };
    let limit = (right - left) * 0.4;
    if flat {
        if !chart.x.hidden {
            left += name_width.min(limit) + GAP;
        }
        if !value_axis.hidden {
            bottom -= value_size * 1.4;
        }
    } else {
        if !value_axis.hidden {
            left += widest(sheet, &value_axis, &value_scale).min(limit) + GAP;
        }
        if has_second && !second_axis.hidden {
            right -= widest(sheet, &second_axis, &second_scale).min(limit) + GAP;
        }
    }
    // Half of a label goes over the ends of the axis.
    top += value_size * 0.4;
    if flat || points {
        right -= x_size;
    } else if chart.x.on_edges && !chart.x.hidden {
        // The last name is in the middle of the edge.
        let last = categories.last().map_or(0.0, |c| width_of(c, x_size));
        right -= (last / 2.0).min((right - left) * 0.1);
    }
    let slot = (right - left) / count as f64;
    let turned = !flat && !points && name_width > slot * 1.05 && count > 1;
    let every = if turned {
        (x_size * 1.3 / slot.max(1e-3)).ceil().max(1.0) as usize
    } else {
        1
    };
    let mut name_limit = f64::INFINITY;
    if !flat && !chart.x.hidden {
        let tall = if turned {
            name_limit = (bottom - top) * 0.85;
            name_width.min(name_limit) * 0.71 + x_size
        } else {
            x_size * 1.4
        };
        bottom -= tall;
    }
    let (width, height) = (right - left, bottom - top);
    if width < 5.0 || height < 5.0 {
        return;
    }
    if let Some(wall) = chart.wall.as_ref().filter(|c| *c != "none") {
        sheet.rect([left, top, right, bottom], wall, &None);
    }

    // Grid and values.
    for (axis, scale, second) in [
        (&value_axis, &value_scale, false),
        (&second_axis, &second_scale, true),
    ] {
        if second && !has_second {
            continue;
        }
        for tick in &scale.ticks {
            let at = scale.at(*tick);
            let text = sheet.number(*tick, &axis.format);
            let size = size_of(&axis.text);
            if flat {
                let x = left + at * width;
                sheet.line((x, top), (x, bottom), &axis.grid);
                if !axis.hidden {
                    sheet.text(&text, x, bottom + size * 1.15, "middle", &axis.text, 0.0);
                }
                continue;
            }
            let y = bottom - at * height;
            sheet.line((left, y), (right, y), &axis.grid);
            let (x, anchor) = if second {
                (right + GAP * 0.8, "start")
            } else {
                (left - GAP * 0.8, "end")
            };
            if !axis.hidden {
                sheet.text(&text, x, y + size * 0.35, anchor, &axis.text, 0.0);
            }
        }
    }

    // Horizontal values, or categories.
    if let Some(scale) = &x_scale {
        for tick in &scale.ticks {
            let x = left + scale.at(*tick) * width;
            sheet.line((x, top), (x, bottom), &chart.x.grid);
            if !chart.x.hidden {
                let text = sheet.number(*tick, &chart.x.format);
                let y = bottom + x_size * 1.15;
                sheet.text(&text, x, y, "middle", &chart.x.text, 0.0);
            }
        }
    }
    let edges = chart.x.on_edges && count > 1 && !flat;
    let place = |i: f64| {
        let share = if edges {
            i / (count - 1) as f64
        } else {
            (i + 0.5) / count as f64
        };
        // Flat bars go up.
        if chart.x.reversed != flat {
            1.0 - share
        } else {
            share
        }
    };
    if !points && !chart.x.hidden {
        let style = &chart.x.text;
        let every = if flat {
            (x_size * 1.1 * count as f64 / height).ceil().max(1.0) as usize
        } else {
            every
        };
        for (i, name) in categories.iter().enumerate().take(count).step_by(every) {
            let at = place(i as f64);
            if flat {
                let name = &wrap(name, limit, x_size, 1)[0];
                let y = top + at * height + x_size * 0.35;
                sheet.text(name, left - GAP * 0.8, y, "end", style, 0.0);
            } else if turned {
                let x = left + at * width + x_size * 0.35;
                let limit = name_limit.min((x - 2.0) / 0.71);
                let name = &wrap(name, limit, x_size, 1)[0];
                sheet.text(name, x, bottom + x_size * 0.9, "end", style, -45.0);
            } else {
                let x = left + at * width;
                sheet.text(name, x, bottom + x_size * 1.15, "middle", style, 0.0);
            }
        }
    }

    let frame = Frame {
        left,
        top,
        width,
        height,
        flat,
        count,
    };
    // The areas are behind the bars, and the lines in front.
    let rank = |kind: Kind| match kind {
        Kind::Area => 0,
        Kind::Bar | Kind::FlatBar => 1,
        _ => 2,
    };
    let mut order: Vec<usize> = (0..chart.plots.len()).collect();
    order.sort_by_key(|i| (rank(chart.plots[*i].kind), chart.plots[*i].second));
    for i in order {
        let (plot, stack) = (&chart.plots[i], &stacked[i]);
        let scale = if plot.second && has_second {
            &second_scale
        } else {
            &value_scale
        };
        match plot.kind {
            Kind::Bar | Kind::FlatBar => bars(sheet, plot, stack, scale, &frame, &place),
            Kind::Stock => stock(sheet, plot, scale, &frame, &place),
            _ => lines(sheet, plot, stack, (scale, &x_scale), &frame, &place),
        }
    }

    // The axes go over the bars.
    let base = value_scale.at(value_scale.base());
    if flat {
        let x = left + base * width;
        sheet.line((x, top), (x, bottom), &chart.x.line);
        sheet.line((left, bottom), (right, bottom), &value_axis.line);
    } else {
        let y = bottom - if points { 0.0 } else { base * height };
        sheet.line((left, y), (right, y), &chart.x.line);
        sheet.line((left, top), (left, bottom), &value_axis.line);
        if has_second {
            sheet.line((right, top), (right, bottom), &second_axis.line);
        }
    }
}

/// Place of the values on the sheet.
struct Frame {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    flat: bool,
    /// Number of categories.
    count: usize,
}

impl Frame {
    fn point(&self, across: f64, up: f64) -> (f64, f64) {
        (
            self.left + across * self.width,
            self.top + (1.0 - up) * self.height,
        )
    }
}

fn color_at(s: &Series, i: usize) -> &str {
    s.colors.get(&i).unwrap_or(&s.color)
}

fn bars(
    sheet: &mut Sheet,
    plot: &Plot,
    stack: &[Vec<Option<(f64, f64)>>],
    scale: &Scale,
    frame: &Frame,
    place: &dyn Fn(f64) -> f64,
) {
    let grouped = plot.stacking == Stacking::None;
    let side = if grouped { plot.series.len() } else { 1 };
    let overlap = if grouped { plot.overlap } else { 0.0 };
    // Widths, as fractions of the whole axis.
    let units = 1.0 + (side.max(1) - 1) as f64 * (1.0 - overlap) + plot.gap;
    let bar = 1.0 / frame.count as f64 / units;
    for (n, (s, points)) in plot.series.iter().zip(stack).enumerate() {
        for (i, point) in points.iter().enumerate() {
            let Some((from, to)) = *point else { continue };
            let from = if from.is_nan() { scale.base() } else { from };
            let (start, end) = (scale.at(from), scale.at(to));
            let step = bar * (1.0 - overlap) * if grouped { n as f64 } else { 0.0 };
            let first = plot.gap / 2.0 * bar - 0.5 / frame.count as f64 + step;
            let middle = place(i as f64);
            let rect = if frame.flat {
                // The first series is at the bottom.
                let low = frame.top + (middle - first) * frame.height;
                let x = |share: f64| frame.left + share * frame.width;
                [x(start), low - bar * frame.height, x(end), low]
            } else {
                let x = frame.left + (middle + first) * frame.width;
                let y = |share: f64| frame.top + (1.0 - share) * frame.height;
                [x, y(end), x + bar * frame.width, y(start)]
            };
            sheet.rect(rect, color_at(s, i), &s.line);
            let Some(labels) = &s.labels else { continue };
            let text = label_text(sheet, s, labels, i, 0.0);
            let size = size_of(&labels.text);
            let (x, y) = ((rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0);
            let sign = if to < from { -1.0 } else { 1.0 };
            let at = match (grouped, frame.flat) {
                (false, _) => (x, y),
                (true, false) => (x, rect[1] - sign * size * 0.6),
                (true, true) => {
                    let half = width_of(&text, size) / 2.0 + 2.0;
                    (rect[2] + sign * half, y)
                }
            };
            sheet.label(labels, &text, at);
        }
    }
}

/// Lines, points and areas.
fn lines(
    sheet: &mut Sheet,
    plot: &Plot,
    stack: &[Vec<Option<(f64, f64)>>],
    (scale, across): (&Scale, &Option<Scale>),
    frame: &Frame,
    place: &dyn Fn(f64) -> f64,
) {
    let sizes = plot.series.iter().flat_map(|s| s.sizes.iter().flatten());
    let largest = sizes.fold(0.0f64, |most, size| most.max(size.abs()));
    let area = plot.kind == Kind::Area;
    // The first area of a stack is the lowest one: the others go over it.
    for (s, points) in plot.series.iter().zip(stack) {
        let spot = |i: usize, value: f64| {
            let across = match across {
                Some(scale) => {
                    let x = s.xs.get(i).copied().flatten();
                    scale.at(x.unwrap_or(i as f64 + 1.0))
                }
                None => place(i as f64),
            };
            frame.point(across, scale.at(value))
        };
        // Missing values cut the line.
        let mut parts: Vec<Vec<(usize, f64, f64)>> = vec![Vec::new()];
        for (i, point) in points.iter().enumerate() {
            match (point, parts.last_mut()) {
                (Some((from, to)), Some(part)) => part.push((i, *from, *to)),
                (None, Some(part)) if !part.is_empty() => parts.push(Vec::new()),
                _ => {}
            }
        }
        for part in parts.iter().filter(|p| !p.is_empty()) {
            let tops: Vec<(f64, f64)> = part.iter().map(|(i, _, to)| spot(*i, *to)).collect();
            let mut path = trace(&tops, s.smooth);
            if area {
                for (i, from, _) in part.iter().rev() {
                    let from = if from.is_nan() { scale.base() } else { *from };
                    let (x, y) = spot(*i, from);
                    let _ = write!(path, "L{x:.2} {y:.2}");
                }
                path.push('Z');
                sheet.path(&path, &s.color, &s.line);
            } else if s.line.is_some() && tops.len() > 1 {
                sheet.path(&path, "none", &s.line);
            }
            for ((i, _, _), at) in part.iter().zip(&tops) {
                if largest > 0.0 {
                    let size = s.sizes.get(*i).copied().flatten().unwrap_or(0.0);
                    let most = frame.width.min(frame.height) / 8.0;
                    let radius = most * (size.abs() / largest).sqrt();
                    let color = color_at(s, *i);
                    // Those behind stay visible.
                    let color = if color.len() == 7 {
                        format!("{color}bf")
                    } else {
                        color.to_string()
                    };
                    sheet.circle(*at, radius, &color);
                } else if s.markers && !area {
                    let width = s.line.as_ref().map_or(2.0, |(w, _)| *w);
                    sheet.circle(*at, (width * 1.2).clamp(2.0, 6.0), color_at(s, *i));
                }
                if let Some(labels) = &s.labels {
                    let text = label_text(sheet, s, labels, *i, 0.0);
                    let above = size_of(&labels.text) * 0.9;
                    sheet.label(labels, &text, (at.0, at.1 - above));
                }
            }
        }
    }
}

fn trace(points: &[(f64, f64)], smooth: bool) -> String {
    let mut path = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            let _ = write!(path, "M{x:.2} {y:.2}");
            continue;
        }
        if !smooth {
            let _ = write!(path, "L{x:.2} {y:.2}");
            continue;
        }
        // The slope at each point is the one between its neighbors.
        let at = |i: usize| points[i.min(points.len() - 1)];
        let (before, from, after) = (at(i.saturating_sub(2)), at(i - 1), at(i + 1));
        let a = (from.0 + (x - before.0) / 6.0, from.1 + (y - before.1) / 6.0);
        let b = (x - (after.0 - from.0) / 6.0, y - (after.1 - from.1) / 6.0);
        let _ = write!(
            path,
            "C{:.2} {:.2} {:.2} {:.2} {x:.2} {y:.2}",
            a.0, a.1, b.0, b.1
        );
    }
    path
}

/// Lowest and highest values, with a mark for the last series.
fn stock(sheet: &mut Sheet, plot: &Plot, scale: &Scale, frame: &Frame, place: &dyn Fn(f64) -> f64) {
    let line = Some((1.0, "#404040".to_string()));
    for i in 0..frame.count {
        let mut values = plot.series.iter().filter_map(|s| *s.values.get(i)?);
        let low = values.clone().fold(f64::INFINITY, f64::min);
        let high = values.clone().fold(f64::NEG_INFINITY, f64::max);
        let Some(last) = values.next_back() else {
            continue;
        };
        let at = place(i as f64);
        let point = |value| frame.point(at, scale.at(value));
        sheet.line(point(low), point(high), &line);
        let (x, y) = point(last);
        let half = (frame.width / frame.count as f64 * 0.25).min(4.0);
        sheet.line((x, y), (x + half, y), &line);
    }
}

fn pie(sheet: &mut Sheet, plot: &Plot, [left, top, right, bottom]: [f64; 4]) {
    let hole = match plot.kind {
        Kind::Pie(hole) => hole,
        _ => 0.0,
    };
    let center = ((left + right) / 2.0, (top + bottom) / 2.0);
    let far = plot.series.iter().flat_map(|s| s.apart.values());
    let far = far.fold(0.0f64, |most, v| most.max(*v));
    let radius = (right - left).min(bottom - top) * 0.47 / (1.0 + far);
    // A pie shows one series, a doughnut one on each ring.
    let rings = if hole > 0.0 { plot.series.len() } else { 1 };
    let ring = radius * (1.0 - hole) / rings.max(1) as f64;
    for (n, s) in plot.series.iter().take(rings).enumerate() {
        let inner = radius * hole + ring * n as f64;
        let outer = inner + ring;
        let total: f64 = s.values.iter().flatten().map(|v| v.abs()).sum();
        if total <= 0.0 || !total.is_finite() {
            continue;
        }
        let mut angle = plot.angle.to_radians();
        for (i, value) in s.values.iter().enumerate() {
            let share = value.unwrap_or(0.0).abs() / total;
            if share <= 0.0 {
                continue;
            }
            let sweep = share * 2.0 * PI * if plot.clockwise { 1.0 } else { -1.0 };
            let (from, to) = (angle, angle + sweep);
            angle = to;
            let middle = (from + to) / 2.0;
            let away = s.apart.get(&i).copied().unwrap_or(0.0) * radius;
            let (x, y) = (
                center.0 + away * middle.sin(),
                center.1 - away * middle.cos(),
            );
            let point =
                |angle: f64, radius: f64| (x + radius * angle.sin(), y - radius * angle.cos());
            // In two halves: a whole circle has no start and end.
            let turn = u8::from(plot.clockwise);
            let mut path = String::new();
            let arc = |path: &mut String, stops: [f64; 3], radius: f64, turn: u8| {
                for (i, stop) in stops.into_iter().enumerate() {
                    let (x, y) = point(stop, radius);
                    let _ = if i > 0 {
                        write!(path, "A{radius:.2} {radius:.2} 0 0 {turn} {x:.2} {y:.2}")
                    } else {
                        let sign = if path.is_empty() { 'M' } else { 'L' };
                        write!(path, "{sign}{x:.2} {y:.2}")
                    };
                }
            };
            arc(&mut path, [from, middle, to], outer, turn);
            if inner > 0.0 {
                arc(&mut path, [to, middle, from], inner, 1 - turn);
            } else {
                let _ = write!(path, "L{x:.2} {y:.2}");
            }
            path.push('Z');
            sheet.path(&path, color_at(s, i), &s.line);
        }
        let mut angle = plot.angle.to_radians();
        for (i, value) in s.values.iter().enumerate() {
            let share = value.unwrap_or(0.0).abs() / total;
            let sweep = share * 2.0 * PI * if plot.clockwise { 1.0 } else { -1.0 };
            let middle = angle + sweep / 2.0;
            angle += sweep;
            if let Some(labels) = s.labels.as_ref().filter(|_| share > 0.0) {
                let away = s.apart.get(&i).copied().unwrap_or(0.0) * radius;
                let place = away
                    + if inner > 0.0 {
                        (inner + outer) / 2.0
                    } else {
                        outer * 0.68
                    };
                let at = (
                    center.0 + place * middle.sin(),
                    center.1 - place * middle.cos(),
                );
                let text = label_text(sheet, s, labels, i, share);
                sheet.label(labels, &text, at);
            }
        }
    }
}

fn radar(sheet: &mut Sheet, chart: &Chart, plot: &Plot, [left, top, right, bottom]: [f64; 4]) {
    let count = plot.series.iter().map(|s| s.values.len()).max();
    let count = count.unwrap_or(0);
    if count < 3 {
        return;
    }
    let size = size_of(&chart.x.text);
    let center = ((left + right) / 2.0, (top + bottom) / 2.0);
    let names = plot.series.iter().map(|s| &s.categories);
    let names = names.clone().find(|c| !c.is_empty());
    let widest = names.into_iter().flatten().take(MAX_POINTS);
    let widest = widest.map(|n| width_of(n, size)).fold(0.0, f64::max);
    let widest = widest.min((right - left) * 0.3);
    let across = (right - left) / 2.0 - widest - size * 0.7;
    let radius = across.min((bottom - top) / 2.0 - size * 1.5).max(5.0);
    let values = plot.series.iter().flat_map(|s| s.values.iter().flatten());
    let room = radius / (size_of(&chart.y.text) * 1.5);
    let scale = scale(&chart.y, values.copied(), true, room);
    let spot = |i: usize, share: f64| {
        let angle = 2.0 * PI * i as f64 / count as f64;
        let away = radius * share;
        (center.0 + away * angle.sin(), center.1 - away * angle.cos())
    };
    let gray = Some((0.75, "#868686".to_string()));
    let grid = chart.y.grid.clone().or(gray);
    for tick in &scale.ticks {
        let ring: Vec<_> = (0..count).map(|i| spot(i, scale.at(*tick))).collect();
        sheet.path(&format!("{}Z", trace(&ring, false)), "none", &grid);
    }
    for i in 0..count {
        sheet.line(center, spot(i, 1.0), &grid);
    }
    let every = count.div_ceil(60);
    for (i, name) in names.into_iter().flatten().enumerate().take(count) {
        if i % every != 0 {
            continue;
        }
        let (x, y) = spot(i, 1.0);
        let anchor = match x - center.0 {
            d if d > 1.0 => "start",
            d if d < -1.0 => "end",
            _ => "middle",
        };
        let away = |from: f64, center: f64| (from - center) / radius * size * 0.7;
        let (x, y) = (x + away(x, center.0), y + away(y, center.1));
        let name = &wrap(name, (right - left) * 0.4, size, 1)[0];
        sheet.text(name, x, y + size * 0.35, anchor, &chart.x.text, 0.0);
    }
    for s in &plot.series {
        let points = s.values.iter().enumerate();
        let points = points.map(|(i, v)| spot(i, scale.at(v.unwrap_or(0.0))));
        let points: Vec<_> = points.collect();
        sheet.path(&format!("{}Z", trace(&points, false)), "none", &s.line);
        for point in points.iter().filter(|_| s.markers) {
            sheet.circle(*point, 3.0, &s.color);
        }
    }
    if !chart.y.hidden {
        for tick in &scale.ticks {
            let (x, y) = spot(0, scale.at(*tick));
            let text = sheet.number(*tick, &chart.y.format);
            let size = size_of(&chart.y.text);
            sheet.text(&text, x - 3.0, y + size * 0.35, "end", &chart.y.text, 0.0);
        }
    }
}
