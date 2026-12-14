import functools
import http.server
import json
import os
from pathlib import Path
import plistlib
import socket
import subprocess
import tempfile
import threading
import time


ROOT = Path(__file__).resolve().parent.parent
TAURI = ROOT / "node_modules/.bin/tauri"
DEMO = ROOT / "ledger/target/debug/examples/verify_ui"
BEFORE = "0.1.0"
AFTER = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["version"]


def run(*args, env=None, **kwargs):
    return subprocess.run(args, cwd=ROOT, env=env, check=True, **kwargs)


def capture(*args, env=None, data=None):
    return json.loads(run(*args, env=env, input=data, text=True, stdout=subprocess.PIPE).stdout)


def ledger(home, command, **args):
    return capture(DEMO, home, "managed", data=json.dumps({"command": command, "args": args}))


def smoke_ledger(work):
    home = work / "home"
    home.mkdir()
    custom = work / "Custom household ledger"
    custom.mkdir()
    ledger(home, "save_changes", operationId="prepare", changes=[{
        "account": {
            "id": "updater-test", "category": "liquid", "subtype": "储蓄卡", "name": "升级验证",
            "institution": "", "note": "", "balance": 12345, "revision": 0, "archived": False,
            "checked_at": None, "mode": "simple", "cash": None, "deposits": [], "holdings": [],
        }, "reason": "创建账户", "checked": False,
    }])
    ledger(home, "set_amount_visibility", hidden=True)
    ledger(home, "relocate_data_directory", directory=str(custom))
    state = ledger(home, "load_ledger")
    assert Path(state["storage"]["directory"]).samefile(custom)
    assert state["storage"]["hidden_amounts"]
    assert state["pending"] == 1
    return home, state


def app_info(app):
    return plistlib.loads((app / "Contents/Info.plist").read_bytes())


def app_version(app):
    return app_info(app)["CFBundleShortVersionString"]


def wait_for_report(reports, version, stages, process, wait_for_restart=False):
    path = reports / f"{version}.json"
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        if path.exists():
            try:
                report = json.loads(path.read_text())
            except json.JSONDecodeError:
                time.sleep(0.1)
                continue
            if report["stage"] in {*stages, "error"}:
                return report
        if process.poll() is not None and not wait_for_restart:
            raise RuntimeError(f"Plutus exited before writing {version} report ({process.returncode})")
        time.sleep(0.1)
    raise TimeoutError(f"Timed out waiting for {version} to reach {stages}")


def wait_for_exit(pid):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        time.sleep(0.1)
    raise TimeoutError(f"Plutus process {pid} did not close its ledger")


def smoke_run(app, work, name, home, expected_error=None):
    reports = work / name
    reports.mkdir()
    info = app_info(app)
    binary = app / "Contents/MacOS" / info["CFBundleExecutable"]
    log = reports / "process.log"
    with log.open("wb") as output:
        process = subprocess.Popen(
            [binary, "--plutus-updater-smoke", home, reports], cwd=ROOT,
            stdout=output, stderr=subprocess.STDOUT, start_new_session=True,
        )
        try:
            original = wait_for_report(reports, BEFORE, {"current", "install"}, process)
            if expected_error is None:
                assert original["stage"] == "install", original
                current = wait_for_report(reports, AFTER, {"current"}, process, wait_for_restart=True)
                assert current["stage"] == "current", current
                assert current["pid"] != original["pid"], current
                assert app_version(app) == AFTER
                wait_for_exit(current["pid"])
            else:
                assert original["stage"] == "error" and original["failed_stage"] == expected_error, original
                assert app_version(app) == BEFORE
            process.wait(timeout=30)
            assert (process.returncode == 0) == (expected_error is None), original
        finally:
            for report in reports.glob("*.json"):
                print(name, report.read_text().strip(), flush=True)
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=10)
            if log.stat().st_size:
                print(log.read_text(errors="replace"), flush=True)


def main():
    assert BEFORE != AFTER
    with tempfile.TemporaryDirectory(prefix="plutus-update-smoke-") as tmp:
        work = Path(tmp).resolve()
        feed = work / "feed"
        feed.mkdir()
        offline = threading.Event()

        class FeedHandler(http.server.SimpleHTTPRequestHandler):
            def do_GET(self):
                if offline.is_set():
                    self.connection.shutdown(socket.SHUT_RDWR)
                    self.close_connection = True
                    return
                super().do_GET()

        handler = functools.partial(FeedHandler, directory=feed)
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                check_updater(work, feed, server.server_port, offline)
            finally:
                server.shutdown()
                thread.join()


def check_updater(work, feed, port, offline):
    key = work / "updater.key"
    run(TAURI, "signer", "generate", "--ci", "--password", "", "--write-keys", key)
    public_key = key.with_suffix(".key.pub").read_text().strip()
    base_url = f"http://127.0.0.1:{port}"
    build_env = dict(
        os.environ, PLUTUS_UPDATER_PUBKEY=public_key, PLUTUS_UPDATER_TEST_URL=f"{base_url}/latest.json",
    )
    installed = work / "Applications/Plutus.app"
    candidate = work / "candidate/Plutus.app"
    run("bash", "scripts/build-mac-app.sh", installed, env=dict(build_env, PLUTUS_BUILD_SMOKE_VERSION=BEFORE))
    run("bash", "scripts/build-mac-app.sh", candidate, env=dict(build_env, PLUTUS_BUILD_SMOKE_VERSION=AFTER))
    assert app_version(installed) == BEFORE and app_version(candidate) == AFTER

    run("bash", "scripts/make-mac-update.sh", candidate, feed, base_url, env=dict(
        build_env, PLUTUS_BUILD_SMOKE_VERSION=AFTER, TAURI_SIGNING_PRIVATE_KEY_PATH=str(key),
        TAURI_SIGNING_PRIVATE_KEY_PASSWORD="", PLUTUS_RELEASE_NOTES="Mac updater smoke",
    ))
    run("cargo", "build", "--locked", "--manifest-path", "ledger/Cargo.toml", "--example", "verify_ui")
    home, before = smoke_ledger(work)
    cli = installed / "Contents/Helpers/plutus"
    cli_env = dict(os.environ, HOME=str(home))
    assert capture(cli, "summary", "--json", env=cli_env)["data"]["net_worth_minor"] == "12345"

    manifest = feed / "latest.json"
    original = json.loads(manifest.read_text())
    archive = feed / Path(original["platforms"]["macos-universal"]["url"]).name
    offline.set()
    try:
        smoke_run(installed, work, "connection-interrupted", home, expected_error="check")
    finally:
        offline.clear()
    assert ledger(home, "load_ledger") == before

    with archive.open("ab") as stream:
        archive_size = stream.tell()
        stream.write(b"tampered package")
    smoke_run(installed, work, "bad-package", home, expected_error="download")
    with archive.open("r+b") as stream:
        stream.truncate(archive_size)
    assert ledger(home, "load_ledger") == before

    major, minor, patch = map(int, AFTER.split("."))
    altered = {**original, "version": f"{major}.{minor}.{patch + 1}"}
    manifest.write_text(json.dumps(altered))
    smoke_run(installed, work, "bad-version", home, expected_error="download")
    manifest.write_text(json.dumps(original))
    assert ledger(home, "load_ledger") == before

    mode = installed.parent.stat().st_mode & 0o777
    installed.parent.chmod(0o555)
    try:
        assert not os.access(installed.parent, os.W_OK)
        smoke_run(installed, work, "read-only-location", home, expected_error="install")
    finally:
        installed.parent.chmod(mode)
    assert ledger(home, "load_ledger") == before

    smoke_run(installed, work, "valid-update", home)
    run("codesign", "--verify", "--deep", "--strict", installed)
    run("lipo", cli, "-verify_arch", "arm64", "x86_64")
    assert ledger(home, "load_ledger") == before
    assert capture(cli, "summary", "--json", env=cli_env)["data"]["net_worth_minor"] == "12345"
    print("PASS macOS refused interrupted feed, tampered package, mismatched version and read-only install. Signed update restarted and kept the custom ledger and CLI.")


if __name__ == "__main__":
    main()
