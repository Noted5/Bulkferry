# Builds the Linux app on any computer with Docker, from the folder of the project:
#   docker build -f packaging/linux/Dockerfile --output target/linux .
FROM ubuntu:22.04 AS build
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
    build-essential ca-certificates cmake curl desktop-file-utils dpkg-dev libasound2-dev libwebkit2gtk-4.1-dev pkg-config squashfs-tools xz-utils \
  && curl -fsSL https://deb.nodesource.com/setup_24.x | bash - && apt-get install -y -qq nodejs \
  && curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
ENV PATH=/root/.cargo/bin:$PATH CARGO_TARGET_DIR=/target
WORKDIR /src
COPY . .
RUN rustup toolchain install && bash packaging/linux/build.sh /out

FROM scratch
COPY --from=build /out /
