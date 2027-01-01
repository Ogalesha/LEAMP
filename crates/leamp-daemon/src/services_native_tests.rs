//! Opt-in checks against the bundled Ubuntu runtime, without systemd or root.

use super::*;
use std::{os::unix::process::CommandExt as _, process::Child};

struct ManagedChild(Child);

impl Drop for ManagedChild {
    fn drop(&mut self) {
        let group = i32::try_from(self.0.id()).expect("Linux child PID fits i32");
        // SAFETY: spawn creates a dedicated process group with this child's
        // PID. Signal that owned group so web/FPM workers exit with the master.
        unsafe { libc::kill(-group, libc::SIGTERM) };
        thread::sleep(Duration::from_millis(100));
        // SAFETY: the child has not been reaped, so its group ID cannot be
        // reused by an unrelated process before this final cleanup signal.
        unsafe { libc::kill(-group, libc::SIGKILL) };
        let _ = self.0.wait();
    }
}

struct TestDirectory(PathBuf);

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn spawn(executable: &Path, args: &[&str]) -> ManagedChild {
    ManagedChild(
        Command::new(executable)
            .process_group(0)
            .args(args)
            .env("LD_LIBRARY_PATH", RuntimeLayout::discover().library_path())
            .stdin(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

fn get(port: u16, path: &str) -> String {
    get_with_host(port, path, "demo.test")
}

fn get_with_host(port: u16, path: &str, host: &str) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn post_body(port: u16, path: &str, host: &str, body_length: usize) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/octet-stream\r\nContent-Length: {body_length}\r\n\r\n"
    )
    .unwrap();
    stream.write_all(&vec![b'x'; body_length]).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[expect(
    clippy::too_many_lines,
    reason = "the native fixture sets up every sensitive path and both web servers"
)]
fn check_routing(with_spaces: bool) {
    let base = std::env::temp_dir().join(format!(
        "lw-native-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ));
    let _directory = TestDirectory(base.clone());
    let paths = Paths {
        config: base.join(if with_spaces {
            "config space"
        } else {
            "config"
        }),
        data: base.join("data"),
        state: base.join(if with_spaces { "state space" } else { "state" }),
        runtime: base.join(if with_spaces { "run space" } else { "run" }),
    };
    paths.create().unwrap();
    let source = base.join(if with_spaces {
        "source space"
    } else {
        ".source"
    });
    fs::create_dir_all(source.join("sub")).unwrap();
    for file in ["index.php", "sub/other.php"] {
        fs::write(
            source.join(file),
            "<?php echo basename($_SERVER['SCRIPT_FILENAME']);",
        )
        .unwrap();
    }
    fs::create_dir_all(source.join(".git")).unwrap();
    fs::create_dir_all(source.join(".well-known")).unwrap();
    fs::create_dir_all(source.join("config/users")).unwrap();
    fs::create_dir_all(source.join("site/templates")).unwrap();
    fs::create_dir_all(source.join("vendor/composer")).unwrap();
    fs::create_dir_all(source.join("wp-content/uploads")).unwrap();
    fs::write(source.join(".env"), "private-token").unwrap();
    fs::write(source.join(".git/config"), "private-token").unwrap();
    fs::write(source.join(".well-known/check"), "public-check").unwrap();
    fs::write(
        source.join("composer.json"),
        r#"{"secret":"private-token"}"#,
    )
    .unwrap();
    fs::write(source.join("composer.lock"), "private-token").unwrap();
    fs::write(source.join("config/config.ini"), "password=private-token").unwrap();
    fs::write(source.join("config/users/user.ini"), "hash=private-token").unwrap();
    fs::write(source.join("config.php"), "<?php echo 'config-leak';").unwrap();
    fs::write(
        source.join("site/config.php"),
        "<?php echo 'site-config-leak';",
    )
    .unwrap();
    fs::write(
        source.join("site/templates/template.php"),
        "<?php echo 'template-leak';",
    )
    .unwrap();
    fs::write(
        source.join("vendor/autoload.php"),
        "<?php echo 'vendor-leak';",
    )
    .unwrap();
    fs::write(
        source.join("vendor/composer/installed.json"),
        "private-token",
    )
    .unwrap();
    fs::write(source.join("wp-config.php"), "<?php echo 'wp-config-leak';").unwrap();
    fs::write(
        source.join("wp-content/uploads/shell.php"),
        "<?php echo 'upload-leak';",
    )
    .unwrap();
    fs::write(source.join("backup.sql"), "private-token").unwrap();
    fs::write(source.join("secret.txt"), "private-token").unwrap();
    fs::write(
        source.join(".htaccess"),
        "<FilesMatch \"secret\\.txt\">\n Require all denied\n</FilesMatch>\nHeader set X-Htaccess-Test \"applied\"\n",
    )
    .unwrap();
    fs::write(
        source.join("server.php"),
        "<?php echo json_encode(array_intersect_key($_SERVER, array_flip(['REMOTE_ADDR', 'REMOTE_PORT', 'SERVER_ADDR', 'SERVER_PORT', 'GATEWAY_INTERFACE'])));",
    )
    .unwrap();
    fs::write(source.join("upper.PHP"), "<?php echo 'uppercase-php-ok';").unwrap();
    fs::write(
        source.join("upload.php"),
        "<?php echo strlen(file_get_contents('php://input'));",
    )
    .unwrap();
    let input = serde_json::from_value(serde_json::json!({
        "path": source, "name": "demo", "hostname": "demo.test",
        "autostart": false, "php": "8.5", "database": "none"
    }))
    .unwrap();
    let mut project = Project::from_new(input, &leamp_core::GlobalConfig::default()).unwrap();
    let services = Services { paths: &paths };
    let runtime = RuntimeLayout::discover();
    let (_, fpm) = services.php_binaries(&project.php).unwrap();
    let fpm_config = services
        .render_php(&project.php, &[project.clone()])
        .unwrap();
    let fpm_process = spawn(&fpm, &["-n", "-F", "-y", fpm_config.path.to_str().unwrap()]);
    wait_for_file(&services.php_socket(&project), "test PHP-FPM").unwrap();
    for web in [WebServer::Nginx, WebServer::Apache] {
        let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = reserved.local_addr().unwrap().port();
        drop(reserved);
        project.web_port = Some(port);
        project.web_server = web;
        let _web = match web {
            WebServer::Nginx => {
                let config = services.render_nginx(&[project.clone()]).unwrap();
                spawn(
                    &runtime.nginx().unwrap(),
                    &[
                        "-p",
                        runtime.nginx_prefix().to_str().unwrap(),
                        "-c",
                        config.path.to_str().unwrap(),
                        "-g",
                        "daemon off;",
                    ],
                )
            }
            WebServer::Apache => {
                let config = services.render_apache(&[project.clone()]).unwrap();
                spawn(
                    &runtime.apache().unwrap(),
                    &["-f", config.path.to_str().unwrap(), "-DFOREGROUND"],
                )
            }
        };
        wait_for_tcp(port, "test web server").unwrap();
        check_responses(web, port);
    }
    check_redis(&services, &project);
    drop(fpm_process);
    fs::remove_dir_all(base).unwrap();
}

fn check_redis(services: &Services<'_>, project: &Project) {
    let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let config = services.render_redis(project, port).unwrap();
    let _redis = spawn(
        &RuntimeLayout::discover().redis().unwrap().0,
        &[config.to_str().unwrap()],
    );
    wait_for_tcp(port, "test Redis").unwrap();
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream.write_all(b"PING\r\n").unwrap();
    let mut response = [0; 7];
    stream.read_exact(&mut response).unwrap();
    assert_eq!(&response, b"+PONG\r\n");
}

#[expect(
    clippy::too_many_lines,
    reason = "one response matrix checks host routing, secrets, .htaccess and public paths"
)]
fn check_responses(web: WebServer, port: u16) {
    for host in [
        "attacker.invalid",
        "demo.test.attacker.invalid",
        "localhost.attacker.invalid",
    ] {
        let response = get_with_host(port, "/index.php", host);
        assert!(
            response.starts_with("HTTP/1.1 4") || response.starts_with("HTTP/1.0 4"),
            "{web:?} accepted unrelated host {host}: {response}"
        );
    }
    for host in ["127.0.0.1", "localhost"] {
        assert!(
            get_with_host(port, "/index.php", host).ends_with("index.php"),
            "{web:?} rejected direct loopback host {host}"
        );
    }
    let response = get(port, "/server.php");
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    let server: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(server["REMOTE_ADDR"], "127.0.0.1", "{web:?}");
    assert_eq!(server["SERVER_ADDR"], "127.0.0.1", "{web:?}");
    assert_eq!(server["SERVER_PORT"], port.to_string(), "{web:?}");
    assert_eq!(server["GATEWAY_INTERFACE"], "CGI/1.1", "{web:?}");
    assert!(
        server["REMOTE_PORT"]
            .as_str()
            .unwrap()
            .parse::<u16>()
            .unwrap()
            > 0,
        "{web:?}"
    );
    for (path, script) in [
        ("/index.php", "index.php"),
        ("/sub/other.php", "other.php"),
        ("/a-route?x=1", "index.php"),
    ] {
        let response = get(port, path);
        assert!(
            response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200"),
            "{web:?} {path}: {response}"
        );
        assert!(response.ends_with(script), "{web:?} {path}: {response}");
    }
    for path in [
        "/.env",
        "/.git/config",
        "/missing.php",
        "/composer.json",
        "/composer.lock",
        "/config/config.ini",
        "/config/users/user.ini",
        "/config.php",
        "/site/config.php",
        "/site/templates/template.php",
        "/vendor/autoload.php",
        "/vendor/composer/installed.json",
        "/wp-config.php",
        "/wp-content/uploads/shell.php",
        "/backup.sql",
    ] {
        let response = get(port, path);
        assert!(
            response.starts_with("HTTP/1.1 40") || response.starts_with("HTTP/1.0 40"),
            "{web:?} {path}: {response}"
        );
        for marker in [
            "private-token",
            "config-leak",
            "site-config-leak",
            "template-leak",
            "vendor-leak",
            "wp-config-leak",
            "upload-leak",
        ] {
            assert!(
                !response.contains(marker),
                "{web:?} exposed {path} ({marker})"
            );
        }
    }
    let index = get(port, "/index.php");
    assert!(index.ends_with("index.php"), "{web:?}: {index}");
    let upper = get(port, "/upper.PHP");
    assert!(
        !upper.contains("<?php"),
        "{web:?} served uppercase PHP source: {upper}"
    );
    let executed = (upper.starts_with("HTTP/1.1 200") || upper.starts_with("HTTP/1.0 200"))
        && upper.ends_with("uppercase-php-ok");
    let denied = upper.starts_with("HTTP/1.1 403")
        || upper.starts_with("HTTP/1.0 403")
        || upper.starts_with("HTTP/1.1 404")
        || upper.starts_with("HTTP/1.0 404");
    assert!(
        executed || denied,
        "{web:?} returned an unexpected response for uppercase PHP: {upper}"
    );
    let upload_length = 1_200_000;
    let upload = post_body(port, "/upload.php", "demo.test", upload_length);
    assert!(
        upload.starts_with("HTTP/1.1 200") || upload.starts_with("HTTP/1.0 200"),
        "{web:?} rejected a {upload_length}-byte upload: {upload}"
    );
    assert!(
        upload.ends_with(&upload_length.to_string()),
        "{web:?} truncated the upload: {upload}"
    );
    if web == WebServer::Apache {
        assert!(
            index
                .to_ascii_lowercase()
                .contains("x-htaccess-test: applied"),
            "Apache ignored the project .htaccess: {index}"
        );
        let response = get(port, "/secret.txt");
        assert!(
            response.starts_with("HTTP/1.1 403") || response.starts_with("HTTP/1.0 403"),
            "Apache ignored the .htaccess deny for secret.txt: {response}"
        );
        assert!(!response.contains("private-token"));
    } else {
        assert!(
            !index.to_ascii_lowercase().contains("x-htaccess-test:"),
            "nginx unexpectedly applied .htaccess: {index}"
        );
    }
    assert!(get(port, "/.well-known/check").ends_with("public-check"));
}

#[test]
#[ignore = "requires the installed Linux PHP 8.5, nginx and Apache runtime"]
fn bundled_web_servers_execute_php() {
    check_routing(false);
}

#[test]
#[ignore = "requires the installed Linux PHP 8.5, nginx and Apache runtime"]
fn bundled_web_servers_support_paths_with_spaces() {
    check_routing(true);
}

fn initialize_test_database(
    engine: Database,
    services: &Services<'_>,
    data: &Path,
) -> (PathBuf, PathBuf, PathBuf, u16) {
    let layout = RuntimeLayout::discover();
    match engine {
        Database::Mariadb => {
            let (server, initializer, client) = layout.mariadb().unwrap();
            let output = Command::new(initializer)
                .arg("--no-defaults")
                .arg(format!("--basedir={}", layout.mariadb_basedir().display()))
                .arg(format!("--datadir={}", data.display()))
                .args(["--auth-root-authentication-method=normal", "--skip-test-db"])
                .env("LD_LIBRARY_PATH", layout.library_path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            (
                server,
                client,
                services.render_mariadb(data).unwrap(),
                MARIADB_PORT,
            )
        }
        Database::Mysql => {
            let (server, client) = layout.mysql().unwrap();
            let output = Command::new(&server)
                .args(["--no-defaults", "--initialize-insecure"])
                .arg(format!("--datadir={}", data.display()))
                .arg(format!(
                    "--lc-messages-dir={}",
                    layout.mysql_messages_dir().display()
                ))
                .env("LD_LIBRARY_PATH", layout.library_path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            (
                server,
                client,
                services.render_mysql(data).unwrap(),
                MYSQL_PORT,
            )
        }
        _ => panic!("unsupported test engine"),
    }
}

fn check_database_administration(engine: Database) {
    let root = std::env::temp_dir().join(format!(
        "lw-db-auth-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ));
    let _directory = TestDirectory(root.clone());
    let paths = Paths {
        config: root.join("config"),
        data: root.join("data"),
        state: root.join("state"),
        runtime: root.join("run"),
    };
    paths.create().unwrap();
    let services = Services { paths: &paths };
    let layout = RuntimeLayout::discover();
    let data = root.join("database");
    fs::create_dir(&data).unwrap();
    let (server, client, config, original_port) =
        initialize_test_database(engine, &services, &data);
    let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(&format!("port={original_port}"), &format!("port={port}")),
    )
    .unwrap();
    for iteration in 0..2 {
        let defaults = format!("--defaults-file={}", config.display());
        let server_process = spawn(&server, &[&defaults]);
        wait_for_tcp(port, "isolated database").unwrap();
        services
            .wait_database_admin(engine)
            .unwrap_or_else(|error| {
                let log_name = if engine == Database::Mariadb {
                    "mariadb.log"
                } else {
                    "mysql.log"
                };
                let log = fs::read_to_string(paths.state.join("logs").join(log_name))
                    .unwrap_or_default()
                    .replace(
                        &services.database_admin_password(engine).unwrap(),
                        "[redacted]",
                    );
                panic!("{error}: {log}");
            });
        let unauthenticated = Command::new(&client)
            .args([
                "--no-defaults",
                "--protocol=tcp",
                "--host=127.0.0.1",
                "--user=root",
                "--skip-password",
            ])
            .arg(format!("--port={port}"))
            .arg("--execute=SELECT 1")
            .env("LD_LIBRARY_PATH", layout.library_path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(
            !unauthenticated.success(),
            "{engine:?} allowed passwordless TCP root"
        );
        let sql = if iteration == 0 {
            "CREATE DATABASE audit; CREATE TABLE audit.marker (value INT); INSERT INTO audit.marker VALUES (42);"
        } else {
            "SELECT value FROM audit.marker;"
        };
        let output = services
            .mysql_admin_command(engine, &client)
            .unwrap()
            .args(["--batch", "--skip-column-names", "--execute", sql])
            .env("LD_LIBRARY_PATH", layout.library_path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if iteration == 1 {
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
        }
        drop(server_process);
    }
}

#[test]
#[ignore = "requires the installed MariaDB runtime; creates an isolated temporary database"]
fn mariadb_rejects_passwordless_root_and_preserves_data_on_restart() {
    check_database_administration(Database::Mariadb);
}

#[test]
#[ignore = "requires the installed MySQL runtime; creates an isolated temporary database"]
fn mysql_rejects_passwordless_root_and_preserves_data_on_restart() {
    check_database_administration(Database::Mysql);
}

fn free_loopback_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

fn initialize_isolated_postgres(layout: &RuntimeLayout, paths: &Paths) -> ManagedChild {
    let (server, initdb, client) = layout.postgres().unwrap();
    let version = Command::new(&server)
        .arg("--version")
        .env("LD_LIBRARY_PATH", layout.library_path())
        .output()
        .unwrap();
    assert!(version.status.success());
    let version = String::from_utf8_lossy(&version.stdout).into_owned();
    let major = version
        .split_whitespace()
        .find_map(|word| {
            word.split('.')
                .next()
                .filter(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        })
        .unwrap();
    let data = paths.data.join("databases/postgres").join(major);
    fs::create_dir_all(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(&initdb)
        .arg("-D")
        .arg(&data)
        .arg("-L")
        .arg(layout.postgres_share())
        .args([
            "--username=leamp_admin",
            "--encoding=UTF8",
            "--locale=C",
            "--auth-local=trust",
            "--auth-host=scram-sha-256",
        ])
        .env("LD_LIBRARY_PATH", layout.library_path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let socket_dir = paths.runtime.join("services/postgres");
    fs::create_dir_all(&socket_dir).unwrap();
    fs::set_permissions(&socket_dir, fs::Permissions::from_mode(0o700)).unwrap();
    let data_arg = data.display().to_string();
    let socket_arg = format!("unix_socket_directories={}", socket_dir.display());
    let library_arg = format!("dynamic_library_path={}", layout.postgres_lib().display());
    let postgres = spawn(
        &server,
        &[
            "-D",
            &data_arg,
            "-c",
            "listen_addresses=127.0.0.1",
            "-c",
            "port=23073",
            "-c",
            &socket_arg,
            "-c",
            "unix_socket_permissions=0700",
            "-c",
            &library_arg,
        ],
    );
    wait_for_tcp(POSTGRES_PORT, "test PostgreSQL").unwrap();
    wait_for_postgres(&client, &socket_dir, &layout.library_path()).unwrap();
    postgres
}

#[test]
#[ignore = "requires the installed Linux PHP 8.4 and PostgreSQL runtime; creates isolated temporary services"]
fn bundled_php84_postgres_fpm_serves_pdo() {
    let base = std::env::temp_dir().join(format!(
        "lw-native-pg84-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ));
    let _directory = TestDirectory(base.clone());
    let paths = Paths {
        config: base.join("config"),
        data: base.join("data"),
        state: base.join("state"),
        runtime: base.join("run"),
    };
    paths.create().unwrap();
    let source = base.join("source");
    fs::create_dir_all(&source).unwrap();
    let web_port = free_loopback_port();
    let database_port = free_loopback_port();
    let input = serde_json::from_value(serde_json::json!({
        "path": source, "name": "pg84", "hostname": "pg84.test",
        "document_root": ".", "profile": "laravel", "web_server": "nginx",
        "php": "8.4", "composer": "2", "node": "24", "database": "postgres",
        "cache": "redis", "mail": false, "autostart": false,
        "web_port": web_port, "database_port": database_port
    }))
    .unwrap();
    let project = Project::from_new(input, &leamp_core::GlobalConfig::default()).unwrap();
    let services = Services { paths: &paths };
    let layout = RuntimeLayout::discover();
    services.check_project(&project).unwrap();
    let _postgres = initialize_isolated_postgres(&layout, &paths);
    services.ensure_project_postgres_database(&project).unwrap();

    let values = services.environment(&project).unwrap();
    assert_eq!(
        values.get("DB_CONNECTION").map(String::as_str),
        Some("pgsql")
    );
    assert_eq!(values.get("DB_HOST").map(String::as_str), Some("127.0.0.1"));
    let database_port_text = database_port.to_string();
    assert_eq!(
        values.get("DB_PORT").map(String::as_str),
        Some(database_port_text.as_str())
    );
    let environment = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let proxy = environment
        .block_on(crate::proxy::DbProxy::start(database_port, POSTGRES_PORT))
        .unwrap();
    let script = format!(
        "<?php\n$pdo = new PDO('pgsql:host=127.0.0.1;port={port};dbname={database}', '{user}', '{password}', [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);\n$pdo->exec('CREATE TABLE IF NOT EXISTS marker (id INTEGER PRIMARY KEY, value TEXT NOT NULL)');\n$pdo->exec('DELETE FROM marker WHERE id = 1');\n$pdo->exec(\"INSERT INTO marker (id, value) VALUES (1, 'php84-postgres')\");\necho PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION.' '.$pdo->query('SELECT value FROM marker WHERE id = 1')->fetchColumn().' redis='.(extension_loaded('redis') ? 'yes' : 'no');\n",
        port = values["DB_PORT"],
        database = values["DB_DATABASE"],
        user = values["DB_USERNAME"],
        password = values["DB_PASSWORD"],
    );
    fs::write(source.join("index.php"), script).unwrap();
    let (_, fpm) = services.php_binaries("8.4").unwrap();
    let fpm_config = services
        .render_php("8.4", std::slice::from_ref(&project))
        .unwrap();
    let ini = services.php_ini("8.4").unwrap();
    let _fpm = spawn(
        &fpm,
        &[
            "-n",
            "-c",
            ini.to_str().unwrap(),
            "-F",
            "-y",
            fpm_config.path.to_str().unwrap(),
        ],
    );
    wait_for_file(&services.php_socket(&project), "test PHP 8.4 FPM").unwrap();
    let nginx_config = services
        .render_nginx(std::slice::from_ref(&project))
        .unwrap();
    let _nginx = spawn(
        &layout.nginx().unwrap(),
        &[
            "-p",
            layout.nginx_prefix().to_str().unwrap(),
            "-c",
            nginx_config.path.to_str().unwrap(),
            "-g",
            "daemon off;",
        ],
    );
    wait_for_tcp(web_port, "test nginx").unwrap();
    let response = get_with_host(web_port, "/index.php", "pg84.test");
    assert!(
        response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200"),
        "{response}"
    );
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    assert_eq!(body, "8.4 php84-postgres redis=yes");
    environment.block_on(proxy.stop());
    drop(environment);
}
