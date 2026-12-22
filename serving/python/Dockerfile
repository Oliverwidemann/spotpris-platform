# Ét image til både server og jobs. Byg fra repo-roden:
#   docker build -f serving/python/Dockerfile -t spotpris-serving .
ARG PYTHON_IMAGE=python:3.12.16-slim-trixie@sha256:d348349087e79cfc52b4a3eda389c62ff9cee8f71f01cafb9e0f4e3e7eb70c14

FROM ghcr.io/astral-sh/uv:0.12.5@sha256:e85be844203885286c60ffad8a858d48afb6c5a5c237ca0e67f12e74b8f174b1 AS uv

FROM ${PYTHON_IMAGE} AS build
COPY --from=uv /uv /usr/local/bin/uv
ENV UV_PROJECT_ENVIRONMENT=/app/.venv UV_PYTHON_DOWNLOADS=never UV_LINK_MODE=copy \
    UV_COMPILE_BYTECODE=1
WORKDIR /src
# Afhængighederne i eget lag, så en kodeændring ikke henter dem igen.
COPY pyproject.toml uv.lock ./
COPY model/pyproject.toml model/
COPY serving/python/pyproject.toml serving/python/
RUN uv sync --locked --no-dev --package spotpris-serving --no-install-workspace
COPY model/src model/src
COPY serving/python/src serving/python/src
RUN uv sync --locked --no-dev --package spotpris-serving --no-editable

FROM ${PYTHON_IMAGE}
# En tråd: 24 rækker regnes hurtigere uden OpenMP, og pod'ens CPU-grænse overholdes.
ENV PATH=/app/.venv/bin:$PATH DATA_DIR=/data OMP_NUM_THREADS=1 PYTHONUNBUFFERED=1
COPY --from=build /app/.venv /app/.venv
RUN mkdir /data && chown 10001:10001 /data
USER 10001:10001
WORKDIR /app
EXPOSE 8000
# Exec-form, så SIGTERM når direkte frem til Python.
ENTRYPOINT ["spotpris"]
CMD ["serve"]
