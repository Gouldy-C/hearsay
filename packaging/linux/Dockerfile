# Builds the Linux downloads (tar.gz + .deb) in Ubuntu 24.04, so the binaries
# run on 24.04 and anything newer. Use scripts/dist-linux-docker.sh.
ARG UBUNTU=24.04
FROM ubuntu:${UBUNTU}
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        build-essential pkg-config libasound2-dev curl ca-certificates dpkg-dev \
    && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
ENV PATH=/root/.cargo/bin:$PATH
RUN cargo install cargo-deb --locked
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs README.md LICENSE ./
COPY src ./src
COPY examples ./examples
COPY packaging ./packaging
COPY scripts ./scripts
RUN bash scripts/dist-linux.sh
CMD ["sh", "-c", "mkdir -p /out && cp dist/*.tar.gz dist/*.deb dist/*.sha256 /out/"]
