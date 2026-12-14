//! Pure command-line and environment option parsers.
use crate::review::{repository::CacheMode, session::SchedulerMode};

/// Selects the scheduler, preferring the last command-line option over the environment.
///
/// # Errors
/// Returns the original diagnostic for a missing or invalid value.
pub fn parse_scheduler_mode<'a>(
    args: impl IntoIterator<Item = &'a str>,
    env: Option<&str>,
) -> Result<SchedulerMode, String> {
    let mut cli = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg {
            "--native-scheduler" => cli = Some(SchedulerMode::Native),
            "--pipeline-scheduler" => cli = Some(SchedulerMode::Pipeline),
            "--scheduler" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Valor ausente para --scheduler.".to_string())?;
                cli = Some(parse_scheduler_label(value, "--scheduler")?);
            }
            _ if arg.starts_with("--scheduler=") => {
                let value = &arg["--scheduler=".len()..];
                cli = Some(parse_scheduler_label(value, "--scheduler")?);
            }
            _ => {}
        }
    }
    if let Some(mode) = cli {
        return Ok(mode);
    }
    match env.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(SchedulerMode::default()),
        Some(value) => parse_scheduler_label(value, "ENGINE_ROOM_SCHEDULER"),
    }
}

fn parse_scheduler_label(value: &str, source: &str) -> Result<SchedulerMode, String> {
    if value.eq_ignore_ascii_case("native") {
        Ok(SchedulerMode::Native)
    } else if value.eq_ignore_ascii_case("pipeline") {
        Ok(SchedulerMode::Pipeline)
    } else {
        Err(format!(
            "Modo de agendador inválido em {source}: '{value}' (use 'pipeline' ou 'native')."
        ))
    }
}

/// Selects the cache mode, preferring the last command-line option over the environment.
///
/// # Errors
/// Returns the original diagnostic for a missing or invalid value.
pub fn parse_cache_mode<'a>(
    args: impl IntoIterator<Item = &'a str>,
    env: Option<&str>,
) -> Result<CacheMode, String> {
    let mut cli = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--no-cache" {
            cli = Some(CacheMode::Bypass);
        } else if arg == "--cache" {
            let value = args.next().ok_or("Valor ausente para --cache.")?;
            cli = Some(parse_cache_label(value, "--cache")?);
        } else if let Some(value) = arg.strip_prefix("--cache=") {
            cli = Some(parse_cache_label(value, "--cache")?);
        }
    }
    if let Some(mode) = cli {
        return Ok(mode);
    }
    match env.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(CacheMode::default()),
        Some(value) => parse_cache_label(value, "ENGINE_ROOM_CACHE"),
    }
}

fn parse_cache_label(value: &str, source: &str) -> Result<CacheMode, String> {
    if value.eq_ignore_ascii_case("on") {
        Ok(CacheMode::Enabled)
    } else if value.eq_ignore_ascii_case("off") {
        Ok(CacheMode::Bypass)
    } else {
        Err(format!(
            "Modo de cache inválido em {source}: '{value}' (use 'on' ou 'off')."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduler_selection_defaults_to_native_and_honors_pipeline_overrides() {
        assert_eq!(
            parse_scheduler_mode([], None).unwrap(),
            SchedulerMode::Native
        );
        assert_eq!(
            parse_scheduler_mode(["--scheduler=native"], None).unwrap(),
            SchedulerMode::Native
        );
        assert_eq!(
            parse_scheduler_mode([], Some("native")).unwrap(),
            SchedulerMode::Native
        );
        assert_eq!(
            parse_scheduler_mode(["--scheduler", "pipeline"], Some("native")).unwrap(),
            SchedulerMode::Pipeline
        );
        assert_eq!(
            parse_scheduler_mode(["--scheduler=pipeline"], None).unwrap(),
            SchedulerMode::Pipeline
        );
        assert_eq!(
            parse_scheduler_mode(["--pipeline-scheduler"], Some("native")).unwrap(),
            SchedulerMode::Pipeline
        );
        assert_eq!(
            parse_scheduler_mode([], Some("pipeline")).unwrap(),
            SchedulerMode::Pipeline
        );
        assert!(parse_scheduler_mode(["--scheduler"], None).is_err());
        assert!(parse_scheduler_mode(["--scheduler=invalid"], None).is_err());
    }

    #[test]
    fn cache_mode_defaults_to_enabled_and_cli_overrides_environment() {
        assert_eq!(parse_cache_mode([], None).unwrap(), CacheMode::Enabled);
        assert_eq!(
            parse_cache_mode([], Some("off")).unwrap(),
            CacheMode::Bypass
        );
        assert_eq!(
            parse_cache_mode(["--scheduler=native", "--cache=off"], Some("on")).unwrap(),
            CacheMode::Bypass
        );
        assert_eq!(
            parse_cache_mode(["--no-cache"], None).unwrap(),
            CacheMode::Bypass
        );
        assert_eq!(
            parse_cache_mode(["--no-cache"], Some("on")).unwrap(),
            CacheMode::Bypass
        );
        assert_eq!(
            parse_cache_mode(["--no-cache", "--cache=on"], Some("off")).unwrap(),
            CacheMode::Enabled
        );
        assert_eq!(
            parse_cache_mode(["--cache=on", "--no-cache"], Some("on")).unwrap(),
            CacheMode::Bypass
        );
        assert_eq!(
            parse_cache_mode(["--cache", "on"], Some("off")).unwrap(),
            CacheMode::Enabled
        );
        assert!(parse_cache_mode(["--cache"], None).is_err());
        assert!(parse_cache_mode([], Some("invalid")).is_err());
    }
}
