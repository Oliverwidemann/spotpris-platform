"""`spotpris <kommando>`: ét program til server og jobs, så de deler image."""

import argparse
import json
import logging
import sys
from datetime import date, timedelta

import uvicorn

from spotpris_model.data import data_dir
from spotpris_serving.app import create_app
from spotpris_serving.jobs import backfill, evaluate_days, predict
from spotpris_serving.predict import today, tomorrow
from spotpris_serving.replay import replay
from spotpris_serving.retrain import retrain


def parser() -> argparse.ArgumentParser:
    root = argparse.ArgumentParser(prog="spotpris")
    commands = root.add_subparsers(dest="command", required=True)

    serve = commands.add_parser("serve", help="start HTTP-serveren")
    serve.add_argument("--host", default="0.0.0.0")
    serve.add_argument("--port", type=int, default=8000)

    one = commands.add_parser("predict", help="gem forudsigelsen for en dato")
    one.add_argument(
        "--date", type=date.fromisoformat, help="standard: i morgen, og indhent manglende dage"
    )
    one.add_argument("--force", action="store_true", help="overskriv en eksisterende")

    evaluation = commands.add_parser("evaluate-day", help="mål fejlen mod de rigtige priser")
    evaluation.add_argument("--date", type=date.fromisoformat, help="standard: alle manglende")

    commands.add_parser("retrain", help="træn på data til og med i går")

    again = commands.add_parser("replay", help="afspil historiske dage")
    again.add_argument("--from", dest="start", type=date.fromisoformat, required=True)
    again.add_argument("--to", dest="end", type=date.fromisoformat, help="standard: i går")
    again.add_argument("--force", action="store_true", help="overskriv eksisterende")
    return root


def run(args: argparse.Namespace) -> object:
    root = data_dir()
    if args.command == "predict":
        day = args.date or tomorrow()
        filled = [] if args.date else backfill(root, day)
        path = predict(root, day, args.force)
        return {
            "date": day.isoformat(),
            "written": path is not None,
            "backfilled": [d.isoformat() for d in filled],
        }
    if args.command == "evaluate-day":
        return evaluate_days(root, args.date)
    if args.command == "retrain":
        return retrain(root)
    return replay(root, args.start, args.end or today() - timedelta(days=1), args.force)


def main(argv: list[str] | None = None) -> None:
    args = parser().parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    if args.command == "serve":
        # uvicorn fanger SIGTERM og lader igangværende kald blive færdige.
        uvicorn.run(
            create_app(),
            host=args.host,
            port=args.port,
            access_log=False,
            timeout_graceful_shutdown=10,
        )
        return
    try:
        result = run(args)
    except (ValueError, FileNotFoundError) as error:
        # Forventede fejl giver en kort besked og en fejlkode, som CronJobben kan se.
        logging.error("%s", error)
        sys.exit(1)
    print(json.dumps(result, indent=2))
