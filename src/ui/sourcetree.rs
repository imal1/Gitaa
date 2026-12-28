use super::{
    app::{App, Page},
    art::line,
    dialog::{self, Dialog},
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    config::expand,
    sourcetree::{self, Import},
    vcs::repo::path_label,
};
use std::{cell::Cell, path::Path, rc::Rc};

impl App {
    pub fn import_sourcetree(&mut self, choose: bool) -> Result<()> {
        if !self.config_valid {
            return Err("Gitaa 设置无法读取，请修复设置文件后再导入。".into());
        }
        let default = expand("~/Library/Application Support/SourceTree/browser.plist");
        let path = if !choose && default.is_file() {
            default
        } else if let Some(file) = choose_path("选择 Sourcetree 的 browser.plist", false, false, "")
        {
            file
        } else {
            return Ok(());
        };
        self.tasks.submit(Slot::Import, "读取 Sourcetree 书签", self.runner(), move |r| {
            let result = sourcetree::read(&path, &r.config.bookmarks, &r.cancel);
            if r.cancel.stopped() {
                return Err("已取消".into());
            }
            Ok(Payload::Sourcetree(path, result))
        })
    }

    pub fn preview_sourcetree(&mut self, file: &Path, outcome: Result<Import>) -> Result<()> {
        let import = match outcome {
            Ok(import) => import,
            Err(err) => {
                if alert("无法读取 Sourcetree 书签", &err, &["选择其他文件…", "取消"], false, None) == 0
                {
                    self.import_sourcetree(true)?;
                }
                return Ok(());
            }
        };
        let total = import.bookmarks.len();
        let summary = format!(
            "可导入 {total} 个仓库    ·    已有或重复 {} 个    ·    失效或不支持 {} 个",
            import.duplicates, import.unavailable
        );
        if total == 0 {
            if alert("没有可导入的仓库", &summary, &["好", "选择其他文件…"], false, None) == 1
            {
                self.import_sourcetree(true)?;
            }
            return Ok(());
        }

        let p = self.pal;
        let mut d = Dialog::wide(p, 680.);
        let root = d.container();
        let path = path_label(file);
        let source = text(&root, rect(16., 13., 512., 22.), &path, 12., p.muted, false);
        set!(source, setLineBreakMode: 5usize);
        source.tip(&path);
        button(&root, rect(532., 8., 135., 28.), "选择其他文件…", "dialog.browse");
        text(&root, rect(16., 49., 470., 22.), &summary, 13., p.fg, true);
        button(&root, rect(522., 44., 67., 28.), "全选", "dialog.all");
        button(&root, rect(591., 44., 76., 28.), "全不选", "dialog.none");
        d.cursor(80.);
        let height = 48. * total as f64;
        let list = d.rows(height.min(336.), height);
        let mut checks = Vec::with_capacity(total);
        for (i, b) in import.bookmarks.iter().enumerate() {
            let y = i as f64 * 48.;
            let path = path_label(&b.root);
            let group = if b.group.is_empty() { "未分组" } else { &b.group };
            let details = format!("{group}   ·   {}", b.vcs);
            let checkbox = check(&list, rect(9., y + 3., 385., 23.), &b.label, true, "dialog.picked");
            checkbox.tip(&format!("{}\n{path}", b.label));
            d.at(format!("repo{i}"), checkbox.clone());
            checks.push(checkbox);
            let group_view = text(&list, rect(398., y + 6., 230., 20.), &details, 11., p.muted, false);
            set!(group_view, setAlignment: 1isize);
            group_view.tip(&details);
            let label = text(&list, rect(30., y + 26., 598., 18.), &path, 11., p.muted, false);
            set!(label, setLineBreakMode: 5usize);
            label.tip(&path);
            line(&list, 10., y + 47., 618., 1., p.line, 0);
        }
        d.note("仅添加本地书签并保留分组。不会修改仓库，也不会导入账户、凭据或信任设置。");
        let browse = Rc::new(Cell::new(false));
        let change_file = browse.clone();
        d.on_change(move |event| {
            if event == "browse" {
                change_file.set(true);
                dialog::respond("modal.cancel");
                return;
            }
            if matches!(event, "all" | "none") {
                for check in &checks {
                    set!(check, setState: isize::from(event == "all"));
                }
            }
            let count = checks.iter().filter(|v| v.on()).count();
            Dialog::accept_title(&root, &format!("导入 ({count})"));
            let ok: Obj = send!(root, viewWithTag: 907isize);
            ok.enable(count != 0);
        });
        let accepted = d.run("从 Sourcetree 导入仓库", &format!("导入 ({total})"));
        if browse.get() {
            return self.import_sourcetree(true);
        }
        if !accepted {
            return Ok(());
        }

        let mut next = self.cfg.clone();
        for (i, b) in import.bookmarks.into_iter().enumerate() {
            if d.on(&format!("repo{i}")) && !next.bookmarks.iter().any(|old| old.root == b.root) {
                next.add_group(&b.group)?;
                next.bookmarks.push(b);
            }
        }
        let added = next.bookmarks.len() - self.cfg.bookmarks.len();
        if added > 0 {
            next.save()?;
            self.cfg = next;
            self.home(Page::Local);
            self.group.clear();
            self.search.clear();
            self.reset_scroll = true;
            self.notify(format!("已从 Sourcetree 导入 {added} 个仓库"));
        }
        Ok(())
    }
}
