---
name: release
description: 'LettAi 发版工作流。当用户要求准备或发布新版本，或调用 /release 时使用。升版、开 PR，并按发版流程打标签触发构建。不把发行说明写入仓库。'
---

# LettAi 发版工作流

本 Skill 对应 [发版流程](../../../docs/development/release.md)。仓库不保存发行说明，流水线也不检查说明能不能生成。发布时把说明写在 GitHub Release 页面上。

## 执行步骤

### 1. 同步 `main` 并检查 CI 状态

```sh
git switch main && git pull --ff-only origin main
gh run list -R jacobs-256/LettAi --branch main --workflow ci.yml --limit 3
```

确认最新 `main` 的 `CI result` 已通过（若仍在运行，可先继续准备草稿，但合并发版 PR 前需等待它变绿，以确保合并后只跑轻量检查）。

### 2. 收集上一个版本标签以来的改动

运行收集脚本，获取 `<上一个 v* tag>..HEAD` 的提交、PR 标题、正文摘要与改动区域：

```sh
bun run release:collect
```

（若只需本地离线查看，可加 `--no-gh`；如需结构化输出，可加 `--json`。收集结果只用来判断版本号该升哪一位，不要写进仓库。）

### 3. 确定版本号方案

若用户未指定升级类型，根据收集到的变更体量建议 `patch`、`minor`、`major` 或预发布（`prepatch` / `preminor` / `premajor` / `pre` / `release`），并向用户确认：

- **patch**：常规修复、中小体验优化或 1–3 个独立小功能；
- **minor**：成批重量级新能力、显著界面/导航改版或多项新架构模块；
- **预发布（alpha / beta / rc）**：用 `version:bump` 的预发布命令。版本脚本不写发行说明。
- 禁止跳过 `bun run version:bump` / `version:set` 手工改版本号。

### 4. 不写仓库里的发行说明

不要创建或修改 `CHANGELOG.md` 的版本条目。若用户需要说明，告诉他们写在 GitHub Release 页面上。数据库迁移编号与表结构只记在 `docs/architecture/database-migrations.md`。

### 5. 创建发版分支、升版并校验

```sh
git switch -c release/vX.Y.Z
bun run version:bump <patch|minor|major|...> --dry-run
bun run version:bump <patch|minor|major|...>
bun run version:check
bun run version:test
git diff --stat && git diff --check
```

确认 `git diff --stat` **只包含版本文件**，这样发版 PR 才会命中轻量 CI（`Release PR checks`）。

### 6. 提交、开 PR 并合并

```sh
git commit -am "chore(release): vX.Y.Z"
git push -u origin release/vX.Y.Z
gh pr create -R jacobs-256/LettAi --base main --head release/vX.Y.Z \
  --title "chore(release): vX.Y.Z" \
  --body "Release LettAi vX.Y.Z."
```

等待发版 PR 的 CI（`Release PR checks`、`Website`、`CI result`）和基准 `main` 的 `CI result` 均通过后，使用 squash 合并并删除远程分支：

```sh
gh pr merge <PR号> -R jacobs-256/LettAi --squash --delete-branch
```

### 7. 等待 `main` 轻量 CI 通过并推送标签

```sh
git switch main && git pull --ff-only origin main
bun run version:check
# 等待该合并提交在 main 上的 CI result 通过后再打标签
git tag -a vX.Y.Z -m "LettAi X.Y.Z"
git push origin vX.Y.Z
git branch -d release/vX.Y.Z
```

获取触发的 `Release` 工作流链接并汇报给用户：

```sh
gh run list -R jacobs-256/LettAi --workflow release.yml --limit 1 --json databaseId,status,displayTitle,url
```

**重要**：推送标签只会创建**草稿 Release**；绝不替用户点击正式发布（不勾 Pre-release 发布即向所有带更新器的用户推送更新），提醒用户在构建完成后核对草稿安装包与 `SHA256SUMS.txt` 再决定发布。
