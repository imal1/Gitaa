//! Standard Git Flow operations using Git itself, including the AVH bugfix prefix.
use super::{
    commands::{Force, PushBranch, branch_name, operand, push},
    repo::{RefKind, Snapshot},
};
use crate::{Result, runner::Job};

pub const TYPES: [&str; 5] = ["feature", "release", "hotfix", "support", "bugfix"];

pub struct Flow<'a> {
    pub family: &'a str,
    pub name: &'a str,
    pub start: &'a str,
    pub remote: &'a str,
    pub keep: bool,
    pub skip_tag: bool,
    pub sign: bool,
}
pub fn prefix(s: &Snapshot, family: &str) -> String {
    s.flow.get(&format!("prefix.{family}")).cloned().unwrap_or_else(|| format!("{family}/"))
}
impl Flow<'_> {
    pub fn jobs(&self, s: &Snapshot, op: usize) -> Result<Vec<Job>> {
        if !TYPES.contains(&self.family) {
            return Err("工作流类型不存在。".into());
        }
        let local = |name: &str| -> Result<String> {
            let branch = branch_name(name)?;
            if s.at(RefKind::Local, branch).is_none() {
                return Err(format!("缺少本地分支 {branch}。请先检查工作流设置。"));
            }
            Ok(branch.to_string())
        };
        let prefix = prefix(s, self.family);
        branch_name(&format!("{prefix}1"))?;
        if op == 5 {
            return Ok(vec![Job::git([
                "branch",
                "--no-color",
                "--all",
                "--verbose",
                "--list",
                "--",
                &format!("{prefix}*"),
                &format!("remotes/*/{prefix}*"),
            ])]);
        }
        let name = branch_name(self.name)?;
        let source = format!("{prefix}{name}");
        branch_name(&source)?;
        let production = s.flow.get("branch.master").ok_or("请先初始化生产分支。")?;
        let develop = s.flow.get("branch.develop").ok_or("请先初始化开发分支。")?;
        if production == develop || source == *production || source == *develop {
            return Err("工作分支、生产分支和开发分支必须互不相同。".into());
        }
        let qualified = format!("refs/heads/{source}");
        let mut jobs = vec![];
        if matches!(op, 1 | 2 | 4 | 6)
            && (!s.operation.is_empty() || s.files.iter().any(|f| !f.untracked()))
        {
            return Err("请先结束未完成的操作并提交或贮藏已跟踪文件的更改。".into());
        }
        match op {
            1 => {
                let base = if !self.start.is_empty() {
                    operand(self.start)?.to_owned()
                } else {
                    let branch =
                        if matches!(self.family, "hotfix" | "support") { production } else { develop };
                    format!("refs/heads/{}", local(branch)?)
                };
                jobs.push(Job::git(["switch", "--no-track", "-c", &source, &base]));
            }
            2 => {
                local(&source)?;
                let release = matches!(self.family, "release" | "hotfix");
                let mut targets = vec![];
                if release {
                    targets.push(local(production)?)
                }
                if self.family == "support" {
                    if self.start.is_empty() {
                        return Err(
                            "支持分支通常长期保留。如要完成，请在起点栏明确填写合并到的本地分支。"
                                .into(),
                        );
                    }
                    if self.start == source {
                        return Err("不能将工作分支合并到自身。".into());
                    }
                    targets.push(local(self.start)?)
                } else {
                    targets.push(local(develop)?)
                }
                for (i, to) in targets.iter().enumerate() {
                    jobs.push(Job::git(["switch", "--no-guess", "--", to]));
                    let mut merge = Job::git(["merge", "--no-ff", "--no-edit"]);
                    if self.sign {
                        merge = merge.arg("-S")
                    }
                    jobs.push(merge.arg(&qualified));
                    if i == 0 && release && !self.skip_tag {
                        let tag = format!(
                            "{}{name}",
                            s.flow.get("prefix.versiontag").map_or("", String::as_str)
                        );
                        branch_name(&tag)?;
                        if s.at(RefKind::Tag, &tag).is_some() {
                            return Err(format!("标签 {tag} 已存在。没有修改分支。"));
                        }
                        jobs.push(Job::git([
                            "tag",
                            if self.sign { "-s" } else { "-a" },
                            "-m",
                            &format!("{} {name}", self.family),
                            "--",
                            &tag,
                            "HEAD",
                        ]));
                    }
                }
                if !self.keep {
                    jobs.push(Job::git(["branch", "-d", "--", &source]))
                }
            }
            3 | 4 | 6 => {
                let remote = operand(self.remote)?;
                if !s.remotes.iter().any(|(n, _)| n == remote) {
                    return Err("请先添加远程仓库。".into());
                }
                if op == 3 {
                    let from = local(&source)?;
                    return push(
                        remote,
                        &[PushBranch { from, to: source, track: true }],
                        false,
                        Force::Off,
                    );
                }
                if op == 4 {
                    if s.at(RefKind::Local, &source).is_some() {
                        return Err(format!("本地分支 {source} 已存在，请使用侧栏设置跟踪。"));
                    }
                    let tracking = format!("refs/remotes/{remote}/{source}");
                    jobs.push(Job::git(["fetch", "--", remote, &format!("{qualified}:{tracking}")]));
                    jobs.push(Job::git(["switch", "-c", &source, "--track", &tracking]));
                } else {
                    jobs.push(Job::git(["switch", "--no-guess", "--", &local(&source)?]));
                    jobs.push(Job::git(["pull", "--ff-only", "--", remote, &qualified]));
                }
            }
            _ => return Err("请选择 Git Flow 操作。".into()),
        }
        Ok(jobs)
    }
}
