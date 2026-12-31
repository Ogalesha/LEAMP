#!/usr/bin/env python3
"""Exercise each PHP/web/database combination against the native service manager.

Run only on a disposable CI host, after installing the newly built package.
The caller supplies administrator authorization for exact test host mappings.
"""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

binary_dir = Path(sys.argv[1]).resolve()
mac = sys.platform == "darwin"
gateway_address = "127.0.0.1" if mac else "127.0.0.2"
base = Path(tempfile.mkdtemp(prefix="lw-accept-", dir=Path.home()))
for name in ("config", "data", "state", "runtime"):
    (base / name).mkdir(mode=0o700)
runtime_parent = base / "runtime" if mac else Path(os.environ["XDG_RUNTIME_DIR"])
env = os.environ | {"XDG_CONFIG_HOME": str(base / "config"), "XDG_DATA_HOME": str(base / "data"), "XDG_STATE_HOME": str(base / "state"), "XDG_RUNTIME_DIR": str(runtime_parent)}
sock = runtime_parent / "leamp/leamp.sock"
uid = subprocess.check_output(["id", "-u"], text=True).strip()
if not mac:
    shim_dir = base / "bin"
    shim_dir.mkdir()
    pkexec = shim_dir / "pkexec"
    pkexec.write_text(
        "#!/bin/sh\n"
        'PKEXEC_UID="${PKEXEC_UID:-$(id -u)}"\n'
        "export PKEXEC_UID\n"
        'exec sudo -n env PKEXEC_UID="$PKEXEC_UID" "$@"\n'
    )
    pkexec.chmod(0o755)
    env["PATH"] = f"{shim_dir}:{env['PATH']}"
    env["PKEXEC_UID"] = uid


def request(kind, data=None, allow_error=False):
    payload = {"type": kind}
    if data is not None:
        payload["data"] = data
    with socket.socket(socket.AF_UNIX) as connection:
        connection.settimeout(120)
        connection.connect(str(sock))
        connection.sendall(json.dumps({"version": 1, "payload": payload}).encode() + b"\n")
        result = b""
        while not result.endswith(b"\n"):
            chunk = connection.recv(65536)
            assert chunk, "Daemon closed the socket without a response"
            result += chunk
    response = json.loads(result)["payload"]
    if allow_error:
        return response
    assert response["type"] != "error", response
    return response.get("data")


def helper(operation, data):
    subprocess.run(["sudo", "env", f"PKEXEC_UID={uid}", str(binary_dir / "leamp-helper"), operation], input=data, check=True)


def cli(*args, allow_error=False, timeout=600):
    result = subprocess.run(
        [str(binary_dir / "leamp"), *args],
        env=env,
        text=True,
        capture_output=True,
        timeout=timeout,
    )
    if not allow_error:
        assert result.returncode == 0, (args, result.stdout, result.stderr)
    return result


def snapshot_names(project):
    payload = json.loads(cli("db", "snapshot", "list", project, "--json").stdout)
    items = payload.get("data", payload)
    return [item["name"] for item in items]


def php_literal(value):
    return "'" + value.replace("\\", "\\\\").replace("'", "\\'") + "'"


def database_php(values, driver):
    if driver == "sqlite":
        dsn = "sqlite:" + values["DB_DATABASE"]
        credentials = ", null, null"
    else:
        dsn = f"{driver}:host={values['DB_HOST']};port={values['DB_PORT']};dbname={values['DB_DATABASE']}"
        credentials = f", {php_literal(values['DB_USERNAME'])}, {php_literal(values['DB_PASSWORD'])}"
    return f"""<?php
header('Content-Type: text/plain');
$pdo = new PDO({php_literal(dsn)}{credentials}, [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
$op = $_GET['op'] ?? 'read';
if ($op === 'init') {{
    $pdo->exec('DROP TABLE IF EXISTS marker');
    $pdo->exec('CREATE TABLE marker (id INTEGER PRIMARY KEY, marker_value TEXT NOT NULL)');
    $stmt = $pdo->prepare('INSERT INTO marker (id, marker_value) VALUES (1, ?)');
    $stmt->execute([$_GET['value'] ?? '']);
    echo 'initialized';
}} elseif ($op === 'set') {{
    $stmt = $pdo->prepare('UPDATE marker SET marker_value = ? WHERE id = 1');
    $stmt->execute([$_GET['value'] ?? '']);
    echo 'updated';
}} elseif ($op === 'count') {{
    echo $pdo->query('SELECT count(*) FROM marker')->fetchColumn();
}} else {{
    echo $pdo->query('SELECT marker_value FROM marker WHERE id = 1')->fetchColumn();
}}
"""


def mcp_call(process, payload):
    process.stdin.write(json.dumps(payload) + "\n")
    process.stdin.flush()
    line = process.stdout.readline()
    assert line, "MCP server closed stdout without a reply"
    return json.loads(line)


def new_project_input(project, **overrides):
    payload = {
        "path": project["path"],
        "name": project["name"],
        "hostname": project["hostname"],
        "additional_domains": project.get("additional_domains") or [],
        "web_port": project["web_port"],
        "database_port": project["database_port"],
        "document_root": project["document_root"],
        "profile": project["profile"],
        "web_server": project["web_server"],
        "php": project["php"],
        "composer": project["composer"],
        "node": project["node"],
        "database": project["database"],
        "cache": project["cache"],
        "supervisor": project["supervisor"],
        "cron": project["cron"],
        "cron_preset": False,
        "clear_cron": False,
        "mail": project["mail"],
        "php_settings": project.get("php_settings"),
        "xdebug_enabled": project.get("xdebug", {}).get("enabled"),
        "autostart": project["autostart"],
    }
    payload.update(overrides)
    return payload


class McpClient:
    """One initialized MCP session for functional acceptance checks."""

    def __init__(self, extra_env=None):
        self.process = subprocess.Popen(
            [str(binary_dir / "leamp-mcp")],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            env=env | (extra_env or {}),
        )
        self.next_id = 0
        initialized = self.request(
            "initialize",
            {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "acceptance", "version": "1"},
            },
        )
        assert initialized["result"]["serverInfo"]["name"] == "leamp", initialized
        self.process.stdin.write(
            json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"
        )
        self.process.stdin.flush()

    def request(self, method, params=None):
        self.next_id += 1
        payload = {"jsonrpc": "2.0", "id": self.next_id, "method": method}
        if params is not None:
            payload["params"] = params
        return mcp_call(self.process, payload)

    def _tool(self, name, arguments=None):
        reply = self.request(
            "tools/call", {"name": name, "arguments": arguments or {}}
        )
        assert "result" in reply, reply
        result = reply["result"]
        content = result.get("content", [])
        assert content and content[0]["type"] == "text", result
        return result["isError"], content[0]["text"]

    def ok_json(self, name, arguments=None):
        failed, text = self._tool(name, arguments)
        assert not failed, (name, text)
        return json.loads(text)

    def ok_text(self, name, arguments=None):
        failed, text = self._tool(name, arguments)
        assert not failed, (name, text)
        return text

    def error(self, name, arguments=None):
        failed, text = self._tool(name, arguments)
        assert failed, (name, text)
        return text

    def close(self):
        if self.process.poll() is None:
            try:
                self.process.stdin.close()
            except OSError:
                pass
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.terminate()
                self.process.wait(timeout=10)

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        self.close()


def wait_for_daemon(process):
    for _ in range(240):
        if sock.is_socket():
            try:
                if request("status")["ready"]:
                    return
            except OSError:
                pass
        assert process.poll() is None, "Daemon did not start"
        time.sleep(0.25)
    raise AssertionError("Daemon did not finish restoring projects")


mcp = None
daemon = subprocess.Popen([str(binary_dir / "leampd")], env=env)
try:
    wait_for_daemon(daemon)
    mcp = subprocess.Popen(
        [str(binary_dir / "leamp-mcp")],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        env=env,
    )
    before_init = mcp_call(mcp, {"jsonrpc": "2.0", "id": 0, "method": "tools/list"})
    assert before_init["error"]["code"] == -32002, before_init
    initialized = mcp_call(mcp, {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "acceptance", "version": "1"}}})
    assert initialized["result"]["serverInfo"]["name"] == "leamp"
    mcp.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
    mcp.stdin.flush()
    status = mcp_call(mcp, {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "leamp_status", "arguments": {}}})
    assert not status["result"]["isError"], status
    duplicate_init = mcp_call(mcp, {"jsonrpc": "2.0", "id": 3, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})
    assert duplicate_init["error"]["code"] == -32600, duplicate_init
    listed = mcp_call(mcp, {"jsonrpc": "2.0", "id": 4, "method": "tools/list"})
    tool_names = [tool["name"] for tool in listed["result"]["tools"]]
    assert len(tool_names) == 43, tool_names
    for required in (
        "leamp_setup",
        "leamp_settings",
        "leamp_project_update",
        "leamp_xdebug",
        "leamp_cms_connection",
        "leamp_shell_integration_status",
        "leamp_shell_integration_install",
        "leamp_shell_integration_remove",
        "leamp_ca_repair",
        "leamp_ca_remove",
        "leamp_data_purge",
        "leamp_project_folders_list",
        "leamp_project_folder_create",
        "leamp_project_folder_update",
        "leamp_project_folder_delete",
        "leamp_project_folder_assign",
        "leamp_project_folder_unassign",
    ):
        assert required in tool_names, required
    mcp.terminate()
    mcp.wait(timeout=10)
    mcp = None
    oversized = subprocess.run([str(binary_dir / "leamp-mcp")], input=" " * (1024 * 1024 + 1) + "\n", text=True, capture_output=True, env=env, timeout=10, check=True)
    assert json.loads(oversized.stdout)["error"]["code"] == -32600
    domains = [f"php8-{minor}-{web}-{db}.test" for minor in range(6) for web in ("nginx", "apache") for db in ("mariadb", "mysql", "postgres", "sqlite")]
    domains.append("php-update.test")
    # Fixtures are added through the raw protocol, so the managed block must
    # publish every domain up front: a start is refused until its domain maps
    # to the gateway address.
    domains.extend(["fault-one.test", "fault-two.test"])
    domains.extend(
        f"db-{label}-{engine}.test"
        for engine in ("mariadb", "mysql", "postgres", "sqlite")
        for label in ("a", "b")
    )
    helper("sync-hosts", json.dumps({"address": gateway_address, "domains": domains}).encode())
    if not mac:
        # The helper lock is global, even when callers use different profiles.
        ready = base / "integration-lock.ready"
        release_lock = base / "integration-lock.release"
        locker = subprocess.Popen(["sudo", "python3", "-c",
            "import fcntl,time,sys; from pathlib import Path; "
            "f=open('/etc/.leamp-integration.lock','a'); fcntl.flock(f,fcntl.LOCK_EX); "
            "Path(sys.argv[1]).write_text('ready'); "
            "exec(\"for _ in range(200):\\n if Path(sys.argv[2]).exists(): break\\n time.sleep(.05)\")",
            str(ready), str(release_lock)])
        for _ in range(200):
            if ready.exists():
                break
            time.sleep(0.025)
        assert ready.exists(), "Could not acquire the native integration lock"
        locked = subprocess.Popen(["sudo", "env", f"PKEXEC_UID={uid}", str(binary_dir / "leamp-helper"), "sync-hosts"], stdin=subprocess.PIPE)
        locked.stdin.write(json.dumps({"address": gateway_address, "domains": domains}).encode())
        locked.stdin.close()
        time.sleep(0.2)
        assert locked.poll() is None, "Privileged integration ignored the global lock"
        release_lock.write_text("release")
        locked.wait(timeout=10)
        locker.wait(timeout=10)
        assert locked.returncode == locker.returncode == 0
        print("PASS global privileged integration lock", flush=True)
    ca = request("ca_status")
    if mac:
        helper("install-ca", Path(ca["certificate"]).read_bytes())
    else:
        subprocess.run(
            [str(binary_dir / "leamp"), "ca", "install"],
            env=env,
            check=True,
        )
    registration = {name: str(base / name / "leamp") for name in ("config", "data", "state")}
    registration["runtime"] = str(runtime_parent / "leamp")
    helper("register-paths", json.dumps(registration).encode())
    ca = request("ca_status")
    assert ca["system_trusted"], ca
    assert ca["browser_trusted"], ca
    assert ca["trusted"], ca
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def fetch(url):
        """Reads a gateway URL, retrying startup failures from a just-restarted service."""
        last = None
        for _ in range(20):
            try:
                with opener.open(url, timeout=20) as response:
                    return response.read().decode()
            except urllib.error.HTTPError as error:
                if error.code not in (502, 503, 504):
                    raise
                last = error
            except (urllib.error.URLError, OSError) as error:
                last = error
            time.sleep(0.25)
        raise AssertionError(f"{url} did not become available: {last}")

    update_name = "php-update"
    update_path = base / update_name
    update_path.mkdir()
    (update_path / "index.php").write_text("<?php echo PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION;", encoding="utf-8")
    update_spec = {"path": str(update_path), "name": update_name, "hostname": f"{update_name}.test", "document_root": ".", "profile": "genericphp", "web_server": "nginx", "php": "8.5", "composer": "2", "node": "24", "database": "none", "cache": "none", "supervisor": {"enabled": False, "command": []}, "cron": [], "cron_preset": False, "mail": False, "autostart": False}
    added = request("project_add", update_spec)
    request("project_start", {"name": update_name})
    web_port = added["project"]["web_port"]
    assert fetch(f"https://{update_name}.test") == "8.5"
    changed = update_spec | {"web_server": "apache", "php": "8.4", "database": "mariadb", "cache": "redis", "mail": True, "autostart": True}
    updated = request("project_update", {"name": update_name, "input": changed})
    project = updated["project"]
    assert updated["running"], "an active project must restart after an update"
    assert project["id"] == added["project"]["id"]
    assert project["name"] == update_name and project["hostname"] == f"{update_name}.test"
    assert project["path"] == added["project"]["path"]
    assert project["web_port"] == web_port, "the direct web port must survive an update"
    assert project["php"] == "8.4" and project["web_server"] == "apache"
    assert project["database"] == "mariadb" and project["cache"] == "redis"
    assert project["database_port"] and project["database_port"] != project["web_port"]
    assert fetch(f"https://{update_name}.test") == "8.4"
    with opener.open(f"http://127.0.0.1:{web_port}/", timeout=20) as response:
        assert response.read().decode() == "8.4"
    domain_alias = "alias.php-update.test"
    domain_update = subprocess.run(
        [str(binary_dir / "leamp"), "project", "update", update_name, "--additional-domain", domain_alias, "--json"],
        env=env,
        text=True,
        capture_output=True,
        timeout=600,
    )
    assert domain_update.returncode == 0, (domain_update.stdout, domain_update.stderr)
    domain_status = request("project_get", {"name": update_name})
    assert domain_alias in domain_status["project"]["additional_domains"], domain_status
    assert domain_status["running"], "a running project must restart after domain sync"
    assert fetch(f"https://{domain_alias}") == "8.4"
    request("project_stop", {"name": update_name})
    stopped = request("project_update", {"name": update_name, "input": changed | {"database": "sqlite", "cache": "none", "mail": False}})
    assert not stopped["running"]
    assert stopped["project"]["database"] == "sqlite"
    assert stopped["project"]["database_port"] is None
    conditional_input = changed | {"database": "sqlite", "cache": "none", "mail": False, "autostart": False}
    conditional = request("project_update_if_current", {"name": update_name, "input": conditional_input, "expected": stopped["project"]})
    assert not conditional["project"]["autostart"]
    rejected = request("project_update_if_current", {"name": update_name, "input": changed, "expected": stopped["project"]}, allow_error=True)
    assert rejected["type"] == "error" and "changed while you were editing" in rejected["data"]["message"], rejected
    assert request("project_get", {"name": update_name})["project"] == conditional["project"]
    redis_config = base / "config/leamp/generated/redis" / f"{update_name}.conf"
    assert redis_config.is_file(), "the Redis configuration was not generated"
    subprocess.check_call([str(binary_dir / "leamp"), "php", update_name, "--", "-r", "exit(0);"], env=env)
    shim_dir = Path(env["XDG_RUNTIME_DIR"]) / "leamp/services/shims" / update_name
    assert shim_dir.is_dir(), "the project command shims were not generated"
    request("project_start", {"name": update_name})
    assert request("project_get", {"name": update_name})["running"]
    request("project_remove", {"name": update_name})
    try:
        request("project_get", {"name": update_name})
    except AssertionError as error:
        assert "not found" in str(error).lower(), error
    else:
        raise AssertionError("removed project is still configured")
    assert not redis_config.exists(), "removal left the generated Redis configuration behind"
    assert not shim_dir.exists(), "removal left the project command shims behind"
    assert (update_path / "index.php").is_file(), "Update or removal touched source files"
    print("PASS php-update: live settings update, restart, database switch, active delete", flush=True)
    # CLI project update/manage rewrites the managed hosts block from the
    # currently configured projects; restore the fixtures seeded up front for
    # the raw-protocol tests that follow.
    helper("sync-hosts", json.dumps({"address": gateway_address, "domains": domains}).encode())
    for minor in range(6):
        for web in ("nginx", "apache"):
            for db in ("mariadb", "mysql", "postgres", "sqlite"):
                name = f"php8-{minor}-{web}-{db}"
                path = base / name
                path.mkdir()
                spec = {"path": str(path), "name": name, "hostname": f"{name}.test", "document_root": ".", "profile": "genericphp", "web_server": web, "php": f"8.{minor}", "composer": "2", "node": "24", "database": db, "cache": "redis", "supervisor": {"enabled": False, "command": []}, "cron": [], "cron_preset": False, "mail": True, "autostart": False}
                request("project_add", spec)
                values = request("project_environment", {"name": name})
                if db == "sqlite":
                    dsn = "sqlite:" + values["DB_DATABASE"]
                else:
                    driver = "pgsql" if db == "postgres" else "mysql"
                    dsn = f"{driver}:host={values['DB_HOST']};port={values['DB_PORT']};dbname={values['DB_DATABASE']}"
                quote = lambda value: "'" + value.replace("\\", "\\\\").replace("'", "\\'") + "'"
                source = (
                    "<?php $pdo = new PDO("
                    + quote(dsn)
                    + ", "
                    + quote(values.get("DB_USERNAME", ""))
                    + ", "
                    + quote(values.get("DB_PASSWORD", ""))
                    + "); "
                    "if ($pdo->query('SELECT 1')->fetchColumn() != 1) { http_response_code(500); exit('database failed'); } "
                    "$im = new Imagick(); $im->newImage(8, 8, new ImagickPixel('#123456'), 'png'); "
                    "$im->setImageFormat('jpeg'); $blob = $im->getImageBlob(); "
                    "$copy = new Imagick(); $copy->readImageBlob($blob); "
                    "if ($copy->getImageWidth() !== 8) { http_response_code(500); exit('imagick failed'); } "
                    "if (!extension_loaded('xdebug') || !str_contains((string) ini_get('xdebug.mode'), 'debug')) { http_response_code(500); exit('xdebug failed'); } "
                    "echo PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION.' database OK';"
                )
                (path / "index.php").write_text(source)
                request("project_start", {"name": name})
                body = fetch(f"https://{name}.test")
                assert body == f"8.{minor} database OK", f"https://{name}.test returned {body!r}"
                status = request("project_get", {"name": name})
                assert status["running"]
                web_port = status["project"]["web_port"]
                assert web_port, "the project has no direct HTTP port"
                with opener.open(f"http://127.0.0.1:{web_port}/", timeout=20) as response:
                    body = response.read().decode()
                    assert body == f"8.{minor} database OK", f"direct HTTP port {web_port} returned {body!r}"
                if name == "php8-0-nginx-mariadb":
                    if not mac:
                        subprocess.run(["systemctl", "--user", "stop", "leamp-nginx"], env=env, check=True)
                        request("project_start", {"name": name})
                        assert fetch(f"https://{name}.test") == "8.0 database OK", "Start did not recover the stopped web server"
                    daemon.kill()
                    daemon.wait(timeout=30)
                    daemon = subprocess.Popen([str(binary_dir / "leampd")], env=env)
                    wait_for_daemon(daemon)
                    for _ in range(120):
                        if request("project_get", {"name": name})["running"]:
                            break
                        time.sleep(0.5)
                    else:
                        raise AssertionError("the restored project did not become running")
                    body = fetch(f"https://{name}.test")
                    assert body == f"8.{minor} database OK", f"recovered project returned {body!r}"
                    print("PASS daemon SIGKILL recovery: project restored and serving", flush=True)
                try:
                    socket.create_connection(("127.0.0.1", 80), timeout=0.5)
                except OSError:
                    pass
                else:
                    raise AssertionError("LEAMP must not listen on plain HTTP port 80")
                with socket.create_connection((values["REDIS_HOST"], int(values["REDIS_PORT"])), timeout=5) as redis:
                    redis.sendall(b"PING\r\n")
                    assert redis.recv(32).startswith(b"+PONG")
                with socket.create_connection((values["MAIL_HOST"], int(values["MAIL_PORT"])), timeout=5) as smtp:
                    assert smtp.recv(128).startswith(b"220")
                php_check = (
                    "if (!extension_loaded('pdo_pgsql') || !extension_loaded('redis') || !extension_loaded('imagick') || !extension_loaded('xdebug')) { fwrite(STDERR, 'required extension missing'); exit(1); } "
                    "if (!str_contains((string) ini_get('xdebug.mode'), 'debug') || !function_exists('xdebug_info')) { fwrite(STDERR, 'xdebug unavailable'); exit(1); } "
                    "$im = new Imagick(); $im->newImage(8, 8, new ImagickPixel('#123456'), 'png'); "
                    "$im->setImageFormat('jpeg'); $blob = $im->getImageBlob(); "
                    "$copy = new Imagick(); $copy->readImageBlob($blob); "
                    "if ($copy->getImageWidth() !== 8) { fwrite(STDERR, 'imagick roundtrip failed'); exit(1); } "
                    "$r = new Redis(); "
                    f"$r->connect('{values['REDIS_HOST']}', {int(values['REDIS_PORT'])}); "
                    "exit($r->ping() ? 0 : 1);"
                )
                subprocess.check_call([str(binary_dir / "leamp"), "php", name, "--", "-r", php_check], env=env)
                request("project_stop", {"name": name})
                assert not request("project_get", {"name": name})["running"]
                request("project_remove", {"name": name})
                assert (path / "index.php").is_file(), "Removal touched source files"
                print(f"PASS {name}: HTTPS, PDO, Redis, Mailpit, CLI, stop/remove", flush=True)
    # Database-only snapshots, export, and import must stay inside one project
    # and one engine. Two projects per engine prove A/B isolation.
    for engine in ("mariadb", "mysql", "postgres", "sqlite"):
        driver = "sqlite" if engine == "sqlite" else ("pgsql" if engine == "postgres" else "mysql")
        projects = {}
        postgres_pid = None

        def shared_postgres_pid():
            return subprocess.check_output(
                ["systemctl", "--user", "show", "--property=MainPID", "--value", "leamp-db-postgres"],
                env=env,
                text=True,
            ).strip()

        for label in ("a", "b"):
            name = f"db-{label}-{engine}"
            path = base / name
            path.mkdir()
            spec = {"path": str(path), "name": name, "hostname": f"{name}.test", "document_root": ".", "profile": "genericphp", "web_server": "nginx", "php": "8.5", "composer": "2", "node": "24", "database": engine, "cache": "none", "supervisor": {"enabled": False, "command": []}, "cron": [], "cron_preset": False, "mail": False, "autostart": False}
            request("project_add", spec)
            values = request("project_environment", {"name": name})
            (path / "db.php").write_text(database_php(values, driver), encoding="utf-8")
            request("project_start", {"name": name})
            if engine == "postgres" and not mac:
                pid = shared_postgres_pid()
                if label == "a":
                    postgres_pid = pid
                else:
                    assert pid == postgres_pid, "starting a second Postgres project restarted the shared server"
            projects[label] = (name, values)
        name_a, _ = projects["a"]
        name_b, _ = projects["b"]

        def db(project, op, value=""):
            suffix = f"&value={urllib.parse.quote(value)}" if op in ("init", "set") else ""
            return fetch(f"https://{project}.test/db.php?op={op}{suffix}")

        body = db(name_a, "init", "alpha")
        assert body == "initialized", f"{engine} init returned {body!r}"
        body = db(name_b, "init", "bravo")
        assert body == "initialized", f"{engine} init returned {body!r}"
        body = db(name_a, "read")
        assert body == "alpha", f"{engine} read returned {body!r}"
        body = db(name_b, "read")
        assert body == "bravo", f"{engine} read returned {body!r}"

        cli("db", "snapshot", "create", name_a, "--name", "baseline", "--json")
        if engine == "postgres" and not mac:
            assert shared_postgres_pid() == postgres_pid, "snapshot creation restarted shared PostgreSQL"
        names = snapshot_names(name_a)
        assert names == ["baseline"], names
        assert snapshot_names(name_b) == [], "snapshots leaked between projects"
        assert db(name_a, "set", "changed") == "updated"
        cli("db", "snapshot", "restore", name_a, "--latest", "--yes", "--json")
        assert db(name_a, "read") == "alpha", f"{engine} restore did not replace data"
        assert db(name_b, "read") == "bravo", f"{engine} restore touched another project"
        names = snapshot_names(name_a)
        assert "baseline" in names and any("safety" in name for name in names), names
        assert snapshot_names(name_b) == [], "restore leaked snapshots between projects"

        for suffix in ("sql", "sql.gz", "sql.zst"):
            destination = base / f"{engine}-export.{suffix}"
            cli("db", "export", name_a, str(destination), "--json")
            assert destination.is_file() and destination.stat().st_size > 0
            assert db(name_a, "set", "mutated-" + suffix) == "updated"
            cli("db", "import", name_a, str(destination), "--yes", "--json")
            assert db(name_a, "read") == "alpha", f"{engine} {suffix} import lost data"
            assert db(name_b, "read") == "bravo", f"{engine} {suffix} import touched another project"
            repeated = cli("db", "export", name_a, str(destination), allow_error=True)
            assert repeated.returncode != 0 and "already exists" in repeated.stderr, repeated

        cli("db", "snapshot", "create", name_a, "--name", "temporary", "--json")
        cli("db", "snapshot", "delete", name_a, "temporary", "--yes", "--json")
        assert "temporary" not in snapshot_names(name_a)
        cli("db", "snapshot", "cleanup", name_a, "--yes", "--json")
        assert snapshot_names(name_a) == []
        assert db(name_b, "read") == "bravo"

        if engine == "mariadb":
            first = subprocess.Popen([str(binary_dir / "leamp"), "db", "snapshot", "create", name_a, "--name", "parallel-one", "--json"], env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            second = subprocess.Popen([str(binary_dir / "leamp"), "db", "snapshot", "create", name_a, "--name", "parallel-two", "--json"], env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            for process in (first, second):
                stdout, stderr = process.communicate(timeout=600)
                assert process.returncode == 0, (stdout, stderr)
            assert sorted(snapshot_names(name_a)) == ["parallel-one", "parallel-two"]
            snapshots_root = base / "data/leamp/databases/snapshots"
            project_id = request("project_get", {"name": name_a})["project"]["id"].replace("-", "")
            payloads = list((snapshots_root / project_id).glob("*/database.sql.zst"))
            assert len(payloads) == 2, payloads
            for payload in payloads:
                payload.write_bytes(b"truncated")
            corrupted = snapshot_names(name_a)
            assert "parallel-one" not in corrupted and "parallel-two" not in corrupted, "corrupt snapshot was listed"
            cli("db", "snapshot", "cleanup", name_a, "--yes", "--json")

        for project in (name_a, name_b):
            request("project_stop", {"name": project})
            request("project_remove", {"name": project})
        print(f"PASS database {engine}: A/B isolation, snapshots, restore, SQL export/import", flush=True)

    # These fault tests run only on the disposable native CI host.
    fault_projects = []
    for name in ("fault-one", "fault-two"):
        path = base / name
        path.mkdir()
        (path / "index.php").write_text("<?php echo 'owned';")
        spec = {"path": str(path), "name": name, "hostname": f"{name}.test", "php": "8.5", "database": "none", "cache": "redis", "mail": True,
                "supervisor": {"enabled": True, "command": ["@php", "-r", "sleep(300);"]}, "autostart": False}
        request("project_add", spec)
        request("project_start", {"name": name})
        fault_projects.append(request("project_get", {"name": name}))
    config = base / "config/leamp/generated/nginx/nginx.conf"
    backup = config.with_suffix(".saved")
    config.rename(backup)
    config.mkdir()  # atomic config replacement must fail even when CI is root.
    failed = request("project_stop", {"name": "fault-one"}, allow_error=True)
    assert failed["type"] == "error", failed
    for name in ("fault-one", "fault-two"):
        status = request("project_get", {"name": name})
        assert status["recovery_needed"] and not status["running"], status
    config.rmdir()
    backup.rename(config)
    for name in ("fault-one", "fault-two"):
        request("project_stop", {"name": name})
        request("project_start", {"name": name})
    print("PASS failed shared rewrite: all affected projects need recovery", flush=True)

    # MCP functional coverage mirrors the desktop and CLI operations.
    mcp_path = base / "mcp-update"
    (mcp_path / "public").mkdir(parents=True)
    (mcp_path / "public/index.php").write_text("<?php echo 'mcp-update';", encoding="utf-8")
    mcp_relative = "~/" + str(mcp_path.relative_to(Path.home()))
    laravel_preset = ["@php", "artisan", "queue:work", "--sleep=3", "--tries=3", "--timeout=90"]
    symfony_preset = ["@php", "bin/console", "messenger:consume", "async", "--time-limit=3600"]
    with McpClient() as client:
        settings = client.ok_json("leamp_settings")
        assert settings["configured"] is True, settings
        assert Path(settings["config_file"]).is_file(), settings
        assert settings["settings"]["schema_version"] == 1, settings

        started = client.ok_json("leamp_daemon_start")
        assert started["ready"] and started["daemon_running"], started

        for tool, arguments in (
            ("leamp_project_remove", {"name": "fault-one"}),
            ("leamp_shell_integration_remove", {}),
            ("leamp_daemon_shutdown", {}),
        ):
            guard = client.error(tool, arguments)
            assert "confirm" in guard, (tool, guard)
        assert daemon.poll() is None and request("status")["ready"]

        error = client.error("leamp_project_add", {"path": mcp_relative, "supervisor_args": ["--orphan"]})
        assert "supervisor_command" in error, error
        error = client.error("leamp_project_update", {"name": "mcp-update"})
        assert "no project settings" in error, error
        assert all(item["project"]["name"] != "mcp-update" for item in request("project_list"))
        added = client.ok_json("leamp_project_add", {
            "path": mcp_relative,
            "name": "mcp-update",
            "hostname": "mcp-update.test",
            "profile": "laravel",
            "web": "nginx",
            "php": "8.5",
            "composer": "2",
            "node": "24",
            "database": "none",
            "cache": "none",
            "supervisor": True,
            "cron": ["* * * * * @php artisan schedule:run"],
            "mail": True,
            "autostart": True,
        })
        assert "not synchronized" not in str(added.get("hosts", "")), added
        status = added["project"]
        project = status["project"]
        assert not status["running"], status
        assert Path(project["path"]).resolve() == mcp_path.resolve(), project
        assert project["profile"] == "laravel" and project["document_root"] == "public", project
        assert project["web_server"] == "nginx" and project["php"] == "8.5", project
        assert project["database"] == "none" and project["database_port"] is None, project
        assert project["cache"] == "none" and project["mail"] and project["autostart"], project
        assert project["supervisor"] == {"enabled": True, "command": laravel_preset}, project
        assert len(project["cron"]) == 1 and project["cron"][0]["enabled"], project["cron"]

        raw_input = new_project_input(project, cron=project["cron"] + [{
            "enabled": False,
            "schedule": "0 3 * * *",
            "command": ["@php", "artisan", "queue:prune"],
        }])
        seeded = request("project_update", {"name": "mcp-update", "input": raw_input})
        project = seeded["project"]
        assert len(project["cron"]) == 2 and not project["cron"][1]["enabled"], project["cron"]

        updated = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "web": "apache",
            "php": "8.4",
            "mail": False,
            "autostart": False,
        })
        assert "not synchronized" not in str(updated.get("hosts", "")), updated
        current = updated["project"]["project"]
        assert updated["project"]["running"] is False, updated
        assert current["id"] == project["id"] and current["web_port"] == project["web_port"], current
        assert current["name"] == project["name"] and current["hostname"] == project["hostname"], current
        assert current["path"] == project["path"] and current["document_root"] == "public", current
        assert current["profile"] == "laravel" and current["web_server"] == "apache", current
        assert current["php"] == "8.4" and current["mail"] is False and current["autostart"] is False, current
        assert current["database"] == "none" and current["cache"] == "none", current
        assert current["supervisor"] == project["supervisor"], current
        assert current["cron"] == project["cron"], current

        migrated = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "profile": "symfony",
        })
        current = migrated["project"]["project"]
        assert current["profile"] == "symfony" and current["document_root"] == "public", current
        assert current["supervisor"] == {"enabled": True, "command": symfony_preset}, current
        assert len(current["cron"]) == 2 and any(not entry["enabled"] for entry in current["cron"])

        custom = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "supervisor_command": ["custom-worker", "--flag"],
            "supervisor_args": ["--extra"],
        })
        assert custom["project"]["project"]["supervisor"] == {
            "enabled": True,
            "command": ["custom-worker", "--flag", "--extra"],
        }, custom
        preserved = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "profile": "genericphp",
        })
        current = preserved["project"]["project"]
        assert current["profile"] == "genericphp", current
        assert current["supervisor"] == {
            "enabled": True,
            "command": ["custom-worker", "--flag", "--extra"],
        }, current

        replaced = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "cron": ["*/5 * * * * @php artisan schedule:run"],
        })
        cron_entries = replaced["project"]["project"]["cron"]
        enabled_entries = [entry for entry in cron_entries if entry["enabled"]]
        assert len(enabled_entries) == 1 and enabled_entries[0]["schedule"] == "*/5 * * * *", cron_entries
        assert len(cron_entries) == 2 and any(not entry["enabled"] for entry in cron_entries), cron_entries

        error = client.error("leamp_project_update", {
            "name": "mcp-update",
            "cron_preset": True,
        })
        assert "no default schedule" in error, error

        preset = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "profile": "laravel",
            "cron_preset": True,
        })
        current = preset["project"]["project"]
        cron_entries = current["cron"]
        enabled_entries = [entry for entry in cron_entries if entry["enabled"]]
        assert len(enabled_entries) == 1, cron_entries
        assert enabled_entries[0]["schedule"] == "* * * * *", enabled_entries
        assert enabled_entries[0]["command"] == ["@php", "artisan", "schedule:run"], enabled_entries
        assert any(not entry["enabled"] for entry in cron_entries), cron_entries
        assert current["supervisor"]["command"] == ["custom-worker", "--flag", "--extra"], current

        cleared = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "clear_cron": True,
        })
        assert cleared["project"]["project"]["cron"] == [], cleared["project"]["project"]["cron"]

        mariadb = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "database": "mariadb",
        })["project"]["project"]
        assert mariadb["database"] == "mariadb", mariadb
        assert mariadb["database_port"] and mariadb["database_port"] != mariadb["web_port"], mariadb
        database_port = mariadb["database_port"]
        postgres = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "database": "postgres",
        })["project"]["project"]
        assert postgres["database"] == "postgres" and postgres["database_port"] == database_port, postgres
        sqlite = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "database": "sqlite",
        })["project"]["project"]
        assert sqlite["database"] == "sqlite" and sqlite["database_port"] is None, sqlite

        disabled = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "supervisor": False,
        })["project"]["project"]
        assert disabled["supervisor"] == {"enabled": False, "command": []}, disabled
        enabled = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "supervisor": True,
        })["project"]["project"]
        assert enabled["supervisor"] == {"enabled": True, "command": laravel_preset}, enabled

        error = client.error("leamp_project_update", {
            "name": "mcp-update",
            "clear_cron": True,
            "cron": ["* * * * * @php artisan schedule:run"],
        })
        assert "clear_cron" in error, error
        error = client.error("leamp_project_update", {
            "name": "mcp-update",
            "php": "8.4",
            "mail": "no",
        })
        assert "boolean" in error, error
        error = client.error("leamp_project_update", {
            "name": "mcp-update",
            "php": "8.4",
            "sync_hosts": "no",
        })
        assert "boolean" in error, error
        info = client.ok_json("leamp_project_info", {"name": "mcp-update"})
        assert info["project"]["name"] == "mcp-update", info

        listed_folders = client.ok_json("leamp_project_folders_list")
        assert all(folder["name"] != "Acceptance" for folder in listed_folders), listed_folders
        created_folder = client.ok_json("leamp_project_folder_create", {
            "name": "Acceptance",
            "projects": ["mcp-update"],
        })
        assert created_folder["name"] == "Acceptance" and created_folder["projects"] == ["mcp-update"], created_folder
        error = client.error("leamp_project_folder_delete", {"folder": "Acceptance"})
        assert "confirm" in error, error
        updated_folder = client.ok_json("leamp_project_folder_update", {
            "folder": "Acceptance",
            "name": "Acceptance Renamed",
            "projects": [],
        })
        assert updated_folder["name"] == "Acceptance Renamed" and updated_folder["projects"] == [], updated_folder
        assigned_folder = client.ok_json("leamp_project_folder_assign", {
            "project": "mcp-update",
            "folder": "Acceptance Renamed",
        })
        assert assigned_folder["projects"] == ["mcp-update"], assigned_folder
        unassigned_folder = client.ok_json("leamp_project_folder_unassign", {"project": "mcp-update"})
        assert unassigned_folder["folder"] is None, unassigned_folder
        deleted_folder = client.ok_json("leamp_project_folder_delete", {
            "folder": "Acceptance Renamed",
            "confirm": True,
        })
        assert deleted_folder["name"] == "Acceptance Renamed", deleted_folder

        featured = client.ok_json("leamp_project_update", {
            "name": "mcp-update",
            "additional_domains": ["alias.mcp-update.test"],
            "memory_limit": "1G",
            "upload_max_filesize": "32M",
            "post_max_size": "64M",
            "max_execution_time": 90,
            "display_errors": False,
            "xdebug": False,
            "sync_hosts": False,
        })
        featured_project = featured["project"]["project"]
        assert featured_project["additional_domains"] == ["alias.mcp-update.test"], featured_project
        assert featured_project["php_settings"]["memory_limit"] == "1G", featured_project
        assert featured_project["php_settings"]["display_errors"] is False, featured_project
        assert featured_project["xdebug"]["enabled"] is False, featured_project
        status = client.ok_json("leamp_xdebug", {"project": "mcp-update", "action": "status"})
        assert status["enabled"] is False and status["effective_mode"] == "off", status
        toggled = client.ok_json("leamp_xdebug", {"project": "mcp-update", "action": "toggle"})
        assert toggled["enabled"] is True and toggled["effective_enabled"] is True, toggled
        assert client.ok_json("leamp_xdebug", {"project": "mcp-update", "action": "off"})["enabled"] is False
        cli_xdebug = json.loads(cli("xdebug", "status", "mcp-update", "--json").stdout)
        assert cli_xdebug["data"]["enabled"] is False, cli_xdebug
        error = client.error("leamp_project_update", {
            "name": "mcp-update",
            "memory_limit": "not-a-size",
        })
        assert "invalid PHP size" in error, error
        log_file = base / "state/leamp/logs/mcp-log.txt"
        log_file.parent.mkdir(parents=True, exist_ok=True)
        log_file.write_text("first\nsecond\nthird\n", encoding="utf-8")
        listing = client.ok_json("leamp_logs")
        assert any(entry["file"] == "mcp-log.txt" for entry in listing), listing
        tail_text = client.ok_text("leamp_logs", {"file": "mcp-log.txt", "lines": 2})
        assert "second" in tail_text and "third" in tail_text and "first" not in tail_text, tail_text

        cms_path = base / "mcp-cms"
        cms_path.mkdir()
        wp_config = cms_path / "wp-config.php"
        wp_original = "<?php\ndefine( 'DB_NAME', 'old' );\ndefine( 'DB_USER', 'old' );\ndefine( 'DB_PASSWORD', 'old' );\ndefine( 'DB_HOST', 'localhost' );\n/* That's all, stop editing! Happy publishing. */\nrequire_once ABSPATH . 'wp-settings.php';\n"
        wp_config.write_text(wp_original, encoding="utf-8")
        cms_relative = "~/" + str(cms_path.relative_to(Path.home()))
        added_cms = client.ok_json("leamp_project_add", {
            "path": cms_relative,
            "name": "mcp-cms",
            "hostname": "mcp-cms.test",
            "profile": "wordpress",
            "database": "mariadb",
            "sync_hosts": False,
        })
        assert added_cms["project"]["project"]["profile"] == "wordpress", added_cms
        preview = client.ok_json("leamp_cms_connection", {"project": "mcp-cms", "action": "preview"})
        assert preview["applicable"] is True and preview["applied"] is False, preview
        error = client.error("leamp_cms_connection", {"project": "mcp-cms", "action": "apply"})
        assert "confirm" in error, error
        applied = client.ok_json("leamp_cms_connection", {"project": "mcp-cms", "action": "apply", "confirm": True})
        assert applied["applied"] is True and applied["backup_available"] is True, applied
        assert "BEGIN LEAMP MANAGED DATABASE" in wp_config.read_text(encoding="utf-8")
        removed_block = client.ok_json("leamp_cms_connection", {"project": "mcp-cms", "action": "remove", "confirm": True})
        assert removed_block["applied"] is False, removed_block
        assert wp_config.read_text(encoding="utf-8") == wp_original
        applied_again = client.ok_json("leamp_cms_connection", {"project": "mcp-cms", "action": "apply", "confirm": True})
        assert applied_again["applied"] is True, applied_again
        wp_config.write_text("changed after apply\n", encoding="utf-8")
        rolled_back = client.ok_json("leamp_cms_connection", {"project": "mcp-cms", "action": "rollback", "confirm": True})
        assert rolled_back["applied"] is False, rolled_back
        assert wp_config.read_text(encoding="utf-8") == wp_original
        cli_cms = json.loads(cli("cms", "connection", "mcp-cms", "preview", "--json").stdout)
        assert cli_cms["data"]["applied"] is False, cli_cms
        client.ok_json("leamp_project_remove", {"name": "mcp-cms", "confirm": True, "sync_hosts": False})

        error = client.error("leamp_project_remove", {"name": "mcp-update", "confirm": False})
        assert "confirm" in error, error
        removed = client.ok_json("leamp_project_remove", {"name": "mcp-update", "confirm": True})
        assert "mcp-update" in removed["result"], removed
        assert "not synchronized" not in str(removed.get("hosts", "")), removed
        assert (mcp_path / "public/index.php").is_file()
        assert "not found" in client.error("leamp_project_info", {"name": "mcp-update"}).lower()

        setup = client.ok_json("leamp_setup", {"shell_integration": False})
        assert setup["setup_complete"] is True and setup["shell_integration_requested"] is False, setup
        assert (base / "state/leamp/setup-state").is_file()
        assert "Setup complete" in setup["stdout"], setup
        assert "Shell integration was skipped" in setup["stdout"], setup
    print("PASS MCP setup, settings, project update and confirmation guards", flush=True)

    fresh_root = base / "mcp-fresh"
    fresh_home = fresh_root / "home"
    fresh_config = fresh_root / "config"
    fresh_data = fresh_root / "data"
    fresh_state = fresh_root / "state"
    fresh_runtime = fresh_root / "runtime"
    for directory in (fresh_home, fresh_config, fresh_data, fresh_state, fresh_runtime):
        directory.mkdir(parents=True, mode=0o700)
    fresh_config_file = fresh_config / "leamp/config.toml"
    fresh_env = env | {
        "HOME": str(fresh_home),
        "XDG_CONFIG_HOME": str(fresh_config),
        "XDG_DATA_HOME": str(fresh_data),
        "XDG_STATE_HOME": str(fresh_state),
        "XDG_RUNTIME_DIR": str(fresh_runtime),
        "SHELL": "/bin/bash",
    }
    with McpClient(fresh_env) as fresh:
        fresh_settings = fresh.ok_json("leamp_settings")
        assert fresh_settings["configured"] is False, fresh_settings
        assert not fresh_config_file.exists(), "settings created config.toml"
        offline = fresh.ok_json("leamp_status")
        assert offline["daemon_running"] is False and offline["setup_complete"] is False, offline
        assert "leamp_setup" in offline["hint"], offline
        error = fresh.error("leamp_setup", {"shell_integration": "no"})
        assert "boolean" in error, error
        assert not fresh_config_file.exists(), "invalid setup created config.toml"
        fresh_config_file.parent.mkdir(parents=True, exist_ok=True)
        fresh_config_file.write_text("invalid = [\n", encoding="utf-8")
        error = fresh.error("leamp_settings", {})
        assert "cannot read LEAMP settings" in error, error
        offline = fresh.ok_json("leamp_status")
        assert offline["setup_complete"] is False, offline
        assert "leamp_setup" in offline["hint"], offline
    print("PASS MCP offline status and settings", flush=True)

    shell_root = base / "mcp-shell"
    shell_home = shell_root / "home"
    shell_config = shell_root / "config"
    shell_data = shell_root / "data"
    shell_state = shell_root / "state"
    shell_runtime = shell_root / "runtime"
    for directory in (shell_home, shell_config, shell_data, shell_state, shell_runtime):
        directory.mkdir(parents=True, mode=0o700)
    shell_shim = shell_data / "leamp/bin"
    shell_bashrc = shell_home / ".bashrc"
    shell_bashrc.write_text("export EDITOR=vim\n", encoding="utf-8")
    shell_env = env | {
        "HOME": str(shell_home),
        "XDG_CONFIG_HOME": str(shell_config),
        "XDG_DATA_HOME": str(shell_data),
        "XDG_STATE_HOME": str(shell_state),
        "XDG_RUNTIME_DIR": str(shell_runtime),
        "SHELL": "/bin/bash",
        "PATH": f"{shell_shim}:{env['PATH']}",
    }
    with McpClient(shell_env) as shell:
        status = shell.ok_json("leamp_shell_integration_status")
        assert status["shim_dir"] == str(shell_shim), status
        assert Path(status["shell_file"]) == shell_bashrc, status
        assert not status["shims_installed"] and not status["shell_configured"], status
        assert sorted(status["missing_tools"]) == ["composer", "node", "npm", "npx", "php"], status
        error = shell.error("leamp_shell_integration_remove", {})
        assert "confirm" in error, error
        assert shell_bashrc.read_text() == "export EDITOR=vim\n"
        removed = shell.ok_json("leamp_shell_integration_remove", {"confirm": True})
        assert "not installed" in removed["stdout"], removed
        installed = shell.ok_json("leamp_shell_integration_install", {})
        assert "LEAMP shims are ready" in installed["stdout"], installed
        for tool in ("php", "composer", "node", "npm", "npx"):
            assert (shell_shim / tool).is_symlink(), tool
        content = shell_bashrc.read_text()
        assert content.count("# BEGIN LEAMP SHELL") == 1 and "export EDITOR=vim" in content, content
        again = shell.ok_json("leamp_shell_integration_install", {})
        assert "already configured" in again["stdout"], again
        assert shell_bashrc.read_text().count("# BEGIN LEAMP SHELL") == 1
        status = shell.ok_json("leamp_shell_integration_status")
        assert status["shims_installed"] and status["shell_configured"] and status["path_active"], status
        removed = shell.ok_json("leamp_shell_integration_remove", {"confirm": True})
        assert "removed" in removed["stdout"].lower(), removed
        assert not shell_shim.exists(), "remove left the shim directory"
        assert shell_bashrc.read_text() == "export EDITOR=vim\n"
        status = shell.ok_json("leamp_shell_integration_status")
        assert not status["shims_installed"] and not status["shell_configured"], status
    print("PASS MCP shell integration status, install and guarded remove", flush=True)

    # A real long-running tool must not block ping, cancellation, or EOF.
    for mode in ("cancel", "eof"):
        mcp = subprocess.Popen([str(binary_dir / "leamp-mcp")], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env)
        mcp_call(mcp, {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})
        mcp.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        marker = base / "fault-one" / f"mcp-{mode}.pid"
        continued = marker.with_suffix(".continued")
        code = f"file_put_contents('{marker}', getmypid()); usleep(1500000); file_put_contents('{continued}', 'leaked'); sleep(30);"
        mcp.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "leamp_project_exec", "arguments": {"name": "fault-one", "command": ["@php", "-r", code]}}}) + "\n")
        mcp.stdin.flush()
        for _ in range(200):
            if marker.exists():
                break
            time.sleep(0.025)
        assert marker.exists(), "MCP command did not start"
        if mode == "cancel":
            ping = mcp_call(mcp, {"jsonrpc": "2.0", "id": 3, "method": "ping"})
            assert ping["id"] == 3 and "result" in ping, ping
            mcp.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 2}}) + "\n")
            ping = mcp_call(mcp, {"jsonrpc": "2.0", "id": 4, "method": "ping"})
            assert ping["id"] == 4 and "result" in ping, ping
        mcp.stdin.close()
        mcp.wait(timeout=10)
        assert mcp.returncode == 0
        time.sleep(1.7)
        assert not continued.exists(), f"MCP {mode} left its command running"
        mcp = None
    print("PASS MCP control transport: ping, cancellation and EOF", flush=True)

    # Neither invalid nor deleted project files may hide owned processes.
    for index, item in enumerate(fault_projects):
        file = base / "config/leamp/projects" / f"{item['project']['id']}.toml"
        if index == 0:
            file.write_text("invalid = [")
        else:
            file.unlink()
    with McpClient() as client:
        error = client.error("leamp_daemon_shutdown", {})
        assert "confirm" in error, error
        assert request("status")["ready"]
        stopped = client.ok_text("leamp_daemon_shutdown", {"confirm": True})
        assert "stopped" in stopped.lower(), stopped
    daemon.wait(timeout=30)
    for item in fault_projects:
        if not mac:
            for kind in ("redis", "mailpit", "supervisor"):
                result = subprocess.run(["systemctl", "--user", "is-active", f"leamp-project-{item['project']['name']}-{kind}"], env=env, capture_output=True)
                assert result.returncode != 0, "Shutdown left an orphan project unit active"
    print("PASS orphan shutdown: malformed and deleted project configs", flush=True)
    assert daemon.returncode == 0
    print("Acceptance passed: 48 native PHP/web/database combinations")
finally:
    if mcp is not None and mcp.poll() is None:
        mcp.terminate()
        mcp.wait(timeout=10)
    if daemon.poll() is None:
        try:
            request("shutdown")
        finally:
            daemon.wait(timeout=30)
    helper("sync-hosts", json.dumps({"address": gateway_address, "domains": []}).encode())
