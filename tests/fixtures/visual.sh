#!/bin/bash
# Prepare private copies of the public tutorial repository without changing the source.
set -eu
unset GIT_DIR GIT_COMMON_DIR GIT_INDEX_FILE GIT_WORK_TREE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES
unset GIT_CONFIG GIT_CONFIG_PARAMETERS GIT_TEMPLATE_DIR GIT_NAMESPACE GIT_SHALLOW_FILE
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_COUNT=0 GIT_ALLOW_PROTOCOL=file
src=$(cd "$1" && pwd)
tip=e60682539c32606de69896fdd87094e85b459162
old=19045fc605377d74e27d212f8907e9f8628f46de
git -C "$src" cat-file -e "$tip^{commit}"
git -C "$src" cat-file -e "$old^{commit}"
dir=$(mktemp -d -t gitaa-visual)
for state in history staged uncommitted; do
  repo="$dir/$state/git-course"
  git -c core.hooksPath=/dev/null clone -q --no-local --no-tags -b master --single-branch --no-checkout "$src" "$repo"
  (
    cd "$repo"
    git config core.hooksPath /dev/null
    git config user.name 'Paul Cochrane'
    git config user.email 'paul.cochrane@posteo.de'
    git remote set-url origin git@gitlab.com:paultcochrane/git-course.git
    git update-ref refs/remotes/origin/master "$old"
    git symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/master
    if [ "$state" = history ]; then
      git checkout -q -B master "$tip"
    else
      git checkout -q -B master "$old"
      git show "$tip:README.md" > README.md
      if [ "$state" = staged ]; then git add README.md; fi
    fi
  )
done
printf '%s\n' "$dir"
