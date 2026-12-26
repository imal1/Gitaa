//! Incremental lane assignment. Keep the frontier between log pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub color: usize,
    pub upper: bool,
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub column: usize,
    pub color: usize,
    pub width: usize,
    pub edges: Vec<Edge>,
}
#[derive(Default, Debug, Clone)]
pub struct Graph {
    lanes: Vec<(String, usize)>,
    next_color: usize,
}
impl Graph {
    fn allocate(&mut self) -> usize {
        let color = self.next_color;
        self.next_color += 1;
        color
    }
    pub fn push(&mut self, oid: &str, parents: &[String]) -> GraphRow {
        let pos = self.lanes.iter().position(|(id, _)| id == oid);
        let column = pos.unwrap_or(self.lanes.len());
        let color = pos.map(|x| self.lanes[x].1).unwrap_or_else(|| self.allocate());
        let before = self.lanes.len();
        let mut edges = Vec::with_capacity(before * 2 + parents.len());
        for (from, (_, c)) in self.lanes.iter().enumerate() {
            edges.push(Edge { from, to: from, color: *c, upper: true });
        }
        if let Some(i) = pos {
            self.lanes.remove(i);
        }
        let mut insert = column;
        for (i, p) in parents.iter().enumerate() {
            if !self.lanes.iter().any(|(id, _)| id == p) {
                let c = if i == 0 { color } else { self.allocate() };
                self.lanes.insert(insert, (p.clone(), c));
                insert += 1;
            }
        }
        // The only change to an existing lane's position is the replacement
        // of the current column by the contiguous block of new parent lanes.
        for from in 0..before {
            if Some(from) == pos {
                continue;
            }
            let to = if from < column { from } else { insert + (from - column - 1) };
            edges.push(Edge { from, to, color: self.lanes[to].1, upper: false });
        }
        for (i, p) in parents.iter().enumerate() {
            if let Some(to) = self.lanes.iter().position(|(id, _)| id == p) {
                edges.push(Edge {
                    from: column,
                    to,
                    color: if i == 0 { color } else { self.lanes[to].1 },
                    upper: false,
                });
            }
        }
        GraphRow { column, color, width: (column + 1).max(before).max(self.lanes.len()), edges }
    }
}
