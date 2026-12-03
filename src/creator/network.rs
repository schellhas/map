//! The graph randomizer: a street network made from three settings. How many junctions have how
//! many roads running in (the degree mix), how many junctions with fewer than five roads have a
//! right angle between two of them, and how dense the junctions lie.
//!
//! Method: points are scattered with a minimum distance that follows from the density; their
//! Delaunay triangulation gives the streets that may exist (they never cross); the shortest
//! connection of all points is kept, so the network is whole; then streets are added until the
//! junctions have the number of roads asked for; at last junctions are moved so that the wanted
//! share of them has a right angle.

use super::delaunay;
use super::mix::Mix;
use super::points;
use crate::geom::{segment_intersection, Bounds, Point};
use crate::rng::Rng;

/// The mix has a share for 1, 2, 3, 4, 5 and "6 or more" roads.
pub const DEGREES: usize = 6;
/// Points per square of the minimum distance that the sampling packs (measured).
const PACKING: f32 = 0.68;
/// Streets that meet at a junction are at least this far apart in angle, in degrees.
const MIN_ANGLE_DEG: f32 = 22.0;
/// An angle counts as a right angle within this many degrees.
const RIGHT_ANGLE_TOLERANCE_DEG: f32 = 4.0;
/// Only junctions with at least two and fewer than five roads are asked about right angles.
const ANGLE_DEGREES: std::ops::RangeInclusive<usize> = 2..=4;
/// A moved junction keeps this share of the spacing from the others, and moves at most this far.
const KEEP_APART: f32 = 0.45;
const MAX_MOVE: f32 = 0.85;
const JITTER: f32 = 0.3;
/// Tries per junction to reach the share of right angles.
const SHAPING_TRIES_PER_NODE: usize = 60;
/// The share of right angles is good enough within this many points.
const SHAPING_TOLERANCE: f32 = 0.015;

#[derive(Clone, Debug, PartialEq)]
pub struct NetworkParams {
    pub width_m: f32,
    pub height_m: f32,
    /// Junctions per square kilometre.
    pub nodes_per_km2: f32,
    /// Shares of junctions with 1, 2, 3, 4, 5 and 6 or more roads.
    pub degree_mix: Mix,
    /// Wanted share of right angles among the junctions with two to four roads, in percent.
    pub right_angle_percent: u32,
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub bounds: Bounds,
    pub nodes: Vec<Point>,
    /// Pairs of node indices, the smaller first.
    pub edges: Vec<(usize, usize)>,
    /// The distance the junctions keep from each other, roughly.
    pub spacing_m: f32,
}

/// What a network is like, to be compared with what was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub nodes: usize,
    pub edges: usize,
    pub nodes_per_km2: f32,
    /// Shares (0 to 1) of junctions with 1, 2, 3, 4, 5 and 6 or more roads.
    pub degree_shares: [f32; DEGREES],
    /// Share (0 to 1) of junctions with two to four roads that have a right angle.
    pub right_angle_share: f32,
}

pub fn generate(params: &NetworkParams) -> Network {
    let mut rng = Rng::new(params.seed);
    let bounds = Bounds::new(0.0, 0.0, params.width_m, params.height_m);
    let area_km2 = params.width_m * params.height_m / 1_000_000.0;
    let wanted = (params.nodes_per_km2 * area_km2).max(4.0);
    let spacing_m = (PACKING * params.width_m * params.height_m / wanted).sqrt();
    let nodes = points::sample(bounds.inset(spacing_m / 2.0), spacing_m, &mut rng);
    let candidates = delaunay::edges(&nodes);
    let mut graph = Graph { nodes, adjacent: Vec::new(), spacing_m, bounds };
    graph.adjacent = vec![Vec::new(); graph.nodes.len()];
    let tree = spanning_tree(&graph.nodes, &candidates);
    for &(a, b) in &tree {
        graph.connect(a, b);
    }
    let targets = degree_targets(&graph, &params.degree_mix, &mut rng);
    graph.add_edges_towards(&candidates, &targets);
    graph.shape_right_angles(params.right_angle_percent as f32 / 100.0, &mut rng);
    graph.into_network()
}

impl Network {
    /// How many roads run in at every junction.
    pub fn degrees(&self) -> Vec<usize> {
        let mut degree = vec![0; self.nodes.len()];
        for &(a, b) in &self.edges {
            degree[a] += 1;
            degree[b] += 1;
        }
        degree
    }

    pub fn stats(&self) -> Stats {
        let degrees = self.degrees();
        let mut shares = [0.0; DEGREES];
        for &d in &degrees {
            shares[(d.clamp(1, DEGREES)) - 1] += 1.0 / degrees.len().max(1) as f32;
        }
        let mut adjacent = vec![Vec::new(); self.nodes.len()];
        for &(a, b) in &self.edges {
            adjacent[a].push(b);
            adjacent[b].push(a);
        }
        let eligible: Vec<usize> = (0..self.nodes.len()).filter(|&v| ANGLE_DEGREES.contains(&adjacent[v].len())).collect();
        let right = eligible.iter().filter(|&&v| has_right_angle(&self.nodes, v, &adjacent[v])).count();
        Stats {
            nodes: self.nodes.len(),
            edges: self.edges.len(),
            nodes_per_km2: self.nodes.len() as f32 / (self.bounds.width() * self.bounds.height() / 1_000_000.0),
            degree_shares: shares,
            right_angle_share: if eligible.is_empty() { 0.0 } else { right as f32 / eligible.len() as f32 },
        }
    }
}

/// The network while it is being made.
struct Graph {
    nodes: Vec<Point>,
    adjacent: Vec<Vec<usize>>,
    spacing_m: f32,
    bounds: Bounds,
}

impl Graph {
    fn connect(&mut self, a: usize, b: usize) {
        self.adjacent[a].push(b);
        self.adjacent[b].push(a);
    }

    fn into_network(self) -> Network {
        let mut edges: Vec<(usize, usize)> = self.adjacent.iter().enumerate().flat_map(|(a, list)| list.iter().filter(move |&&b| a < b).map(move |&b| (a, b))).collect();
        edges.sort_unstable();
        Network { bounds: self.bounds, nodes: self.nodes, edges, spacing_m: self.spacing_m }
    }

    /// Whether a new street from `a` to `b` would be at least `MIN_ANGLE_DEG` away from the
    /// streets that are there at both ends.
    fn angles_allow(&self, a: usize, b: usize) -> bool {
        let fine = |at: usize, to: usize| self.adjacent[at].iter().all(|&other| angle_deg(self.nodes[at], self.nodes[to], self.nodes[other]) >= MIN_ANGLE_DEG);
        fine(a, b) && fine(b, a)
    }

    /// Adds candidate streets (the shortest first) between junctions that both want more roads.
    fn add_edges_towards(&mut self, candidates: &[(usize, usize)], targets: &[usize]) {
        let mut by_length: Vec<(usize, usize)> = candidates.iter().copied().filter(|&(a, b)| !self.adjacent[a].contains(&b)).collect();
        by_length.sort_by(|&(a, b), &(c, d)| self.nodes[a].distance(self.nodes[b]).total_cmp(&self.nodes[c].distance(self.nodes[d])));
        for (a, b) in by_length {
            if self.adjacent[a].len() < targets[a] && self.adjacent[b].len() < targets[b] && self.angles_allow(a, b) {
                self.connect(a, b);
            }
        }
    }

    // ---- right angles ----

    fn is_eligible(&self, v: usize) -> bool {
        ANGLE_DEGREES.contains(&self.adjacent[v].len())
    }

    fn is_right(&self, v: usize) -> bool {
        self.is_eligible(v) && has_right_angle(&self.nodes, v, &self.adjacent[v])
    }

    /// How many of `nodes` have a right angle.
    fn count_right(&self, nodes: &[usize]) -> usize {
        nodes.iter().filter(|&&v| self.is_right(v)).count()
    }

    /// Moves junctions until about `wanted` (0 to 1) of those with two to four roads have a right
    /// angle: junctions are moved onto the circle over two of their neighbours (every point of it
    /// sees the two at a right angle) to make angles, and shaken to unmake them.
    fn shape_right_angles(&mut self, wanted: f32, rng: &mut Rng) {
        let eligible = (0..self.nodes.len()).filter(|&v| self.is_eligible(v)).count();
        if eligible == 0 {
            return;
        }
        // The count is kept up to date by `try_move`: counting everything for every try is too slow.
        let mut right = (0..self.nodes.len()).filter(|&v| self.is_right(v)).count();
        for _ in 0..eligible * SHAPING_TRIES_PER_NODE {
            let share = right as f32 / eligible as f32;
            if (share - wanted).abs() <= SHAPING_TOLERANCE {
                return;
            }
            let make = share < wanted;
            let v = rng.below(self.nodes.len());
            if !self.is_eligible(v) || self.is_right(v) == make {
                continue;
            }
            if make {
                // The first way that works is taken: moving the junction, or one of its neighbours.
                for (mover, to) in self.right_angle_moves(v, rng) {
                    let change = self.try_move(mover, to, true);
                    right = right.saturating_add_signed(change);
                    if change > 0 {
                        break;
                    }
                }
            } else {
                let to = self.shaken(v, rng);
                right = right.saturating_add_signed(self.try_move(v, to, false));
            }
        }
    }

    /// Moves that could give junction `v` a right angle, in random order: `v` itself onto the
    /// circle over two of its neighbours (every point of it sees them at a right angle), or one
    /// neighbour turned round `v` until it stands at a right angle to another.
    fn right_angle_moves(&self, v: usize, rng: &mut Rng) -> Vec<(usize, Point)> {
        let around = &self.adjacent[v];
        let current = self.nodes[v];
        let mut moves: Vec<(usize, Point)> = Vec::new();
        for (i, &a) in around.iter().enumerate() {
            for &b in &around[i + 1..] {
                let (pa, pb) = (self.nodes[a], self.nodes[b]);
                let (middle, radius) = (pa.lerp(pb, 0.5), pa.distance(pb) / 2.0);
                let away = current.distance(middle);
                if away > 1e-3 && radius > 1e-3 {
                    moves.push((v, middle.lerp(current, radius / away)));
                }
                for (mover, other) in [(a, b), (b, a)] {
                    let (pm, po) = (self.nodes[mover], self.nodes[other]);
                    let (length, to_other) = (pm.distance(current), current.distance(po).max(1e-3));
                    let across = ((po.y - current.y) / to_other, -(po.x - current.x) / to_other);
                    for side in [-1.0, 1.0] {
                        moves.push((mover, Point::new(current.x + side * across.0 * length, current.y + side * across.1 * length)));
                    }
                }
            }
        }
        rng.shuffle(&mut moves);
        moves
    }

    fn shaken(&self, v: usize, rng: &mut Rng) -> Point {
        let (angle, distance) = (rng.range(0.0, std::f32::consts::TAU), rng.range(0.1, 1.0) * JITTER * self.spacing_m);
        Point::new(self.nodes[v].x + distance * angle.cos(), self.nodes[v].y + distance * angle.sin())
    }

    /// Moves junction `v` to `to` if that is allowed and makes the count of right angles around
    /// it go up (`make`) or down; otherwise leaves it where it is. Returns how the number of
    /// right angles changed.
    fn try_move(&mut self, v: usize, to: Point, make: bool) -> isize {
        let from = self.nodes[v];
        if from.distance(to) > MAX_MOVE * self.spacing_m || !self.bounds.inset(self.spacing_m / 4.0).contains(to) || !self.is_valid_position(v, to) {
            return 0;
        }
        let mut affected = self.adjacent[v].clone();
        affected.push(v);
        let before = self.count_right(&affected) as isize;
        self.nodes[v] = to;
        let after = self.count_right(&affected) as isize;
        let better = if make { after > before } else { after < before };
        if better {
            after - before
        } else {
            self.nodes[v] = from;
            0
        }
    }

    /// A junction can stand at `to` if it keeps away from the others, its streets do not cross
    /// other streets and still keep their angles.
    fn is_valid_position(&self, v: usize, to: Point) -> bool {
        let apart = KEEP_APART * self.spacing_m;
        if self.nodes.iter().enumerate().any(|(i, p)| i != v && p.distance(to) < apart) {
            return false;
        }
        let around = &self.adjacent[v];
        for &n in around {
            for (a, list) in self.adjacent.iter().enumerate() {
                for &b in list.iter().filter(|&&b| a < b) {
                    let shares_end = a == v || b == v || a == n || b == n;
                    if !shares_end && segment_intersection(to, self.nodes[n], self.nodes[a], self.nodes[b], 0.0).is_some() {
                        return false;
                    }
                }
            }
        }
        // Angles at v itself, between its streets, and at its neighbours, where the street to v turns.
        let at_v = around.iter().enumerate().all(|(i, &a)| around[i + 1..].iter().all(|&b| angle_deg(to, self.nodes[a], self.nodes[b]) >= MIN_ANGLE_DEG));
        at_v && around.iter().all(|&n| self.adjacent[n].iter().filter(|&&o| o != v).all(|&o| angle_deg(self.nodes[n], to, self.nodes[o]) >= MIN_ANGLE_DEG))
    }
}

/// The wanted number of roads for every junction, in the proportions of the mix. Junctions that
/// already have few roads in the tree get the small numbers.
fn degree_targets(graph: &Graph, mix: &Mix, rng: &mut Rng) -> Vec<usize> {
    let n = graph.nodes.len();
    let fractions = mix.fractions();
    let mut counts: Vec<usize> = fractions.iter().map(|f| (f * n as f32).floor() as usize).collect();
    // Hand out the rest by the largest remainders.
    let mut remainders: Vec<usize> = (0..DEGREES).collect();
    remainders.sort_by(|&a, &b| ((fractions[b] * n as f32).fract()).total_cmp(&(fractions[a] * n as f32).fract()));
    let mut missing = n - counts.iter().sum::<usize>();
    for &i in remainders.iter().cycle() {
        if missing == 0 {
            break;
        }
        counts[i] += 1;
        missing -= 1;
    }
    let mut wanted: Vec<usize> = counts.iter().enumerate().flat_map(|(i, &c)| std::iter::repeat_n(i + 1, c)).collect();
    wanted.sort_unstable();
    let mut order: Vec<usize> = (0..n).collect();
    rng.shuffle(&mut order);
    order.sort_by_key(|&v| graph.adjacent[v].len());
    let mut targets = vec![1; n];
    for (&v, &t) in order.iter().zip(&wanted) {
        // A junction never wants fewer roads than the tree already gave it.
        targets[v] = t.max(graph.adjacent[v].len());
    }
    targets
}

/// The shortest set of edges that connects all points (Kruskal's method over the candidates).
fn spanning_tree(nodes: &[Point], candidates: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut by_length: Vec<(usize, usize)> = candidates.to_vec();
    by_length.sort_by(|&(a, b), &(c, d)| nodes[a].distance(nodes[b]).total_cmp(&nodes[c].distance(nodes[d])));
    let mut group: Vec<usize> = (0..nodes.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut tree = Vec::new();
    for (a, b) in by_length {
        let (ra, rb) = (root(&mut group, a), root(&mut group, b));
        if ra != rb {
            group[ra] = rb;
            tree.push((a, b));
        }
    }
    tree
}

/// The angle at `at` between the directions to `a` and `b`, in degrees (0 to 180).
fn angle_deg(at: Point, a: Point, b: Point) -> f32 {
    let (u, v) = ((a.x - at.x, a.y - at.y), (b.x - at.x, b.y - at.y));
    let cos = (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1)).max(1e-6);
    cos.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Whether two of the streets at `v` meet at a right angle.
fn has_right_angle(nodes: &[Point], v: usize, around: &[usize]) -> bool {
    around.iter().enumerate().any(|(i, &a)| around[i + 1..].iter().any(|&b| (angle_deg(nodes[v], nodes[a], nodes[b]) - 90.0).abs() <= RIGHT_ANGLE_TOLERANCE_DEG))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(density: f32, mix: &[u32], right: u32, seed: u64) -> NetworkParams {
        NetworkParams { width_m: 2000.0, height_m: 1500.0, nodes_per_km2: density, degree_mix: Mix::new(mix), right_angle_percent: right, seed }
    }

    const MIX: [u32; 6] = [5, 20, 40, 25, 8, 2];

    fn connected(network: &Network) -> bool {
        let mut seen = vec![false; network.nodes.len()];
        let mut adjacent = vec![Vec::new(); network.nodes.len()];
        for &(a, b) in &network.edges {
            adjacent[a].push(b);
            adjacent[b].push(a);
        }
        let mut stack = vec![0];
        seen[0] = true;
        while let Some(v) = stack.pop() {
            for &w in &adjacent[v] {
                if !seen[w] {
                    seen[w] = true;
                    stack.push(w);
                }
            }
        }
        seen.iter().all(|&s| s)
    }

    #[test]
    fn the_network_is_whole_inside_the_map_and_its_streets_do_not_cross() {
        for seed in [1, 2, 3] {
            let n = generate(&params(120.0, &MIX, 40, seed));
            assert!(connected(&n), "seed {seed}");
            assert!(n.nodes.iter().all(|&p| n.bounds.contains(p)));
            for (i, &(a, b)) in n.edges.iter().enumerate() {
                for &(c, d) in &n.edges[i + 1..] {
                    if a != c && a != d && b != c && b != d {
                        assert!(segment_intersection(n.nodes[a], n.nodes[b], n.nodes[c], n.nodes[d], 0.0).is_none(), "seed {seed}: {a}-{b} crosses {c}-{d}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_density_decides_how_many_junctions_there_are() {
        for density in [40.0, 100.0, 250.0] {
            let n = generate(&params(density, &MIX, 30, 4));
            let stats = n.stats();
            assert!((stats.nodes_per_km2 / density - 1.0).abs() < 0.25, "asked {density}, got {}", stats.nodes_per_km2);
        }
        assert!(generate(&params(250.0, &MIX, 30, 4)).nodes.len() > 4 * generate(&params(40.0, &MIX, 30, 4)).nodes.len());
    }

    #[test]
    fn the_junctions_have_about_the_asked_number_of_roads() {
        let mixes: [[u32; 6]; 4] = [[5, 20, 40, 25, 8, 2], [10, 60, 20, 10, 0, 0], [2, 8, 20, 50, 15, 5], [30, 40, 20, 10, 0, 0]];
        for mix in mixes {
            let stats = generate(&params(150.0, &mix, 30, 7)).stats();
            let asked = Mix::new(&mix).fractions();
            for (degree, (&got, &want)) in stats.degree_shares.iter().zip(&asked).enumerate() {
                assert!((got - want).abs() <= 0.12, "mix {mix:?}: {} roads: asked {want:.2}, got {got:.2}", degree + 1);
            }
        }
    }

    #[test]
    fn the_share_of_right_angles_follows_the_setting() {
        let mut got = Vec::new();
        for percent in [0, 30, 60] {
            let share = generate(&params(130.0, &MIX, percent, 9)).stats().right_angle_share;
            assert!((share - percent as f32 / 100.0).abs() <= 0.08, "asked {percent} %, got {:.0} %", share * 100.0);
            got.push(share);
        }
        // Far up the limits of the geometry (distance, angles, no crossings) are reached: as many as fit.
        let most = generate(&params(130.0, &MIX, 100, 9)).stats().right_angle_share;
        assert!(most > 0.7, "asked 100 %, got only {:.0} %", most * 100.0);
        got.push(most);
        assert!(got.windows(2).all(|w| w[0] < w[1]), "more asked, more got: {got:?}");
    }

    #[test]
    fn the_same_seed_gives_the_same_network_and_another_seed_another() {
        let p = params(100.0, &MIX, 40, 11);
        assert_eq!(generate(&p), generate(&p));
        assert_ne!(generate(&p), generate(&NetworkParams { seed: 12, ..p }));
    }

    #[test]
    fn streets_at_a_junction_keep_their_angles() {
        let n = generate(&params(150.0, &MIX, 50, 13));
        let mut adjacent = vec![Vec::new(); n.nodes.len()];
        for &(a, b) in &n.edges {
            adjacent[a].push(b);
            adjacent[b].push(a);
        }
        for (v, around) in adjacent.iter().enumerate() {
            for (i, &a) in around.iter().enumerate() {
                for &b in &around[i + 1..] {
                    assert!(angle_deg(n.nodes[v], n.nodes[a], n.nodes[b]) >= MIN_ANGLE_DEG - 0.5, "node {v}");
                }
            }
        }
    }

    #[test]
    fn junctions_keep_their_distance() {
        let n = generate(&params(150.0, &MIX, 80, 14));
        let closest = n.nodes.iter().enumerate().flat_map(|(i, a)| n.nodes[i + 1..].iter().map(move |b| a.distance(*b))).fold(f32::MAX, f32::min);
        assert!(closest >= KEEP_APART * n.spacing_m - 0.5, "{closest} < {}", KEEP_APART * n.spacing_m);
    }

    #[test]
    fn the_stats_describe_the_network() {
        let n = generate(&params(100.0, &MIX, 40, 15));
        let s = n.stats();
        assert_eq!((s.nodes, s.edges), (n.nodes.len(), n.edges.len()));
        assert!((s.degree_shares.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        assert!(s.edges >= s.nodes - 1, "a whole network has at least a tree of edges");
    }
}
