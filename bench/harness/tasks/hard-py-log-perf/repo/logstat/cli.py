"""The command line.

    python -m logstat report ACCESS_LOG [--top N] [--gap SECONDS] [--json]
    python -m logstat sessions ACCESS_LOG [--user USER] [--gap SECONDS]
"""

import argparse
import sys

from .events import format_timestamp, read_events
from .report import nightly_report, to_json, to_text
from .sessions import DEFAULT_GAP, sessionize


def build_parser():
    parser = argparse.ArgumentParser(prog="logstat", description="The nightly traffic report of an access log.")
    commands = parser.add_subparsers(dest="command", required=True)
    report = commands.add_parser("report", help="the nightly report")
    report.add_argument("log", help="the access log")
    report.add_argument("--top", type=int, default=10, help="entries in each list (default 10)")
    report.add_argument("--gap", type=int, default=DEFAULT_GAP, help="seconds of silence that end a session (default 1800)")
    report.add_argument("--json", action="store_true", help="print JSON instead of text")
    listing = commands.add_parser("sessions", help="list the sessions")
    listing.add_argument("log", help="the access log")
    listing.add_argument("--user", help="only this user's sessions")
    listing.add_argument("--gap", type=int, default=DEFAULT_GAP, help="seconds of silence that end a session")
    return parser


def main(argv=None, out=None):
    out = out or sys.stdout
    args = build_parser().parse_args(argv)
    events, malformed = read_events(args.log)
    if args.command == "report":
        report = nightly_report(events, top=args.top, gap=args.gap, malformed=malformed)
        out.write(to_json(report) if args.json else to_text(report))
        return 0
    sessions, _ = sessionize(events, args.gap)
    for session in sessions:
        if args.user and session.user != args.user:
            continue
        paths = " ".join(event.path for event in session.events)
        out.write(f"{session.id:<16} {format_timestamp(session.start)} {session.duration:>6}s  {paths}\n")
    return 0
