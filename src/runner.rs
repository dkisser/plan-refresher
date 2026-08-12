use crate::config::Plan;
use chrono::FixedOffset;
use std::time::Instant;
use tokio_cron_scheduler::Job;
use tracing::{info, warn};

/// Build a single cron job that calls `providers::refresh` on each tick.
/// The job closure logs either the trimmed (200-char) reply or the error,
/// always with the plan name, provider, and elapsed time for easy filtering.
pub fn make_job(cron: String, plan: Plan, tz: FixedOffset) -> anyhow::Result<Job> {
    let job = Job::new_async_tz(cron.as_str(), tz, move |_uuid, _lock| {
        let plan = plan.clone();
        Box::pin(async move {
            let started = Instant::now();
            let plan_name = plan.name.clone();
            let provider = plan.provider;
            let elapsed_ms = || started.elapsed().as_millis() as u64;

            match crate::providers::refresh(&plan).await {
                Ok(text) => {
                    let trimmed = text.trim();
                    let preview: String = if trimmed.chars().count() > 200 {
                        let t: String = trimmed.chars().take(200).collect();
                        format!("{}…", t)
                    } else {
                        trimmed.to_string()
                    };
                    info!(
                        plan = %plan_name,
                        provider = ?provider,
                        elapsed_ms = elapsed_ms(),
                        "ok: {}",
                        preview
                    );
                }
                Err(e) => {
                    warn!(
                        plan = %plan_name,
                        provider = ?provider,
                        elapsed_ms = elapsed_ms(),
                        "failed: {e:#}"
                    );
                }
            }
        })
    })?;
    Ok(job)
}
