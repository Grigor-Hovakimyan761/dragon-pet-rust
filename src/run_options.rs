pub struct RunOptions {
    pub seconds: Option<u64>,
    pub trace: bool,
}

impl RunOptions {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        match args {
            [] => Ok(Self {
                seconds: None,
                trace: false,
            }),
            [flag, value] if matches!(flag.as_str(), "--trial-seconds" | "--measure-seconds") => {
                let seconds = value
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=1800).contains(n))
                    .ok_or("Duration must be 1..1800 seconds")?;
                Ok(Self {
                    seconds: Some(seconds),
                    trace: flag == "--trial-seconds",
                })
            }
            _ => Err(
                "Usage: dragon-rust.exe [--trial-seconds 1..1800 | --measure-seconds 1..1800]"
                    .into(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_and_measurement_runs_omit_diagnostics_while_trials_keep_them() {
        let normal = RunOptions::parse(&[]).unwrap();
        assert!(normal.seconds.is_none() && !normal.trace);
        for flag in ["--trial-seconds", "--measure-seconds"] {
            for duration in ["1", "1200", "1800"] {
                let options = RunOptions::parse(&[flag.into(), duration.into()]).unwrap();
                assert_eq!(options.seconds, Some(duration.parse().unwrap()));
                assert_eq!(options.trace, flag == "--trial-seconds");
            }
        }
    }

    #[test]
    fn invalid_or_ambiguous_run_options_are_rejected_before_native_initialization() {
        for duration in ["0", "1801", "-1", "1.5", "no", "18446744073709551616"] {
            for flag in ["--trial-seconds", "--measure-seconds"] {
                assert!(RunOptions::parse(&[flag.into(), duration.into()]).is_err());
            }
        }
        for args in [
            vec!["--measure-seconds"],
            vec!["--other", "10"],
            vec!["--trial-seconds", "10", "--measure-seconds", "10"],
        ] {
            assert!(
                RunOptions::parse(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err()
            );
        }
    }
}
