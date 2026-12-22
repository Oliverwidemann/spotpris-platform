# Byg fra repo-roden: docker build -f rust/ingest/Dockerfile -t spotpris-ingest .
FROM rust:1.98.1-slim-trixie@sha256:4cd829461bd5c4d511c32e269da9cb8929223b666519d8004e35fc8d1d771ab7 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY rust ./rust
RUN cargo build --release --locked -p spotpris-ingest
# Runtime-imaget har ingen shell, så data-mappen laves her og kopieres over.
RUN mkdir /empty-data

# distroless: kun glibc, libgcc og CA-certifikater. Ingen shell eller pakkemanager.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /src/target/release/spotpris-ingest /usr/local/bin/spotpris-ingest
COPY --from=build --chown=10001:10001 /empty-data /data
ENV DATA_DIR=/data
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/spotpris-ingest"]
