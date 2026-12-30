import importlib.util
import json
import os
import sys
from pathlib import Path

import pytest

# Tests exercise the classic web faces unless one turns Studio's browser build on.
os.environ.setdefault("DM_STUDIO_WEB", "")

# The shipped games are data for the Rust table now. The Python rules play the copies
# kept from before that, see python_games/README.md.
if importlib.util.find_spec("dmcore"):
    from dmcore import systems
    systems.OVERLAY_DIR = Path(__file__).parent / "python_games" / "rulesets"


@pytest.fixture(autouse=True)
def no_seat_left_from_another_test():
    """A test may speak for a seat. The next one starts as nobody."""
    yield
    serve = sys.modules.get("dmcore.serve")
    if serve is not None:
        serve._request_ctx.__dict__.clear()


def pytest_addoption(parser):
    parser.addoption(
        "--m2-evidence", action="store_true",
        help="Run the reviewed installed-profile and CP-01–09 probes; report the remaining gaps.",
    )
    parser.addoption(
        "--part", type=_part, default=(1, 1), metavar="N/M",
        help="Run part N of M. The parts share no test, and together they are the whole suite.",
    )


def _part(text):
    number, total = (int(piece) for piece in text.split("/"))
    if not 1 <= number <= total:
        raise ValueError(text)
    return number, total


def pytest_collection_modifyitems(config, items):
    """Deal the tests out in turn, so a file of slow tests is spread over the parts."""
    number, total = config.getoption("--part")
    if total > 1:
        mine = items[number - 1::total]
        config.hook.pytest_deselected(
            items=[item for index, item in enumerate(items) if index % total != number - 1])
        items[:] = mine


def pytest_configure(config):
    if config.getoption("--m2-evidence"):
        config.pluginmanager.register(_M2Evidence(), "m2-evidence")


class _M2Evidence:
    def __init__(self):
        source = Path(__file__).with_name("m2_acceptance_matrix.json")
        self.matrix = json.loads(source.read_text(encoding="utf-8"))
        self.expected = set()
        self.passed = set()

    @pytest.hookimpl(trylast=True)
    def pytest_collection_modifyitems(self, config, items):
        selected, rest = [], []
        found = set()
        names = {node for row in self.matrix.values() for node in row["tests"]}
        for item in items:
            name = item.nodeid.partition("[")[0]
            if name in names:
                found.add(name)
                selected.append(item)
            else:
                rest.append(item)
        if missing := names - found:
            raise pytest.UsageError("M2 evidence did not collect:\n  " + "\n  ".join(sorted(missing)))
        self.expected = {item.nodeid for item in selected}
        config.hook.pytest_deselected(items=rest)
        items[:] = selected

    def pytest_runtest_logreport(self, report):
        if report.when == "call" and report.passed and not hasattr(report, "wasxfail"):
            self.passed.add(report.nodeid)

    def pytest_sessionfinish(self, session, exitstatus):
        if exitstatus == pytest.ExitCode.OK and self.expected - self.passed:
            session.exitstatus = pytest.ExitCode.TESTS_FAILED

    def pytest_terminal_summary(self, terminalreporter):
        terminalreporter.section("M2 evidence: baseline probes only, not sign-off")
        for case, row in self.matrix.items():
            terminalreporter.write_line(f"{case} still open: {row['remaining']}")
        if not_proved := self.expected - self.passed:
            terminalreporter.write_line("Evidence did not pass:")
            for node in sorted(not_proved):
                terminalreporter.write_line(f"  {node}")
