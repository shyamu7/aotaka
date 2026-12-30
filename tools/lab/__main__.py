"""Local Aotaka research command line."""
import argparse
import json
import subprocess
import sys
from pathlib import Path

from . import Lab, NAMES
from .server import LOOPBACK, create_server
from .samples import export


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("run", help="record and verify one or more fixed-work games")
    run.add_argument("game")
    run.add_argument("profile")
    run.add_argument("seed", type=int, nargs="+")
    ingest = commands.add_parser("import", help="verify and copy local replay files")
    ingest.add_argument("game", choices=NAMES)
    ingest.add_argument("files", nargs="+")
    samples = commands.add_parser("samples", help="export verified dual-seat locks as JSONL")
    samples.add_argument("runs", nargs="+", help="archived run IDs")
    samples.add_argument("--out", type=Path, required=True, help="new JSONL file")
    samples.add_argument("--seat", choices=["left", "right", "both"], default="both")
    commands.add_parser("list", help="show recorded runs")
    commands.add_parser("reports", help="list completed benchmark summaries")
    commands.add_parser("catalog", help="list profiles and recorded runs")
    serve = commands.add_parser("serve", help="serve the local web application and API")
    serve.add_argument("--port", type=int, default=8765)
    args = parser.parse_args()
    lab = Lab()
    if args.command == "serve":
        if not 1 <= args.port <= 65535:
            parser.error("port must be in 1..65535")
        with create_server(lab, port=args.port) as server:
            print(f"http://{LOOPBACK}:{server.server_port}/", flush=True)
            server.serve_forever()
    elif args.command == "samples":
        print(json.dumps(export(lab, args.runs, args.out, args.seat), ensure_ascii=False))
    elif args.command == "import":
        for path in args.files:
            print(json.dumps(lab.import_replay(args.game, path)["run"], ensure_ascii=False))
    elif args.command == "run":
        for run in lab.batch(args.game, args.profile, args.seed):
            print(json.dumps(run, ensure_ascii=False), flush=True)
    else:
        data = {"catalog": lab.catalog, "list": lab.list_runs, "reports": lab.reports}[args.command]()
        print(json.dumps(data, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
    except (OSError, ValueError, RuntimeError, KeyError, TypeError, IndexError, subprocess.SubprocessError) as error:
        sys.exit(f"lab: {error}")
