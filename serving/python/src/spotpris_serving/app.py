"""HTTP-API'et fra kontrakten."""

import logging
import os
import re
import time
from contextlib import asynccontextmanager
from datetime import date
from pathlib import Path

import anyio.to_thread
from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse, Response
from prometheus_client import CONTENT_TYPE_LATEST, generate_latest
from starlette.exceptions import HTTPException

from spotpris_model.data import data_dir
from spotpris_model.features import MissingPricesError
from spotpris_serving.metrics import Metrics
from spotpris_serving.predict import predict_day, tomorrow
from spotpris_serving.store import Store

ROUTES = ("/predict", "/health", "/ready", "/metrics")
# `/predict` holder GIL'en det meste af tiden, så FastAPI's 40 tråde gav kun kamp om den ene
# CPU, og allerede to tråde kostede gennemløb (se docs/benchmark.md). `/health` er async og
# svarer, selv om tråden er optaget.
DEFAULT_THREADS = 1

log = logging.getLogger(__name__)


def error(status: int, message: str) -> JSONResponse:
    return JSONResponse({"error": message}, status_code=status)


def parse_date(text: str) -> date:
    """Kun YYYY-MM-DD; fromisoformat alene tager også ugedatoer og 20260101."""
    if not re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}", text):
        raise ValueError(text)
    day = date.fromisoformat(text)
    if not 1900 <= day.year <= 2200:  # længere ude løber datoregningen over
        raise ValueError(text)
    return day


def thread_count() -> int:
    """Størrelsen på trådpuljen, fra SPOTPRIS_THREADS."""
    threads = int(os.environ.get("SPOTPRIS_THREADS", DEFAULT_THREADS))
    if threads < 1:
        raise ValueError("SPOTPRIS_THREADS skal være mindst 1")
    return threads


def create_app(root: Path | None = None) -> FastAPI:
    store = Store(root or data_dir())
    metrics = Metrics(store)
    threads = thread_count()  # en forkert værdi skal stoppe serveren ved start

    @asynccontextmanager
    async def lifespan(app: FastAPI):
        # Grænsen hører til event-loopet og kan først sættes, når det kører.
        anyio.to_thread.current_default_thread_limiter().total_tokens = threads
        yield

    app = FastAPI(
        docs_url=None,
        redoc_url=None,
        openapi_url=None,
        redirect_slashes=False,
        lifespan=lifespan,
    )

    @app.middleware("http")
    async def measure(request: Request, call_next):
        start = time.perf_counter()
        # Ukendte stier samles, så en scanner ikke kan lave ubegrænset mange serier.
        route = request.url.path if request.url.path in ROUTES else "other"
        try:
            response = await call_next(request)
        except Exception:
            log.exception("uventet fejl på %s", route)
            response = error(500, "intern fejl")
        metrics.observe(route, response.status_code, time.perf_counter() - start)
        return response

    @app.exception_handler(HTTPException)
    async def http_error(request: Request, exc: HTTPException):
        return error(exc.status_code, str(exc.detail))

    @app.get("/predict")
    def predict(request: Request):
        text = request.query_params.get("date")
        try:
            day = tomorrow() if text is None else parse_date(text)
        except ValueError:
            return error(400, "date skal være en dato på formen YYYY-MM-DD")
        model = store.model()
        if model is None:
            return error(503, "ingen model er indlæst")
        prices = store.prices()
        if prices is None:
            return error(404, "der er ingen priser")
        try:
            return predict_day(model, prices, day)
        except MissingPricesError as exc:
            return error(404, str(exc))

    @app.get("/health")
    async def health():
        return {"status": "ok"}

    @app.get("/ready")
    def ready():
        if store.model() is None or store.prices() is None:
            return error(503, "model eller priser er ikke indlæst")
        return {"status": "ready"}

    @app.get("/metrics")
    def prometheus():
        return Response(generate_latest(metrics.registry), media_type=CONTENT_TYPE_LATEST)

    return app
