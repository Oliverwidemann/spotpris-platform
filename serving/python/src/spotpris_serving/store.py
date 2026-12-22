"""Model og priser i hukommelsen, genindlæst når filerne ændrer sig."""

import logging
import threading
from collections.abc import Callable
from pathlib import Path

import pandas as pd

from spotpris_model.data import prices_path, read_prices
from spotpris_serving.predict import AREA, Model, load_model

log = logging.getLogger(__name__)


class Watched:
    """En indlæst værdi, der følger en fil. Den sidst gode værdi beholdes ved fejl."""

    def __init__(self, path: Path, load: Callable[[], object]):
        self.path = path
        self.load = load
        self.value = None
        self.signature = None
        self.lock = threading.Lock()

    def get(self):
        with self.lock:
            try:
                stat = self.path.stat()
                # Atomisk omdøbning giver ny inode, også når tid og størrelse er ens.
                signature = (stat.st_mtime_ns, stat.st_size, stat.st_ino)
                if signature != self.signature:
                    # Signaturen er taget før indlæsningen, så en ændring imens opdages næste gang.
                    self.value = self.load()
                    self.signature = signature
            except FileNotFoundError as error:
                if self.value is not None or self.path.exists():
                    log.warning("beholder forrige udgave af %s: %s", self.path.name, error)
            except Exception:
                log.exception("kunne ikke indlæse %s, beholder forrige udgave", self.path.name)
            return self.value


class Store:
    def __init__(self, root: Path):
        self.root = root
        self._model = Watched(root / "models" / "current.json", lambda: load_model(root))
        self._prices = Watched(prices_path(AREA, root), lambda: read_prices(AREA, root))

    def model(self) -> Model | None:
        return self._model.get()

    def prices(self) -> pd.Series | None:
        return self._prices.get()
