#!/bin/bash
# Generate a disposable repository. No commands operate on the caller's checkout.
set -euo pipefail
root=$(mktemp -d "${TMPDIR:-/tmp}/gitaa-test.XXXXXXXX")
cd "$root"
unset GIT_DIR GIT_COMMON_DIR GIT_INDEX_FILE GIT_WORK_TREE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES
unset GIT_CONFIG GIT_CONFIG_PARAMETERS GIT_TEMPLATE_DIR GIT_NAMESPACE GIT_SHALLOW_FILE
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_COUNT=0 GIT_ALLOW_PROTOCOL=file
git init -q --bare -b main upstream.git
git init -q -b main work
cd work
git config user.name "Gitaa Test"
git config user.email "test@example.invalid"
git config commit.gpgsign false
git config core.hooksPath /dev/null
git remote add origin "$root/upstream.git"
printf '# Gitaa\n\nLocal Git fixtures\n' > README.md
git add .
git commit -qm '初始化仓库'
for i in {1..14}; do
  printf '\n### Step %d\nTest revision %d\n' "$i" "$i" >> README.md
  git commit -qam "记录测试步骤 $i"
done
git checkout -qb feature/search
mkdir -p src
echo 'pub fn search() {}' > src/search.rs
git add src
git commit -qm '添加按作者搜索'
git checkout -q main
echo 'status' > status.txt
git add status.txt
git commit -qm '增加文件状态筛选'
git tag v0.1
git merge --no-ff -qm '合并搜索分支' feature/search
git push -qu origin main
git checkout -qb docs
echo 'docs' > docs.md
git add docs.md
git commit -qm '补充提交说明'
git checkout -q main
echo 'build/' > .gitignore
git add .
git commit -qm '忽略临时构建目录'
git merge --no-ff -qm '合并文档变更' docs
sed -i '' 's/Local Git fixtures/Isolated repositories for Git operations/' README.md
git commit -qam '更新仓库操作说明'
echo 'staged line' >> README.md
git add README.md
echo 'worktree line' >> README.md
echo 'New file' > '分支 文档.md'
printf '%s\n' "$root"
