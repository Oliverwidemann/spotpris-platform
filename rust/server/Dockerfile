# Byg fra repo-roden: docker build -f rust/server/Dockerfile -t spotpris-server .
FROM rust:1.98.1-slim-bookworm@sha256:ff521445a372125ed4f76e1453a1f8098f2d05332d1601d30db1c1f62757e730 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY rust ./rust
RUN cargo build --release --locked -p spotpris-server
# Runtime-imaget har ingen shell, så data-mappen laves her og kopieres over.
RUN mkdir /empty-data

# distroless: kun glibc, libgcc og CA-certifikater. Ingen shell eller pakkemanager.
# Tidszonedata er bygget ind i binæren (chrono-tz).
FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
COPY --from=build /src/target/release/spotpris-server /usr/local/bin/spotpris-server
COPY --from=build --chown=10001:10001 /empty-data /data
ENV DATA_DIR=/data
USER 10001:10001
EXPOSE 8000
# Exec-form, så SIGTERM når direkte frem til serveren.
ENTRYPOINT ["/usr/local/bin/spotpris-server"]
