use crate::{Result, config::Config};
use std::{
    ffi::{OsStr, OsString},
    io::{Read, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Default, Debug)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub struct Job {
    pub program: String,
    pub args: Vec<OsString>,
    pub input: Vec<u8>,
    pub env: Vec<(String, OsString)>,
    pub allowed: Vec<i32>,
    pub limit: usize,
}
impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.display())
    }
}
impl Job {
    pub fn new(program: &str, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(|v| v.as_ref().to_owned()).collect(),
            input: vec![],
            env: vec![],
            allowed: vec![0],
            limit: 64 * 1024 * 1024,
        }
    }
    pub fn git(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        Self::new("git", args)
    }
    pub fn hg(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        Self::new("hg", args)
    }
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.args.push(arg.as_ref().to_owned());
        self
    }
    pub fn args(mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        self.args.extend(args.into_iter().map(|s| s.as_ref().to_owned()));
        self
    }
    pub fn input(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.input = bytes.into();
        self
    }
    pub fn env(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        self.env.push((key.to_string(), value.as_ref().to_owned()));
        self
    }
    pub fn allow(mut self, code: i32) -> Self {
        self.allowed.push(code);
        self
    }
    pub fn with_limit(mut self, n: usize) -> Self {
        self.limit = n;
        self
    }
    pub fn display(&self) -> String {
        let args = self
            .args
            .iter()
            .map(|a| {
                let s = redact(&a.to_string_lossy());
                if s.contains(char::is_whitespace) { format!("{s:?}") } else { s }
            })
            .collect::<Vec<_>>()
            .join(" ");
        format!("{} {}", self.program, args)
    }
}
pub fn redact(s: &str) -> String {
    let mut out = String::new();
    for token in s.split_inclusive(char::is_whitespace) {
        let mut clean = token.to_string();
        if let Some(scheme) = clean.find("://") {
            let from = scheme + 3;
            let end = clean[from..].find(['/', '?', '#']).map_or(clean.len(), |i| from + i);
            if let Some(at) = clean[from..end].rfind('@') {
                clean.replace_range(from..from + at, "***");
            }
            if let Some(i) = clean.find('?') {
                clean.truncate(i);
                clean.push_str("?…");
            }
        }
        out.push_str(&clean);
    }
    out
}

#[derive(Debug)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub status: i32,
    pub truncated: bool,
}
impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim_end_matches(['\n', '\r']).into()
    }
    pub fn message(&self) -> String {
        redact(&format!("{}\n{}", self.text(), self.stderr)).trim().to_owned()
    }
}
#[derive(Clone)]
pub struct Runner {
    pub dir: PathBuf,
    pub config: Arc<Config>,
    pub cancel: Cancel,
    pub explicit_bare: bool,
}
fn capture(mut stream: impl Read, limit: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut buf = [0; 16384];
    let mut data = Vec::new();
    let mut truncated = false;
    loop {
        let n = match stream.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            break;
        }
        let keep = (limit - data.len()).min(n);
        truncated |= keep < n;
        data.extend_from_slice(&buf[..keep]);
    }
    Ok((data, truncated))
}
pub fn search_path(c: &Config) -> OsString {
    let mut dirs = vec![];
    for val in c.paths.values() {
        if let Some(parent) = Path::new(val).parent().filter(|p| p.is_absolute()) {
            dirs.push(parent.to_path_buf());
        }
    }
    for path in [
        "/opt/homebrew/opt/gnu-getopt/bin",
        "/usr/local/opt/gnu-getopt/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ] {
        dirs.push(PathBuf::from(path));
    }
    if let Some(orig) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&orig).filter(|p| p.is_absolute()));
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| "/usr/bin:/bin".into())
}

impl Runner {
    pub fn new(dir: impl AsRef<Path>, config: Config) -> Self {
        Self {
            dir: dir.as_ref().to_owned(),
            config: Arc::new(config),
            cancel: Cancel::default(),
            explicit_bare: false,
        }
    }
    pub fn execute(&self, job: Job) -> Result<Output> {
        self.run(job, None)
    }
    /// Stream to a private sibling of the destination. A failed/cancelled command
    /// must not truncate an existing file, even for archives larger than RAM.
    pub fn export(&self, job: Job, destination: &Path, allow_empty: bool) -> Result<u64> {
        use std::{fs, os::unix::fs::OpenOptionsExt, sync::atomic::AtomicU64};
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        if destination.is_symlink() {
            return Err("不覆盖符号链接".into());
        }
        let parent = destination.parent().ok_or("无法打开导出目录")?;
        let temporary = parent.join(format!(
            ".gitaa-export-{}-{}.tmp",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            self.run(job, Some(file.try_clone().map_err(|e| e.to_string())?))?;
            let len = file.metadata().map_err(|e| e.to_string())?.len();
            if len == 0 && !allow_empty {
                return Err("无可导出的内容".into());
            }
            file.sync_all().map_err(|e| e.to_string())?;
            if self.cancel.stopped() {
                return Err("已取消".into());
            }
            if destination.is_symlink() {
                return Err("目标路径已经变为符号链接".into());
            }
            fs::rename(&temporary, destination).map_err(|e| e.to_string())?;
            Ok(len)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
    fn run(&self, job: Job, redirect: Option<std::fs::File>) -> Result<Output> {
        if self.cancel.stopped() {
            return Err("已取消".into());
        }
        if self.config.confirm_trust
            && let Some(accepted) = self
                .config
                .bookmarks
                .iter()
                .find(|b| b.root == self.dir && b.trusted)
                .and_then(|b| b.trusted_identity.as_ref())
            && crate::config::RepositoryIdentity::read(&self.dir).as_ref() != Ok(accepted)
        {
            return Err("仓库目录已更换，请重新打开仓库并确认其来源。".into());
        }
        let mut job = job;
        if job.program == "git"
            && job.args.first().is_some_and(|s| s == "subtree")
            && self.config.paths.contains_key("git-subtree")
        {
            job.args.remove(0);
            job.program = "git-subtree".into();
        }
        let exe = self.config.tool(&job.program);
        let mut cmd = Command::new(&exe);
        let proxy = self.config.network.apply(&mut cmd, &job.program)?;
        cmd.current_dir(&self.dir)
            .args(&job.args)
            .process_group(0)
            .env("PATH", search_path(&self.config))
            .env("LC_ALL", "C")
            .env("LANG", "en_US.UTF-8")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "true")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env("GIT_PAGER", "cat")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("HGPLAIN", "1")
            .env("HGENCODING", "UTF-8")
            .env("HGEDITOR", "false")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .stdin(if job.input.is_empty() { Stdio::null() } else { Stdio::piped() })
            .stdout(redirect.map_or_else(Stdio::piped, Stdio::from))
            .stderr(Stdio::piped());
        // A launcher inside a Git hook can pass repository-local state to
        // every child. Keep this set in sync with git rev-parse --local-env-vars.
        for name in [
            "GIT_CONFIG",
            "GIT_IMPLICIT_WORK_TREE",
            "GIT_GRAFT_FILE",
            "GIT_NO_REPLACE_OBJECTS",
            "GIT_REPLACE_REF_BASE",
            "GIT_SHALLOW_FILE",
            "GIT_NAMESPACE",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_PREFIX",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_PARAMETERS",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        ] {
            cmd.env_remove(name);
        }
        if let Some(path) = self.config.paths.get("ssh") {
            cmd.env_remove("GIT_SSH_COMMAND").env("GIT_SSH", path);
        }
        let git_client = matches!(job.program.as_str(), "git" | "git-lfs" | "git-flow" | "git-subtree");
        if git_client {
            if self.explicit_bare {
                cmd.env("GIT_DIR", &self.dir);
            }
            let mut cfg = vec![];
            if let Some(proxy) = proxy {
                cfg.push(("http.proxy", proxy));
            }
            if let Some(gpg) = self.config.paths.get("gpg") {
                cfg.push(("gpg.program", gpg.as_str()));
            }
            if !self.config.accounts.is_empty() {
                cfg.push(("credential.useHttpPath", "true"));
                if self.config.bookmarks.iter().any(|b| b.root == self.dir && !b.account.is_empty())
                    || job.env.iter().any(|(k, v)| k == "GITAA_SELECTED_ACCOUNT" && !v.is_empty())
                {
                    cfg.push(("credential.helper", ""));
                }
                if self.config.accounts.iter().any(|a| !a.oauth_client.is_empty()) {
                    cfg.push(("credential.helper", "!\"$GITAA_HELPER\" --credential"));
                }
            }
            if !cfg.is_empty() {
                cmd.env("GIT_CONFIG_COUNT", cfg.len().to_string());
                for (i, (key, value)) in cfg.into_iter().enumerate() {
                    cmd.env(format!("GIT_CONFIG_KEY_{i}"), key)
                        .env(format!("GIT_CONFIG_VALUE_{i}"), value);
                }
            }
        }
        if git_client
            && !self.config.accounts.is_empty()
            && let Ok(path) = std::env::current_exe()
        {
            cmd.env("GIT_ASKPASS", &path)
                .env("GITAA_HELPER", &path)
                .env("GITAA_ASKPASS", "1")
                .env_remove("GITAA_SELECTED_ACCOUNT");
            if let Some(b) = self.config.bookmarks.iter().find(|b| b.root == self.dir) {
                cmd.env("GITAA_SELECTED_ACCOUNT", &b.account);
            }
        }
        for (k, v) in &job.env {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "找不到 {}。请在设置的工具路径中指定可执行文件，或先安装相应工具。",
                    exe.display()
                )
            } else {
                format!("{}: {e}", exe.display())
            }
        })?;
        let input = child.stdin.take().map(|mut st| thread::spawn(move || st.write_all(&job.input)));
        let stdout = child.stdout.take();
        let stderr = child.stderr.take().unwrap();
        let out = stdout.map(|stream| thread::spawn(move || capture(stream, job.limit)));
        let err = thread::spawn(move || capture(stderr, 2 * 1024 * 1024));
        let mut cancelled = 0;
        let mut status = None;
        let status = loop {
            if status.is_none() {
                status = child.try_wait().map_err(|e| e.to_string())?
            }
            // A hook or transport can outlive Git and keep the pipes open. Stay
            // cancellable until all pipe workers have finished, not just Git.
            if let Some(result) = status
                && err.is_finished()
                && out.as_ref().is_none_or(thread::JoinHandle::is_finished)
                && input.as_ref().is_none_or(thread::JoinHandle::is_finished)
            {
                break result;
            }
            if self.cancel.stopped() {
                if cancelled == 0 || cancelled == 50 {
                    // Only signal the newly-created process group.
                    unsafe {
                        libc::kill(
                            -(child.id() as i32),
                            if cancelled == 0 { libc::SIGTERM } else { libc::SIGKILL },
                        );
                    }
                }
                if cancelled >= 150 && status.is_some() {
                    return Err("已取消".into());
                }
                cancelled += 1;
            }
            thread::sleep(Duration::from_millis(8));
        };
        let input_result =
            input.map(|t| t.join().map_err(|_| "输入线程已退出")?.map_err(|e| e.to_string()));
        let (stdout, truncated) = match out {
            Some(handle) => handle.join().map_err(|_| "读取输出失败")?.map_err(|e| e.to_string())?,
            None => (vec![], false),
        };
        let (stderr, _) = err.join().map_err(|_| "读取错误输出失败")?.map_err(|e| e.to_string())?;
        if self.cancel.stopped() {
            return Err("已取消".into());
        }
        let output = Output {
            stdout,
            stderr: redact(&String::from_utf8_lossy(&stderr)).trim().to_owned(),
            status: status.code().unwrap_or(-1),
            truncated,
        };
        if !job.allowed.contains(&output.status) {
            let m = output.message();
            return Err(if m.is_empty() {
                format!("{} 退出码 {}", job.program, output.status)
            } else {
                m
            });
        }
        if let Some(result) = input_result {
            result?;
        }
        Ok(output)
    }
    pub fn bytes(&self, job: Job) -> Result<Vec<u8>> {
        let data = self.execute(job)?;
        if data.truncated {
            return Err("结果过大，请缩小查询范围".into());
        }
        Ok(data.stdout)
    }
    pub fn text(&self, job: Job) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes(job)?).trim_end_matches(['\n', '\r']).into())
    }
}
