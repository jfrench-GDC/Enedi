def pytest_addoption(parser):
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
