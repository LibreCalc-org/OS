#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Lists, sends, reads, deletes and runs scripts in LibreCalc's Python app over USB.

It talks to a calculator plugged in over USB (needs pyusb and libusb; on Linux, a udev rule
giving access to 0483:a291; on Windows, the WinUSB driver), or to the N0120 emulator's USB/IP
server (`--usbip-serve`) over TCP. By default it uses a plugged-in calculator if there is one,
and the emulator otherwise; --usb or --emulator picks one. The Python app must show its script
list or its shell. The protocol is described in usb/src/lib.rs.

    lcpy.py list
    lcpy.py push snake.py [NAME]
    lcpy.py pull snake.py [FILE]
    lcpy.py delete snake.py
    lcpy.py run snake.py          (sends the file first if it exists on the computer)
"""

import argparse
import errno
import os
import socket
import struct
import sys
import time
import zlib

USBIP_VERSION = 0x0111
OP_REQ_IMPORT = 0x8003
CMD_SUBMIT = 1
RET_SUBMIT = 3
BUS_ID = b"1-1"
BULK_ENDPOINT = 1
PACKET = 64
TIMEOUT = 20.0
VENDOR_ID = 0x0483
PRODUCT_ID = 0xA291
NOT_LISTENING = "is the Python app's script list or shell shown, and is LibreCalc up to date?"

MAGIC = b"LCP2"
MAX_SIZE = 32 * 1024
STATUS = {1: "bad request", 2: "invalid script name", 3: "no such script", 4: "storage is full",
          6: "the calculator is busy: go back to the Python app's script list or shell and try again"}


def read_length(size):
    return -(-size // PACKET) * PACKET


class UsbIpDevice:
    def __init__(self, host, port):
        self.socket = socket.create_connection((host, port), timeout=TIMEOUT)
        self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.sequence = 0
        self.socket.sendall(struct.pack(">HHI32s", USBIP_VERSION, OP_REQ_IMPORT, 0, BUS_ID))
        _, _, status = struct.unpack(">HHI", self.receive(8))
        if status != 0:
            raise ConnectionError("the emulator refused the import: is the calculator on, and no other client attached?")
        device = self.receive(312)
        busnum, devnum = struct.unpack(">II", device[288:296])
        self.devid = busnum << 16 | devnum
        self.control_out(bytes([0x00, 0x09, 1, 0, 0, 0, 0, 0]))  # SET_CONFIGURATION 1

    def receive(self, size):
        data = b""
        while len(data) < size:
            chunk = self.socket.recv(size - len(data))
            if not chunk:
                raise ConnectionError("the emulator closed the connection")
            data += chunk
        return data

    def submit(self, endpoint, direction_in, data=b"", length=0, setup=bytes(8)):
        self.sequence += 1
        length = length if direction_in else len(data)
        header = struct.pack(">IIIII", CMD_SUBMIT, self.sequence, self.devid, int(direction_in), endpoint)
        header += struct.pack(">IiiiI", 0, length, 0, 0, 0) + setup
        self.socket.sendall(header + (b"" if direction_in else data))
        reply = self.receive(48)
        command, sequence, _, _, _, status, actual = struct.unpack(">IIIIIii", reply[:28])
        if command != RET_SUBMIT or sequence != self.sequence:
            raise ConnectionError("unexpected USB/IP reply")
        payload = self.receive(actual) if direction_in and actual > 0 else b""
        if status != 0:
            raise ConnectionError(f"USB transfer failed ({status}): {NOT_LISTENING}")
        return payload

    def control_out(self, setup):
        self.submit(0, False, setup=setup)

    def write(self, data):
        self.submit(BULK_ENDPOINT, False, data)

    def read(self, size):
        data = b""
        while len(data) < size:
            data += self.submit(BULK_ENDPOINT, True, length=read_length(size - len(data)))
        return data


class UsbDevice:
    def __init__(self, usb, handle):
        self.usb = usb
        self.handle = handle
        try:
            if handle.is_kernel_driver_active(0):
                handle.detach_kernel_driver(0)
        except (NotImplementedError, usb.core.USBError):
            pass
        try:
            # The kernel usually configured it on enumeration; setting it again would reset the bulk toggles.
            handle.get_active_configuration()
        except usb.core.USBError:
            handle.set_configuration()
        # The bootloader's DFU mode has the same ids, without these endpoints.
        interface = handle.get_active_configuration()[(0, 0)]
        if BULK_ENDPOINT not in {endpoint.bEndpointAddress for endpoint in interface}:
            raise ConnectionError("the calculator is in DFU mode: start LibreCalc first")
        usb.util.claim_interface(handle, 0)

    @staticmethod
    def find():  # None if nothing is plugged in; ImportError without pyusb
        import usb.core
        import usb.util
        try:
            handle = usb.core.find(idVendor=VENDOR_ID, idProduct=PRODUCT_ID)
        except usb.core.NoBackendError as error:
            raise ImportError("pyusb found no libusb backend") from error
        return UsbDevice(usb, handle) if handle is not None else None

    def transfer(self, operation):
        try:
            return operation()
        except self.usb.core.USBTimeoutError as error:
            raise ConnectionError(f"the calculator did not answer: {NOT_LISTENING}") from error
        except self.usb.core.USBError as error:
            if error.errno == errno.EACCES:
                raise ConnectionError("no permission to open the calculator: install a udev rule for 0483:a291") from error
            raise ConnectionError(f"USB transfer failed ({error})") from error

    def write(self, data):
        self.transfer(lambda: self.handle.write(BULK_ENDPOINT, data, int(TIMEOUT * 1000)))

    def read(self, size):
        data = b""
        while len(data) < size:
            length = read_length(size - len(data))
            data += bytes(self.transfer(lambda: self.handle.read(0x80 | BULK_ENDPOINT, length, int(TIMEOUT * 1000))))
        return data


def open_device(arguments):
    if not arguments.emulator:
        try:
            device = UsbDevice.find()
        except ImportError as error:
            if arguments.usb:
                raise ConnectionError(f"--usb needs pyusb and libusb (pip install pyusb): {error}") from error
        else:
            if device is not None:
                return device
            if arguments.usb:
                raise ConnectionError("no calculator is plugged in over USB")
    return UsbIpDevice(arguments.host, arguments.port)


def exchange(device, magic, command, name, data):
    name = name.encode()
    sent = os.urandom(4)
    header = magic + command + struct.pack("<BI", len(name), len(data)) + sent
    checksum = struct.pack("<I", zlib.crc32(header + name + data))
    device.write(header + checksum + name + data)
    deadline = time.monotonic() + TIMEOUT
    received = b""
    while True:
        # Replies to requests that an earlier run gave up on come first.
        at = received.find(magic)
        while at >= 0 and at + 13 <= len(received) and received[at + 9:at + 13] != sent:
            at = received.find(magic, at + 1)
        if at >= 0 and at + 13 <= len(received):
            break
        received = received[at if at >= 0 else -3:]
        if time.monotonic() > deadline:
            raise ConnectionError(f"the calculator did not answer: {NOT_LISTENING}")
        received += device.read(1)
    status, length = struct.unpack("<BI", received[at + 4:at + 9])
    payload = received[at + 13:]
    if length > len(payload):
        payload += device.read(length - len(payload))
    return status, payload[:length]


def request(device, command, name="", data=b""):
    if len(data) > MAX_SIZE:
        raise RuntimeError("script is too large: the limit is 32 KiB")
    status, payload = exchange(device, MAGIC, command, name, data)
    if status != 0:
        detail = payload.decode(errors="replace")
        raise RuntimeError(STATUS.get(status, f"error {status}") + (f": {detail}" if detail else ""))
    return payload


def script_name(path):
    name = os.path.basename(path)
    return name if name.endswith(".py") else name + ".py"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    transport = parser.add_mutually_exclusive_group()
    transport.add_argument("--usb", action="store_true", help="only use a calculator plugged in over USB")
    transport.add_argument("--emulator", action="store_true", help="only use the emulator's USB/IP server")
    parser.add_argument("--host", default="127.0.0.1", help="USB/IP server (default 127.0.0.1)")
    parser.add_argument("--port", type=int, default=3240, help="USB/IP port (default 3240)")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list", help="list the scripts")
    push = commands.add_parser("push", help="send a script")
    push.add_argument("file")
    push.add_argument("name", nargs="?")
    pull = commands.add_parser("pull", help="read a script")
    pull.add_argument("name")
    pull.add_argument("file", nargs="?")
    delete = commands.add_parser("delete", help="delete a script")
    delete.add_argument("name")
    run = commands.add_parser("run", help="run a script, sending it first if it is a file here")
    run.add_argument("name")
    arguments = parser.parse_args()

    try:
        device = open_device(arguments)
        if arguments.command == "list":
            names = request(device, b"L").decode()
            print(names if names else "(no scripts)")
        elif arguments.command == "push":
            name = script_name(arguments.name or arguments.file)
            with open(arguments.file, "rb") as file:
                request(device, b"P", name, file.read())
            print(f"sent {name}")
        elif arguments.command == "pull":
            name = script_name(arguments.name)
            source = request(device, b"G", name)
            with open(arguments.file or name, "wb") as file:
                file.write(source)
            print(f"read {name}")
        elif arguments.command == "delete":
            request(device, b"D", script_name(arguments.name))
        elif arguments.command == "run":
            name = script_name(arguments.name)
            if os.path.isfile(arguments.name):
                with open(arguments.name, "rb") as file:
                    request(device, b"P", name, file.read())
            request(device, b"R", name)
            print(f"running {name}")
    except (OSError, ConnectionError, RuntimeError) as error:
        sys.exit(f"lcpy: {error}")


if __name__ == "__main__":
    main()
