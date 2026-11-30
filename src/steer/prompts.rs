//! Unified prompt templates, ContextPack Brief builder, and `steer review`.
//!
//! Built-in templates (`handoff`, `review`) can be overridden by placing
//! `<app_dir>/prompts/<name>.md` on disk. Both `steer handoff` and
//! `steer review` share the same structured ContextPack & Brief mechanism.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_DIFF_BYTES: usize = 32_000;

/// Default prompt template for read-only cross-model code review.
pub const DEFAULT_REVIEW_TEMPLATE: &str = "\
你是只读代码审查 Agent（严禁修改任何文件、严禁执行写操作或 git commit）。
请先完整阅读审查简报：{{brief_path}}

审查要求：
1. 结合简报里的 git diff、变更文件与共享上下文契约，重点发现逻辑 bug、边界条件、并发/状态错误、安全与回归风险；
2. 按严重程度分级输出：**P0（阻塞/必改）**、**P1（高风险/建议修）**、**P2（细节/优化）**；每条必须给出准确的 `文件路径:行号` 与修复建议；
3. 若未发现实质问题，明确给出 `APPROVE` 并简述已核查的关键路径；否则给出 `REQUEST_CHANGES`；
{{report_line}}{{focus_block}}";

/// Default prompt template for cross-model session handoff.
pub const DEFAULT_HANDOFF_TEMPLATE: &str = "\
你接手终端 {{terminal}} 的工作，之前由 {{from}} 进行。
先完整阅读 {{history_path}}（共 {{turns}} 轮对话，约 {{tokens}} token）。{{read_rule}}
再看当前改动（git status、git diff）和这个会话的子 Agent（hc ls 中父会话是 {{terminal}} 的终端）。{{context_block}}
{{restate_rule}}{{note_block}}";

/// Loads `<app_dir>/prompts/<name>.md` if present and non-empty, else `default`.
pub fn load_template(app_dir: &Path, name: &str, default: &str) -> String {
    let path = app_dir.join("prompts").join(format!("{name}.md"));
    std::fs::read_to_string(&path)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Simple `{{key}}` placeholder substitution.
pub fn render_template(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (k, v) in vars {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

/// Collected workspace & git snapshot shared by handoff and review Briefs.
#[derive(Clone, Debug, Default)]
pub struct ContextPack {
    pub cwd: PathBuf,
    pub branch: String,
    pub status: String,
    pub diff_stat: String,
    pub diff: String,
    pub diff_truncated: bool,
    pub shared_context: Option<String>,
}

fn git_stdout(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Collects git state and workspace shared context for `cwd`.
pub fn collect_context_pack(app_dir: &Path, cwd: &Path, base: Option<&str>) -> ContextPack {
    let branch = git_stdout(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "(not a git repo)".into());
    let status = git_stdout(cwd, &["status", "--short"])
        .map(|s| s.trim_end().to_owned())
        .unwrap_or_default();
    let (diff_stat, raw_diff) = match base {
        Some(r) => (
            git_stdout(cwd, &["diff", "--stat", r]).unwrap_or_default(),
            git_stdout(cwd, &["diff", r]).unwrap_or_default(),
        ),
        None => {
            // Include staged + unstaged working-tree changes against HEAD when HEAD exists.
            let has_head = git_stdout(cwd, &["rev-parse", "--verify", "HEAD"]).is_some();
            if has_head {
                (
                    git_stdout(cwd, &["diff", "--stat", "HEAD"]).unwrap_or_default(),
                    git_stdout(cwd, &["diff", "HEAD"]).unwrap_or_default(),
                )
            } else {
                (
                    git_stdout(cwd, &["diff", "--stat"]).unwrap_or_default(),
                    git_stdout(cwd, &["diff"]).unwrap_or_default(),
                )
            }
        }
    };
    let (diff, diff_truncated) = if raw_diff.len() > MAX_DIFF_BYTES {
        let mut cut = MAX_DIFF_BYTES;
        while cut > 0 && !raw_diff.is_char_boundary(cut) {
            cut -= 1;
        }
        (raw_diff[..cut].to_owned(), true)
    } else {
        (raw_diff, false)
    };
    ContextPack {
        cwd: cwd.to_path_buf(),
        branch,
        status,
        diff_stat: diff_stat.trim_end().to_owned(),
        diff,
        diff_truncated,
        shared_context: super::context::render_markdown(app_dir, cwd),
    }
}

/// Renders a ContextPack as a clean Markdown Brief file.
pub fn format_review_brief(pack: &ContextPack, parent: Option<&str>, base: Option<&str>, focus: Option<&str>) -> String {
    let mut md = String::new();
    md.push_str("# Steer Review Brief\n\n");
    md.push_str(&format!("- **目录**: `{}`\n", pack.cwd.display()));
    md.push_str(&format!("- **分支**: `{}`\n", pack.branch));
    if let Some(b) = base {
        md.push_str(&format!("- **对比基准**: `{b}`\n"));
    }
    if let Some(p) = parent {
        md.push_str(&format!("- **父会话**: `{p}`\n"));
    }
    if let Some(f) = focus.filter(|s| !s.trim().is_empty()) {
        md.push_str(&format!("- **重点关注**: {}\n", f.trim()));
    }
    md.push('\n');

    if let Some(ctx) = &pack.shared_context {
        md.push_str("## 共享上下文板 (`steer context`)\n\n");
        md.push_str(ctx);
        md.push_str("\n\n");
    }

    md.push_str("## Git 状态\n\n```text\n");
    if pack.status.is_empty() {
        md.push_str("(working tree clean)\n");
    } else {
        md.push_str(&pack.status);
        md.push('\n');
    }
    md.push_str("```\n\n");

    if !pack.diff_stat.is_empty() {
        md.push_str("## Diff 概览\n\n```text\n");
        md.push_str(&pack.diff_stat);
        md.push_str("\n```\n\n");
    }

    if !pack.diff.is_empty() {
        md.push_str("## Diff 内容\n\n```diff\n");
        md.push_str(&pack.diff);
        if !pack.diff.ends_with('\n') {
            md.push('\n');
        }
        md.push_str("```\n");
        if pack.diff_truncated {
            md.push_str("\n> Diff 已截断（超过 32 KB），请直接读取对应源码或运行 `git diff <file>` 查看完整改动。\n");
        }
    } else {
        md.push_str("## Diff 内容\n\n(当前无未提交改动；请结合 git log 或指定 `--base` 审查。)\n");
    }
    super::scrub_emails(&md)
}

/// Picks the default cross-model reviewer for `current_agent` (`claude` <-> `codex`).
pub fn default_reviewer(current_agent: Option<&str>) -> &'static str {
    match current_agent.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("codex") => "claude",
        _ => "codex",
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `steer review [--to <agent>] [--base <ref>] [--cwd <dir>] [--parent <t>] [--dry-run] [focus...]`
pub fn review_cli(args: &[String]) -> i32 {
    let app_dir = crate::mods::app_dir();
    review_cli_in(&app_dir, args)
}

pub fn review_cli_in(app_dir: &Path, args: &[String]) -> i32 {
    if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help" | "help")) {
        println!("usage: steer review [--to <agent>] [--base <git-ref>] [--cwd <dir>] [--parent <t>] [--dry-run] [focus note...]");
        return 0;
    }

    let mut to: Option<String> = None;
    let mut base: Option<String> = None;
    let mut cwd: Option<PathBuf> = None;
    let mut parent: Option<String> = None;
    let mut dry_run = false;
    let mut focus_parts: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--to" => {
                to = args.get(i + 1).cloned();
                i += 2;
            }
            "--base" => {
                base = args.get(i + 1).cloned();
                i += 2;
            }
            "--cwd" => {
                cwd = args.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            "--parent" => {
                parent = args.get(i + 1).cloned();
                i += 2;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            other => {
                focus_parts.push(other.to_owned());
                i += 1;
            }
        }
    }

    let cwd = cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let parent = parent.or_else(super::me);
    let current_agent = std::env::var("STEER_AGENT").ok();
    let target_arg = to.as_deref().unwrap_or_else(|| default_reviewer(current_agent.as_deref()));
    let Some(adapter) = super::adapters::find(target_arg) else {
        eprintln!("steer review: unknown agent {target_arg:?}: {}", super::adapters::known_list());
        return 2;
    };
    let target = adapter.spec().key;
    let focus = (!focus_parts.is_empty()).then(|| focus_parts.join(" "));

    let pack = collect_context_pack(app_dir, &cwd, base.as_deref());
    let brief_md = format_review_brief(&pack, parent.as_deref(), base.as_deref(), focus.as_deref());
    let briefs_dir = app_dir.join("briefs");
    if let Err(e) = std::fs::create_dir_all(&briefs_dir) {
        eprintln!("steer review: cannot create briefs dir: {e}");
        return 1;
    }
    let brief_path = briefs_dir.join(format!("review-{}.md", now_secs()));
    if let Err(e) = crate::persist::write_atomic(&brief_path, brief_md.as_bytes()) {
        eprintln!("steer review: cannot write brief: {e}");
        return 1;
    }

    let report_line = match parent.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => format!("4. 审查完成后，用 `hc send {p}` 将结论与问题清单汇报给主会话 {p}。"),
        None => "4. 审查完成后直接输出完整结论与问题清单。".to_owned(),
    };
    let focus_block = match focus.as_deref().filter(|f| !f.trim().is_empty()) {
        Some(f) => format!("\n\n重点审查要求：{}", f.trim()),
        None => String::new(),
    };
    let template = load_template(app_dir, "review", DEFAULT_REVIEW_TEMPLATE);
    let prompt = render_template(
        &template,
        &[
            ("brief_path", &brief_path.display().to_string()),
            ("report_line", &report_line),
            ("focus_block", &focus_block),
        ],
    );

    if dry_run {
        println!("agent: {target}");
        println!("brief: {}", brief_path.display());
        println!("---");
        println!("{prompt}");
        return 0;
    }

    let hc = crate::core_bin::path();
    let steer_bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("steer"));
    let mut cmd = Command::new(&hc);
    cmd.args(["run", "--bg", "--cwd"])
        .arg(&cwd)
        .args(["--label", "kind=review", "--label", &format!("agent={target}")]);
    if let Some(p) = parent.as_deref().filter(|p| !p.is_empty()) {
        cmd.args(["--parent", p]);
    }
    cmd.arg("--")
        .arg(steer_bin)
        .args(["run", target, "--child", "--task", &prompt]);

    match cmd.output() {
        Ok(o) if o.status.success() => {
            let out = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            if !out.is_empty() {
                println!("{out}");
            } else {
                println!("started {target} read-only review (brief: {})", brief_path.display());
            }
            0
        }
        Ok(o) => {
            eprintln!("steer review: hc run failed: {}", String::from_utf8_lossy(&o.stderr).trim());
            1
        }
        Err(e) => {
            eprintln!("steer review: cannot run hc: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_reviewer_crosses_models() {
        assert_eq!(default_reviewer(Some("claude")), "codex");
        assert_eq!(default_reviewer(Some("codex")), "claude");
        assert_eq!(default_reviewer(None), "codex");
    }

    #[test]
    fn template_override_and_rendering() {
        let dir = std::env::temp_dir().join(format!("steer-tpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = dir.join("prompts");
        std::fs::create_dir_all(&p).unwrap();

        assert_eq!(load_template(&dir, "review", "fallback {{x}}"), "fallback {{x}}");
        std::fs::write(p.join("review.md"), "custom {{brief_path}}").unwrap();
        let tpl = load_template(&dir, "review", "fallback");
        assert_eq!(render_template(&tpl, &[("brief_path", "/tmp/b.md")]), "custom /tmp/b.md");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn review_dry_run_writes_brief_with_shared_context() {
        let app = std::env::temp_dir().join(format!("steer-rev-app-{}", std::process::id()));
        let work = std::env::temp_dir().join(format!("steer-rev-work-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&app);
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&work).unwrap();

        super::super::context::set_entry(&app, &work, "contract", "must be read-only", "t1x").unwrap();
        let args: Vec<String> = vec![
            "--to".into(),
            "codex".into(),
            "--cwd".into(),
            work.to_string_lossy().into_owned(),
            "--dry-run".into(),
            "check".into(),
            "edge".into(),
            "cases".into(),
        ];
        assert_eq!(review_cli_in(&app, &args), 0);
        let briefs: Vec<_> = std::fs::read_dir(app.join("briefs")).unwrap().filter_map(Result::ok).collect();
        assert_eq!(briefs.len(), 1);
        let body = std::fs::read_to_string(briefs[0].path()).unwrap();
        assert!(body.contains("must be read-only"));
        assert!(body.contains("check edge cases"));

        let _ = std::fs::remove_dir_all(&app);
        let _ = std::fs::remove_dir_all(&work);
    }
}
