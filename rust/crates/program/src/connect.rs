//! Letting the AI assistants on this computer start this program: for the installer, and by hand.

use std::path::PathBuf;
use std::process::ExitCode;

use dimension_connect::{Assistant, Place, connected, here, of_bits, offered};

use crate::{Outcome, refuse, say};

fn own() -> std::io::Result<(Place, PathBuf)> {
    let place = Place::own().ok_or_else(|| std::io::Error::other("Your own folder is not known."))?;
    Ok((place, std::env::current_exe()?))
}

/// As the exit code: what the person can choose from.
pub fn open() -> ExitCode {
    own().map_or(ExitCode::SUCCESS, |(place, _)| ExitCode::from(u8::try_from(offered(&place)).unwrap_or(0)))
}

/// As the exit code: those that are connected.
pub fn now() -> ExitCode {
    own().map_or(ExitCode::SUCCESS, |(place, program)| ExitCode::from(u8::try_from(connected(&place, &program)).unwrap_or(0)))
}

/// Connects the one the number stands for. The exit code stands for those that could not be changed.
pub fn bits(bits: &str) -> ExitCode {
    let bits = bits.parse().unwrap_or(0);
    let Some(chosen) = of_bits(bits).next() else { return ExitCode::SUCCESS };
    let failed = match own() {
        Ok((place, program)) => dimension_connect::bits(dimension_connect::choose(&place, &program, Some(chosen)).into_iter().map(|(one, _)| one)),
        Err(_) => bits,
    };
    ExitCode::from(u8::try_from(failed).unwrap_or(u8::MAX))
}

pub fn list() -> Outcome {
    let (place, program) = own()?;
    let line = |one: Assistant| format!("{:16}{:16}{}", one.id(), one.name(), if one.is_connected(&place, &program) { "connected" } else { "not connected" });
    let lines: Vec<String> = here(&place).into_iter().map(line).collect();
    say(&if lines.is_empty() { "No AI assistant that Dimension knows was found on this computer.".into() } else { lines.join("\n") })
}

pub fn choose(name: Option<&str>) -> Outcome {
    let (place, program) = own()?;
    let chosen = match name.map(|name| Assistant::by_id(name).ok_or(name)).transpose() {
        Ok(chosen) => chosen,
        Err(name) => return refuse(&format!("There is no assistant named {name}. `connect` lists those on this computer.")),
    };
    let failed = dimension_connect::choose(&place, &program, chosen);
    if !failed.is_empty() {
        return refuse(&failed.iter().map(|(one, why)| format!("{} was not changed: {why}.", one.name())).collect::<Vec<_>>().join("\n"));
    }
    say(&chosen.map_or_else(|| "No assistant is connected any more.".into(), |one| format!("{} is connected. Restart it.", one.name())))
}
