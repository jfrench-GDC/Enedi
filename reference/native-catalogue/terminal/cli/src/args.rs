use std::env;
use std::path::PathBuf;

pub const DEFAULT_DB: &str = "data/session.sqlite";

#[derive(Debug, Clone)]
pub struct Args {
    pub scenario: PathBuf,
    pub db: String,
    pub campaign: Option<String>,
    pub resume: Option<String>,
    pub seed: Option<i64>,
    pub force: bool,
    pub validate: bool,
    pub rust_import: bool,
    pub print_state: bool,
    pub manual: bool,
    pub demo: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug)]
pub struct ParseError {
    pub message: String,
    pub code: i32,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 2,
        }
    }
}

pub fn parse_env() -> Result<Args, ParseError> {
    parse(env::args().skip(1))
}

pub fn parse<I, S>(argv: I) -> Result<Args, ParseError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut scenario = None;
    let mut db = env::var("DM_DB").unwrap_or_else(|_| DEFAULT_DB.to_string());
    let mut campaign = None;
    let mut resume = None;
    let mut seed = None;
    let mut force = false;
    let mut validate = false;
    let mut rust_import = false;
    let mut print_state = false;
    let mut manual = false;
    let mut demo = false;
    let mut provider = None;
    let mut model = None;

    let mut args = argv.into_iter().map(|item| item.as_ref().to_string());
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "-h" | "--help" => {
                return Err(ParseError {
                    message: usage(),
                    code: 0,
                });
            }
            "--scenario" => scenario = Some(PathBuf::from(need(&mut args, "--scenario")?)),
            "--db" => db = need(&mut args, "--db")?,
            "--campaign" => campaign = Some(need(&mut args, "--campaign")?),
            "--resume" => resume = Some(need(&mut args, "--resume")?),
            "--seed" => {
                let raw = need(&mut args, "--seed")?;
                seed = Some(raw.parse().map_err(|_| {
                    ParseError::new(format!("--seed must be an integer, not {raw:?}"))
                })?);
            }
            "--force" => force = true,
            "--validate" => validate = true,
            "--rust-import" => rust_import = true,
            "--print-state" => print_state = true,
            "--manual" => manual = true,
            "--demo" => demo = true,
            "--provider" => provider = Some(need(&mut args, "--provider")?),
            "--model" => model = Some(need(&mut args, "--model")?),
            other if other.starts_with('-') => {
                return Err(ParseError::new(format!("unknown flag {other}")));
            }
            other => {
                return Err(ParseError::new(format!("unexpected argument {other}")));
            }
        }
    }

    let scenario = scenario.ok_or_else(|| ParseError::new("--scenario is required"))?;
    Ok(Args {
        scenario,
        db,
        campaign,
        resume,
        seed,
        force,
        validate,
        rust_import,
        print_state,
        manual,
        demo,
        provider,
        model,
    })
}

fn need(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, ParseError> {
    args.next()
        .ok_or_else(|| ParseError::new(format!("{flag} needs a value")))
}

pub fn usage() -> String {
    "enedi --scenario PATH [--db PATH] [--campaign ID] [--resume ID] [--seed N]\n\
     [--force] [--validate] [--rust-import] [--print-state] [--manual] [--demo]\n\
     A human-led --manual game does not need a model."
        .into()
}
