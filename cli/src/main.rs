use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

const BASE_URL: &str = "https://adventofcode.com";
const USER_AGENT: &str = "aoc-cli";

/// Advent of Code helper: download input, run solutions, submit answers.
#[derive(Parser)]
#[command(name = "aoc")]
struct Args {
    /// Year (default: from the current directory, else today in US Eastern time)
    #[arg(long, global = true)]
    year: Option<u32>,
    /// Day (default: from the current directory, else today in US Eastern time)
    #[arg(long, global = true)]
    day: Option<u32>,
    /// Part (default: 2 if part_2.py exists, else 1)
    #[arg(long, global = true, value_parser = clap::value_parser!(u32).range(1..=2))]
    part: Option<u32>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Download the puzzle input to input.txt
    Download,
    /// Run part_N.py on input.txt, saving the answer to answer_N.txt
    Run {
        /// Interpreter for the solution
        #[arg(long, default_value = "python3")]
        python: String,
    },
    /// Submit the answer in answer_N.txt
    Submit,
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<ExitCode> {
    // Under `bazel run`, the process cwd is the runfiles tree.
    let cwd = match env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) => PathBuf::from(dir),
        None => env::current_dir()?,
    };
    let (cwd_year, cwd_day) = date_from_path(&cwd);
    let (today_year, today_month, today_day) = today_eastern();
    let year = args.year.or(cwd_year).unwrap_or(today_year);
    let day = match args.day.or(cwd_day) {
        Some(day) => day,
        None if today_month == 12 => today_day,
        None => bail!("--day is required outside December"),
    };

    let dir = find_root(&cwd)?
        .join(format!("year-{year}"))
        .join(format!("day-{day:02}"));
    fs::create_dir_all(&dir)?;
    let input = dir.join("input.txt");
    let part = args
        .part
        .unwrap_or(if dir.join("part_2.py").exists() { 2 } else { 1 });
    let answer_path = dir.join(format!("answer_{part}.txt"));

    match args.command {
        Cmd::Download => {
            download(&read_session()?, year, day, &input)?;
        }
        Cmd::Run { python } => {
            let solution = dir.join(format!("part_{part}.py"));
            if !solution.exists() {
                bail!("{} does not exist", solution.display());
            }
            if fs::metadata(&input).map_or(true, |m| m.len() == 0) {
                download(&read_session()?, year, day, &input)?;
            }
            eprintln!("Running {}", solution.display());
            let output = Command::new(&python)
                .arg(&solution)
                .current_dir(&dir)
                .stdin(fs::File::open(&input)?)
                .stderr(Stdio::inherit())
                .output()
                .with_context(|| format!("failed to run {python}"))?;
            if !output.status.success() {
                bail!("solution exited with {}", output.status);
            }
            let stdout = String::from_utf8(output.stdout)?;
            let Some(answer) = stdout
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .last()
            else {
                bail!("solution printed nothing");
            };
            fs::write(&answer_path, format!("{answer}\n"))?;
            println!("{answer}");
            io::stdout().flush()?;
        }
        Cmd::Submit => {
            let answer = fs::read_to_string(&answer_path)
                .with_context(|| format!("no answer in {}; run first", answer_path.display()))?;
            let answer = answer.trim();
            eprintln!("Submitting {answer} for {year} day {day} part {part}");
            let message = submit(&read_session()?, year, day, part, answer)?;
            println!("{message}");
            if !message.contains("That's the right answer") {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn download(session: &str, year: u32, day: u32, input: &Path) -> Result<()> {
    eprintln!("Downloading input for {year} day {day}");
    let text = get_input(session, year, day)?;
    fs::write(input, text)?;
    eprintln!("Saved {}", input.display());
    Ok(())
}

/// Reads year-YYYY and day-DD from the path's components.
fn date_from_path(path: &Path) -> (Option<u32>, Option<u32>) {
    let mut year = None;
    let mut day = None;
    for component in path.iter().filter_map(|c| c.to_str()) {
        if let Some(y) = component.strip_prefix("year-") {
            year = y.parse().ok();
        } else if let Some(d) = component.strip_prefix("day-") {
            day = d.parse().ok();
        }
    }
    (year, day)
}

/// The repo root: the nearest ancestor containing a year-* directory or .git.
fn find_root(start: &Path) -> Result<PathBuf> {
    for dir in start.ancestors() {
        if dir.join(".git").exists() {
            return Ok(dir.to_path_buf());
        }
        let has_year = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("year-") && e.path().is_dir());
        if has_year {
            return Ok(dir.to_path_buf());
        }
    }
    bail!("not inside the advent-of-code repo")
}

/// Puzzles unlock at midnight EST (UTC-5; December has no DST).
fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Unix time when a puzzle unlocks: midnight EST (05:00 UTC).
fn unlock_secs(year: u32, day: u32) -> i64 {
    days_from_civil(year as i64, 12, day as i64) * 86400 + 5 * 3600
}

/// Howard Hinnant's civil-to-days algorithm.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn today_eastern() -> (u32, u32, u32) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    civil_from_days((secs - 5 * 3600).div_euclid(86400))
}

/// Howard Hinnant's days-to-civil algorithm.
fn civil_from_days(days: i64) -> (u32, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y as u32, m as u32, d as u32)
}

fn session_path() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("no config directory")?
        .join("advent-of-code")
        .join("session"))
}

/// The session cookie, from AOC_SESSION or the config file.
fn read_session() -> Result<String> {
    if let Ok(session) = env::var("AOC_SESSION") {
        return Ok(session.trim().to_string());
    }
    let path = session_path()?;
    let session = fs::read_to_string(&path).with_context(|| {
        format!(
            "set AOC_SESSION or save the adventofcode.com session cookie to {}",
            path.display()
        )
    })?;
    Ok(session.trim().to_string())
}

fn get_input(session: &str, year: u32, day: u32) -> Result<String> {
    let remaining = unlock_secs(year, day) - now_secs();
    if remaining > 0 {
        bail!(
            "{year} day {day} unlocks in {}h {:02}m",
            remaining / 3600,
            remaining % 3600 / 60
        );
    }
    let mut response = ureq::get(format!("{BASE_URL}/{year}/day/{day}/input"))
        .header("Cookie", format!("session={session}"))
        .header("User-Agent", USER_AGENT)
        .call()
        .context("failed to download input")?;
    Ok(response.body_mut().read_to_string()?)
}

fn submit(session: &str, year: u32, day: u32, part: u32, answer: &str) -> Result<String> {
    let level = part.to_string();
    let mut response = ureq::post(format!("{BASE_URL}/{year}/day/{day}/answer"))
        .header("Cookie", format!("session={session}"))
        .header("User-Agent", USER_AGENT)
        .send_form([("level", level.as_str()), ("answer", answer)])
        .context("failed to submit answer")?;
    let html = response.body_mut().read_to_string()?;
    Ok(article_text(&html))
}

/// The text of the response's <article>, without tags.
fn article_text(html: &str) -> String {
    let body = html
        .split_once("<article")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</article>"))
        .map_or(html, |(article, _)| article);
    let mut text = String::new();
    let mut in_tag = false;
    for c in body.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
