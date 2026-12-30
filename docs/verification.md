# Gitaa 验收记录与复现方法

目标平台为 Apple Silicon Mac。界面验收以 Gitaa 在 macOS 上的实际交互、可读性和保存结果为准。窗口、菜单栏、文本输入、键盘组合和文件选择器使用原生控件或系统接口。

## 证据与边界

- `dist/report.json` 为签名后重新解压的完整包测量。汇总普通文件逻辑字节，拒绝符号链接。只允许 arm64 以及引用系统目录中的动态库。上限取 173,424,012 字节的十分之一向下取整。`scripts/verify.py` 另外检查标识、临时签名以及自有生产源代码的 Tokei 比例。排除测试代码、注释、依赖、锁文件、静态资源、生成文件和构建输出。
- `dist/external.json` 记录实际机器、命令行工具入口和可选工具测试目录。外部工具按文件逻辑字节独立报告。共享解释器、系统框架、Xcode 和 Cargo 编译缓存不算作应用。测试所用的 Mercurial、GnuPG、Git LFS、git-flow 和 GNU getopt 路径仅在隔离配置里生效。
- `dist/Gitaa-verification.zip` 内的 `tests.json` 是实跑结果。`appkit` 用例由独立子进程运行 AppKit 主线程、真实控件与 Git/Hg。测试驱动在测试构建中填写对话框、选择行和发送操作，部分测试使用完整原生模态事件循环。未向正式应用嵌入测试仓库或测试驱动。`launch.json` 单独记录实际分发版本的系统启动测试。
- `menus.json` 记录历史和文件状态两个场景中读到的 macOS 菜单项、按键和启用状态。显示菜单项与验证该项的操作结果分别判断。`dialogs.json` 按测试场景列出触发的对话框。字段值和临时测试目录不会写入清单。
- `appkit/` 和 `launch/` 保留测试应用和签名应用的原生截图，供人工复核布局、选区和明暗外观。字体、窗口阴影、滚动条、头像和日期会随运行环境变化。
- 签名为本机 ad hoc。未提交 Apple 公证，未在 macOS 12 至实测系统之间的各版本逐机回归。真实服务商账号、公司代理、私有证书、硬件签名设备、Finder 用户服务开关和第三方编辑器偏好仍需相关环境验证。

## 复跑

本地构建需要 Xcode 命令行开发工具、Rust、Cargo、Python 3 和可输出 JSON 的 Tokei。准备好依赖后，回归所需的仓库在本机生成，网络场景使用回环服务。不要用日常工作仓库作为测试工作目录。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
python3 tests/check.py --large --out target/local-checks
scripts/package.sh
python3 tests/inventory.py --out dist/external.json
```

如需完整回归，先在本机准备 Git LFS、git-flow、GNU getopt、GnuPG 2 和 Mercurial。可设置 `GITAA_TEST_LFS`、`GITAA_TEST_FLOW`、`GITAA_TEST_GETOPT`、`GITAA_TEST_GPG` 和 `GITAA_TEST_HG` 为相应可执行文件的绝对路径。`--full` 包含十万次提交的历史测试，缺少工具、用例失败或跳过都会使回归失败。未启用完整模式时，缺少可选依赖的用例会列为跳过。

完成上面的构建和工具清单后，在项目根目录运行以下命令。使用新的输出目录可以避免混入其他版本的截图。

```sh
python3 tests/check.py --full --out target/checks
python3 tests/launch.py --out target/launch
python3 -B tests/deliver.py --checks target/checks --launch target/launch --rebuild
(cd dist && shasum -a 256 -c checksums.sha256)
```

`tests/launch.py` 默认创建临时 Git 仓库，使用独立配置和解压目录。也可传入可信的临时工作副本来验证打开仓库和恢复提交的行为。测试中的文件写入、暂存与取消暂存始终在脚本创建的仓库中进行。信任询问仅在临时配置中关闭。

使用 `--rebuild` 时，生成器把源码包解到独立临时目录，使用本机已缓存的 Cargo 依赖离线重建。两份应用均通过严格签名校验后，逐文件比较资源、文件清单和可执行文件。Mach-O 仅允许构建 UUID 及其所在第一页的签名摘要不一致。对照内容、差异字节数和两份摘要记录于 `dist/verification.json` 的 `rebuild`。

## macOS 界面与交互检查

- `menu_bar_and_window` 和 `menu_bar_open_repositories` 检查菜单栏图标、简要状态、关窗监听、冲突置顶、标签切换、草稿恢复和状态范围的保存。
- `menu_bar_mixed_repositories` 和 `menu_bar_untrusted_repository` 检查 Git、Mercurial、裸仓库与失效目录混合显示，核对未确认信任、仅显示当前仓库或仅显示程序坞图标时的后台读取范围。
- `local_repository_views` 创建临时工作副本与本地远端，检查历史、深色主题、取消推送、暂存区和未提交行。克隆页用本地地址映射验证 SSH 形式的仓库地址和名称。
- `history_and_diff` 从表格单元格实拍像素，比较内缩边缘、圆角和行中点，覆盖明暗外观。十万次提交用例在紧凑和常规窗口之间往返，验证历史选区仍在可视区域。
- `double_click_branch_checkout` 向侧栏发送原生鼠标事件，核对取消、确认、当前分支、嵌套远程分支、本地跟踪关系与未提交修改。
- `grouped_settings_and_shortcuts` 覆盖无仓库、工具栏、分区、独立子窗口、输入校验、取消、重启与切换仓库。外部比较测试用临时可执行文件读取两侧内容，检查 Git 工作区、索引、首次提交、历史、未跟踪文件与 Mercurial 工作区和历史，另测旧名称、特殊字符路径、程序退出失败和路径失效。
- `side_by_side_diff` 和 `split_history_wrap_and_binary_preview` 检查布局、切换、复制、滚动和选行。Rust 测试对不等长变更组合、多块替换和无末行换行符运行真实的 Git 暂存、取消暂存与丢弃。
- `horizontal_scroll_keeps_diff_columns_pinned` 在截图前检查统一与左右视图横向滚动后的实际重绘范围，再核对暂存块只写入选中的差异块。
- `fluid_staging_preserves_dragged_divider` 用四层目录复现自动分栏，检查历史未提交行与文件状态页的拖动、选择、外部修改和手动刷新，再验证取消暂存、重新暂存和切换布局时的高度。
- `github_release_update_check_and_download` 和 `update_private_release_uses_fixed_gh_api_and_respects_opt_out` 检查同版本、更新可用、无正式版、授权、限流、无效响应、下载摘要和关闭 GitHub CLI 的行为。

## 入口核对清单

下面列出会改变操作范围的入口及其检查方法。括号内是用于复核的自动化场景。每个场景的具体断言见 `tests/appkit/run.py` 或 `tests/changes.rs`。同一个入口下未被断言的选项保留人工检查，不能从“窗口已打开”推断每种选项均已验证。

### 系统菜单和全局操作

- **Gitaa**。关于、设置、Git 全局设置、外部工具、网络设置、命令历史、隐藏和退出。对照主题、双击行为、自动抓取、信任记录、头像、空白、字号、暂存方式、标签排序、签名及抓取标签设置。全局 Git 写入只在临时配置中验证（`global_settings_and_safe_bare`、`repository_settings_and_custom_action`、`trust_is_bound_to_the_checkout`）。另从带有其他工作区环境变量的启动进程修改目标仓库的设置、暂存并提交，核对原工作区文件、索引、配置和引用均未变化（`inherited_git_variables_do_not_cross_worktrees`）。
- **文件**。新建标签页、打开仓库、克隆、新建、添加工作副本、最近仓库与关闭标签页。检查书签搜索、分组、同名目录、克隆地址验证、分支和裸仓库选项（`bookmark_create_clone_group`、`duplicate_tabs_and_filtered_bookmark`、`create_branch_and_bare_options`）。
- **编辑**。撤销、重做、剪切、复制、粘贴、全选、复制提交 ID 和查找提交。原生文本控件优先响应剪贴板命令，另查选择行、草稿、输入法与焦点（`draft_and_native_input`、`ambiguous_reference_filter_and_search_focus`）。
- **显示**。文件状态、历史记录、搜索、跳转、对比、树、统计、刷新、侧栏、列宽、标签页和主题。检查拖动及重启后位置、窄屏与搜索后返回完整历史（`resize_history_native_mouse`、`size_indicator_and_narrow_filter`、`complete_tree_and_arbitrary_compare`、`hundred_thousand_commits`）。
- **仓库、操作、工具**。下文按界面场景列出。**窗口、帮助**。最小化、全屏、内置帮助、Git 文档、诊断和安装引导。窗口系统行为、外部网页和第三方程序需按实际环境检查。
- **快捷键和辅助功能**。从 NSMenu 读取键位，区分 Command、Shift、Option。验证部分真实按键派发、表格、编辑区和按钮的辅助标签、裸仓库禁用项（`accessible_labels_and_real_shortcuts`、`native_menus_shortcuts_and_bare`）。尚未使用 VoiceOver 完成全部操作。

### 标签页、工具栏和右键

- **仓库标签**。打开、关闭、切换、左右排序、关闭其他或右侧、重命名、复制路径、终端和访达。分别检查关闭时的草稿确认以及重新启动后恢复标签、路径和选中提交（`watch_and_tabs`、`duplicate_tabs_and_filtered_bookmark`、`launch.json`）。
- **仓库浏览器**。本地、远程、克隆、添加和创建。书签右键含打开、仓库信息、分组或重命名、排序、查看远程、复制路径、访达、终端和移除。远程列表可选择账户与组织、搜索、复制地址及克隆。Finder 服务通过私有粘贴板验证多地址处理（`finder_service_multiple_urls`）。
- **仓库工具栏左侧**。提交、拉取、推送、抓取、分支、合并、贮藏、丢弃和标签。检查选择分支、远程跟踪、抓取标签、提交后推送、取消和并发更新（`remote_push_fetch_pull`、`push_remote_rows`、`pull_selector_and_publish_address`、`tracking_remote_after_commit`、`batch_branches_and_remote_lease`、`merge_picker_live`）。
- **仓库工具栏右侧**。Git Flow、远程网站、终端、访达和仓库设置。确认使用所选仓库根路径、账户服务与远程地址。外部窗口是否成功打开由本机应用注册状态决定。
- **分支和远程**。按名称筛选，检出、跟踪、拉取、推送、从此创建、历史、对比、合并、变基、重命名、删除、创建拉取请求、复制及详情。远程节点含地址、抓取、拉取、推送和修改。标签区分本地与远端删除。贮藏区含应用、弹出、查看和删除（`branch_from_picker_or_remote`、`checkout_picker_live`、`tracking_checkout_and_guarded_reset`、`publish_one_tag_and_remove_only_remote`、`stash_including_untracked_preview`）。
- **提交记录**。检出、新建分支、标签、合并、变基、交互式变基、拣选、反向提交、重置、比较、浏览文件、统计、完整历史、复制、补丁和归档。多选支持首尾对比。未提交行可以切换到暂存面板（`history_and_diff`、`rebase_interactive_and_cherry_pick`、`abbreviated_rebase_and_autosquash`、`stash_paths_revert_and_amend`、`branch_tag_merge_and_reset`、`parent_links_and_tags`）。

- **文件、目录和差异**。暂存、反暂存、丢弃、忽略、停止跟踪、贮藏所选、还原版本、导出版本、快速查看、打开文件、访达、外部比较、文件历史、逐行追溯和补丁。差异支持按行或块处理与反向应用，齿轮菜单提供空白、换行、行数和字号（`stage_and_commit`、`drag_stage_and_unstage`、`context_and_directory_selection`、`combined_partial_and_fluid_staging`、`wrap_wide_diff_without_changing_lines`、`historical_file_export_and_restore`、`blame_and_image_revisions`、`oversized_diff_table_and_whole_file_staging`）。
- **提交与冲突**。模板、作者、签署、修改上次提交和提交后推送。按文件处理双方版本、已删除的路径、标记解决、重新打开、调用合并工具、继续、跳过或中止。确认后文件再次变更会阻止过期操作（`signing_template_author`、`resolve_and_abort_conflicts`、`batch_conflict_delete_reopen_and_guard`、`stale_discard_and_include_all`、`rapid_selection_and_patch_safety`）。

### 高级操作与外部边界

- **Git Flow**。选择系统 Git 或独立 git-flow，配置生产、开发分支和前缀。检查开始、完成、发布、跟踪、拉取与列出。自动场景实际创建并合并工作分支，验证版本及热修复标签和第二工作副本的内容（`system_git_flow_release_and_tracking`、`git_flow_and_lfs`）。
- **Git LFS**。初始化、跟踪规则、对象获取、拉取、推送、检出、文件锁、检查、清理和迁移。实际验证本地初始化、两份工作副本间的对象传输、二进制迁入迁出和再迁入、嵌套文件、迁移前引用变化、检查存储以及选定远程上的加锁和解锁（`lfs_publish_migrate_and_checkout`、`authenticated_lfs_locking_on_selected_remote`）。对象使用本地文件传输，锁请求由测试用 HTTPS 服务响应。未在真实托管服务进行历史迁移。
- **子模块、子树、工作树与二分查找**。检查添加、更新、同步、打开、移除、关联、拉取、拆分、工作树锁和查找状态等入口。覆盖隔离仓库中的代表性操作（`modules_subtree_worktree_bisect`、`bisect_continue_keeps_current_search`、`mercurial_bisect`）。二分查找还检查中途取消和切换修订后的实际提交 ID。补丁、归档与导出使用 `patch_archive_export` 及流式导出测试核对结果，包括空文件和失败后原文件的保留。
- **Mercurial**。打开、修改、选择部分文件提交、历史、详情、分支、搁置与恢复、合并和终止。单独配置拉取和推送路径，检查提交后推送、历史合并、暂停后重新打开、继续编辑、终止恢复和反向提交（`mercurial_workflow`、`mercurial_conflict_and_shelve`、`hg_changes_commit_history_and_diff`、`mercurial_remote_and_selected_files`、`mercurial_interactive_history_and_recovery`）。签名和 hg flow 依赖安装的 Mercurial 版本与扩展。
- **托管服务**。GitHub、GitHub Enterprise、GitLab、Bitbucket Cloud、Bitbucket Server 和 Azure DevOps。检查账户、访问令牌、浏览器授权、组织与工作区、远程列表、克隆、创建仓库、创建拉取请求与在浏览器查看。`tests/unit/providers.rs` 和 `tests/unit/oauth.rs` 核对地址、请求结构、分页、作用范围、回调及令牌轮换。测试未使用私人账号，未向外部服务创建仓库、推送或提交拉取请求。测试通过 macOS Security 框架创建临时钥匙串，使用一次性令牌、本地 TLS 证书、GitLab 兼容回环服务和 `git-http-backend`。检查账户切换及清除、101 个项目的分页与分组、创建项目和拉取请求、浏览器回调及刷新令牌轮换。实际通过 HTTPS 完成受认证仓库的推送、抓取和克隆（`private_keychain_and_hosted_projects`、`private_keychain_oauth_rotation`、`scoped_account_switch_and_remove`、`authenticated_git_https_push_fetch_and_clone`）。另以回环服务分别核对 GitHub Enterprise、Bitbucket Server、Azure DevOps 的访问令牌、列表分页或参数、项目浏览、创建仓库和拉取请求、结果链接、账户清除（`enterprise_hosting_roundtrips`）。浏览器回调覆盖建立连接后分段发送的请求（`callback_reads_fragmented_browser_requests`）。认证失败及连接中断由本地回环服务触发。
- **网络设置**。检查直连、手动代理、例外主机、拒绝含有凭据的地址和证书包配置。验证应用使用本地 CONNECT 代理建立 HTTPS 通道，不改动 Git 全局配置（`network_profile_and_proxy_exceptions`、`network_settings_stay_local_and_reject_persisted_secrets`）。系统模式读取 macOS 静态代理，不执行自动配置脚本。
- **签名**。使用一次性 SSH 密钥和专用签名者文件。验证未签名提交、轻量标签、附注标签、独立的提交及标签签名，并在移除信任后重新验证（`signed_object_reports`）。`openpgp_git_and_mercurial` 使用独立的临时 GnuPG 目录和代理，检查密钥指纹选择、本仓库签名设置、Git 提交和 Mercurial 共享或私有签名。交付包不含任何私钥。真实智能卡、X.509 以及需要交互输入口令的外部程序未实测。
- **系统集成**。SSH 密钥与代理、外部 Diff 和合并、终端、访达、快速查看、自定义操作和键位。自动覆盖独立 SSH 签名、参数替换以及部分外部命令。真实登录钥匙串、第三方应用及硬件密钥依赖实际环境。

## 阅读测试结论

`tests/check.py` 使用临时目录、独立 Git 配置、目录范围限制和一次性工作副本。Git 和 Mercurial 的变更结果通过再次读取索引、工作区、引用和历史确认。`tests/launch.py` 解压签名 ZIP 后核对摘要与签名，使用系统 Launch Services 传入目录和启动参数，检查两次启动后选中的完整提交 ID，再切换深色主题与文件状态。脚本还会分别恢复文件状态页选中的暂存文件和历史页的未提交行，并核对保存的仓库、页面和选区。

`tests/deliver.py` 会拒绝摘要或签名不符、测试失败或跳过、关键 AppKit 场景缺失，以及签名包未通过会话恢复检查的结果。关键场景覆盖历史与差异、本地仓库、创建与删除分支、Git Flow、合并和检出。验收包中的截图供人工复核。
