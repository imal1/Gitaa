use super::{
    app::*,
    art::*,
    commands::{ask, one},
    dialog::Dialog,
    native::*,
};
use gitaa::{
    Result,
    runner::Job,
    vcs::{
        commands::{self, Force, PushBranch, branch_name, operand},
        repo::RefKind,
    },
};
impl App {
    pub fn sync_action(&mut self, cmd: &str) -> Result<()> {
        self.sync_for(cmd, None, None)
    }
    pub fn sync_for(&mut self, cmd: &str, requested: Option<&str>, source: Option<&str>) -> Result<()> {
        let repo = self.repo()?;
        if cmd == "remotes" {
            return self.edit_remotes(requested);
        }
        let s = &self.s.snapshot;
        if s.remotes.is_empty() {
            return self.edit_remotes(requested);
        }
        let mut p = self.pal;
        let push = cmd == "push" && repo.is_git();
        if push && !p.dark {
            p.bar = 0xf0f0f0
        }
        let mut d = Dialog::wide(p, if push { 800. } else { 550. });
        let mut names = s.remotes.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>();
        let remote = requested
            .unwrap_or_else(|| if repo.is_git() { s.remote() } else { s.hg_path(cmd == "push") });
        let idx = names.iter().position(|n| *n == remote).unwrap_or(0);
        let title = |what: &str| format!("{} · {}", what, self.cfg.title(&repo.root));
        if !repo.is_git() {
            d.choose("remote", "远程路径", &names, idx);
            d.field("revision", "指定修订（可选）", "");
            if cmd == "push" {
                d.tick("new", "允许创建新的远程分支", false);
                d.tick("force", "强制推送", false);
            } else {
                d.tick("update", "拉取后更新工作目录", cmd == "pull");
            }
            let label = if cmd == "push" { "推送" } else { "拉取" };
            if !d.run(&title(label), label) {
                return Ok(());
            }
            let mut j = Job::hg([if cmd == "push" { "push" } else { "pull" }]);
            if d.on("update") {
                j = j.arg("--update")
            }
            if !d.val("revision").is_empty() {
                j = j.args(["--rev", &d.val("revision")])
            }
            if d.on("new") {
                j = j.arg("--new-branch")
            }
            if d.on("force") {
                if !confirm("强制推送？", "远程仓库可能出现多个头。", "强制推送") {
                    return Ok(());
                }
                j = j.arg("--force")
            }
            return self.write(label, vec![j.args(["--", &d.choice("remote")?])]);
        }
        if cmd == "push" {
            d.compact_actions();
            let host = d.container();
            text(&host, rect(9., 9., 103., 21.), "推送到仓库", 12., p.fg, false);
            let pick = popup(&host, rect(107., 4., 87., 26.), &names, idx, "dialog.remote");
            let remotes = s
                .remotes
                .iter()
                .map(|(name, addr)| {
                    let targets =
                        s.push_urls.get(name).map_or_else(|| addr.clone(), |urls| urls.join("  ·  "));
                    (name.clone(), targets)
                })
                .collect::<Vec<_>>();
            let url = native_url(&host, &remotes[idx].1, p);
            d.at("pushURL".into(), url.clone());
            d.at("remote".into(), pick.clone());
            let border = if p.dark { p.line } else { 0xa0a0a0 };
            line(&host, 9., 42., 8., 1., border, 0);
            line(&host, 108., 42., 683., 1., border, 0);
            for x in [9., 790.] {
                line(&host, x, 42., 1., 190., border, 0);
            }
            text(&host, rect(17., 32., 91., 19.), "要推送的分支", 12., p.fg, false);
            d.cursor(52.);
            let branches: Vec<_> = s.refs.iter().filter(|rf| rf.kind == RefKind::Local).collect();
            let area = d.rows(147., 25. + 25. * branches.len() as f64);
            let list: Obj = send!(area, enclosingScrollView);
            list.set_frame(rect(16., 52., 768., 147.));
            list.bg(p.bar);
            let content = 24. + 25. * branches.len() as f64;
            area.set_frame(rect(0., 0., 768., content.max(147.)));
            if content < 147. {
                child(&area, rect(0., content, 768., 147. - content), p.bar, 0);
            }
            for x in [383., 712.] {
                line(&area, x, 0., 1., 24., p.line, 0)
            }
            let choices = s
                .refs
                .iter()
                .filter(|rf| rf.kind == RefKind::Remote)
                .map(|r| r.name.clone())
                .collect::<Vec<_>>();
            let available = remote_names(&choices, remote);
            line(&host, 9., 231., 782., 1., border, 0);
            let mut controls = Vec::new();
            for (x, label) in [(3., "推送"), (57., "本地分支"), (387., "远程分支"), (715., "跟踪")]
            {
                text(
                    &area,
                    rect(x, 4., if x < 700. { 145. } else { 51. }, 21.),
                    label,
                    12.,
                    p.muted,
                    false,
                );
            }
            line(&area, 0., 24., area.w(), 1., p.line, 0);
            for (i, b) in branches.iter().enumerate() {
                let y = 24. + i as f64 * 25.;
                let selected = b.name == s.branch;
                let ok = check(&area, rect(17., y, 39., 24.), "", selected, "dialog.selection");
                set!(ok,setAccessibilityLabel:&*ns(&format!("推送 {}",b.name)));
                d.at(format!("select{i}"), ok.clone());
                text(&area, rect(55., y + 1., 307., 22.), &b.name, 12., p.fg, false);
                let tracking = b.upstream.strip_prefix(&format!("{remote}/"));
                let dest = new_view!(NSComboBox, rect(383., y, 329., 24.));
                set!(dest,setCompletes:true);
                set!(dest,setFont:&*font(12.,false));
                set!(dest,addItemsWithObjectValues:&*available);
                set!(dest,setAccessibilityLabel:&*ns(&format!("{} 的远程分支",b.name)));
                dest.set_value(tracking.unwrap_or(&b.name));
                area.add(&dest);
                let track = check(
                    &area,
                    rect(730., y, 28., 23.),
                    "",
                    tracking.is_some() || b.upstream.is_empty(),
                    "",
                );
                set!(track,setAccessibilityLabel:&*ns(&format!("跟踪 {}",b.name)));
                d.at(format!("dest{i}"), dest.clone());
                d.at(format!("track{i}"), track.clone());
                controls.push((ok, dest, track, b.name.clone(), b.upstream.clone()));
            }
            let all = check(
                &host,
                rect(14., 204., 156., 23.),
                "全选",
                !controls.is_empty() && controls.iter().all(|(ok, ..)| ok.on()),
                "dialog.all",
            );
            d.at("all".into(), all.clone());
            let tags = check(&host, rect(8., 237., 117., 25.), "推送所有标签", false, "");
            d.at("tags".into(), tags);
            d.at(
                "force".into(),
                popup(
                    &host,
                    rect(129., 236., 248., 25.),
                    &["正常推送", "强制推送（检查远程是否已变更）", "强制覆盖"],
                    0,
                    "",
                ),
            );
            d.on_change(move|key|{
                if key=="all"{
                    for (check,..) in &controls{set!(check,setState:isize::from(all.on()))}
                }else if key=="selection"{
                    set!(all,setState:isize::from(!controls.is_empty()&&controls.iter().all(|(ok,..)|ok.on())));
                }else if key=="remote"&&let Some((name,addr))=remotes.get(pick.picked()){
                    url.set_value(addr);url.tip(addr);
                    let available=remote_names(&choices,name);
                    for (_,dest,track,local,up) in &controls{
                        set!(dest,removeAllItems);set!(dest,addItemsWithObjectValues:&*available);
                        let mapping=up.strip_prefix(&format!("{name}/"));
                        dest.set_value(mapping.unwrap_or(local));
                        set!(track,setState:isize::from(mapping.is_some()||up.is_empty()));
                    }
                }
            });
            d.cursor(221.);
            if !d.run(&title("推送"), "推送") {
                return Ok(());
            }
            let remote = d.choice("remote")?;
            let selected = branches
                .iter()
                .enumerate()
                .filter(|(i, _)| d.on(&format!("select{i}")))
                .map(|(i, b)| PushBranch {
                    from: b.name.clone(),
                    to: d.val(&format!("dest{i}")),
                    track: d.on(&format!("track{i}")),
                })
                .collect::<Vec<_>>();
            let force = match d.idx("force") {
                1 => Force::Lease,
                2 => Force::Always,
                _ => Force::Off,
            };
            let jobs = commands::push(&remote, &selected, d.on("tags"), force)?;
            if force != Force::Off {
                let refs = selected
                    .iter()
                    .map(|b| format!("{remote}/{}", b.to))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !confirm(
                    "强制推送？",
                    &format!("可能覆盖下列远程分支中的提交：\n{refs}"),
                    "强制推送",
                ) {
                    return Ok(());
                }
            }
            return self.write("推送", jobs);
        }
        let fetch = cmd == "fetch";
        let title = title(if fetch { "抓取" } else { "拉取" });
        if fetch {
            names.insert(0, "所有远程仓库")
        }
        if fetch {
            d.choose("remote", "远程仓库", &names, if requested.is_some() { idx + 1 } else { 0 });
        } else {
            let root = d.container();
            let pick = popup(&root, rect(148., 9., 390., 28.), &names, idx, "dialog.pullRemote");
            set!(pick,setAccessibilityLabel:&*ns("远程仓库"));
            text(&root, rect(14., 14., 133., 22.), "远程仓库", 12., p.fg, false);
            let addr = text(&root, rect(151., 40., 385., 21.), &s.remotes[idx].1, 11.5, p.muted, false);
            addr.tip(&s.remotes[idx].1);
            set!(addr,setSelectable:true);
            let choices = s
                .refs
                .iter()
                .filter(|rf| rf.kind == RefKind::Remote)
                .map(|rf| rf.name.clone())
                .collect::<Vec<_>>();
            text(&root, rect(14., 71., 133., 22.), "远程分支", 12., p.fg, false);
            let branch = new_view!(NSComboBox, rect(151., 66., 383., 26.));
            set!(branch,setCompletes:true);
            set!(branch,setFont:&*font(12.,false));
            set!(branch,setAccessibilityLabel:&*ns("远程分支"));
            set!(branch,addItemsWithObjectValues:&*remote_names(&choices,remote));
            let current = if s.branch == "(detached)" { String::new() } else { s.branch.clone() };
            branch.set_value(
                source.or_else(|| s.upstream.strip_prefix(&format!("{remote}/"))).unwrap_or(&current),
            );
            root.add(&branch);
            d.at("remote".into(), pick.clone());
            d.at("branch".into(), branch.clone());
            d.at("pullURL".into(), addr.clone());
            let upstream =
                source.map_or_else(|| s.upstream.clone(), |branch| format!("{remote}/{branch}"));
            let remotes = s.remotes.clone();
            d.on_change(move |event| {
                if event == "pullRemote"
                    && let Some((name, url)) = remotes.get(pick.picked())
                {
                    addr.set_value(url);
                    addr.tip(url);
                    set!(branch, removeAllItems);
                    set!(branch,addItemsWithObjectValues:&*remote_names(&choices,name));
                    branch.set_value(upstream.strip_prefix(&format!("{name}/")).unwrap_or(&current));
                }
            });
            d.cursor(100.);
            d.note(&format!("拉取到当前分支    {}", s.branch));
            d.choose(
                "strategy",
                "整合方式",
                &[
                    "合并",
                    "变基",
                    "仅快进",
                    "总是创建合并提交",
                    "合并并在提交前暂停",
                    "变基并保留合并结构",
                ],
                0,
            );
            d.tick("autostash", "自动贮藏并恢复本地更改", false);
        }
        d.choose(
            "tags",
            "标签",
            &["自动跟随", "抓取所有标签", "不抓取标签", "强制更新本地标签"],
            if self.cfg.force_fetch_tags { 3 } else { usize::from(self.cfg.fetch_tags) },
        );
        d.tick("prune", "清理远程已删除的跟踪分支", false);
        d.tick("recursive", "递归抓取子模块", false);
        let action = if fetch { "抓取" } else { "拉取" };
        if !d.run(&title, action) {
            return Ok(());
        }
        let dest = if fetch && d.idx("remote") == 0 { String::new() } else { d.choice("remote")? };
        let branch = if fetch { String::new() } else { d.required("branch")? };
        if d.idx("tags") == 3
            && !confirm("强制更新本地标签？", "同名的本地标签可能被覆盖。", "更新标签")
        {
            return Ok(());
        }
        let pull = (!fetch).then_some((branch.as_str(), d.idx("strategy") + 1, d.on("autostash")));
        let job =
            commands::fetch_or_pull(&dest, pull, d.on("prune"), d.idx("tags"), d.on("recursive"))?;
        self.write(action, vec![job])
    }
    fn edit_remotes(&mut self, requested: Option<&str>) -> Result<()> {
        let repo = self.repo()?;
        let items = &self.s.snapshot.remotes;
        if !repo.is_git() {
            if let Some(values) = ask(
                "管理远程仓库",
                "为当前 Mercurial 仓库添加或更新路径。",
                &[("名称", "default"), ("路径", "")],
                "保存",
                self.pal,
            ) {
                super::browser::validate_remote(&values[1])?;
                self.hg_config("paths", operand(&values[0])?, &values[1])?
            }
            return Ok(());
        }
        let mut d = Dialog::new(self.pal);
        let names = items.iter().map(|(n, url)| format!("{n}  ·  {url}")).collect::<Vec<_>>();
        let idx =
            items.iter().position(|(name, _)| Some(name.as_str()) == requested).unwrap_or_default();
        if !names.is_empty() {
            d.choose(
                "remote",
                "选择远程仓库",
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
                idx,
            );
        }
        d.choose(
            "action",
            "操作",
            if items.is_empty() {
                &["添加"]
            } else {
                &["添加", "修改地址", "重命名", "移除", "设置推送地址", "显示详情"]
            },
            usize::from(requested.is_some() && !items.is_empty()),
        );
        if !d.run("管理远程仓库", "继续") {
            return Ok(());
        }
        let other = items.get(d.idx("remote"));
        let name = other.map(|pair| pair.0.as_str()).unwrap_or("origin");
        let cmd = match d.idx("action") {
            0 => {
                let Some(values) = ask(
                    "添加远程仓库",
                    "",
                    &[("名称", if items.is_empty() { "origin" } else { "" }), ("URL", "")],
                    "添加",
                    self.pal,
                ) else {
                    return Ok(());
                };
                super::browser::validate_remote(&values[1])?;
                Job::git(["remote", "add", branch_name(&values[0])?, &values[1]])
            }
            1 | 4 => {
                let Some(url) =
                    one("修改远程地址", "URL", other.map(|r| r.1.as_str()).unwrap_or(""), self.pal)
                else {
                    return Ok(());
                };
                super::browser::validate_remote(&url)?;
                let mut j = Job::git(["remote", "set-url"]);
                if d.idx("action") == 4 {
                    j = j.arg("--push")
                }
                j.args([name, &url])
            }
            2 => {
                let Some(new) = one("重命名远程仓库", "名称", name, self.pal) else {
                    return Ok(());
                };
                Job::git(["remote", "rename", name, branch_name(&new)?])
            }
            3 => {
                if !confirm(
                    "移除远程仓库？",
                    &format!("移除 {name} 的本地配置和跟踪分支，保留服务器上的仓库。"),
                    "移除",
                ) {
                    return Ok(());
                }
                Job::git(["remote", "remove", name])
            }
            _ => return self.show_job("远程详情", Job::git(["remote", "show", "-n", name])),
        };
        self.write("更新远程配置", vec![cmd])
    }
}

fn native_url(host: &Obj, addr: &str, p: Palette) -> Obj {
    let border = child(host, rect(198., 5., 593., 24.), if p.dark { p.line } else { 0xcacaca }, 0);
    let bg = child(&border, rect(1., 1., 591., 22.), if p.dark { p.paper } else { 0xf8f8f8 }, 0);
    let field = text(&bg, rect(2., 2., 586., 19.), addr, 12., p.muted, false);
    field.tip(addr);
    set!(field,setSelectable:true);
    field
}
fn remote_names(choices: &[String], remote: &str) -> Obj {
    let array: Obj = unsafe { objc2::msg_send![objc2::class!(NSMutableArray), array] };
    let prefix = format!("{remote}/");
    for branch in choices.iter().filter_map(|s| s.strip_prefix(&prefix)) {
        set!(array,addObject:&*ns(branch))
    }
    array
}

impl App {
    pub fn publish_ref(&mut self, rf: &gitaa::vcs::repo::Reference, delete: bool) -> Result<()> {
        let tag = rf.kind == RefKind::Tag;
        if !tag && (delete || rf.kind != RefKind::Local) {
            return Err("请选择一个本地分支或标签。".into());
        }
        let mut d = Dialog::new(self.pal);
        let snap = &self.s.snapshot;
        let names = snap.remotes.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>();
        if names.is_empty() {
            return self.sync_action("remotes");
        }
        let remote = names
            .iter()
            .filter(|n| rf.upstream.starts_with(&format!("{n}/")))
            .max_by_key(|n| n.len())
            .copied()
            .unwrap_or_else(|| snap.remote());
        let name = branch_name(&rf.name)?;
        let title = if delete {
            "删除远程标签"
        } else if tag {
            "推送标签"
        } else {
            "推送此分支"
        };
        d.note(&format!("{}    {}", name, rf.oid));
        d.choose("remote", "远程仓库", &names, names.iter().position(|n| *n == remote).unwrap_or(0));
        if !tag {
            d.field(
                "branch",
                "远程分支",
                rf.upstream.strip_prefix(&format!("{remote}/")).unwrap_or(name),
            );
            d.tick("track", "设置为该分支的上游", rf.upstream.is_empty());
        }
        if delete {
            d.note("删除服务器上的标签，保留本地标签。")
        }
        if !d.run(title, if delete { "继续" } else { "推送" }) {
            return Ok(());
        }
        let dest = d.choice("remote")?;
        operand(&dest)?;
        let jobs = if tag {
            let spec = format!("refs/tags/{name}");
            let refspec = if delete {
                if !confirm(
                    "删除服务器上的标签？",
                    &format!("将删除 {dest} 上的 {spec}，已发布的版本可能无法再通过这个名称获取。"),
                    "删除远程标签",
                ) {
                    return Ok(());
                }
                format!(":{spec}")
            } else {
                format!("{spec}:{spec}")
            };
            vec![Job::git(["push", "--porcelain", "--", &dest, &refspec])]
        } else {
            let b = PushBranch { from: name.into(), to: d.required("branch")?, track: d.on("track") };
            commands::push(&dest, &[b], false, Force::Off)?
        };
        self.write(title, jobs)
    }
}
