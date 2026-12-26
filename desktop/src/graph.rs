use crate::{
    Synapse,
    ui::{self, I, button, icon},
};
use gpui::{
    AnyElement, Bounds, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, PinchEvent, Pixels, Point, ScrollEvent, Window, canvas, div, fill, point,
    prelude::*, px, rgb, rgba, size,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use synapse_core::Kind;

pub struct Node {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub external: bool,
}

pub struct Edge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub kind: Kind,
    pub label: String,
}

const WIDTH: f32 = 182.;
const HEIGHT: f32 = 48.;
const PITCH: f32 = 65.;
struct Card {
    node: Node,
    x: f32,
    y: f32,
}
struct Route {
    edge: Edge,
    count: usize,
}
struct Layout {
    cards: Vec<Card>,
    routes: Vec<Route>,
    width: f32,
    height: f32,
}

fn layout(
    mut nodes: Vec<Node>,
    mut edges: Vec<Edge>,
    selected: Option<&str>,
    radius: u8,
) -> Layout {
    let ids: HashSet<_> = nodes.iter().map(|n| n.id.as_str()).collect();
    edges.retain(|e| ids.contains(e.from.as_str()) && ids.contains(e.to.as_str()));
    if let Some(id) = selected.filter(|id| radius > 0 && ids.contains(*id)) {
        let mut visible = HashSet::from([id]);
        for _ in 0..radius {
            let mut next = visible.clone();
            for e in &edges {
                if visible.contains(e.from.as_str()) || visible.contains(e.to.as_str()) {
                    next.extend([e.from.as_str(), e.to.as_str()]);
                }
            }
            visible = next;
        }
        nodes.retain(|n| visible.contains(n.id.as_str()));
        let included: HashSet<_> = nodes.iter().map(|n| n.id.as_str()).collect();
        edges.retain(|e| included.contains(e.from.as_str()) && included.contains(e.to.as_str()));
    }
    let mut groups: BTreeMap<_, Route> = BTreeMap::new();
    for edge in edges {
        let key = (edge.from.clone(), edge.to.clone(), edge.kind);
        if let Some(group) = groups.get_mut(&key) {
            if selected == Some(edge.id.as_str()) {
                group.edge = edge;
            }
            group.count += 1;
        } else {
            groups.insert(key, Route { edge, count: 1 });
        }
    }
    let routes: Vec<_> = groups.into_values().collect();
    let external = nodes.iter().any(|n| n.external);
    let (mut right, mut left): (Vec<_>, Vec<_>) = nodes.into_iter().partition(|n| {
        if external {
            n.external
        } else {
            routes.iter().any(|r| r.edge.to == n.id)
        }
    });
    if left.is_empty() || right.is_empty() {
        left.append(&mut right);
        right = left.split_off(left.len().div_ceil(2));
    }
    // Alternate neighbour-centre sweeps to reduce crossings between columns.
    for pass in 0..4 {
        let (fixed, moving) = if pass % 2 == 0 {
            (&left, &mut right)
        } else {
            (&right, &mut left)
        };
        let order: HashMap<_, _> = fixed
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        moving.sort_by_cached_key(|n| {
            let mut sum = 0;
            let mut count = 0;
            for r in &routes {
                let e = &r.edge;
                let other = if e.from == n.id {
                    &e.to
                } else if e.to == n.id {
                    &e.from
                } else {
                    continue;
                };
                if let Some(i) = order.get(other.as_str()) {
                    sum += i;
                    count += 1;
                }
            }
            (sum * 100).checked_div(count).unwrap_or(usize::MAX)
        });
    }
    let height = left.len().max(right.len()).max(1) as f32 * PITCH;
    let mut x = 0.;
    let mut cards = Vec::new();
    for (lane, col) in [left, right].into_iter().enumerate() {
        if col.is_empty() {
            continue;
        }
        let looped = routes.iter().any(|r| {
            col.iter().any(|n| n.id == r.edge.from) && col.iter().any(|n| n.id == r.edge.to)
        });
        if lane == 1 {
            x += 206.;
        } else if looped {
            x += 156.;
        }
        let y = (height - col.len() as f32 * PITCH) * 0.5;
        for (i, node) in col.into_iter().enumerate() {
            cards.push(Card {
                node,
                x: x + WIDTH * 0.5,
                y: y + (i as f32 + 0.5) * PITCH,
            });
        }
        if lane == 1 && looped {
            x += 156.;
        }
        x += WIDTH;
    }
    Layout {
        cards,
        routes,
        width: x.max(WIDTH),
        height,
    }
}

type Pt = Point<Pixels>;

#[derive(Default)]
pub struct Graph {
    bounds: Bounds<Pixels>,
    pan: Pt,
    zoom: Option<f32>,
    drag: Option<(Pt, Pt)>,
    radius: u8,
}

struct Wire {
    id: String,
    points: [Pt; 4],
    kind: Kind,
    active: bool,
    dim: bool,
}
impl Wire {
    fn at(&self, t: f32) -> Pt {
        let [a, b, c, d] = self.points;
        let s = 1. - t;
        a * (s * s * s) + b * (3. * s * s * t) + c * (3. * s * t * t) + d * (t * t * t)
    }

    fn distance(&self, p: Pt) -> f64 {
        // Sample only on click; select the nearest curve at a crossing.
        let mut min = f64::INFINITY;
        let mut a = self.points[0];
        for i in 1..=24 {
            let b = self.at(i as f32 / 24.);
            let v = (b - a).map(f32::from);
            let d = (p - a).map(f32::from);
            let t = ((v.x * d.x + v.y * d.y) / (v.x * v.x + v.y * v.y).max(0.001)).clamp(0., 1.);
            min = min.min((p - a - (b - a) * t).magnitude());
            a = b;
        }
        min
    }

    fn draw(&self, origin: Pt, window: &mut Window) {
        let [a, b, c, d] = self.points.map(|p| p + origin);
        let color = rgba(
            (tone(self.kind) << 8)
                | if self.active {
                    255
                } else if self.dim {
                    46
                } else if self.kind == Kind::External {
                    143
                } else {
                    206
                },
        );
        let mut line = PathBuilder::stroke(px(if self.active { 2.1 } else { 1.25 }));
        if self.kind == Kind::External {
            line = line.dash_array(&[px(4.), px(3.)]);
        }
        line.move_to(a);
        line.cubic_bezier_to(d, b, c);
        if let Ok(path) = line.build() {
            window.paint_path(path, color);
        }
        let base = point(d.x + px(if c.x < d.x { -7. } else { 7. }), d.y);
        let mut arrow = PathBuilder::fill();
        arrow.move_to(d);
        arrow.line_to(base + point(px(0.), px(3.6)));
        arrow.line_to(base - point(px(0.), px(3.6)));
        arrow.close();
        if let Ok(path) = arrow.build() {
            window.paint_path(path, color);
        }
    }
}

fn tone(kind: Kind) -> u32 {
    ui::protocol(kind).1
}

fn picker(id: String, label: String, cx: &mut Context<Synapse>) -> gpui::Stateful<gpui::Div> {
    button(
        format!("map-{id}-{label}"),
        label,
        false,
        cx,
        move |view, _, _| view.select(Some(id.clone())),
    )
    .px_0()
    .gap_0()
    .border_1()
    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl Graph {
    fn fit(&mut self) {
        self.zoom = None;
        self.pan = Pt::default();
    }

    fn zoom_to(&mut self, pos: Pt, scale: f32, factor: f32) {
        let new = (scale * factor).clamp(0.08, 3.);
        let offset = pos - self.bounds.center();
        self.pan = offset + (self.pan - offset) * (new / scale);
        self.zoom = Some(new);
    }

    pub fn render(
        &mut self,
        nodes: Vec<Node>,
        edges: Vec<Edge>,
        selected: Option<String>,
        cx: &mut Context<Synapse>,
    ) -> AnyElement {
        let is_edge = edges.iter().any(|e| Some(&e.id) == selected.as_ref());
        let is_node = nodes.iter().any(|n| Some(&n.id) == selected.as_ref());
        if !is_node {
            self.radius = 0;
        }
        let mut plan = layout(nodes, edges, selected.as_deref(), self.radius);
        if is_edge {
            plan.routes
                .retain(|r| Some(&r.edge.id) == selected.as_ref());
        }
        let viewport = self.bounds.size;
        let scale = self.zoom.unwrap_or_else(|| {
            let width = (f32::from(viewport.width) - 44.) / plan.width;
            let height = (f32::from(viewport.height) - 32.) / plan.height;
            width.min(height).clamp(0.08, 1.15)
        });
        let unit = |v: f32| px(v * scale);
        let center = viewport.center() + self.pan;
        let at =
            |x: f32, y: f32| center + point(unit(x - plan.width / 2.), unit(y - plan.height / 2.));
        let positions: HashMap<_, _> = plan
            .cards
            .iter()
            .map(|n| (n.node.id.clone(), (n.x, n.y)))
            .collect();
        let mut highlighted = HashSet::new();
        let mut wires = Vec::new();
        let mut chips = Vec::new();
        let mut labels: Vec<Pt> = Vec::new();
        let mut ports = HashMap::new();
        for r in &plan.routes {
            *ports.entry(&r.edge.to).or_insert(0) += 1;
        }
        let mut used = HashMap::new();
        for r in &plan.routes {
            let e = &r.edge;
            let (x1, y1) = positions[&e.from];
            let (x2, y2) = positions[&e.to];
            let side = if x1 == x2 {
                if x1 < plan.width * 0.5 { -1. } else { 1. }
            } else {
                (x2 - x1).signum()
            };
            let incoming = if x1 == x2 { side } else { -side };
            let index = used.entry(&e.to).or_insert(0);
            *index += 1;
            let port = (*index as f32 / (ports[&e.to] + 1) as f32 - 0.5) * 36.;
            let start = at(
                x1 + side * WIDTH / 2.,
                y1 + if e.from == e.to { -13. } else { 0. },
            );
            let end = at(
                x2 + incoming * WIDTH / 2.,
                y2 + if e.from == e.to { 13. } else { port },
            );
            let elbow = if x1 == x2 {
                102. + ((y2 - y1).abs() * 0.13).min(44.)
            } else {
                98.
            };
            let points = [
                start,
                start + point(unit(elbow * side), px(0.)),
                end + point(unit(elbow * incoming), px(0.)),
                end,
            ];
            let active = selected
                .as_ref()
                .is_some_and(|s| s == &e.id || s == &e.to || s == &e.from);
            if active {
                highlighted.extend([e.from.clone(), e.to.clone()]);
            }
            let dim = (is_edge || is_node) && !active;
            let wire = Wire {
                id: e.id.clone(),
                points,
                kind: e.kind,
                active,
                dim,
            };
            if e.kind != Kind::External || is_edge {
                let protocol = ui::protocol(e.kind).0;
                let named = is_edge || (r.count == 1 && x1 != x2 && plan.routes.len() <= 5);
                let label = if named {
                    format!("{protocol} · {}", e.label)
                } else if r.count > 1 {
                    format!("{protocol} × {}", r.count)
                } else {
                    protocol.to_owned()
                };
                let span = if named && x1 != x2 {
                    174.
                } else if named {
                    123.
                } else {
                    80.
                };
                let mut anchor = wire.at(0.5);
                for t in [0.5, 0.35, 0.65, 0.25, 0.75] {
                    let mut p = wire.at(t);
                    if x1 != x2 {
                        let margin = unit(span * 0.5 + 5.);
                        p.x =
                            p.x.clamp(start.x.min(end.x) + margin, start.x.max(end.x) - margin);
                    }
                    if !labels.iter().any(|a| {
                        (a.x - p.x).abs() < unit(span + 2.) && (a.y - p.y).abs() < unit(23.)
                    }) {
                        anchor = p;
                        break;
                    }
                }
                labels.push(anchor);
                chips.push(
                    picker(
                        e.id.clone(),
                        format!("{} · {} → {} · {}", protocol, e.from, e.to, e.label),
                        cx,
                    )
                    .absolute()
                    .left(anchor.x - unit(span * 0.5))
                    .top(anchor.y - unit(10.))
                    .w(unit(span))
                    .h(unit(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0x1e2127))
                    .rounded(unit(5.))
                    .border_color(rgb(if active { tone(e.kind) } else { 0x3e454f }))
                    .text_size(unit(11.))
                    .text_color(rgb(if dim { 0x737b88 } else { tone(e.kind) }))
                    .child(div().truncate().px(unit(4.)).child(label)),
                );
            }
            wires.push(wire);
        }
        wires.sort_by_key(|w| w.active);
        let wires = Rc::new(wires);
        let lines = wires.clone();
        let entity = cx.weak_entity();
        let old = self.bounds;
        let drawing = canvas(
            move |bounds, _, cx| {
                if old != bounds {
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |v, cx| {
                            v.graph.bounds = bounds;
                            cx.notify();
                        });
                    });
                }
            },
            move |bounds, _, window, _| {
                for i in 0..(f32::from(bounds.size.width) / 24.) as usize {
                    for j in 0..(f32::from(bounds.size.height) / 24.) as usize {
                        let pos = bounds.origin
                            + point(px(i as f32 * 24. + 12.), px(j as f32 * 24. + 12.));
                        window.paint_quad(fill(
                            Bounds::new(pos, size(px(1.3), px(1.3))),
                            rgb(0x323740),
                        ));
                    }
                }
                for wire in lines.iter() {
                    wire.draw(bounds.origin, window);
                }
            },
        )
        .absolute()
        .size_full();

        let stage = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x1e2127))
            .child(drawing)
            .children(chips)
            .children(plan.cards.into_iter().map(|card| {
                let pos = at(card.x - WIDTH / 2., card.y - HEIGHT / 2.);
                let n = card.node;
                let active = selected.as_ref() == Some(&n.id);
                let dim = (is_edge || is_node) && !active && !highlighted.contains(&n.id);
                let accent = if n.external { 0xe5c07b } else { 0x61afef };
                picker(n.id, format!("{} · {}", n.name, n.detail), cx)
                    .absolute()
                    .left(pos.x)
                    .top(pos.y)
                    .w(unit(WIDTH))
                    .h(unit(HEIGHT))
                    .flex()
                    .items_center()
                    .gap(unit(9.))
                    .px(unit(10.))
                    .rounded(unit(6.))
                    .bg(rgb(if active {
                        0x293d53
                    } else if n.external {
                        0x302d28
                    } else {
                        0x282d35
                    }))
                    .border_color(rgb(if active {
                        accent
                    } else if n.external {
                        0x5b4f39
                    } else {
                        0x414855
                    }))
                    .child(
                        icon(
                            if n.external { I::Globe } else { I::Box },
                            if dim { 0x6a7280 } else { accent },
                        )
                        .size(unit(17.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(if dim { 0x8c939f } else { 0xe0e5ec }))
                                    .text_size(unit(13.))
                                    .line_height(unit(18.))
                                    .child(n.name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(unit(11.))
                                    .line_height(unit(15.))
                                    .text_color(rgb(0x989fab))
                                    .child(n.detail),
                            ),
                    )
            }))
            .when(positions.is_empty(), |el| {
                el.flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(0x929bad))
                    .child("Нет сервисов по выбранным фильтрам")
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, ev: &MouseDownEvent, _, _| {
                    v.graph.drag = Some((ev.position, v.graph.pan));
                }),
            )
            .on_mouse_move(cx.listener(|v, ev: &MouseMoveEvent, _, cx| {
                if ev.dragging()
                    && let Some((origin, pan)) = v.graph.drag
                {
                    v.graph.pan = pan + (ev.position - origin);
                    cx.notify();
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, _| v.graph.drag = None),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |v, ev: &MouseUpEvent, _, cx| {
                    if let Some((origin, _)) = v.graph.drag.take()
                        && (ev.position - origin).magnitude() < 4.
                    {
                        let p = ev.position - v.graph.bounds.origin;
                        let wire = wires
                            .iter()
                            .map(|w| (w, w.distance(p)))
                            .filter(|(_, d)| *d < 6.)
                            .min_by(|a, b| a.1.total_cmp(&b.1));
                        v.select(wire.map(|(w, _)| w.id.clone()));
                        cx.notify();
                    }
                }),
            )
            .on_pinch(cx.listener(move |v, ev: &PinchEvent, _, cx| {
                v.graph.zoom_to(ev.position, scale, 1. + ev.delta);
                cx.notify();
            }))
            .on_scroll(cx.listener(move |v, ev: &ScrollEvent, _, cx| {
                let d = ev.delta.pixel_delta(px(24.));
                if ev.delta.precise() && !ev.modifiers.control && !ev.modifiers.platform {
                    v.graph.pan += d;
                } else {
                    v.graph
                        .zoom_to(ev.position, scale, (f32::from(d.y) * 0.004).exp());
                }
                cx.stop_propagation();
                cx.notify();
            }));

        let mut bar = div()
            .flex()
            .items_center()
            .h(px(36.))
            .flex_shrink_0()
            .gap_1()
            .px_2()
            .bg(rgb(0x21242a))
            .border_t_1()
            .border_color(rgb(0x343944))
            .text_size(px(12.))
            .text_color(rgb(0xabb2bf));
        for (i, (label, desc)) in [
            ("Вся карта", "Снять выделение"),
            ("1 шаг", "Соседи на один шаг"),
            ("2 шага", "Соседи на два шага"),
            ("−", "Уменьшить"),
            ("+", "Увеличить"),
            ("Вместить", "Вместить карту"),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 3 {
                bar = bar.child(div().flex_1());
            }
            if i == 4 {
                bar = bar.child(
                    div()
                        .w(px(43.))
                        .text_center()
                        .child(format!("{:.0}%", scale * 100.)),
                );
            }
            if (i == 1 || i == 2) && !is_node {
                continue;
            }
            bar = bar.child(
                button(
                    format!("graph-tool-{i}"),
                    desc,
                    i == self.radius as usize && (i != 0 || selected.is_none()),
                    cx,
                    move |v, _, _| match i {
                        0..=2 => {
                            v.graph.fit();
                            v.graph.radius = i as u8;
                            if i == 0 {
                                v.select(None);
                            }
                        }
                        3 | 4 => v.graph.zoom_to(
                            v.graph.bounds.center(),
                            scale,
                            if i == 3 { 0.8 } else { 1.25 },
                        ),
                        _ => v.graph.fit(),
                    },
                )
                .h(px(25.))
                .child(label),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(stage)
            .child(bar)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_keeps_the_service_under_the_pointer_and_fit_resets() {
        let mut graph = Graph {
            bounds: Bounds::new(point(px(10.), px(10.)), size(px(500.), px(400.))),
            pan: point(px(30.), px(-10.)),
            ..Graph::default()
        };
        let cursor = point(px(330.), px(260.));
        let local = cursor - graph.bounds.center() - graph.pan;
        graph.zoom_to(cursor, 1., 2.);
        assert_eq!(graph.bounds.center() + graph.pan + local * 2., cursor);
        graph.fit();
        assert_eq!(graph.pan, Pt::default());
        assert_eq!(graph.zoom, None);
    }

    #[test]
    fn curved_link_hit_testing_distinguishes_blank_canvas() {
        let wire = Wire {
            id: "link".into(),
            kind: Kind::External,
            active: false,
            dim: false,
            points: [(0., 0.), (100., 0.), (100., 200.), (200., 200.)]
                .map(|(x, y)| point(px(x), px(y))),
        };
        assert!(wire.distance(wire.at(0.32)) < 1.);
        assert!(wire.distance(point(px(100.), px(0.))) > 6.);
    }

    fn data() -> (Vec<Node>, Vec<Edge>) {
        let nodes = ["client", "api", "db", "other"]
            .map(|s| Node {
                id: s.into(),
                name: s.into(),
                detail: String::new(),
                external: s == "db",
            })
            .into();
        let edges = [
            ("a", "client", "api", Kind::Http),
            ("b", "client", "api", Kind::Http),
            ("c", "api", "client", Kind::Event),
            ("d", "api", "db", Kind::External),
            ("e", "other", "db", Kind::External),
        ]
        .map(|(id, from, to, kind)| Edge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind,
            label: id.into(),
        })
        .into();
        (nodes, edges)
    }

    #[test]
    fn grouped_parallel_edges_keep_reversed_events_and_selected_method() {
        let (nodes, edges) = data();
        let plan = layout(nodes, edges, Some("b"), 0);
        assert_eq!(plan.routes.len(), 4);
        let group = plan.routes.iter().find(|r| r.edge.id == "b").unwrap();
        assert_eq!(group.count, 2);
        assert!(plan.routes.iter().any(|r| r.edge.id == "c"));
        for (i, a) in plan.cards.iter().enumerate() {
            for b in &plan.cards[..i] {
                assert!((a.x - b.x).abs() >= WIDTH || (a.y - b.y).abs() >= HEIGHT);
            }
        }
    }

    #[test]
    fn neighbours_respect_radius_in_cycles_and_ignore_missing_endpoints() {
        for (radius, count) in [(0, 4), (1, 2), (2, 3)] {
            let (nodes, mut edges) = data();
            edges.push(Edge {
                id: "bad".into(),
                from: "client".into(),
                to: "gone".into(),
                kind: Kind::Grpc,
                label: String::new(),
            });
            edges.push(Edge {
                id: "ghost".into(),
                from: "gone".into(),
                to: "other".into(),
                kind: Kind::Grpc,
                label: String::new(),
            });
            let plan = layout(nodes, edges, Some("client"), radius);
            assert_eq!(plan.cards.len(), count);
            assert!(plan.routes.iter().all(|r| r.edge.id != "bad"));
        }
    }
}
