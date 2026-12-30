use super::{art::*, native::*, table::Table};
use gitaa::config::Config;
use std::collections::HashMap;

pub struct ProgressView {
    pub label: Obj,
    pub bar: Obj,
    pub state: std::rc::Rc<std::cell::Cell<(Option<u8>, f64)>>,
    pub for_form: bool,
}

#[derive(Default)]
pub struct Layout {
    pub rendered_diff: Option<std::rc::Rc<gitaa::vcs::patch::Patch>>,
    pub diff_rows: std::rc::Rc<Vec<gitaa::vcs::patch::DiffRow>>,
    pub split_diff: bool,
    pub fields: HashMap<String, Obj>,
    pub tables: HashMap<String, Table>,
    pub splits: Vec<(String, Obj, bool)>,
    pub progress_views: Vec<ProgressView>,
}
pub fn bounds(key: &str, total: f64) -> (f64, f64) {
    let (min, remain, cap): (f64, f64, f64) = match key {
        "sidebar" => (175., 601., 425.),
        "diff" => (294., 270., f64::MAX),
        "stage" => (65., 65., f64::MAX),
        "log" => (136., 180., f64::MAX),
        "details" => (86., 68., f64::MAX),
        _ => (75., 75., f64::MAX),
    };
    let lo = min.min(total * 0.5);
    (lo, (total - remain).min(cap).max(lo))
}
pub fn split_limits(view: &objc2::runtime::AnyObject) -> (f64, f64) {
    let frame: Rect = send!(view, bounds);
    let vertical: bool = send!(view, isVertical);
    bounds(&identifier(view), if vertical { frame.size.width } else { frame.size.height })
}
impl Layout {
    pub fn keep(&mut self, name: &str, obj: Obj) {
        self.fields.insert(name.into(), obj);
    }
    pub fn table(&mut self, key: &str, t: Table) {
        self.tables.insert(key.into(), t);
    }
    pub fn get(&self, s: &str) -> Option<&Obj> {
        self.fields.get(s)
    }
    pub fn val(&self, s: &str) -> String {
        self.get(s).map(Native::value).unwrap_or_default()
    }
    pub fn selected(&self, s: &str) -> Vec<usize> {
        self.tables.get(s).map(Table::selected).unwrap_or_default()
    }
    pub fn choice(&self, s: &str) -> usize {
        self.get(s).map_or(0, Native::picked)
    }
    pub fn checked(&self, s: &str) -> bool {
        self.get(s).is_some_and(|c| c.on())
    }
    pub fn save(&self, cfg: &mut Config) {
        for (key, split, vertical) in &self.splits {
            let views: Obj = send!(split, subviews);
            let count: usize = send!(views, count);
            if count < 2 {
                continue;
            }
            let v: Obj = send!(views,objectAtIndex:0usize);
            let fraction =
                if *vertical { v.w() / split.w().max(1.) } else { v.h() / split.h().max(1.) };
            if fraction.is_finite() && (0.01..0.99).contains(&fraction) {
                cfg.splits.insert(key.clone(), fraction);
            }
        }
    }
    pub fn fit_staging(&self, previous: &Self) {
        let Some((_, split, _)) = self.splits.iter().find(|(key, ..)| key == "fluid") else {
            return;
        };
        // Measure the expanded outline, including shared directories only once.
        let content = |layout: &Self| {
            let table = &layout.tables["staged"];
            let rows: isize = send!(table.view, numberOfRows);
            let height: f64 = send!(table.view, rowHeight);
            (rows, height, table.outline, layout.tables.contains_key("log"))
        };
        let current = content(self);
        // split() already restored the dragged position. Keep it on unrelated redraws.
        if previous.splits.iter().any(|(key, ..)| key == "fluid") && content(previous) == current {
            return;
        }
        let total = split.h();
        let (lo, hi) = bounds("fluid", total);
        let needed = 36. + current.0 as f64 * current.1;
        let pos = needed.clamp(0.18 * total, 0.78 * total).round().clamp(lo, hi);
        set!(split,setPosition:pos,ofDividerAtIndex:0isize);
    }
    pub fn split(
        &mut self,
        parent: &Obj,
        r: Rect,
        key: &str,
        vertical: bool,
        ratio: f64,
    ) -> (Obj, Obj) {
        let split = new_view!(NSSplitView, r);
        set!(split,setVertical:vertical);
        set!(split,setDividerStyle:2isize);
        let w = r.size.width;
        let h = r.size.height;
        let total = if vertical { w } else { h };
        let (lo, hi) = bounds(key, total);
        let pos = (total * ratio).round().clamp(lo, hi);
        split.set_id(key);
        let label = match key {
            "sidebar" => "侧边栏宽度",
            "diff" => "文件列表与差异",
            "stage" | "fluid" => "暂存与未暂存文件",
            "log" => "历史与提交详情",
            "details" => "提交说明与文件",
            _ => key,
        };
        set!(split,setAccessibilityLabel:&*ns(label));
        set!(split,setDelegate:&*super::target());
        let first = if vertical { rect(0., 0., pos, h) } else { rect(0., 0., w, pos) };
        let second = if vertical {
            rect(pos + 1., 0., w - pos - 1., h)
        } else {
            rect(0., pos + 1., w, h - pos - 1.)
        };
        let a = clear_panel(first);
        let b = clear_panel(second);
        split.add(&a);
        split.add(&b);
        parent.add(&split);
        split.resize(FILL);
        set!(split,setPosition:pos,ofDividerAtIndex:0isize);
        self.splits.push((key.into(), split, vertical));
        (a, b)
    }
    pub fn split_glass(
        &mut self,
        parent: &Obj,
        r: Rect,
        key: &str,
        ratio: f64,
        p: Palette,
    ) -> (Obj, Obj) {
        let split = new_view!(NSSplitView, r);
        set!(split,setVertical:true);
        set!(split,setDividerStyle:2isize);
        let w = r.size.width;
        let h = r.size.height;
        let (lo, hi) = bounds(key, w);
        let pos = (w * ratio).round().clamp(lo, hi);
        split.set_id(key);
        set!(split,setAccessibilityLabel:&*ns("侧边栏宽度"));
        set!(split,setDelegate:&*super::target());
        let first = rect(0., 0., pos, h);
        let second = rect(pos + 1., 0., w - pos - 1., h);
        let (rgb, a_alpha) = p.sidebar_tint();
        let a = if p.material == Material::Solid {
            panel(first, p.bar)
        } else {
            tinted_panel(first, rgb, a_alpha)
        };
        let b = tinted_panel(second, p.paper, p.content_opacity());
        split.add(&a);
        split.add(&b);
        parent.add(&split);
        split.resize(FILL);
        set!(split,setPosition:pos,ofDividerAtIndex:0isize);
        self.splits.push((key.into(), split, true));
        (a, b)
    }
}
