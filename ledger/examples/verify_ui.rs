use plutus_ledger::{
    open, save, snapshot,
    storage::{Location, Storage},
    sync,
};
use serde_json::{json, Value};
use std::{env, io, path::PathBuf};

fn main() -> Result<(), String> {
    let input: Value = serde_json::from_reader(io::stdin()).map_err(|e| e.to_string())?;
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("Missing test path")?);
    let location = args.next().map(|_| Location::mac(&path));
    let mut store = location.as_ref().map(Storage::open).transpose()?;
    let mut plain_db = if store.is_none() {
        Some(open(&path)?)
    } else {
        None
    };
    let result = match input["command"].as_str() {
        Some("set_amount_visibility") => {
            store
                .as_ref()
                .ok_or("Missing managed storage")?
                .set_hidden(
                    input["args"]["hidden"]
                        .as_bool()
                        .ok_or("Missing hidden flag")?,
                )?;
            Value::Null
        }
        Some("relocate_data_directory") => {
            let storage = store.as_mut().ok_or("Missing managed storage")?;
            let target = PathBuf::from(
                input["args"]["directory"]
                    .as_str()
                    .ok_or("Missing target")?,
            );
            let cleanup_warning = storage.relocate(location.as_ref().unwrap(), &target)?;
            json!({"directory": storage.dir, "cleanup_warning": cleanup_warning})
        }
        _ => {
            let db = match store.as_mut() {
                Some(storage) => &mut storage.db,
                None => plain_db.as_mut().unwrap(),
            };
            let mut result = ledger_command(db, &input)?;
            if input["command"] == "load_ledger" {
                if let (Some(storage), Some(location)) = (&store, &location) {
                    result["storage"] = json!({
                        "directory": storage.dir,
                        "default_directory": location.default_dir(),
                        "can_relocate": location.can_relocate(),
                        "hidden_amounts": storage.preferences()?,
                    });
                }
            }
            result
        }
    };
    println!("{result}");
    Ok(())
}

fn ledger_command(db: &mut rusqlite::Connection, input: &Value) -> Result<Value, String> {
    match input["command"].as_str() {
        Some(command @ ("loan_schedule" | "loan_simulate")) => {
            use plutus_ledger::loan;
            let terms =
                serde_json::from_value(input["args"]["loan"].clone()).map_err(|e| e.to_string())?;
            if command == "loan_schedule" {
                Ok(json!(loan::schedule(&terms).map_err(|e| e.to_string())?))
            } else {
                let scenario = serde_json::from_value(input["args"]["scenario"].clone())
                    .map_err(|e| e.to_string())?;
                Ok(json!(
                    loan::simulate(&terms, &scenario).map_err(|e| e.to_string())?
                ))
            }
        }
        Some("load_ledger") => {
            let mut state = snapshot(db)?;
            state["cloud"] = json!(false);
            state["conflicts"] = sync::conflicts(db)?;
            Ok(state)
        }
        Some("validate_import") => {
            plutus_ledger::validate_import(db, input["args"]["changes"].clone())?;
            Ok(Value::Null)
        }
        Some("save_changes") => {
            let args = &input["args"];
            save(
                db,
                args["changes"].clone(),
                args["operationId"].as_str().ok_or("Missing operation id")?,
            )?;
            Ok(Value::Null)
        }
        _ => Err("Unexpected command".into()),
    }
}
