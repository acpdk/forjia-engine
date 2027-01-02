#!/usr/bin/env sh
# Everything the build and the tests need on Ubuntu 24.04 or Debian 13, apart from Rust.
# SDL leaves out what it does not find while it is built, so a missing package means a missing
# screen system or device, not always an error.
set -eu

apt-get update
apt-get install -y --no-install-recommends \
    cmake g++ pkg-config \
    libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxfixes-dev libxi-dev libxss-dev \
    libxtst-dev libxkbcommon-dev \
    libwayland-dev wayland-protocols libdecor-0-dev libegl-dev \
    libudev-dev libusb-1.0-0-dev libdbus-1-dev \
    libpipewire-0.3-dev libpulse-dev libasound2-dev \
    mesa-vulkan-drivers xvfb xauth xdotool valgrind
