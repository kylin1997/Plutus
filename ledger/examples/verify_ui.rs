use plutus_ledger::{open, save, snapshot, sync};
use serde_json::{json, Value};
use std::{env, io, path::PathBuf};

fn main() -> Result<(), String> {
    let input: Value = serde_json::from_reader(io::stdin()).map_err(|e| e.to_string())?;
    let path = PathBuf::from(env::args_os().nth(1).ok_or("Missing test path")?);
    let mut db = open(&path)?;
    match input["command"].as_str() {
        Some("load_ledger") => {
            let mut state = snapshot(&db)?;
            state["cloud"] = json!(false);
            state["conflicts"] = sync::conflicts(&db)?;
            println!("{state}");
        }
        Some("validate_import") => {
            plutus_ledger::validate_import(&mut db, input["args"]["changes"].clone())?;
            println!("null");
        }
        Some("save_changes") => {
            let args = &input["args"];
            save(
                &mut db,
                args["changes"].clone(),
                args["operationId"].as_str().ok_or("Missing operation id")?,
            )?;
            println!("null");
        }
        _ => return Err("Unexpected command".into()),
    }
    Ok(())
}
