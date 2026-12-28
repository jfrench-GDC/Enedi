import os
import sys

import pytest

# Tests exercise the classic web faces unless one turns Studio's browser build on.
os.environ.setdefault("DM_STUDIO_WEB", "")


@pytest.fixture(autouse=True)
def no_seat_left_from_another_test():
    """A test may speak for a seat. The next one starts as nobody."""
    yield
    serve = sys.modules.get("dmcore.serve")
    if serve is not None:
        serve._request_ctx.__dict__.clear()
