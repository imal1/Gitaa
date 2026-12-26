use super::{
    app::{App, Page},
    credentials,
    dialog::Dialog,
    hosting::{self, SERVICES},
    native::*,
    oauth::{self, Binding},
    tasks::{Payload, Slot},
};
use gitaa::{Result, config::Account, vcs::commands::branch_name};

fn default_server(provider: &str) -> &'static str {
    match provider {
        "GitLab" => "https://gitlab.com",
        "GitHub" => "https://github.com",
        "Azure DevOps" => "https://dev.azure.com/",
        "Bitbucket Cloud" => "https://bitbucket.org",
        _ => "https://",
    }
}
fn auth_url(a: &Account) -> String {
    match a.provider.as_str() {
        "Bitbucket Cloud" => "https://id.atlassian.com/manage-profile/security/api-tokens".into(),
        "GitLab" => format!("{}/-/user_settings/personal_access_tokens", a.server),
        "Azure DevOps" => format!("{}/_usersSettings/tokens", a.server),
        "Bitbucket Server" => format!("{}/plugins/servlet/access-tokens/manage", a.server),
        _ => format!("{}/settings/tokens", a.server),
    }
}
fn validate_account(a: &Account) -> Result<()> {
    hosting::base(a)?;
    if a.user.is_empty()
        || a.user.contains(['\r', '\n', '\0', ':'])
        || a.scope.contains(['\r', '\n', '\0'])
    {
        return Err("账户名或组织字段无效".into());
    }
    if !a.scope.is_empty()
        && (!a.scope.split('/').all(hosting::safe_part)
            || a.provider != "GitLab" && a.scope.contains('/'))
    {
        return Err("组织或项目名称无效".into());
    }

    if a.provider == "Azure DevOps" && a.server == "https://dev.azure.com" {
        return Err("请在服务地址中附加组织名。".into());
    }
    Ok(())
}
impl App {
    pub fn services(&mut self, cmd: &str) -> Result<()> {
        self.services_for(cmd, None)
    }
    pub fn services_for(&mut self, cmd: &str, source: Option<&str>) -> Result<()> {
        if cmd == "accounts" {
            return self.account_settings();
        }
        let remote = if cmd == "newRemote" {
            None
        } else {
            self.repo()?;
            let s = &self.s.snapshot;
            let idx = s.remotes.iter().position(|(n, _)| n == s.remote()).unwrap_or_default();
            if s.remotes.is_empty() {
                return self.sync_action("remotes");
            }
            let i = if s.remotes.len() > 1 {
                let mut d = Dialog::new(self.pal);
                let list = s.remotes.iter().map(|(n, url)| format!("{n}    {url}")).collect::<Vec<_>>();
                d.choose(
                    "remote",
                    "远程仓库",
                    &list.iter().map(String::as_str).collect::<Vec<_>>(),
                    idx,
                );
                if !d.run("选择远程仓库", "继续") {
                    return Ok(());
                }
                d.idx("remote")
            } else {
                idx
            };
            Some(hosting::remote_url(&s.remotes[i].1)?)
        };
        let selected = self
            .cfg
            .bookmarks
            .iter()
            .find(|b| b.root == self.root())
            .map(|b| b.account.as_str())
            .unwrap_or("");
        let matches = self
            .cfg
            .accounts
            .iter()
            .filter(|a| remote.as_ref().is_none_or(|u| a.matches_url(u)))
            .collect::<Vec<_>>();
        let account = matches
            .iter()
            .position(|a| a.id() == selected)
            .unwrap_or_else(|| self.account.min(matches.len().saturating_sub(1)));
        if let Some(u) = &remote
            && matches!(cmd, "web" | "prs")
        {
            let a = matches.get(account).copied();
            let mut web = hosting::website(a, u);
            if cmd == "prs" {
                web.push_str(match (a.map(|a| a.provider.as_str()), u.host_str()) {
                    (Some("GitLab"), _) | (_, Some("gitlab.com")) => "/-/merge_requests",
                    (Some("Bitbucket Cloud" | "Bitbucket Server"), _) | (_, Some("bitbucket.org")) => {
                        "/pull-requests"
                    }
                    (Some("Azure DevOps"), _) | (_, Some("dev.azure.com")) => "/pullrequests",
                    _ => "/pulls",
                });
            }
            open_url(&web);
            return Ok(());
        }
        if matches.is_empty() {
            if !confirm("需要托管账户", "请先为此服务添加包含仓库权限的账户。", "添加账户")
            {
                return Ok(());
            }
            return self.account_settings();
        }
        let labels = matches.iter().map(|a| a.id()).collect::<Vec<_>>();
        let mut d = Dialog::wide(self.pal, 680.);
        d.choose(
            "account",
            "托管账户",
            &labels.iter().map(String::as_str).collect::<Vec<_>>(),
            account,
        );
        if let Some(url) = remote {
            let s = &self.s.snapshot;
            d.note(url.as_str());
            let source = source.unwrap_or(&s.branch);
            d.field("from", "源分支", source);
            let target = ["main", "master", "develop"]
                .into_iter()
                .find(|n| {
                    *n != source
                        && s.refs.iter().any(|r| r.name == *n || r.name.ends_with(&format!("/{n}")))
                })
                .unwrap_or("main");
            d.field("to", "目标分支", target);
            d.field(
                "title",
                "标题",
                &self.s.selected_commit().map(|c| c.description).unwrap_or_default(),
            );
            d.long_text("body", "描述", "", 145., false);
            d.note("源分支应已推送到此远程仓库，创建请求不会自动推送本地提交。");
            if !d.run("创建拉取请求", "创建") {
                return Ok(());
            }
            let a = matches[d.idx("account")].clone();
            let path = hosting::repo_path(&a, &url)?;
            let (source, dest) = (d.required("from")?, d.required("to")?);
            if source == dest {
                return Err("源分支和目标分支不能相同。".into());
            }
            let (path, params) = hosting::pull_request(
                &a,
                &path,
                branch_name(&source)?,
                branch_name(&dest)?,
                &d.required("title")?,
                &d.body("body"),
            )?;
            self.tasks.submit(Slot::Write, "创建拉取请求", self.runner(), move |r| {
                let value = hosting::api(r, &a, &path, Some(params))?;
                Ok(Payload::OpenUrl(hosting::browser_link(&a, &value, Some(&url))?))
            })
        } else {
            d.field("name", "仓库名", "");
            d.field("target", "组织 / 组 / 项目", &self.browse_scope(matches[account]));
            d.note("此字段决定仓库归属。更换账户时请确认组织或项目。");
            d.field("desc", "描述", "");
            d.tick("private", "创建为私有仓库", true);
            d.note("仓库将创建在所选账户或其组织中。Azure DevOps 使用项目的访问权限。");
            if !d.run("创建远程仓库", "创建") {
                return Ok(());
            }
            let a = matches[d.idx("account")].clone();
            let name = d.required("name")?;
            let desc = d.val("desc");
            let private = d.on("private");
            let mut destination = a.clone();
            destination.scope = d.val("target");
            hosting::validate_scope(&a, &destination.scope)?;
            if !private && !confirm("创建公开仓库？", &format!("外部用户可能可以访问 {name}。"), "创建")
            {
                return Ok(());
            }
            self.tasks.submit(Slot::Write, "创建远程仓库", self.runner(), move |r| {
                let group = if a.provider == "GitLab" && !destination.scope.is_empty() {
                    hosting::api(r, &a, &format!("/groups/{}", hosting::enc(&destination.scope)), None)?
                        ["id"]
                        .as_u64()
                } else {
                    None
                };
                let (path, body) = hosting::create_repo(&destination, &name, &desc, private, group)?;
                let value = hosting::api(r, &a, &path, Some(body))?;
                Ok(Payload::OpenUrl(hosting::browser_link(&a, &value, None)?))
            })
        }
    }
    fn account_settings(&mut self) -> Result<()> {
        if !self.config_valid {
            return Err("请先修复设置文件，再修改账户。".into());
        }
        let mut editing = None;
        let mut d = Dialog::wide(self.pal, 660.);
        let accounts = &self.cfg.accounts;
        let ids = accounts.iter().map(Account::id).collect::<Vec<_>>();
        if !accounts.is_empty() {
            d.choose(
                "account",
                "已有账户",
                &ids.iter().map(String::as_str).collect::<Vec<_>>(),
                self.account.min(ids.len() - 1),
            );
            d.choose(
                "action",
                "操作",
                &["添加新账户", "编辑或更新令牌", "验证并浏览仓库", "打开令牌管理页面", "移除账户"],
                0,
            );
        }
        d.choose("provider", "添加到", &SERVICES, 0);
        d.note("GitLab 支持自托管服务。Azure DevOps 支持组织和服务器集合 URL。");
        if !d.run("托管账户", "继续") {
            return Ok(());
        }
        let idx = d.idx("account");
        let mut a = Account::default();
        match d.idx("action") {
            0 => {
                a.provider = d.choice("provider")?;
                a.server = default_server(&a.provider).into();
            }
            1 => {
                a = accounts[idx].clone();
                editing = Some(idx)
            }
            2 => {
                if idx != self.account || self.page != Page::Remote {
                    self.search.clear();
                }
                self.account = idx;
                self.home(Page::Remote);
                return self.load_hosted();
            }
            3 => {
                hosting::base(&accounts[idx])?;
                open_url(&auth_url(&accounts[idx]));
                return Ok(());
            }
            _ => {
                if !confirm(
                    "移除托管账户？",
                    &format!("{}\n将删除 Gitaa 存入钥匙串的访问令牌。", ids[idx]),
                    "移除",
                ) {
                    return Ok(());
                }
                let mut next = self.cfg.clone();
                let old = next.accounts.remove(idx);
                for b in &mut next.bookmarks {
                    if b.account == old.id() {
                        b.account.clear()
                    }
                }
                next.save()?;
                if let Err(e) = credentials::update(&old, None) {
                    self.cfg.save()?;
                    return Err(e);
                }
                self.browsing.remove(&old.id());
                if self.account == idx {
                    self.account = idx.min(next.accounts.len().saturating_sub(1));
                    if self.page == Page::Remote {
                        self.search.clear();
                    }
                } else if self.account > idx {
                    self.account -= 1;
                }
                self.cfg = next;
                self.needs_redraw = true;
                if self.page == Page::Remote {
                    self.load_hosted()?
                }
                return Ok(());
            }
        }
        let mut form = Dialog::wide(self.pal, 660.);
        form.heading(&a.provider);
        form.field("server", "HTTPS 服务地址", &a.server);
        form.field(
            "user",
            if a.provider == "Bitbucket Cloud" { "Atlassian 邮箱" } else { "用户名" },
            &a.user,
        );
        let scope = match a.provider.as_str() {
            "Bitbucket Cloud" => "工作区 ID",
            "Azure DevOps" => "项目名称",
            "Bitbucket Server" => "项目键",
            "GitLab" => "组路径（可选）",
            _ => "组织（可选）",
        };
        form.field("scope", scope, &a.scope);
        form.note("可留空，稍后从远程仓库页面选择组织、工作区或项目。");
        form.choose(
            "method",
            "身份验证",
            &["个人访问令牌", "浏览器授权（OAuth 2.0）"],
            usize::from(!a.oauth_client.is_empty()),
        );
        form.secret("token", "个人访问令牌");
        form.note("访问令牌保存在登录钥匙串中。请授予所需的仓库和拉取请求权限。");
        if editing.is_some() {
            form.note("账户、服务和范围不变时可留空令牌以保留现有授权。")
        }
        form.tick("visit", "打开令牌管理页面后返回填写", false);
        if self.repo.is_some() {
            form.tick("assign", "在当前仓库使用此账户", false)
        }
        loop {
            if !form.run("账户授权", "保存") {
                return Ok(());
            }
            a.server = form.required("server")?.trim_end_matches('/').into();
            a.user = form.val("user");
            a.scope = form.val("scope");
            if form.on("visit") {
                hosting::base(&a)?;
                open_url(&auth_url(&a));
                form.reset_toggle("visit");
                continue;
            }
            break;
        }
        validate_account(&a)?;
        let previous = editing.map(|idx| ids[idx].clone());
        let assign = form.on("assign").then(|| self.root());
        if form.idx("method") == 1 {
            let mut wizard = Dialog::wide(self.pal, 640.);
            wizard.heading(&format!("{} · 浏览器授权", a.provider));
            wizard.note("请使用你在此服务注册的 OAuth 客户端，将以下地址登记为回调 URL。");
            wizard.field("callback", "回调 URL", oauth::CALLBACK);
            wizard.field("client", "客户端 ID", &a.oauth_client);
            wizard.secret("secret", "客户端密钥");
            wizard.field(
                "scope",
                "授权范围",
                if a.oauth_scope.is_empty() { oauth::scopes(&a.provider) } else { &a.oauth_scope },
            );
            wizard.note(
                "GitLab 和 Microsoft Entra 公共客户端可留空密钥。Bitbucket Cloud 由应用控制权限。",
            );
            if !wizard.run("OAuth 2.0 授权", "打开浏览器") {
                return Ok(());
            }
            if wizard.val("callback") != oauth::CALLBACK {
                return Err(format!("请登记固定的本机回调地址 {}", oauth::CALLBACK));
            }
            a.oauth_client = wizard.required("client")?;
            a.oauth_scope = wizard.val("scope");
            if ids.iter().enumerate().any(|(i, id)| *id == a.id() && Some(i) != editing) {
                return Err("账户已存在，请选中它并重新授权。".into());
            }
            let pending = oauth::Pending::begin(&a, wizard.val("secret"))?;
            let url = pending.url.to_string();
            self.tasks.submit(Slot::Auth, "正等待浏览器授权", self.runner(), move |r| {
                let secret = pending.exchange(r, &a)?;
                Ok(Payload::Authorized(Box::new(Binding { account: a, previous, assign, secret })))
            })?;
            open_url(&url);
            self.notify("请在浏览器中完成授权。切换仓库或取消任务将中止授权。");
            return Ok(());
        }
        a.oauth_client.clear();
        a.oauth_scope.clear();
        self.save_account(Binding { account: a, previous, assign, secret: form.val("token") })
    }
    pub fn save_account(&mut self, binding: Binding) -> Result<()> {
        let Binding { account: a, previous, assign, secret: password } = binding;
        let ids = self.cfg.accounts.iter().map(Account::id).collect::<Vec<_>>();
        let editing = previous.as_ref().and_then(|old| ids.iter().position(|id| id == old));
        if previous.is_some() && editing.is_none() {
            return Err("原账户已变更，请重新授权。".into());
        }
        let key = a.id();
        if ids.iter().enumerate().any(|(i, id)| *id == key && Some(i) != editing) {
            return Err("账户已存在，请选择编辑或更新令牌。".into());
        }
        let changed = editing.is_some_and(|i| ids[i] != key);
        if password.is_empty() && (editing.is_none() || changed) {
            return Err("请提供访问令牌。".into());
        }
        let mut next = self.cfg.clone();
        let new_index = editing.unwrap_or(next.accounts.len());
        if let Some(i) = editing {
            next.accounts[i] = a.clone();
            if changed {
                for b in &mut next.bookmarks {
                    if b.account == ids[i] {
                        b.account = key.clone()
                    }
                }
            }
        } else {
            next.accounts.push(a.clone());
        }
        if let Some(target) = assign {
            next.bookmark(&target).account = key;
        }
        if !password.is_empty() {
            credentials::update(&a, Some(&password))?
        }
        if let Err(e) = next.save() {
            if editing.is_none() || changed {
                let _ = credentials::update(&a, None);
            }
            return Err(e);
        }
        let old = editing.filter(|_| changed).map(|i| self.cfg.accounts[i].clone());
        if self.page == Page::Remote && (new_index != self.account || editing.is_none() || changed) {
            self.search.clear();
        }
        self.cfg = next;
        self.account = new_index;
        self.needs_redraw = true;
        if let Some(old) = old {
            self.browsing.remove(&old.id());
            credentials::update(&old, None)?
        }
        if self.page == Page::Remote {
            self.load_hosted()?
        }
        self.notify("已保存托管账户");
        Ok(())
    }
}

impl App {
    pub fn browse_scope(&self, account: &Account) -> String {
        self.browsing.get(&account.id()).unwrap_or(&account.scope).clone()
    }
    pub fn load_scopes(&mut self) -> Result<()> {
        let Some(a) = self.cfg.accounts.get(self.account).cloned() else {
            return self.services("accounts");
        };
        self.tasks.submit(Slot::Host, "读取可用组织与项目", self.runner(), move |r| {
            Ok(Payload::Scopes(a.id(), hosting::scopes(r, &a)?))
        })
    }
    pub fn select_scope(&mut self, mut names: Vec<String>) -> Result<()> {
        let Some(account) = self.cfg.accounts.get(self.account) else { return Ok(()) };
        let current = self.browse_scope(account);
        if !current.is_empty() && !names.contains(&current) {
            names.push(current.clone())
        }
        if !account.scope.is_empty() && !names.contains(&account.scope) {
            names.push(account.scope.clone())
        }
        let all = !hosting::requires_scope(account);
        let mut d = Dialog::wide(self.pal, 620.);
        d.note(&account.id());
        if all {
            names.insert(0, "我有权限的仓库".into())
        }
        if !names.is_empty() {
            d.choose(
                "pick",
                hosting::scope_label(account),
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
                names.iter().position(|s| s == &current).unwrap_or(0),
            )
        }
        d.field("scope", "手动填写（优先）", "");
        d.note("更换浏览范围会刷新列表，保留已保存的账户和授权。");
        if !d.run("浏览组织与项目", "浏览") {
            return Ok(());
        }
        let selected = if !d.val("scope").is_empty() {
            d.val("scope")
        } else if all && d.idx("pick") == 0 {
            String::new()
        } else {
            d.choice("pick")?
        };
        hosting::validate_scope(account, &selected)?;
        self.browsing.insert(account.id(), selected);
        self.search.clear();
        self.needs_redraw = true;
        self.load_hosted()
    }
}
