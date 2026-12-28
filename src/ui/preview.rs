//! Native, scrollable annotations and previews for both sides of a binary change.
use super::{app::App, art::*, native::*, table::Table};
use gitaa::vcs::repo::Source;
use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};
use std::ffi::c_void;
pub(super) fn decode(bytes: Option<&[u8]>) -> Option<(Obj, String)> {
    let bytes = bytes?;
    if bytes.is_empty() {
        return None;
    }
    let data: Obj = unsafe {
        msg_send![class!(NSData),dataWithBytes:bytes.as_ptr().cast::<c_void>(),length:bytes.len()]
    };
    let rep: Option<Obj> = unsafe { msg_send![class!(NSBitmapImageRep),imageRepWithData:&*data] };
    let rep = rep?;
    let w: isize = send!(rep, pixelsWide);
    let h: isize = send!(rep, pixelsHigh);
    if w <= 0 || h <= 0 || w.saturating_mul(h) > 48_000_000 {
        return None;
    }
    let image: Obj = unsafe {
        let a: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![a,initWithSize:size(w as f64,h as f64)]
    };
    set!(image,addRepresentation:&*rep);
    Some((image, format!("{w} × {h}  ·  {:.1} KB", bytes.len() as f64 / 1024.)))
}
impl App {
    pub fn image_view(&mut self, parent: &Obj) -> bool {
        let Some(pair) = self.s.images.as_ref() else { return false };
        let before = decode(pair.before.as_deref());
        let after = decode(pair.after.as_deref());
        if before.is_none() && after.is_none() {
            return false;
        }
        let p = self.pal;
        let m = self.s.image_mode;
        let tabs = popup(
            parent,
            rect(12., 46., 136., 25.),
            &["并排比较", "叠加比较", "仅显示旧版", "仅显示新版"],
            m,
            "imageMode",
        );
        self.layout.keep("imageMode", tabs);
        let (left, right) = match &self.s.source {
            Source::Work => (if self.git() { "暂存区" } else { "父版本" }, "工作区"),
            Source::Index => ("HEAD", "暂存区"),
            Source::Revision { .. } => ("旧版", "新版"),
        };
        let host = clear_panel(rect(0., 76., parent.w(), (parent.h() - 76.).max(40.)));
        host.resize(FILL);
        parent.add(&host);
        let pane = |side: &Obj, img: Option<&(Obj, String)>, label: &str, overlay: bool| {
            if !overlay {
                let bar = p.surface(side, rect(0., 0., side.w(), 23.), p.bar, FLEX_W);
                let title = img
                    .map_or_else(|| format!("{label}    无预览"), |(_, s)| format!("{label}    {s}"));
                text(&bar, rect(9., 2., side.w() - 15., 20.), &title, 11., p.muted, false)
                    .resize(FLEX_W);
            }
            if let Some((image, _)) = img {
                let view = new_view!(NSImageView, rect(6., 30., side.w() - 12., side.h() - 36.));
                set!(view,setImageScaling:0usize);
                set!(view,setImage:&**image);
                view.resize(FILL);
                set!(view,setAccessibilityLabel:&*ns(label));
                if overlay {
                    set!(view,setAlphaValue:0.5f64)
                }
                side.add(&view);
            }
        };
        match m {
            0 => {
                let (a, b) = self.layout.split(
                    &host,
                    host.bounds(),
                    "images",
                    true,
                    self.fraction("images", 0.5),
                );
                pane(&a, before.as_ref(), left, false);
                pane(&b, after.as_ref(), right, false);
            }
            1 => {
                pane(&host, before.as_ref(), left, false);
                pane(&host, after.as_ref(), right, true);
                text(
                    parent,
                    rect(158., 49., parent.w() - 164., 20.),
                    "新版以 50% 不透明度叠加",
                    11.5,
                    p.muted,
                    false,
                )
                .resize(FLEX_W);
            }
            2 => pane(&host, before.as_ref(), left, false),
            _ => pane(&host, after.as_ref(), right, false),
        }
        true
    }

    pub fn annotation_view(&mut self, parent: &Obj) {
        let lines = self.s.annotations.as_ref().unwrap().clone();
        let p = self.pal;
        let fs = self.cfg.font_size;
        let bar = p.surface(parent, rect(0., 40., parent.w(), 30.), p.bar, FLEX_W);
        text(
            &bar,
            rect(12., 5., bar.w() - 110., 20.),
            &format!("逐行追溯    ·    {} 行    ·    双击定位提交", lines.len()),
            12.,
            p.muted,
            false,
        )
        .resize(FLEX_W);
        button(&bar, rect(bar.w() - 96., 3., 88., 24.), "返回差异", "closeBlame").resize(RIGHT);
        line(&bar, 0., 29., bar.w(), 1., p.line, FLEX_W);
        let table = Table::new_transparent(
            parent,
            rect(0., 70., parent.w(), (parent.h() - 70.).max(40.)),
            "annotation",
            fs + 8.,
            false,
            true,
        );
        table.scroll.resize(FILL);
        let longest = lines.iter().map(|row| row.code.len().min(16384)).max().unwrap_or_default();
        table.width(277. + longest as f64 * fs * 0.65);
        let label = lines.clone();
        table.load(
            lines.len(),
            None,
            move |i| {
                let row = &label[i];
                format!(
                    "第 {} 行 {} {} 原始行号 {} {} {}",
                    i + 1,
                    row.commit.author,
                    row.commit.summary,
                    row.original,
                    row.commit.id,
                    row.code
                )
            },
            move |i, r, on| {
                let row = &lines[i];
                let item = &row.commit;
                let h = r.size.height;
                let id = item.id.get(..7).unwrap_or("未提交");
                let color = if p.dark {
                    [0x414965, 0x334E55, 0x4f4356, 0x534c37, 0x3d504b]
                } else {
                    [0xe5efff, 0xe0f1f5, 0xefe7fb, 0xfcf1d8, 0xe2f5e9]
                };
                let group = id.bytes().fold(0usize, |v, c| v + usize::from(c)) % color.len();
                if on {
                    p.highlight(r, p.select)
                } else {
                    p.highlight(rect(0., 0., 270., h), color[group]);
                }
                let fg = if on { p.selected_text } else { p.fg };
                let fade = if on { fg } else { p.muted };
                for (x, w, s) in [
                    (2., 37., (i + 1).to_string()),
                    (40., 59., id.into()),
                    (102., 86., item.author.clone()),
                    (188., 80., item.date.chars().take(10).collect()),
                ] {
                    print(
                        rect(x, 0., w, h),
                        &s,
                        &font(11.5, false),
                        if x == 40. && !on { p.blue } else { fade },
                        0,
                    )
                }
                let code = row.code.chars().take(16384).collect::<String>().replace('\t', "    ");
                print(rect(276., 0., r.size.width - 279., h), &code, &mono(fs), fg, 0);
            },
        );
        table.contextual(|_, _| {
            vec![
                ("在历史中定位提交", "annotationShow"),
                ("复制提交 ID", "annotationId"),
                ("复制所选代码", "annotationCopy"),
            ]
        });
        self.layout.table("annotation", table);
    }
}
