#!/usr/bin/env python3
"""Creates a wheel with a motor through Linux's uinput, runs a program and checks the forces.

Usage: sudo python3 scripts/wheel_motor.py PROGRAM [ARGUMENT...]

The structures and numbers are those of linux/uinput.h and linux/input.h on 64-bit systems.
"""

import fcntl
import os
import select
import struct
import subprocess
import sys
import time

EV_SYN, EV_KEY, EV_ABS, EV_FF, EV_UINPUT = 0x00, 0x01, 0x03, 0x15, 0x0101
UPLOAD, ERASE = 1, 2
BUTTONS = range(0x120, 0x12C)
STEERING, PEDALS = 0x00, (0x02, 0x05)
FORCES = {0x52: "push", 0x53: "spring", 0x54: "friction", 0x55: "damper"}
MAX_EFFECTS = 16
# A Thrustmaster T300RS, which SDL knows as a wheel.
BUS_USB, VENDOR, PRODUCT = 0x03, 0x044F, 0xB66D
EVENT = struct.Struct("@llHHi")
EFFECT_BYTES = 48
UPLOAD_BYTES = 8 + 2 * EFFECT_BYTES
ERASE_BYTES = 12
SECONDS_TO_APPEAR = 2
SECONDS_AT_MOST = 30
# Closing the wheel also stops its forces; a stop counts only when it comes this long before.
PAUSE_SECONDS = 0.1


def request(number, size=0, reads=False):
    direction = (1 if size else 0) | (2 if reads else 0)
    return direction << 30 | size << 16 | ord("U") << 8 | number


def create_wheel():
    wheel = os.open("/dev/uinput", os.O_RDWR | os.O_NONBLOCK)
    for kind in (EV_KEY, EV_ABS, EV_FF):
        fcntl.ioctl(wheel, request(100, 4), kind)
    for button in BUTTONS:
        fcntl.ioctl(wheel, request(101, 4), button)
    for axis in (STEERING, *PEDALS):
        fcntl.ioctl(wheel, request(103, 4), axis)
        limits = struct.pack("@Hxxiiiiii", axis, 0, -32768, 32767, 0, 0, 0)
        fcntl.ioctl(wheel, request(4, len(limits)), limits)
    for force in FORCES:
        fcntl.ioctl(wheel, request(107, 4), force)
    name = b"Simulated wheel"
    setup = struct.pack("@HHHH80sI", BUS_USB, VENDOR, PRODUCT, 1, name, MAX_EFFECTS)
    fcntl.ioctl(wheel, request(3, len(setup)), setup)
    fcntl.ioctl(wheel, request(1))
    return wheel


def answer_upload(wheel, request_id):
    """Accepts an effect and returns its number, kind, direction, length and strength."""
    data = bytearray(struct.pack("@Ii", request_id, 0) + bytes(UPLOAD_BYTES - 8))
    fcntl.ioctl(wheel, request(200, UPLOAD_BYTES, reads=True), data)
    kind, number, direction, _, _, length = struct.unpack_from("@HhHHHH", data, 8)
    # A constant force starts with its level; the others with two limits and then the level.
    level = struct.unpack_from("@h", data, 8 + 16 + (0 if FORCES[kind] == "push" else 4))[0]
    fcntl.ioctl(wheel, request(201, UPLOAD_BYTES), data)
    return number, FORCES[kind], direction, length, level


def answer_erase(wheel, request_id):
    data = bytearray(struct.pack("@IiI", request_id, 0, 0))
    fcntl.ioctl(wheel, request(202, ERASE_BYTES, reads=True), data)
    fcntl.ioctl(wheel, request(203, ERASE_BYTES), data)


def steer(wheel, position):
    os.write(wheel, EVENT.pack(0, 0, EV_ABS, STEERING, position) + EVENT.pack(0, 0, EV_SYN, 0, 0))


def watch(wheel, program):
    """Answers the wheel's requests until the program ends; returns what each force received and
    which ones were stopped before the program closed the wheel."""
    kinds, received, position = {}, {name: [] for name in FORCES.values()}, 20000
    stopped_at, erased_at = {}, None
    end = time.monotonic() + SECONDS_AT_MOST
    while program.poll() is None:
        if time.monotonic() > end:
            program.kill()
            sys.exit("the program did not end")
        steer(wheel, position)
        position = -position
        if not select.select([wheel], [], [], 0.05)[0]:
            continue
        _, _, kind, code, value = EVENT.unpack(os.read(wheel, EVENT.size))
        if (kind, code) == (EV_UINPUT, UPLOAD):
            number, name, direction, length, level = answer_upload(wheel, value)
            kinds[number] = name
            received[name].append(("set", direction, length, level))
        elif (kind, code) == (EV_UINPUT, ERASE):
            answer_erase(wheel, value)
            erased_at = erased_at or time.monotonic()
        elif kind == EV_FF and code in kinds:
            received[kinds[code]].append(("play", value))
            if value == 0:
                stopped_at.setdefault(kinds[code], time.monotonic())
    in_time = [name for name, at in stopped_at.items() if at < (erased_at or 0) - PAUSE_SECONDS]
    return received, in_time


def mistakes(received, stopped):
    # 0x4000 is what SDL sends for a force along the steering axis. Its convention is that a
    # positive level turns to the left; only a real wheel can confirm it.
    levels = {"push": -32767, "spring": 16383, "damper": 8191, "friction": 4095}
    for name, orders in received.items():
        if ("set", 0x4000, 500, levels[name]) not in orders:
            yield f"{name}: the level {levels[name]} did not arrive"
        if orders.count(("play", 1)) < 3:
            yield f"{name}: it was not renewed"
        if name not in stopped:
            yield f"{name}: it was not stopped"


def main():
    wheel = create_wheel()
    time.sleep(SECONDS_TO_APPEAR)
    program = subprocess.Popen(sys.argv[1:])
    received, stopped = watch(wheel, program)
    found = list(mistakes(received, stopped))
    if program.returncode != 0 or found:
        print(received)
        sys.exit("\n".join(found) or "the program failed")
    print("every force reached the wheel, was renewed and was stopped")


if __name__ == "__main__":
    main()
