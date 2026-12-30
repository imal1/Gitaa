use super::{native::*, target};
use gitaa::config::Config;
use objc2::{
    class, msg_send,
    rc::Allocated,
    runtime::{AnyObject, Sel},
    sel,
};
fn make(title: &str) -> Obj {
    let m: Obj = unsafe {
        let a: Allocated<AnyObject> = msg_send![class!(NSMenu), alloc];
        msg_send![a,initWithTitle:&*ns(title)]
    };
    set!(m,setAutoenablesItems:false);
    m
}
pub(super) fn item(menu: &Obj, title: &str, id: &str, key: &str) -> Obj {
    if title == "-" {
        let s: Obj = unsafe { msg_send![class!(NSMenuItem), separatorItem] };
        set!(menu,addItem:&*s);
        return s;
    }
    let action: Option<Sel> = match id {
        "paste" => Some(sel!(paste:)),
        "copy" => Some(sel!(copy:)),
        "cut" => Some(sel!(cut:)),
        "selectAll" => Some(sel!(selectAll:)),
        "undo" => Some(sel!(undo:)),
        "redo" => Some(sel!(redo:)),
        "hide" => Some(sel!(hide:)),
        "minimize" => Some(sel!(performMiniaturize:)),
        "fullscreen" => Some(sel!(toggleFullScreen:)),
        "" => None,
        _ => Some(sel!(fire:)),
    };
    // AppKit compares printable letter equivalents by case when dispatching
    // key events. An uppercase key is the shifted equivalent.
    let raw = key.trim_start_matches(['+', '^', '~']);
    let shifted = key.starts_with('+') && raw.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
    let keyval = if shifted { raw.to_ascii_uppercase() } else { raw.to_owned() };
    let i: Obj = unsafe {
        let a: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
        msg_send![a,initWithTitle:&*ns(title),action:action,keyEquivalent:&*ns(&keyval)]
    };
    let mut mask = 1usize << 20;
    if key.starts_with('+') && !shifted {
        mask |= 1usize << 17;
    }
    if key.starts_with('^') {
        mask = 1usize << 18;
    }
    if key.starts_with('~') {
        mask |= 1usize << 19;
    }
    if !key.is_empty() {
        set!(i,setKeyEquivalentModifierMask:mask)
    }
    if !id.is_empty() {
        i.set_id(id)
    }
    if action == Some(sel!(fire:)) {
        set!(i,setTarget:&*target())
    }
    set!(menu,addItem:&*i);
    i
}
fn submenu(menu: &Obj, title: &str) -> Obj {
    let parent = item(menu, title, "", "");
    let sub = make(title);
    set!(sub,setAutoenablesItems:true);
    set!(parent,setSubmenu:&*sub);
    sub
}
fn fill(m: &Obj, entries: &[(&str, &str, &str)]) {
    for &(label, cmd, key) in entries {
        item(m, label, cmd, key);
    }
}
pub fn replace(menu: &Obj, entries: &[(&str, &str)]) {
    set!(menu, removeAllItems);
    for &(title, id) in entries {
        item(menu, title, id, "");
    }
}
pub fn context(entries: &[(&str, &str)]) -> Obj {
    let m = make("");
    for &(name, cmd) in entries {
        item(&m, name, cmd, "");
    }
    m
}
pub fn popup(m: &Obj, view: &Obj) {
    let _: bool = send!(m,popUpMenuPositioningItem:Option::<&AnyObject>::None,atLocation:pt(0.,view.h()),inView:&**view);
}
pub fn install(cfg: &Config) {
    let main = make("");
    let app = submenu(&main, "Gitaa");
    fill(
        &app,
        &[
            ("关于 Gitaa", "about", ""),
            ("检查更新…", "checkUpdate", ""),
            ("设置…", "settings", ","),
            ("Git 全局设置…", "globalGit", ""),
            ("外部工具…", "tools", ""),
            ("网络设置…", "networkSettings", ""),
            ("命令历史", "commands", "+l"),
            ("-", "", ""),
            ("隐藏 Gitaa", "hide", "h"),
            ("退出 Gitaa", "quit", "q"),
        ],
    );
    let file = submenu(&main, "文件");
    fill(
        &file,
        &[
            ("新建标签页", "home", "t"),
            ("打开仓库…", "open", "o"),
            ("克隆仓库…", "clone", "+o"),
            ("新建仓库…", "create", "n"),
            ("添加工作副本", "add", ""),
            ("从 Sourcetree 导入…", "importSourcetree", ""),
        ],
    );
    let recent = submenu(&file, "打开最近的仓库");
    for p in &cfg.recent {
        item(&recent, &p.display().to_string(), &format!("open_path:{}", p.display()), "");
    }
    item(&file, "关闭标签页", "closeTab", "w");
    fill(
        &submenu(&main, "编辑"),
        &[
            ("撤销", "undo", "z"),
            ("重做", "redo", "+z"),
            ("-", "", ""),
            ("剪切", "cut", "x"),
            ("复制", "copy", "c"),
            ("粘贴", "paste", "v"),
            ("全选", "selectAll", "a"),
            ("复制提交 ID", "copyId", "+c"),
            ("查找提交", "search", "f"),
        ],
    );
    let view = submenu(&main, "显示");
    fill(
        &view,
        &[
            ("文件状态", "status", "1"),
            ("历史记录", "history", "2"),
            ("搜索", "search", "3"),
            ("跳转到提交…", "jump", "j"),
            ("与其他版本比较…", "compareTo", ""),
            ("浏览提交全部文件", "viewTree", ""),
            ("提交统计", "commitInfo", ""),
            ("验证提交签名", "verifyCommit", ""),
            ("刷新", "refresh", "r"),
            ("切换侧边栏", "toggleSidebar", "~s"),
            ("历史记录列宽…", "columnSettings", ""),
            ("上一个标签页", "prevTab", "+["),
            ("下一个标签页", "nextTab", "+]"),
            ("-", "", ""),
            ("跟随系统", "theme:system", ""),
            ("浅色", "theme:light", ""),
            ("深色", "theme:dark", ""),
            ("-", "", ""),
            ("标准玻璃", "glass:standard", ""),
            ("透亮玻璃", "glass:clear", ""),
            ("降低透明度", "glass:solid", ""),
        ],
    );
    let repo = submenu(&main, "仓库");
    fill(
        &repo,
        &[
            ("仓库设置…", "repoSettings", ""),
            ("选择 OpenPGP 签名密钥…", "signingKey", ""),
            ("仓库信息", "repoInfo", ""),
            ("管理远程仓库…", "remotes", ""),
            ("-", "", ""),
            ("提交…", "prepareCommit", "k"),
            ("提交当前更改", "commit", "\r"),
            ("推送…", "push", "p"),
            ("拉取…", "pull", "+p"),
            ("抓取…", "fetch", "+f"),
            ("检出 / 更新…", "checkout", ""),
            ("分支…", "branch", "b"),
            ("合并…", "merge", "+m"),
            ("标签…", "tag", ""),
            ("贮藏…", "stash", "+s"),
            ("变基…", "rebase", ""),
            ("交互式变基…", "interactive", ""),
            ("重置到提交…", "reset", ""),
            ("继续操作", "continue", ""),
            ("跳过当前提交", "skip", ""),
            ("终止操作", "abort", ""),
        ],
    );
    fill(
        &submenu(&main, "操作"),
        &[
            ("在 Finder 中显示", "finder", ""),
            ("打开终端", "terminal", ""),
            ("打开文件", "openFile", ""),
            ("快速查看", "quick", ""),
            ("外部差异工具", "externalDiff", ""),
            ("-", "", ""),
            ("切换暂存状态", "toggleStage", "s"),
            ("暂存所选", "stage", ""),
            ("取消暂存", "unstage", ""),
            ("处理所选差异行", "applyLines", ""),
            ("处理整个差异块", "applyHunk", ""),
            ("丢弃所选更改…", "discard", ""),
            ("忽略…", "ignore", ""),
            ("停止跟踪…", "untrack", ""),
            ("解决冲突…", "resolve", ""),
            ("重新打开冲突…", "reopenConflict", ""),
            ("打开外部合并工具…", "externalMerge", "d"),
            ("文件历史", "fileLog", ""),
            ("逐行追溯", "blame", ""),
            ("创建补丁…", "createPatch", ""),
            ("应用补丁…", "applyPatch", ""),
        ],
    );
    let tools = submenu(&main, "工具");
    fill(
        &tools,
        &[
            ("Git Flow…", "flow", ""),
            ("Git LFS…", "lfs", ""),
            ("子模块…", "submodule", ""),
            ("子树…", "subtree", ""),
            ("工作树…", "worktree", ""),
            ("归档…", "archive", ""),
            ("二分查找…", "bisect", ""),
            ("Mercurial…", "hg", ""),
            ("-", "", ""),
            ("托管账户…", "accounts", ""),
            ("创建远程仓库…", "newRemote", ""),
            ("创建拉取请求…", "pr", ""),
            ("查看拉取请求…", "prs", ""),
            ("打开远程网站", "web", ""),
            ("SSH 密钥…", "ssh", ""),
            ("自定义操作…", "custom", ""),
        ],
    );
    for (i, a) in cfg.actions.iter().enumerate() {
        item(&tools, &a.name, &format!("run:{i}"), &a.shortcut);
    }
    fill(&submenu(&main, "窗口"), &[("最小化", "minimize", "m"), ("切换全屏", "fullscreen", "")]);
    fill(
        &submenu(&main, "帮助"),
        &[
            ("使用帮助", "help", ""),
            ("Git 文档", "gitDocs", ""),
            ("诊断外部工具", "diagnose", ""),
            ("安装外部工具…", "installGuide", ""),
        ],
    );
    let a: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    set!(a,setMainMenu:&*main)
}

use super::app::{App, Page};
impl App {
    /// Only menu items go through AppKit validation. Commands coming from the
    /// toolbar, a contextual menu or a shortcut also check their inputs.
    pub fn enabled(&self, key: &str) -> bool {
        let cmd = key.split_once(':').map_or(key, |v| v.0);
        match cmd {
            "" | "about" | "quit" | "home" | "open" | "clone" | "add" | "create" | "open_path"
            | "importSourcetree" | "settings" | "globalGit" | "networkSettings" | "tools"
            | "commands" | "help" | "gitDocs" | "diagnose" | "installGuide" | "theme" | "glass"
            | "appearance" | "checkUpdate" | "showUpdate" | "accounts" | "newRemote" | "custom"
            | "ssh" => {
                return true;
            }
            "copy" => return self.copy_selection().is_some(),
            "refresh" => return self.repo.is_some() || self.page == Page::Remote,
            "closeTab" => return !self.cfg.open.is_empty(),
            "prevTab" | "nextTab" => return self.cfg.open.len() + usize::from(self.new_tab) > 1,
            _ => {}
        }
        let Some(repo) = self.repo.as_ref() else { return false };
        let s = &self.s;
        let ready = s.initialized;
        let editable = ready && !self.tasks.busy(&repo.root);
        let working = editable && !repo.bare;
        let work_page = self.page == Page::Status || s.work_row;
        let picked = s.file.as_ref();
        let conflicted = s.snapshot.files.iter().any(|f| f.conflict);
        match cmd {
            "copyId" | "compareTo" | "commitInfo" | "viewTree" => {
                s.inspecting() && s.selected_commit().is_some()
            }
            "verifyCommit" => s.inspecting() && s.revision.len() == 1 && s.selected_commit().is_some(),
            "status" | "prepareCommit" => !repo.bare,
            "search" | "history" | "columnSettings" | "toggleSidebar" | "expand" | "finder"
            | "terminal" => true,
            "web" | "pr" | "prs" => {
                ready && (!s.snapshot.remotes.is_empty() || !self.cfg.accounts.is_empty())
            }
            "repoInfo" | "jump" => ready,
            "quick" => picked.is_some(),
            "openFile" => !repo.bare && picked.is_some_and(|f| repo.root.join(&f.path).exists()),
            "fileLog" => picked.is_some(),
            "blame" => picked.is_some() && !s.patch.binary,
            "stage" | "unstage" => {
                working
                    && work_page
                    && self
                        .chosen_files(if cmd == "stage" { "pending" } else { "staged" }, false)
                        .iter()
                        .any(|f| !f.whole())
            }
            "toggleStage" => working && work_page && picked.is_some_and(|f| !f.whole()),
            "applyLines" | "applyHunk" => self.can_patch() && !self.layout.selected("diff").is_empty(),
            "discard" => working && work_page && picked.is_some_and(|f| !f.whole()),
            "ignore" => working && work_page && picked.is_some_and(|f| f.work == '?'),
            "untrack" => working && work_page && picked.is_some_and(|f| !f.untracked() && !f.conflict),
            "resolve" | "externalMerge" => working && conflicted,
            "reopenConflict" => working && !s.snapshot.resolved.is_empty(),
            "externalDiff" => !repo.bare && picked.is_some(),
            "continue" | "abort" => working && !s.snapshot.operation.is_empty(),
            "skip" => {
                working
                    && (s.snapshot.operation == "bisect"
                        || repo.is_git()
                            && matches!(
                                s.snapshot.operation.as_str(),
                                "cherry-pick" | "revert" | "rebase" | "am"
                            ))
            }
            "hg" => working && !repo.is_git(),
            "worktree" => editable && repo.is_git(),
            "signingKey" => working && repo.is_git(),
            "submodule" | "subtree" | "lfs" => working && repo.is_git(),
            "commit" | "pull" | "checkout" | "merge" | "rebase" | "interactive" | "reset"
            | "applyPatch" | "flow" | "bisect" => working,
            "stash" => working && (s.changed() || !repo.is_git()),
            _ => editable,
        }
    }
    /// The application delegate is the last stop in the responder chain.
    /// Native text views and field editors handle their own Cmd-C.
    pub fn copy_selection(&self) -> Option<String> {
        let focus: Option<Obj> = send!(self.window, firstResponder);
        let focus = focus?;
        let (key, table) =
            self.layout.tables.iter().find(|(_, table)| std::ptr::eq(&*focus, &*table.view))?;
        let ids = table.selected();
        if ids.is_empty() {
            return None;
        }
        let values = match key.as_str() {
            "log" => self.s.revision.clone(),
            "diff" => {
                self.diff_selection().into_iter().map(|i| self.s.patch.text(i).to_string()).collect()
            }
            "nav" => ids.iter().filter_map(|&i| self.nav.get(i)).map(|v| v.title.clone()).collect(),
            "annotation" => ids
                .iter()
                .filter_map(|&i| self.s.annotations.as_ref()?.get(i))
                .map(|l| l.code.clone())
                .collect(),
            "bookmarks" => ids
                .iter()
                .filter_map(|&i| {
                    let idx = *self.bookmark_ids.get(i)?;
                    if self.page == Page::Local {
                        Some(self.cfg.bookmarks.get(idx)?.root.display().to_string())
                    } else {
                        Some(self.hosted.get(idx)?.1.clone())
                    }
                })
                .collect(),
            _ => self
                .chosen_files(key, false)
                .iter()
                .map(|f| f.path.to_string_lossy().into_owned())
                .collect(),
        };
        (!values.is_empty()).then(|| values.join("\n"))
    }
}
