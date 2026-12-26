use rescue_core::memory_export::{render_task_history, write_new_markdown};
use rescue_core::{Project, TaskState, database::DatabaseStore as Store};
use std::path::{Path, PathBuf};
fn usage() -> &'static str {
    "usage: rescue-cli <store-dir> <projects | dashboard ID | new ID TITLE | add ID TASK TITLE | rename ID TASK TITLE | progress ID TASK PERCENT | transition ID TASK STATE | show ID | recover-stopped ID | show-handoff ID TASK | preview-history ID | export-history ID VAULT FILENAME DIGEST | inspect-git-index INDEX sha1|sha256 | check-public-remote OWNER REPO>"
}
fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [root, command, rest @ ..] = args else {
        return Err(usage().into());
    };
    let store = Store::new(PathBuf::from(root));
    let project = match (command.as_str(), rest) {
        ("check-public-remote", [owner, repo]) => {
            let bytes = rescue_core::git_remote::fetch_public_advertisement(owner, repo)?;
            let refs = rescue_core::git_remote::parse_advertisement(&bytes)?;
            println!("Read-only public Git ref advertisement: {owner}/{repo}");
            println!("HEAD: {}", refs.head.as_deref().unwrap_or("not advertised"));
            println!("Default branch: {:?}", refs.default_branch);
            for (name, oid) in refs.branches {
                println!("{name:?}: {oid}");
            }
            return Ok(());
        }
        ("inspect-git-index", [index, format]) => {
            use rescue_core::git_index::{ObjectFormat, inspect_file};
            let format = match format.as_str() {
                "sha1" => ObjectFormat::Sha1,
                "sha256" => ObjectFormat::Sha256,
                _ => return Err("choose sha1 or sha256".into()),
            };
            let report = inspect_file(Path::new(index), format)?;
            let count = report.conflicts.len();
            let suffix = if count == 1 { "" } else { "s" };
            println!(
                "Read-only index snapshot: {count} unmerged path{suffix}; {} entries",
                report.entries
            );
            for entry in report.conflicts {
                let stages = [
                    (entry.base, "base"),
                    (entry.ours, "ours"),
                    (entry.theirs, "theirs"),
                ]
                .into_iter()
                .filter_map(|(present, name)| present.then_some(name))
                .collect::<Vec<_>>()
                .join(", ");
                println!("{:?}: {stages}", entry.path);
            }
            return Ok(());
        }
        ("projects", []) => {
            let catalog = store.list_projects()?;
            for p in catalog.projects {
                println!(
                    "{}: {} (revision {}, {} tasks, {} agents, {:?})",
                    p.id, p.title, p.revision, p.task_count, p.agent_count, p.source
                );
            }
            for id in catalog.unreadable {
                eprintln!("Unreadable project: {id}");
            }
            return Ok(());
        }
        ("dashboard", [id]) => {
            let p = store.load(id)?;
            let s = rescue_core::dashboard::summarize(&p)?;
            println!(
                "Local dashboard for {} (not live provider telemetry)",
                p.id()
            );
            println!(
                "{} pending, {} running, {} interrupted, {} completed, {} failed, {} cancelled",
                s.tasks.pending,
                s.tasks.running,
                s.tasks.interrupted,
                s.tasks.completed,
                s.tasks.failed,
                s.tasks.cancelled
            );
            println!(
                "Dependency-ready: {}; assigned: {}",
                s.ready_tasks, s.assigned_tasks
            );
            println!(
                "Agents: {} simulated; {} registered providers, {} unverified, {} historical observations",
                s.agents.simulated,
                s.agents.registered_providers,
                s.agents.unverified_providers,
                s.agents.observed_providers
            );
            match s.reported_progress {
                Some(progress) => println!(
                    "Reported progress: {}% from {} local estimates",
                    progress.mean_percent, progress.sample_count
                ),
                None => println!("Reported progress: unavailable"),
            }
            return Ok(());
        }
        ("show-handoff", [id, task]) => {
            let receipt = store
                .latest_handoff_receipt(id, task)?
                .ok_or("no local handoff receipt")?;
            println!(
                "Local handoff (not external execution): revision {} -> {}, recipient {}",
                receipt.package.project_revision(),
                receipt.result_revision,
                receipt.to_agent
            );
            println!(
                "Private recovery context: {}",
                receipt.package.context().summary
            );
            println!("Next action: {}", receipt.package.context().next_action);
            return Ok(());
        }
        ("preview-history", [id]) => {
            let doc = render_task_history(&store.load(id)?)?;
            println!(
                "Review digest: {}\n{}",
                blake3::hash(doc.as_str().as_bytes()),
                doc.as_str()
            );
            return Ok(());
        }
        ("export-history", [id, vault, filename, digest]) => {
            let doc = render_task_history(&store.load(id)?)?;
            if blake3::hash(doc.as_str().as_bytes()).to_hex().as_str() != digest {
                return Err("preview changed or digest incorrect; review again".into());
            }
            let path = write_new_markdown(Path::new(vault), filename, &doc)?;
            println!("Saved reviewed snapshot: {}", path.display());
            return Ok(());
        }
        ("new", [id, title]) => store.save(&Project::new(id, title)?, None)?,
        ("add", [id, task, title]) => {
            let mut p = store.load(id)?;
            p.add_task(task, title)?;
            store.save(&p, Some(p.revision()))?
        }
        ("rename", [id, task, title]) => {
            let mut p = store.load(id)?;
            p.rename_task(task, title)?;
            store.save(&p, Some(p.revision()))?
        }
        ("progress", [id, task, percent]) => {
            let mut p = store.load(id)?;
            p.record_task_progress(task, percent.parse()?)?;
            store.save(&p, Some(p.revision()))?
        }
        ("transition", [id, task, state]) => {
            let mut p = store.load(id)?;
            if p.agents().assignee(task).is_some() {
                return Err(
                    "assigned task requires agent workflow; use the simulation controls".into(),
                );
            }
            let next = match state.as_str() {
                "running" => TaskState::Running,
                "interrupted" => TaskState::Interrupted,
                "completed" => TaskState::Completed,
                "failed" => TaskState::Failed,
                "cancelled" => TaskState::Cancelled,
                "pending" => TaskState::Pending,
                _ => return Err("unknown state".into()),
            };
            p.transition(task, next)?;
            store.save(&p, Some(p.revision()))?
        }
        ("show", [id]) => store.load(id)?,
        ("recover-stopped", [id]) => store.recover(id)?,
        _ => return Err(usage().into()),
    };
    println!(
        "{} ({}), revision {}",
        project.title(),
        project.id(),
        project.revision()
    );
    for t in project.tasks() {
        println!("- {}: {} [{:?}]", t.id(), t.title(), t.state());
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
