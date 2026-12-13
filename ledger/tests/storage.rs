use plutus_ledger::{
    save, snapshot,
    storage::{Location, Storage, DATABASE},
};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use uuid::Uuid;

struct Fixture {
    home: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let home = env::temp_dir().join(format!("plutus-storage-{}", Uuid::new_v4()));
        fs::create_dir(&home).unwrap();
        Self { home }
    }

    fn location(&self) -> Location {
        Location::mac(&self.home)
    }

    fn target(&self) -> PathBuf {
        let target = self.home.join("迁移后的账本");
        fs::create_dir(&target).unwrap();
        target
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_plutus"))
            .env("HOME", &self.home)
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn create_balance(storage: &mut Storage, name: &str, minor: u64) {
    save(
        &mut storage.db,
        json!([{"account":{
            "id":name,"category":"liquid","subtype":"储蓄卡","balance":minor,
            "name":name,"institution":"","note":"","revision":0,
            "mode":"simple","archived":false,"cash":null,"holdings":[],"deposits":[],"checked_at":null
        },"reason":"创建账户","checked":false}]),
        name,
    )
    .unwrap();
}

fn assert_cli_balance(output: Output, expected: &str) {
    assert!(output.status.success(), "{:?}", output);
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["data"]["net_worth_minor"], expected);
}

#[test]
fn relocate_moves_wal_history_and_preferences_and_cli_tracks_restore_default() {
    let fixture = Fixture::new();
    let location = fixture.location();
    let mut store = Storage::open(&location).unwrap();
    let original = store.dir.clone();
    assert_eq!(store.preferences().unwrap(), None);
    create_balance(&mut store, "bank", 1_234_567);
    store.set_hidden(true).unwrap();
    let before = snapshot(&store.db).unwrap();
    assert_eq!(before["history"].as_array().unwrap().len(), 1);
    assert_eq!(before["pending"], 1);
    assert!(
        fs::metadata(original.join("ledger.sqlite-wal"))
            .unwrap()
            .len()
            > 0
    );

    assert_cli_balance(fixture.cli(&["summary"]), "1234567");
    let target = fixture.target().canonicalize().unwrap();
    assert_eq!(store.relocate(&location, &target).unwrap(), None);
    assert_eq!(store.dir, target);
    assert!(!original.exists());
    assert_eq!(snapshot(&store.db).unwrap(), before);
    assert_eq!(store.preferences().unwrap(), Some(true));
    assert_cli_balance(fixture.cli(&["summary"]), "1234567");
    assert_eq!(
        fixture
            .cli(&[
                "summary",
                "--database",
                original.join(DATABASE).to_str().unwrap()
            ])
            .status
            .code(),
        Some(3)
    );

    drop(store);
    let mut reopened = Storage::open(&location).unwrap();
    assert_eq!(reopened.dir, target);
    assert_eq!(reopened.preferences().unwrap(), Some(true));
    create_balance(&mut reopened, "cash", 33);
    assert_eq!(
        reopened
            .relocate(&location, location.default_dir())
            .unwrap(),
        None
    );
    assert_eq!(reopened.dir, original);
    assert!(!target.exists());
    assert_eq!(location.active_dir().unwrap(), original);
    assert_cli_balance(fixture.cli(&["summary"]), "1234600");
}

#[test]
fn old_directory_keeps_unrelated_files_and_target_with_data_is_never_overwritten() {
    let fixture = Fixture::new();
    let location = fixture.location();
    let mut store = Storage::open(&location).unwrap();
    let original = store.dir.clone();
    create_balance(&mut store, "bank", 123);
    fs::write(original.join("my-export.csv"), "unrelated").unwrap();
    let target = fixture.target();
    let occupied = Location::new(target.clone(), None);
    let mut other = Storage::open(&occupied).unwrap();
    create_balance(&mut other, "bank", 999);
    let target_db = other.dir.join(DATABASE);
    drop(other);

    assert!(store.relocate(&location, &target).is_err());
    assert_eq!(store.dir, original);
    assert_cli_balance(fixture.cli(&["summary"]), "123");
    assert_cli_balance(
        fixture.cli(&["summary", "--database", target_db.to_str().unwrap()]),
        "999",
    );

    let empty = fixture.home.join("empty");
    fs::create_dir(&empty).unwrap();
    assert_eq!(store.relocate(&location, &empty).unwrap(), None);
    assert!(!original.join(DATABASE).exists());
    assert!(!original.join("writer.lock").exists());
    assert_eq!(
        fs::read_to_string(original.join("my-export.csv")).unwrap(),
        "unrelated"
    );

    let journal = original.join("ledger.sqlite-journal");
    fs::write(&journal, "leftover app file").unwrap();
    assert!(store.relocate(&location, location.default_dir()).is_err());
    assert_eq!(fs::read_to_string(&journal).unwrap(), "leftover app file");
    fs::remove_file(journal).unwrap();

    assert_eq!(
        store.relocate(&location, location.default_dir()).unwrap(),
        None
    );
    assert_eq!(store.dir, original);
    assert!(!empty.exists());
    assert_eq!(
        fs::read_to_string(original.join("my-export.csv")).unwrap(),
        "unrelated"
    );
    assert_cli_balance(fixture.cli(&["summary"]), "123");
}

#[test]
fn failed_activation_leaves_original_readable_and_rolls_back_copy() {
    let fixture = Fixture::new();
    let directory = fixture.home.join("source");
    let pointer = fixture.home.join("directory.json");
    let location = Location::new(directory, Some(pointer.clone()));
    let mut store = Storage::open(&location).unwrap();
    let original = store.dir.clone();
    create_balance(&mut store, "bank", 123);
    fs::create_dir(&pointer).unwrap();
    let target = fixture.target();

    assert!(store.relocate(&location, &target).is_err());
    assert_eq!(store.dir, original);
    assert_eq!(snapshot(&store.db).unwrap()["accounts"][0]["balance"], 123);
    assert!(original.join(DATABASE).is_file());
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
}

#[test]
fn selected_directory_missing_db_cannot_silently_create_one() {
    let fixture = Fixture::new();
    let location = fixture.location();
    let mut store = Storage::open(&location).unwrap();
    let target = fixture.target();
    assert_eq!(store.relocate(&location, &target).unwrap(), None);
    drop(store);
    fs::remove_file(target.join(DATABASE)).unwrap();

    assert!(Storage::open(&location).is_err());
    assert!(plutus_ledger::open_existing(&target.join(DATABASE)).is_err());
    assert_eq!(fixture.cli(&["summary"]).status.code(), Some(3));
    assert!(!target.join(DATABASE).exists());
}

#[test]
fn same_directory_is_a_no_op_and_nested_target_is_rejected() {
    let fixture = Fixture::new();
    let location = fixture.location();
    let mut store = Storage::open(&location).unwrap();
    assert_eq!(
        store.relocate(&location, location.default_dir()).unwrap(),
        None
    );
    let nested = store.dir.join(Path::new("child"));
    fs::create_dir(&nested).unwrap();
    assert!(store.relocate(&location, &nested).is_err());
    assert!(store.dir.join(DATABASE).is_file());
    assert_eq!(fs::read_dir(nested).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn replacing_source_path_during_session_cannot_delete_another_ledger() {
    let fixture = Fixture::new();
    let location = fixture.location();
    let mut store = Storage::open(&location).unwrap();
    create_balance(&mut store, "bank", 123);
    let origin = store.dir.clone();
    let relocated_externally = fixture.home.join("externally moved");
    fs::rename(&origin, &relocated_externally).unwrap();
    let mut unrelated = Storage::open(&location).unwrap();
    create_balance(&mut unrelated, "bank", 999);

    let target = fixture.target();
    assert!(store.open_sync_connection().is_err());
    assert!(store.relocate(&location, &target).is_err());
    assert_cli_balance(fixture.cli(&["summary"]), "999");
    assert!(relocated_externally.join(DATABASE).exists());
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
}
