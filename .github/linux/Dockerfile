# Only Ubuntu's desktop build dependencies. The runner provides Node, Rust and source.
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

RUN export DEBIAN_FRONTEND=noninteractive \
    && apt-get -o Acquire::Retries=2 -o Acquire::http::Timeout=20 update \
    && apt-get -o Acquire::Retries=2 -o Acquire::http::Timeout=20 install -y --no-install-recommends \
        build-essential ca-certificates file pkg-config libwebkit2gtk-4.1-dev \
        libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev \
    && rm -rf /var/lib/apt/lists/*
