use glam::Vec3;

/// Triangles in the last boxes, at most.
const FEW: usize = 4;
const BINS: usize = 16;

/// A triangle as one corner and the way to the other two.
#[derive(Clone, Copy)]
pub(crate) struct Triangle {
    pub(crate) corner: Vec3,
    pub(crate) sides: [Vec3; 2],
}

/// Boxes inside boxes, to find soon what a ray touches.
pub(crate) struct Tree {
    boxes: Boxes,
    /// In the order of `boxes`.
    triangles: Vec<Triangle>,
}

/// Boxes inside boxes around things of any kind.
pub(crate) struct Boxes {
    nodes: Vec<Node>,
    /// The number of each thing, those of a last box together.
    order: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Node {
    low: Vec3,
    high: Vec3,
    /// The first triangle, or the second box inside; the first one is next to this.
    first: u32,
    /// How many triangles, or 0 when it has boxes.
    count: u32,
}

/// Where a ray touches a triangle.
#[derive(Clone, Copy)]
pub(crate) struct Touch {
    /// Which part of the `Geometry` has the triangle.
    pub(crate) part: u32,
    pub(crate) triangle: u32,
    pub(crate) distance: f32,
    /// How near the second and the third corner are, from 0 to 1.
    pub(crate) near: [f32; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct Bounds(pub(crate) Vec3, pub(crate) Vec3);

impl Bounds {
    pub(crate) const NONE: Self = Self(Vec3::INFINITY, Vec3::NEG_INFINITY);

    pub(crate) fn with(self, other: Self) -> Self {
        Self(self.0.min(other.0), self.1.max(other.1))
    }

    fn area(self) -> f32 {
        let size = (self.1 - self.0).max(Vec3::ZERO);
        size.x * size.y + size.y * size.z + size.z * size.x
    }
}

impl Tree {
    pub(crate) fn new(triangles: &[Triangle]) -> Self {
        let bounds: Vec<Bounds> = triangles
            .iter()
            .map(|it| {
                let ends = [it.corner, it.corner + it.sides[0], it.corner + it.sides[1]];
                Bounds(ends[0].min(ends[1]).min(ends[2]), ends[0].max(ends[1]).max(ends[2]))
            })
            .collect();
        let boxes = Boxes::new(&bounds);
        let sorted = boxes.order.iter().map(|index| triangles[*index as usize]).collect();
        Self { boxes, triangles: sorted }
    }

    /// The nearest triangle that a ray touches before `far` and that `accepts` takes, or with `ANY` the
    /// first one that is found.
    pub(crate) fn touch<const ANY: bool>(
        &self,
        start: Vec3,
        toward: Vec3,
        far: f32,
        mut accepts: impl FnMut(&Touch) -> bool,
    ) -> Option<Touch> {
        let mut found = None;
        self.boxes.visit(start, toward, far, |at, number, far| {
            let touch = self.triangles[at].touch(start, toward, far)?;
            let touch = Touch { triangle: number, ..touch };
            accepts(&touch).then(|| {
                found = Some(touch);
                if ANY { f32::NEG_INFINITY } else { touch.distance }
            })
        });
        found
    }

    /// The box around all.
    pub(crate) fn bounds(&self) -> Bounds {
        self.boxes.nodes.first().map_or(Bounds::NONE, |it| Bounds(it.low, it.high))
    }
}

impl Boxes {
    pub(crate) fn new(bounds: &[Bounds]) -> Self {
        let mut order: Vec<u32> = (0..bounds.len() as u32).collect();
        let mut nodes = Vec::new();
        if !order.is_empty() {
            split(&mut nodes, bounds, &mut order, 0);
        }
        Self { nodes, order }
    }

    /// Asks `look` for each thing whose box a ray meets before `far`, the nearest boxes first. It gets the
    /// place of the thing in the order, its number and how far to look, and answers with how far to look from
    /// then on, if that changes.
    pub(crate) fn visit(
        &self,
        start: Vec3,
        toward: Vec3,
        mut far: f32,
        mut look: impl FnMut(usize, u32, f32) -> Option<f32>,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let inverse = toward.recip();
        let mut waiting = [(0_u32, 0.0_f32); 64];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (index, entry) = waiting[count];
            if entry > far {
                continue;
            }
            let node = &self.nodes[index as usize];
            if node.count > 0 {
                let first = node.first as usize;
                for (at, number) in (first..first + node.count as usize).zip(&self.order[first..]) {
                    far = look(at, *number, far).unwrap_or(far);
                }
                continue;
            }
            let children = [index + 1, node.first];
            let [a, b] = children.map(|it| self.nodes[it as usize].entry(start, inverse, far));
            let near_first = if a <= b { [(1, b), (0, a)] } else { [(0, a), (1, b)] };
            for (child, entry) in near_first {
                if entry < f32::INFINITY {
                    waiting[count] = (children[child], entry);
                    count += 1;
                }
            }
        }
    }
}

impl Node {
    fn entry(&self, start: Vec3, inverse: Vec3, far: f32) -> f32 {
        let (a, b) = ((self.low - start) * inverse, (self.high - start) * inverse);
        let first = a.min(b).max_element().max(0.0);
        // A little more, so that no ray passes between two boxes.
        let last = a.max(b).min_element().min(far) * 1.000_001;
        if first <= last { first } else { f32::INFINITY }
    }
}

impl Triangle {
    pub(crate) fn touch(&self, start: Vec3, toward: Vec3, far: f32) -> Option<Touch> {
        let across = toward.cross(self.sides[1]);
        let size = self.sides[0].dot(across);
        if size == 0.0 {
            return None;
        }
        let from = start - self.corner;
        let second = from.dot(across) / size;
        if !(0.0..=1.0).contains(&second) {
            return None;
        }
        let turned = from.cross(self.sides[0]);
        let third = toward.dot(turned) / size;
        if third < 0.0 || second + third > 1.0 {
            return None;
        }
        let distance = self.sides[1].dot(turned) / size;
        let is_ahead = distance > 0.0 && distance < far;
        is_ahead.then_some(Touch { part: 0, triangle: 0, distance, near: [second, third] })
    }
}

fn split(boxes: &mut Vec<Node>, bounds: &[Bounds], order: &mut [u32], first: u32) {
    let middle_of = |index: u32| {
        let Bounds(low, high) = bounds[index as usize];
        (low + high) / 2.0
    };
    let mut whole = Bounds::NONE;
    let mut middles = Bounds::NONE;
    for index in order.iter() {
        whole = whole.with(bounds[*index as usize]);
        let middle = middle_of(*index);
        middles = middles.with(Bounds(middle, middle));
    }
    let place = boxes.len();
    let count = order.len() as u32;
    boxes.push(Node { low: whole.0, high: whole.1, first, count });
    if order.len() <= FEW {
        return;
    }
    let size = middles.1 - middles.0;
    let axis = if size.x >= size.y && size.x >= size.z {
        0
    } else if size.y >= size.z {
        1
    } else {
        2
    };
    let bin_of = |index: u32| {
        let part = (middle_of(index)[axis] - middles.0[axis]) / size[axis];
        ((part * BINS as f32) as usize).min(BINS - 1)
    };
    let mut at = order.len() / 2;
    // With every middle in one place, any half is as good.
    if size[axis] > 0.0 {
        let mut bins = [(Bounds::NONE, 0_usize); BINS];
        for index in order.iter() {
            let bin = &mut bins[bin_of(*index)];
            *bin = (bin.0.with(bounds[*index as usize]), bin.1 + 1);
        }
        let cost = |bins: &[(Bounds, usize)]| {
            let join =
                |sum: (Bounds, usize), it: &(Bounds, usize)| (sum.0.with(it.0), sum.1 + it.1);
            let (bounds, count) = bins.iter().fold((Bounds::NONE, 0), join);
            if count == 0 { f32::INFINITY } else { bounds.area() * count as f32 }
        };
        let costs = (1..BINS).map(|cut| (cut, cost(&bins[..cut]) + cost(&bins[cut..])));
        let best = costs.min_by(|a, b| a.1.total_cmp(&b.1)).map_or(1, |it| it.0);
        let mut left = 0;
        for index in 0..order.len() {
            if bin_of(order[index]) < best {
                order.swap(left, index);
                left += 1;
            }
        }
        if left > 0 && left < order.len() {
            at = left;
        }
    }
    let (left, right) = order.split_at_mut(at);
    split(boxes, bounds, left, first);
    let second = boxes.len() as u32;
    split(boxes, bounds, right, first + at as u32);
    boxes[place].first = second;
    boxes[place].count = 0;
}
