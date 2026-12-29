# Gitaa

Apple Silicon Mac 上的原生 Git 和 Mercurial 客户端。界面依据 Windows 版 Sourcetree 的仓库标签、工具栏、侧栏、提交图和差异面板设计。保留 macOS 窗框、菜单、输入法和快捷键，默认使用简体中文。Gitaa 使用自己的图标、应用标识、设置和钥匙串服务，可以和 Sourcetree 同时使用。

## 打开应用

已打包时，直接双击 `dist/Gitaa.app`，或从终端打开一个可信的仓库。

```sh
open dist/Gitaa.app
open -a "$PWD/dist/Gitaa.app" /path/to/repo
```

分发给本机的压缩包是 `dist/Gitaa-arm64.zip`。应用使用本机临时签名（ad hoc），未做 Apple Developer ID 公证。若要在另一台 Mac 使用，建议在目标机从源码构建。部署目标为 macOS 12.0，实机回归环境记录在验收报告里。

首次使用时在“帮助 → 诊断外部工具”检查本机环境。默认 Git 路径为 `/usr/bin/git`，需已配置 Apple 命令行开发工具或在“Gitaa → 外部工具”指定其他 Git。Git Flow 可以直接使用系统 Git，也可指定外部 git-flow 和 GNU getopt。Git LFS、git-subtree、Mercurial、GnuPG、SSH 和编辑器由系统或本机安装提供。各工具的可用操作取决于本机版本及启用的扩展。“帮助 → 安装外部工具”可以打开安装说明。测试工具目录不会随应用分发。

在文件菜单选择“打开仓库”或将文件夹拖入窗口。还可从 Finder 的“服务”菜单使用“在 Gitaa 中打开”，服务是否可见取决于系统注册和快捷键设置。首次打开仓库时请核对完整路径。信任记录区分工作区、Git 或 Mercurial 元数据目录和关联工作树的共享目录。重新放入同名仓库后会再次要求确认。Git 和 Mercurial 可以使用仓库中的配置、过滤器、扩展或钩子执行程序。查看界面可先使用以下命令创建带有本地远程仓库、合并提交和中文文件的独立试用仓库。该命令会打印临时目录的位置。

```sh
demo="$(scripts/fixture.sh)"
printf '%s\n' "$demo"
open -a "$PWD/dist/Gitaa.app" "$demo/work"
```

## 常用操作

- 按 `⌘T` 打开本地书签和远程仓库。新增、拖入、搜索、建立分组和重命名书签只修改 Gitaa 保存的列表。克隆和新建会在指定目录建立真实仓库。
- 在“文件 → 从 Sourcetree 导入…”或本地仓库页底部打开导入预览，按需勾选仓库。默认读取 Mac 上的 `~/Library/Application Support/SourceTree/browser.plist`，也可选择备份文件。Gitaa 保留书签名和分组，按实际路径跳过重复及失效的仓库。导入只添加本地书签，不会克隆仓库、改动工作副本或迁移账户、凭据及信任设置。
- 按 `⌘1` 查看文件状态。双击文件或使用行右侧的加减按钮暂存与取消暂存，也可以在两侧文件列表间拖放。差异中可选择部分行，右键暂存、取消暂存、丢弃或反向应用。逐行操作要求完整的文本差异，并关闭“忽略空白”。可以在齿轮菜单开启自动换行，换行不会改变 Git 操作的行号。`⌘S` 切换所选文件的暂存状态。
- `⌘K` 进入提交区，`⌘Return` 在文件状态页执行提交。选择“提交选项”可修改上次提交、设置签名、选用模板等。暂存区为空时会在暂存并提交所有更改前询问。提交后推送失败时，原提交已保留，可以单独重试推送。
- 在 Git 提交区点“AI生成”（英文系统下显示“AI Gen”），核对模型、服务地址和文件后点“继续生成”。只发送已暂存的文本差异，排除二进制文件。超过 64 KiB 时会提示大小和可能的费用，确认后完整发送。已有草稿时可先预览再替换。生成期间可以取消，提交和推送仍需手动操作。
- “仓库 → 选择 OpenPGP 签名密钥”可从本机 GnuPG 列出的身份中选择指纹，确认后将指纹、格式和签名偏好写入本仓库。SSH 签名可在“仓库设置”中指定签名密钥和 SSH 签名者文件（`gpg.ssh.allowedSignersFile`）。在提交或附注标签的右键菜单中验证所选对象的签名。轻量标签没有独立签名。Mercurial 使用 gpg 扩展，可把签名保存在本机、提交到 `.hgsigs` 或稍后提交。
- `⌘2` 查看历史。点选一行可查看详情和文件，按住 Command 选择两行可对比版本。点击父提交跳转。未提交更改一行可直接操作暂存区。`⌘3` 或 `⌘F` 搜索提交，`⌘J` 跳转到提交、分支或标签。大仓库按每页 500 条读取。拖动表头分隔线可调整列宽，双击可恢复默认值。`⌥⌘S` 隐藏或显示侧栏。
- 分支、远程仓库、标签、贮藏、提交和文件的右键菜单随选择而变化。分支按钮可创建或批量删除分支。合并和检出窗口可浏览提交图、定位来源、检查文件及差异。可从所选提交检出新分支，也可选择远程分支并配置跟踪关系。冲突发生时，先处理冲突文件，再选择“继续操作”或“终止操作”。对 Git 保留了解决记录的文件，可以通过“操作 → 重新打开冲突”再次处理。
- `⌘P` 推送，`⇧⌘P` 拉取，`⇧⌘F` 抓取，`⌘R` 刷新。自动抓取默认关闭。`⇧⌘L` 查看本次会话命令结果。
- “仓库 → 交互式变基”可在原生列表修改提交顺序、操作与说明。Git 选择基底，Mercurial 选择从哪次修订开始编辑。遇到无法用列表表达的命令会保留原始指令，交由文本编辑器处理。暂停后可在文件状态页继续或终止。
- “工具 → 二分查找”可在 Git 或 Mercurial 中选择已知正常和有问题的修订。逐次测试后按“继续”，根据结果标为正常、有问题或跳过。结束查找时 Git 返回起始位置，Mercurial 清除查找记录并保留当前修订。
- “工具 → 自定义操作”接受可执行文件的完整路径和逐行参数。`$REPO`、`$FILE`、`$BRANCH`、`$REMOTE`、`$SHA` 会展开为当前选择。`$FILES` 和 `$STAGED_FILES` 各自独占一行。快捷键使用 `⌥⌘` 加一个字母或数字。参数直接传给可执行文件，请勿在参数中保存密钥。

## 账户与本地数据

在“工具 → 托管账户”创建或更新账户。支持 GitHub、GitHub Enterprise、GitLab 及其自建实例、Bitbucket Cloud、Bitbucket Server 和 Azure DevOps。根据服务选择组织、组路径、工作区或项目。令牌需具备执行所选操作的权限。使用浏览器授权需要提供自己在服务商注册的 OAuth 客户端 ID，按平台要求填写密钥，回调地址登记为 `http://127.0.0.1:48763/gitaa/oauth`。服务不接受本机回调时可使用访问令牌。SSH 认证使用系统代理和 SSH 配置。

- “Gitaa → 网络设置”只影响 Gitaa 启动的网络命令。默认继承命令行环境，也可直连、读取 macOS 静态 HTTP 和 HTTPS 代理、手动指定 HTTP 代理并设置例外主机。支持指定本机 PEM 证书包。不执行 PAC 脚本，不在代理地址中保存用户名或密码。
- “Gitaa → 设置 → AI 生成”对所有 Git 仓库生效，也可从仓库设置进入。选择 OpenAI Chat Completions 兼容接口、OpenAI Responses、Anthropic Messages 或 Gemini generateContent，填写模型名。基础地址留空使用所选服务的默认地址。远程服务要求 HTTPS 和 API Key，本机回环地址可用 HTTP 并留空密钥。密钥保存在 macOS 钥匙串，更换接口或地址后需重新填写。
- 固定模板留空时使用 `{type}({scope}): {summary}`，生成带提交类型和可选范围的中文单行摘要。范围为空时省略括号，需要正文时可另起一段加入 `{body}`。也可选择“自然语言”直接描述格式要求。
- `~/Library/Application Support/Gitaa/settings.json` 保存书签、会话、面板比例、账户元数据、提交草稿及最近的提交说明。可用环境变量 `GITAA_DATA_DIR` 指向单独的测试目录。
- 默认以首字母显示提交作者。点按头像可指定本地图片，保存在同级 `Avatars` 目录。Gravatar 默认关闭。手动开启后会向该服务发送作者邮箱的 SHA-256 摘要。
- 登录钥匙串的 `local.gitaa.desktop.credentials` 服务保存访问令牌或 OAuth 授权数据。移除账户可删除对应条目。在 URL 或自定义操作中粘贴的敏感信息不应视为受此保护。
- “仓库设置”控制当前仓库的身份和配置。“Gitaa → Git 全局设置”会先摘要列出改动，经确认才修改当前用户的 Git 全局配置，影响其他客户端。
- 文本差异的内嵌预览上限为 12 MiB 和 150,000 行，单行最多显示 16 KiB。单侧图片预览上限为 16 MiB。被截断的差异禁止部分写入。可使用外部比较或导出操作处理大文件。
- 大型操作使用后台进程，单个仓库同时只接受一个写操作。取消已开始写入的命令不会撤销它此前完成的步骤。批量操作跨多个仓库或远程地址时，请在命令历史中检查每个结果。

## 构建与验证

开发需要 Apple Silicon、Xcode 命令行开发工具、Rust、Cargo、Python 3 以及可输出 JSON 的 Tokei。Rust 版本以 `Cargo.toml` 和 `Cargo.lock` 的依赖约束为准。无需 Node、Electron 或第三方 UI 运行时。

```sh
cargo install tokei --locked
cargo run --locked -- /path/to/repo
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
python3 tests/check.py --large
scripts/package.sh
```

`scripts/package.sh` 构建 arm64 Release，生成图标、校验 Info.plist、签名并压缩。再解压到新的目录，逐文件比较，检查签名、动态链接、架构、体积和代码占比。`dist/report.json` 含各文件字节数、代码行数及二进制和 ZIP 的 SHA-256。Tokei 统计 `src` 中剔除 `#[cfg(test)]` 适配代码的 Rust 源文件，并将打包脚本、图标生成器和门槛校验脚本计入分母。签名应用包超过 17,342,401 字节或 Rust 占比低于 60% 会使打包失败。基准为本机 Sourcetree 4.2.21 的 173,424,012 字节，按两者应用包内普通文件的逻辑字节数求和。

`tests/check.py` 默认只使用本地资源，缺少依赖的可选测试会明确记为跳过。参阅[验收记录与复现方法](docs/verification.md)运行完整回归，了解截图测量范围和需要真实账户的验证项目。

完整交付目录还包含 `dist/Gitaa-source.zip`、`dist/Gitaa-verification.zip`、`dist/external.json` 和 `dist/checksums.sha256`。使用 `(cd dist && shasum -a 256 -c checksums.sha256)` 校验归档。

## 核心代码

`src/ui` 包含 AppKit 生命周期、原生表格、分割视图、提交图、仓库工作区、操作弹窗、网络服务和钥匙串接口。`src/vcs` 处理 Git、Mercurial 数据解析和差异操作。`src/runner.rs` 管理进程、参数、取消和流式导出。`src/network.rs` 处理仅对本应用生效的代理和证书设置。`src/config.rs` 负责偏好与会话持久化。Swift 用于打包时生成图标和测试时读取截图，均不作为运行时依赖。
