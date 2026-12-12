mod bundle;
mod draft;
mod model;
mod review;

#[cfg(test)]
mod tests;

use bundle::{Result, error, read_json, read_tree, write_new, write_tree};
use std::{env, fs, path::Path};

const USAGE: &str = "\
Usage:
  agentos-acp-generator acp.discovery.validate SYSTEM EVIDENCE
  agentos-acp-generator acp.discovery.import SYSTEM EVIDENCE NEW_INTAKE
  agentos-acp-generator acp.draft.generate INTAKE NEW_DRAFT
  agentos-acp-generator acp.draft.review DRAFT DECISIONS NEW_RECEIPT
  agentos-acp-generator acp.package.key-public SIGNING_SEED NEW_PUBLIC_KEY
  agentos-acp-generator acp.package.build DRAFT REVIEW SIGNING_SEED NEW_PACKAGE
  agentos-acp-generator acp.package.verify PACKAGE TRUSTED_PUBLIC_KEY
";

fn reject_nested_output(source: &Path, target: &Path) -> Result<()> {
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if fs::canonicalize(parent)?.starts_with(fs::canonicalize(source)?) {
        return Err(error("Write outputs outside read-only bundle inputs"));
    }
    Ok(())
}

fn run(args: &[String]) -> Result<()> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--help" | "-h"] => print!("{USAGE}"),
        ["acp.discovery.validate", system, evidence] => {
            let spec: model::Specification = read_json(Path::new(system))?;
            let files = read_tree(Path::new(evidence))?;
            spec.validate(&files)?;
            println!(
                "Validated {} frozen files plus their checksum index",
                files.len() - 1
            );
        }
        ["acp.discovery.import", system, evidence, out] => {
            let spec = read_json(Path::new(system))?;
            reject_nested_output(Path::new(evidence), Path::new(out))?;
            let intake = draft::intake(&spec, read_tree(Path::new(evidence))?)?;
            write_tree(Path::new(out), &intake)?;
            println!("Imported frozen discovery into {out}");
        }
        ["acp.draft.generate", intake, out] => {
            reject_nested_output(Path::new(intake), Path::new(out))?;
            let files = draft::generate(&read_tree(Path::new(intake))?)?;
            write_tree(Path::new(out), &files)?;
            println!("Generated a disabled, unverified draft at {out}");
        }
        ["acp.draft.review", draft_path, decisions, out] => {
            let files = read_tree(Path::new(draft_path))?;
            reject_nested_output(Path::new(draft_path), Path::new(out))?;
            let candidate = read_json(Path::new(decisions))?;
            write_new(Path::new(out), &review::record(&files, &candidate)?)?;
            println!("Recorded the review at {out}");
        }
        ["acp.package.key-public", seed, out] => {
            let key = review::load_signing_key(Path::new(seed))?;
            let public = format!("{}\n", hex::encode(key.verifying_key().as_bytes()));
            write_new(Path::new(out), public.as_bytes())?;
        }
        ["acp.package.build", draft_path, decision, seed, out] => {
            let files = read_tree(Path::new(draft_path))?;
            reject_nested_output(Path::new(draft_path), Path::new(out))?;
            let decision = read_json(Path::new(decision))?;
            let key = review::load_signing_key(Path::new(seed))?;
            write_tree(Path::new(out), &review::build(&files, &decision, &key)?)?;
            println!("Built a signed, reviewed draft at {out}");
        }
        ["acp.package.verify", package, trusted_key] => {
            let key = review::load_verifying_key(Path::new(trusted_key))?;
            review::verify(read_tree(Path::new(package))?, &key)?;
            println!("Verified the signed package and bound review");
        }
        _ => return Err(error(USAGE)),
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
