//! Board geometry, layout, and the rows a board stores.
//!
//! The functions here are pure: no SQL, no Qt, no clock. The store and the view both call them, so the
//! picture on screen and the SVG export share one geometry law.

use std::collections::HashMap;

use crate::model::BlockRow;

/// A point in board units. One unit is one logical pixel at 100% zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }
}

/// An axis-aligned rectangle. `w` and `h` are never negative; callers normalize a drag that crosses
/// the origin before building one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// A rectangle from two corners, so a drag in any direction has a positive size.
    pub fn from_corners(ax: f64, ay: f64, bx: f64, by: f64) -> Rect {
        Rect {
            x: ax.min(bx),
            y: ay.min(by),
            w: (bx - ax).abs(),
            h: (by - ay).abs(),
        }
    }

    pub fn center(self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn right(self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    pub fn inflate(self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            w: self.w + by * 2.0,
            h: self.h + by * 2.0,
        }
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    pub fn intersects(self, other: Rect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    /// The smallest rectangle holding every point, or `None` for an empty slice.
    pub fn bounds(points: impl IntoIterator<Item = Point>) -> Option<Rect> {
        let mut iter = points.into_iter();
        let first = iter.next()?;
        let mut min_x = first.x;
        let mut min_y = first.y;
        let mut max_x = first.x;
        let mut max_y = first.y;
        for p in iter {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        Some(Rect::new(min_x, min_y, max_x - min_x, max_y - min_y))
    }
}

/// What a node is. A card points at a block; a shape is board-authored geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Card,
    Shape,
}

impl NodeKind {
    pub fn parse(raw: &str) -> NodeKind {
        match raw {
            "shape" => NodeKind::Shape,
            _ => NodeKind::Card,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Card => "card",
            NodeKind::Shape => "shape",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Diamond,
    Path,
}

impl ShapeKind {
    pub fn parse(raw: &str) -> Option<ShapeKind> {
        match raw {
            "rect" => Some(ShapeKind::Rect),
            "ellipse" => Some(ShapeKind::Ellipse),
            "diamond" => Some(ShapeKind::Diamond),
            "path" => Some(ShapeKind::Path),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ShapeKind::Rect => "rect",
            ShapeKind::Ellipse => "ellipse",
            ShapeKind::Diamond => "diamond",
            ShapeKind::Path => "path",
        }
    }

    pub fn contains(self, rect: Rect, p: Point, tolerance: f64) -> bool {
        let rect = rect.inflate(tolerance);
        match self {
            ShapeKind::Rect | ShapeKind::Path => rect.contains(p),
            ShapeKind::Ellipse => {
                let center = rect.center();
                let rx = rect.w.max(1.0) / 2.0;
                let ry = rect.h.max(1.0) / 2.0;
                let dx = (p.x - center.x) / rx;
                let dy = (p.y - center.y) / ry;
                dx * dx + dy * dy <= 1.0
            }
            ShapeKind::Diamond => {
                let center = rect.center();
                let dx = (p.x - center.x).abs();
                let dy = (p.y - center.y).abs();
                dx / (rect.w.max(1.0) / 2.0) + dy / (rect.h.max(1.0) / 2.0) <= 1.0
            }
        }
    }
}

/// Whether a node's frame was derived by the layout or authored by a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSource {
    Derived,
    Authored,
}

impl FrameSource {
    pub fn parse(raw: &str) -> FrameSource {
        if raw == "authored" {
            FrameSource::Authored
        } else {
            FrameSource::Derived
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FrameSource::Derived => "derived",
            FrameSource::Authored => "authored",
        }
    }
}

/// The colours and line settings of a node. The values are names on the QML `theme` object, never hex,
/// so a board drawn in one theme reopens correctly in another.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeStyle {
    pub stroke: String,
    pub fill: String,
    pub stroke_width: f64,
    pub dash: String,
    pub opacity: f64,
}

impl Default for NodeStyle {
    fn default() -> NodeStyle {
        NodeStyle {
            stroke: "border".to_string(),
            fill: "none".to_string(),
            stroke_width: 2.0,
            dash: "solid".to_string(),
            opacity: 1.0,
        }
    }
}

/// One board row. The id is stable for the life of the node, including across undo.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: i64,
    pub board_id: i64,
    pub kind: NodeKind,
    pub own_block_id: Option<i64>,
    pub portal_block_id: Option<i64>,
    pub shape: Option<ShapeKind>,
    pub text: String,
    pub points: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub z_key: String,
    pub frame_source: FrameSource,
    pub style: NodeStyle,
    pub created_at: String,
    pub updated_at: String,
}

impl Node {
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.w, self.h)
    }

    pub fn block_id(&self) -> Option<i64> {
        self.own_block_id.or(self.portal_block_id)
    }

    pub fn is_detached_card(&self) -> bool {
        self.kind == NodeKind::Card && self.block_id().is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub id: i64,
    pub board_id: i64,
    pub from_node: i64,
    pub to_node: i64,
    pub label: String,
    pub style: String,
    pub arrow: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub page_id: i64,
    pub background: String,
    pub created_at: String,
    pub updated_at: String,
}

/// A card's block, resolved for the view. The text is never copied into the board row; this is a
/// snapshot projection of the canonical block.
#[derive(Debug, Clone, PartialEq)]
pub struct CardBlock {
    pub block_id: i64,
    pub content: String,
    pub marker: Option<crate::model::Marker>,
    pub scheduled_date: Option<String>,
    pub page_name: String,
    pub journal_date: Option<String>,
}

/// One node as the view receives it.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeRow {
    pub node: Node,
    pub card: Option<CardBlock>,
    pub html: String,
    pub diagram: String,
    pub diagram_error: String,
    pub missing: bool,
}

impl NodeRow {
    pub fn rect(&self) -> Rect {
        self.node.rect()
    }

    pub fn source_label(&self) -> String {
        match &self.card {
            Some(card) => card
                .journal_date
                .clone()
                .unwrap_or_else(|| card.page_name.clone()),
            None => String::new(),
        }
    }
}

/// One edge with its resolved endpoints.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeRow {
    pub edge: Edge,
    pub ax: f64,
    pub ay: f64,
    pub bx: f64,
    pub by: f64,
    pub label_x: f64,
    pub label_y: f64,
}

/// Everything the board view needs for one snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardSnapshot {
    pub page_id: i64,
    pub name: String,
    pub background: String,
    pub nodes: Vec<NodeRow>,
    pub edges: Vec<EdgeRow>,
    pub width: f64,
    pub height: f64,
}

/// Frames derived for owned cards, plus the parent-to-child guides drawn between unplaced cards.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardLayout {
    pub frames: HashMap<i64, Rect>,
    pub guides: Vec<(i64, i64)>,
    pub width: f64,
    pub height: f64,
}

const CARD_WIDTH: f64 = 240.0;
const CARD_MIN_HEIGHT: f64 = 44.0;
const COLUMN_GAP: f64 = 48.0;
const ROW_GAP: f64 = 24.0;
const OBSTACLE_GAP: f64 = 16.0;
const MARGIN: f64 = 40.0;

/// A first arrangement for a page's own blocks. Authored frames are obstacles; an unplaced card takes
/// the next free slot in its depth column. The result is deterministic for the same input.
pub fn layout(blocks: &[BlockRow], authored: &HashMap<i64, Rect>) -> BoardLayout {
    if blocks.is_empty() {
        return BoardLayout::default();
    }

    let max_depth = blocks.iter().map(|block| block.depth).max().unwrap_or(0) as usize;
    let mut widths = vec![CARD_WIDTH; max_depth + 1];
    for block in blocks {
        let width = authored.get(&block.id).map_or(CARD_WIDTH, |rect| rect.w);
        let depth = block.depth as usize;
        if depth < widths.len() {
            widths[depth] = widths[depth].max(width);
        }
    }

    let mut column_x = vec![MARGIN; max_depth + 1];
    for depth in 1..column_x.len() {
        column_x[depth] = column_x[depth - 1] + widths[depth - 1] + COLUMN_GAP;
    }

    let mut cursor_y = vec![MARGIN; max_depth + 1];
    let mut frames = HashMap::new();
    let obstacles: Vec<Rect> = authored.values().copied().collect();

    for block in blocks {
        let depth = block.depth as usize;
        if depth >= column_x.len() {
            continue;
        }
        let authored_rect = authored.get(&block.id).copied();
        let (rect, source) = match authored_rect {
            Some(rect) => (rect, FrameSource::Authored),
            None => {
                let width = CARD_WIDTH;
                let height = estimated_height(block);
                let mut y = cursor_y[depth];
                let mut attempts = 0;
                loop {
                    let candidate = Rect::new(column_x[depth], y, width, height);
                    let blocked = obstacles
                        .iter()
                        .any(|obstacle| candidate.intersects(obstacle.inflate(OBSTACLE_GAP)));
                    if !blocked || attempts >= 200 {
                        break;
                    }
                    y += height + ROW_GAP;
                    attempts += 1;
                }
                cursor_y[depth] = y + height + ROW_GAP;
                (Rect::new(column_x[depth], y, width, height), FrameSource::Derived)
            }
        };
        let _ = source;
        frames.insert(block.id, rect);
    }

    let mut guides = Vec::new();
    for block in blocks {
        if let Some(parent) = block.parent_id {
            if !authored.contains_key(&block.id) && !authored.contains_key(&parent) {
                guides.push((parent, block.id));
            }
        }
    }

    let width = frames
        .values()
        .map(|rect| rect.right())
        .fold(MARGIN, f64::max)
        + MARGIN;
    let height = frames
        .values()
        .map(|rect| rect.bottom())
        .fold(MARGIN, f64::max)
        + MARGIN;

    BoardLayout {
        frames,
        guides,
        width,
        height,
    }
}

fn estimated_height(block: &BlockRow) -> f64 {
    let lines = block.content.lines().count().clamp(1, 6) as f64;
    let mut height = CARD_MIN_HEIGHT + 18.0 * lines;
    if crate::markdown::mermaid_fence(&block.content).is_some() {
        height += 120.0;
    }
    height.max(CARD_MIN_HEIGHT)
}

/// The point where the ray from `center` toward `toward` leaves `rect`.
fn boundary(rect: Rect, center: Point, toward: Point) -> Point {
    let dx = toward.x - center.x;
    let dy = toward.y - center.y;
    if dx == 0.0 && dy == 0.0 {
        return center;
    }
    let tx = if dx != 0.0 {
        (rect.w / 2.0) / dx.abs()
    } else {
        f64::INFINITY
    };
    let ty = if dy != 0.0 {
        (rect.h / 2.0) / dy.abs()
    } else {
        f64::INFINITY
    };
    let t = tx.min(ty);
    Point::new(center.x + dx * t, center.y + dy * t)
}

/// The clipped centre-to-centre segment between two node frames.
pub fn route(from: Rect, to: Rect) -> (Point, Point) {
    let a = from.center();
    let b = to.center();
    (boundary(from, a, b), boundary(to, b, a))
}

/// The point of a segment nearest `p`, for edge hit testing.
pub fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let length_sq = dx * dx + dy * dy;
    if length_sq == 0.0 {
        return ((p.x - a.x).powi(2) + (p.y - a.y).powi(2)).sqrt();
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / length_sq).clamp(0.0, 1.0);
    let x = a.x + t * dx;
    let y = a.y + t * dy;
    ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt()
}

/// The topmost card or shape under `p`, in descending paint order.
pub fn hit_test(nodes: &[NodeRow], p: Point, tolerance: f64) -> Option<i64> {
    nodes
        .iter()
        .rev()
        .find(|row| match row.node.shape {
            Some(shape) => shape.contains(row.node.rect(), p, tolerance),
            None => row.node.rect().inflate(tolerance).contains(p),
        })
        .map(|row| row.node.id)
}

/// Every node whose frame intersects `rect`. A marquee that touches an edge counts.
pub fn nodes_within(nodes: &[NodeRow], rect: Rect) -> Vec<i64> {
    nodes
        .iter()
        .filter(|row| row.node.rect().intersects(rect))
        .map(|row| row.node.id)
        .collect()
}

/// The zoom and pan that fit `bounds` inside `viewport`, clamped to the canvas's zoom range.
pub fn fit(bounds: Rect, viewport: Rect) -> (f64, Point) {
    let zoom = if bounds.w > 0.0 && bounds.h > 0.0 {
        (viewport.w / bounds.w)
            .min(viewport.h / bounds.h)
            .clamp(0.25, 2.0)
    } else {
        1.0
    };
    let center = bounds.center();
    let pan = Point::new(
        viewport.w / 2.0 - center.x * zoom,
        viewport.h / 2.0 - center.y * zoom,
    );
    (zoom, pan)
}

/// An SVG path for a rectangle.
pub fn rect_path(rect: Rect) -> String {
    format!(
        "M{} {}H{}V{}H{}Z",
        rect.x,
        rect.y,
        rect.right(),
        rect.bottom(),
        rect.x
    )
}

/// An SVG path for an ellipse inscribed in `rect`.
pub fn ellipse_path(rect: Rect) -> String {
    let c = rect.center();
    let rx = rect.w / 2.0;
    let ry = rect.h / 2.0;
    format!(
        "M{} {}a{} {} 0 1 0 {} 0a{} {} 0 1 0 {} 0Z",
        c.x - rx,
        c.y,
        rx,
        ry,
        rx * 2.0,
        rx,
        ry,
        -(rx * 2.0)
    )
}

/// An SVG path for a diamond inscribed in `rect`.
pub fn diamond_path(rect: Rect) -> String {
    let c = rect.center();
    format!(
        "M{} {}L{} {}L{} {}L{} {}Z",
        c.x,
        rect.y,
        rect.right(),
        c.y,
        c.x,
        rect.bottom(),
        rect.x,
        c.y
    )
}

pub fn shape_path(shape: ShapeKind, rect: Rect) -> String {
    match shape {
        ShapeKind::Rect | ShapeKind::Path => rect_path(rect),
        ShapeKind::Ellipse => ellipse_path(rect),
        ShapeKind::Diamond => diamond_path(rect),
    }
}

/// An SVG path for a straight edge.
pub fn edge_path(a: Point, b: Point) -> String {
    format!("M{} {}L{} {}", a.x, a.y, b.x, b.y)
}

/// An SVG path for an arrowhead at `tip`, pointing from `from`.
pub fn arrow_path(from: Point, tip: Point, size: f64) -> String {
    let dx = tip.x - from.x;
    let dy = tip.y - from.y;
    let length = (dx * dx + dy * dy).sqrt();
    if length == 0.0 {
        return String::new();
    }
    let ux = dx / length;
    let uy = dy / length;
    let px = -uy;
    let py = ux;
    let left = Point::new(tip.x - ux * size + px * size / 2.0, tip.y - uy * size + py * size / 2.0);
    let right = Point::new(tip.x - ux * size - px * size / 2.0, tip.y - uy * size - py * size / 2.0);
    format!(
        "M{} {}L{} {}L{} {}Z",
        tip.x, tip.y, left.x, left.y, right.x, right.y
    )
}

/// A small SVG writer. It draws the same shapes and routes as the canvas, so the picture and the file
/// cannot disagree about geometry.
pub mod svg {
    use super::*;

    pub fn document(
        snapshot: &BoardSnapshot,
        background: &str,
        text_colour: &str,
        line_colour: &str,
    ) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
            snapshot.width, snapshot.height, snapshot.width, snapshot.height
        ));
        out.push_str(&format!(
            "<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>",
            escape(background)
        ));
        for row in &snapshot.nodes {
            let rect = row.node.rect();
            let d = match row.node.shape {
                Some(shape) => shape_path(shape, rect),
                None => rect_path(rect),
            };
            let fill = if row.node.kind == NodeKind::Card {
                background
            } else {
                "none"
            };
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
                escape(&d),
                escape(fill),
                escape(line_colour),
                row.node.style.stroke_width
            ));
            let label = row
                .card
                .as_ref()
                .map(|card| card.content.as_str())
                .unwrap_or(row.node.text.as_str());
            if !label.is_empty() {
                out.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\" font-size=\"13\" fill=\"{}\">{}</text>",
                    rect.x + 10.0,
                    rect.y + 22.0,
                    escape(text_colour),
                    escape(label)
                ));
            }
        }
        for row in &snapshot.edges {
            let a = Point::new(row.ax, row.ay);
            let b = Point::new(row.bx, row.by);
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"2\"/>",
                escape(&edge_path(a, b)),
                escape(line_colour)
            ));
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"{}\"/>",
                escape(&arrow_path(a, b, 12.0)),
                escape(line_colour)
            ));
            if !row.edge.label.is_empty() {
                out.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\" font-size=\"11\" fill=\"{}\">{}</text>",
                    row.label_x,
                    row.label_y,
                    escape(text_colour),
                    escape(&row.edge.label)
                ));
            }
        }
        out.push_str("</svg>");
        out
    }

    fn escape(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: i64, parent: Option<i64>, depth: u32, content: &str) -> BlockRow {
        BlockRow {
            id,
            parent_id: parent,
            depth,
            order_key: String::new(),
            content: content.to_string(),
            marker: None,
            scheduled_date: None,
            collapsed: false,
            child_count: 0,
        }
    }

    #[test]
    fn a_route_leaves_both_rectangles_on_the_line() {
        let a = Rect::new(0.0, 0.0, 100.0, 50.0);
        let b = Rect::new(200.0, 100.0, 100.0, 50.0);
        let (start, end) = route(a, b);
        assert!(start.x >= a.x && start.x <= a.right());
        assert!(start.y >= a.y && start.y <= a.bottom());
        assert!(end.x >= b.x && end.x <= b.right());
        assert!(end.y >= b.y && end.y <= b.bottom());
    }

    #[test]
    fn a_horizontal_route_leaves_the_sides() {
        let a = Rect::new(0.0, 0.0, 100.0, 50.0);
        let b = Rect::new(200.0, 0.0, 100.0, 50.0);
        let (start, end) = route(a, b);
        assert!((start.x - 100.0).abs() < 1e-9);
        assert!((end.x - 200.0).abs() < 1e-9);
    }

    #[test]
    fn a_vertical_route_leaves_the_top_and_bottom() {
        let a = Rect::new(0.0, 0.0, 100.0, 50.0);
        let b = Rect::new(0.0, 200.0, 100.0, 50.0);
        let (start, end) = route(a, b);
        assert!((start.y - 50.0).abs() < 1e-9);
        assert!((end.y - 200.0).abs() < 1e-9);
    }

    #[test]
    fn hit_testing_respects_rotationless_ellipse_and_diamond() {
        let node = |shape: Option<ShapeKind>| NodeRow {
            node: Node {
                id: 1,
                board_id: 1,
                kind: if shape.is_some() { NodeKind::Shape } else { NodeKind::Card },
                own_block_id: None,
                portal_block_id: None,
                shape,
                text: String::new(),
                points: None,
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 100.0,
                z_key: "a".to_string(),
                frame_source: FrameSource::Authored,
                style: NodeStyle::default(),
                created_at: String::new(),
                updated_at: String::new(),
            },
            card: None,
            html: String::new(),
            diagram: String::new(),
            diagram_error: String::new(),
            missing: false,
        };
        let inside = Point::new(50.0, 50.0);
        let corner = Point::new(2.0, 2.0);
        assert!(hit_test(&[node(None)], inside, 0.0).is_some());
        assert!(hit_test(&[node(None)], corner, 0.0).is_some());
        assert!(hit_test(&[node(Some(ShapeKind::Ellipse))], corner, 0.0).is_none());
        assert!(hit_test(&[node(Some(ShapeKind::Diamond))], corner, 0.0).is_none());
    }

    #[test]
    fn marquee_touches_any_overlapping_node() {
        let row = |id: i64, x: f64| NodeRow {
            node: Node {
                id,
                board_id: 1,
                kind: NodeKind::Card,
                own_block_id: None,
                portal_block_id: None,
                shape: None,
                text: String::new(),
                points: None,
                x,
                y: 0.0,
                w: 100.0,
                h: 50.0,
                z_key: "a".to_string(),
                frame_source: FrameSource::Authored,
                style: NodeStyle::default(),
                created_at: String::new(),
                updated_at: String::new(),
            },
            card: None,
            html: String::new(),
            diagram: String::new(),
            diagram_error: String::new(),
            missing: false,
        };
        let nodes = vec![row(1, 0.0), row(2, 200.0)];
        assert_eq!(nodes_within(&nodes, Rect::new(50.0, 0.0, 100.0, 50.0)), vec![1]);
    }

    #[test]
    fn fit_keeps_an_extreme_board_inside_the_viewport() {
        let (zoom, pan) = fit(Rect::new(0.0, 0.0, 10_000.0, 10.0), Rect::new(0.0, 0.0, 800.0, 600.0));
        assert!((0.25..=2.0).contains(&zoom));
        assert!(pan.x.is_finite() && pan.y.is_finite());
    }

    #[test]
    fn layout_puts_depths_in_columns_and_pushes_around_an_obstacle() {
        let blocks = vec![block(1, None, 0, "one"), block(2, Some(1), 1, "two")];
        let mut authored = HashMap::new();
        authored.insert(2, Rect::new(400.0, 40.0, 200.0, 60.0));
        let layout = layout(&blocks, &authored);
        let one = layout.frames.get(&1).copied().expect("one");
        let two = layout.frames.get(&2).copied().expect("two");
        assert_eq!(one.x, 40.0);
        assert!(two.x > one.right());
        assert_eq!(two, Rect::new(400.0, 40.0, 200.0, 60.0));
    }

    #[test]
    fn svg_uses_the_same_edge_path_as_the_canvas() {
        let snapshot = BoardSnapshot {
            page_id: 1,
            name: "Board".to_string(),
            background: "grid".to_string(),
            nodes: Vec::new(),
            edges: vec![EdgeRow {
                edge: Edge {
                    id: 1,
                    board_id: 1,
                    from_node: 1,
                    to_node: 2,
                    label: String::new(),
                    style: "solid".to_string(),
                    arrow: "end".to_string(),
                    created_at: String::new(),
                    updated_at: String::new(),
                },
                ax: 10.0,
                ay: 20.0,
                bx: 100.0,
                by: 50.0,
                label_x: 55.0,
                label_y: 35.0,
            }],
            width: 200.0,
            height: 100.0,
        };
        let svg = svg::document(&snapshot, "#fff", "#000", "#333");
        let path = edge_path(Point::new(10.0, 20.0), Point::new(100.0, 50.0));
        assert!(svg.contains(&path), "{svg}");
    }

    #[test]
    fn layout_draws_a_guide_only_between_unplaced_cards() {
        let blocks = vec![block(1, None, 0, "one"), block(2, Some(1), 1, "two")];
        let derived = layout(&blocks, &HashMap::new());
        assert_eq!(derived.guides, vec![(1, 2)]);
        let mut authored = HashMap::new();
        authored.insert(1, Rect::new(0.0, 0.0, 240.0, 60.0));
        let pinned = layout(&blocks, &authored);
        assert!(pinned.guides.is_empty());
    }
}
