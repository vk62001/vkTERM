//! Árbol de divisiones de una pestaña y su geometría.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::PaneId;

/// `Row`: uno al lado del otro; `Column`: uno encima del otro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// Qué proporción guarda una división: la suya propia o una del IDE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitTag {
    Free,
    Ide(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Layout {
    Pane(PaneId),
    Split { axis: Axis, ratio: f32, tag: SplitTag, a: Box<Layout>, b: Box<Layout> },
}

/// La forma de una pestaña guardada para reabrirla: sus divisiones y la carpeta de cada
/// terminal (no los programas ni su historial).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Pane { cwd: Option<PathBuf> },
    Split { axis: Axis, ratio: f32, a: Box<Shape>, b: Box<Shape> },
}

/// Un divisor que se puede arrastrar.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    /// Camino desde la raíz (`false` = primera mitad).
    pub path: Vec<bool>,
    pub axis: Axis,
    /// La franja del divisor.
    pub rect: Rect,
    /// El área que reparte la división.
    pub area: Rect,
}

impl Layout {
    pub fn split(axis: Axis, ratio: f32, tag: SplitTag, a: Layout, b: Layout) -> Layout {
        Layout::Split { axis, ratio, tag, a: Box::new(a), b: Box::new(b) }
    }

    pub fn panes(&self) -> Vec<PaneId> {
        let mut v = Vec::new();
        self.collect(&mut v);
        v
    }

    fn collect(&self, v: &mut Vec<PaneId>) {
        match self {
            Layout::Pane(p) => v.push(*p),
            Layout::Split { a, b, .. } => {
                a.collect(v);
                b.collect(v);
            }
        }
    }

    /// La forma de este árbol, con la carpeta que `cwd` da para cada panel.
    pub fn shape(&self, cwd: &impl Fn(PaneId) -> Option<PathBuf>) -> Shape {
        match self {
            Layout::Pane(p) => Shape::Pane { cwd: cwd(*p) },
            Layout::Split { axis, ratio, a, b, .. } => Shape::Split { axis: *axis, ratio: *ratio, a: Box::new(a.shape(cwd)), b: Box::new(b.shape(cwd)) },
        }
    }

    pub fn contains(&self, pane: PaneId) -> bool {
        match self {
            Layout::Pane(p) => *p == pane,
            Layout::Split { a, b, .. } => a.contains(pane) || b.contains(pane),
        }
    }

    /// Divide `target` en dos: él a la izquierda (o arriba) y `new` al lado.
    pub fn split_pane(&mut self, target: PaneId, new: PaneId, axis: Axis) -> bool {
        match self {
            Layout::Pane(p) if *p == target => {
                *self = Layout::split(axis, 0.5, SplitTag::Free, Layout::Pane(target), Layout::Pane(new));
                true
            }
            Layout::Pane(_) => false,
            Layout::Split { a, b, .. } => a.split_pane(target, new, axis) || b.split_pane(target, new, axis),
        }
    }

    /// El árbol sin `pane`: su hermano ocupa su sitio. `None` si no queda nada.
    pub fn without(&self, pane: PaneId) -> Option<Layout> {
        match self {
            Layout::Pane(p) if *p == pane => None,
            Layout::Pane(_) => Some(self.clone()),
            Layout::Split { axis, ratio, tag, a, b } => match (a.without(pane), b.without(pane)) {
                (Some(a), Some(b)) => Some(Layout::split(*axis, *ratio, *tag, a, b)),
                (Some(x), None) | (None, Some(x)) => Some(x),
                (None, None) => None,
            },
        }
    }

    fn halves(axis: Axis, ratio: f32, r: Rect, gap: f32) -> (Rect, Rect, Rect) {
        match axis {
            Axis::Row => {
                let w = ((r.w - gap) * ratio).round();
                (Rect { w, ..r }, Rect { x: r.x + w, w: gap, ..r }, Rect { x: r.x + w + gap, w: r.w - w - gap, ..r })
            }
            Axis::Column => {
                let h = ((r.h - gap) * ratio).round();
                (Rect { h, ..r }, Rect { y: r.y + h, h: gap, ..r }, Rect { y: r.y + h + gap, h: r.h - h - gap, ..r })
            }
        }
    }

    /// El rectángulo de cada panel dentro de `r`, con `gap` entre paneles.
    pub fn rects(&self, r: Rect, gap: f32) -> Vec<(PaneId, Rect)> {
        let mut v = Vec::new();
        self.rects_into(r, gap, &mut v);
        v
    }

    fn rects_into(&self, r: Rect, gap: f32, v: &mut Vec<(PaneId, Rect)>) {
        match self {
            Layout::Pane(p) => v.push((*p, r)),
            Layout::Split { axis, ratio, a, b, .. } => {
                let (ra, _, rb) = Self::halves(*axis, *ratio, r, gap);
                a.rects_into(ra, gap, v);
                b.rects_into(rb, gap, v);
            }
        }
    }

    pub fn dividers(&self, r: Rect, gap: f32) -> Vec<Divider> {
        let mut v = Vec::new();
        self.dividers_into(r, gap, &mut Vec::new(), &mut v);
        v
    }

    fn dividers_into(&self, r: Rect, gap: f32, path: &mut Vec<bool>, v: &mut Vec<Divider>) {
        if let Layout::Split { axis, ratio, a, b, .. } = self {
            let (ra, rd, rb) = Self::halves(*axis, *ratio, r, gap);
            v.push(Divider { path: path.clone(), axis: *axis, rect: rd, area: r });
            path.push(false);
            a.dividers_into(ra, gap, path, v);
            path.pop();
            path.push(true);
            b.dividers_into(rb, gap, path, v);
            path.pop();
        }
    }

    fn at_mut(&mut self, path: &[bool]) -> Option<&mut Layout> {
        match (path.split_first(), self) {
            (None, l) => Some(l),
            (Some((first, rest)), Layout::Split { a, b, .. }) => if *first { b.at_mut(rest) } else { a.at_mut(rest) },
            (Some(_), Layout::Pane(_)) => None,
        }
    }

    fn at(&self, path: &[bool]) -> Option<&Layout> {
        match (path.split_first(), self) {
            (None, l) => Some(l),
            (Some((first, rest)), Layout::Split { a, b, .. }) => if *first { b.at(rest) } else { a.at(rest) },
            (Some(_), Layout::Pane(_)) => None,
        }
    }

    pub fn set_ratio(&mut self, path: &[bool], new: f32) {
        if let Some(Layout::Split { ratio, .. }) = self.at_mut(path) {
            *ratio = new;
        }
    }

    pub fn tag_at(&self, path: &[bool]) -> Option<SplitTag> {
        match self.at(path)? {
            Layout::Split { tag, .. } => Some(*tag),
            Layout::Pane(_) => None,
        }
    }

    /// El panel vecino en una dirección: el que toca el borde y más se solapa.
    pub fn neighbor(&self, from: PaneId, dir: Dir) -> Option<PaneId> {
        let rects = self.rects(Rect { x: 0.0, y: 0.0, w: 1000.0, h: 1000.0 }, 0.0);
        let (_, f) = *rects.iter().find(|(p, _)| *p == from)?;
        let eps = 0.5;
        let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a1.min(b1) - a0.max(b0)).max(0.0);
        rects
            .iter()
            .filter(|(p, _)| *p != from)
            .filter_map(|(p, r)| {
                let (touch, ov) = match dir {
                    Dir::Left => ((r.x + r.w - f.x).abs() < eps, overlap(f.y, f.y + f.h, r.y, r.y + r.h)),
                    Dir::Right => ((f.x + f.w - r.x).abs() < eps, overlap(f.y, f.y + f.h, r.y, r.y + r.h)),
                    Dir::Up => ((r.y + r.h - f.y).abs() < eps, overlap(f.x, f.x + f.w, r.x, r.x + r.w)),
                    Dir::Down => ((f.y + f.h - r.y).abs() < eps, overlap(f.x, f.x + f.w, r.x, r.x + r.w)),
                };
                (touch && ov > 0.0).then_some((*p, ov))
            })
            // A igual solape, el primero (el de arriba o el de la izquierda).
            .fold(None, |best: Option<(PaneId, f32)>, c| if best.is_some_and(|b| b.1 >= c.1) { best } else { Some(c) })
            .map(|(p, _)| p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dividir_quitar_y_vecinos() {
        let mut l = Layout::Pane(1);
        l.split_pane(1, 2, Axis::Row);
        l.split_pane(2, 3, Axis::Column);
        assert_eq!(l.panes(), vec![1, 2, 3]);
        assert_eq!(l.neighbor(1, Dir::Right), Some(2));
        assert_eq!(l.neighbor(3, Dir::Up), Some(2));
        assert_eq!(l.neighbor(3, Dir::Left), Some(1));
        assert_eq!(l.neighbor(1, Dir::Left), None);
        let r = l.rects(Rect { x: 0.0, y: 0.0, w: 101.0, h: 51.0 }, 1.0);
        assert_eq!(r[0].1, Rect { x: 0.0, y: 0.0, w: 50.0, h: 51.0 });
        assert_eq!(r[1].1, Rect { x: 51.0, y: 0.0, w: 50.0, h: 25.0 });
        let d = l.dividers(Rect { x: 0.0, y: 0.0, w: 101.0, h: 51.0 }, 1.0);
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].path, vec![true]);
        l.set_ratio(&[true], 0.25);
        assert_eq!(l.without(2).unwrap().panes(), vec![1, 3]);
        assert_eq!(l.without(1).unwrap().panes(), vec![2, 3]);
        assert_eq!(Layout::Pane(1).without(1), None);
    }
}
