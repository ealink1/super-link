"""Opt-in local acceptance. Preload the two images on a disposable Docker host."""
import argparse
import os
from pathlib import Path
import secrets
import subprocess as sp
import threading

ROOT = Path(__file__).resolve().parents[1]
RUNNER = ROOT / "rust/target/debug/examples/database_acceptance"
IMAGES = {
    "sqlserver": "mcr.microsoft.com/mssql/server:2022-latest",
    "oracle": "gvenzl/oracle-free:23-slim-faststart",
}


def check(kind):
    ms = kind == "sqlserver"
    name = "sl-p1-" + secrets.token_hex(6)
    password = "Aa1" + secrets.token_hex(14)
    port = "1433" if ms else "1521"
    if ms:
        script = """
        read -r MSSQL_SA_PASSWORD
        export MSSQL_SA_PASSWORD ACCEPT_EULA=Y MSSQL_PID=Developer
        exec /opt/mssql/bin/launch_sqlservr.sh /opt/mssql/bin/sqlservr
        """
        ready = b"SQL Server is now ready for client connections"
    else:
        script = """
        read -r ORACLE_PASSWORD
        export ORACLE_PASSWORD APP_USER=sltest APP_USER_PASSWORD="$ORACLE_PASSWORD"
        exec container-entrypoint.sh
        """
        ready = b"DATABASE IS READY TO USE"
    cmd = ["docker", "run", "--pull=never", "-i", "--rm", "--name", name,
           "--log-driver=none", "-p", "127.0.0.1::" + port, "--entrypoint", "/bin/bash"]
    if ms:
        cmd += ["--platform", "linux/amd64"]
    proc = sp.Popen(cmd + [IMAGES[kind], "-ec", script], stdin=sp.PIPE,
                    stdout=sp.PIPE, stderr=sp.STDOUT)
    started = threading.Event()
    done = threading.Event()

    def watch():
        for line in proc.stdout:
            if ready in line:
                started.set()
                done.set()
        done.set()

    try:
        threading.Thread(target=watch, daemon=True).start()
        proc.stdin.write((password + "\n").encode())
        proc.stdin.close()
        if not done.wait(240) or not started.is_set():
            raise RuntimeError(f"{kind} failed to start, check local image and platform")
        endpoint = sp.check_output(["docker", "port", name, port], text=True).strip()
        host, mapped = endpoint.rsplit(":", 1)
        if host != "127.0.0.1" or not mapped.isdecimal() or not 0 < int(mapped) <= 65535:
            raise RuntimeError("expected a loopback fixture")
        env = {k: v for k, v in os.environ.items() if not k.startswith("SUPERLINK_")}
        env.update(SUPERLINK_QA_PORT=mapped,
                   SUPERLINK_DRIVERS_DIR=os.getenv("SUPERLINK_QA_DRIVERS", str(ROOT / "bin/drivers")))
        sp.run([RUNNER, "enterprise", kind], env=env, input=password.encode(),
               timeout=180, check=True)
    finally:
        sp.run(["docker", "rm", "-fv", name], stdout=sp.DEVNULL, stderr=sp.DEVNULL, timeout=30)
        proc.wait(timeout=15)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("engine", choices=IMAGES)
    parser.add_argument("--accept-sqlserver-eula", action="store_true")
    args = parser.parse_args()
    if args.engine == "sqlserver" and not args.accept_sqlserver_eula:
        parser.error("SQL Server Developer requires explicit --accept-sqlserver-eula")
    check(args.engine)
