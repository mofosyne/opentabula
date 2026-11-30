#!/usr/bin/env python3
"""Send Wi-Fi settings (and optionally a location) to the board over USB.

Run with PlatformIO's Python, which has pyserial:
    ~/.platformio/penv/bin/python tools/set_wifi.py [PORT]
The password is not echoed or saved on this computer.
"""
import getpass
import sys
import time

import serial


def main():
    port = sys.argv[1] if len(sys.argv) > 1 else "/dev/ttyACM0"
    ssid = input("Wi-Fi name (SSID): ")
    password = getpass.getpass("Wi-Fi password: ")
    place = input("Location as LATITUDE LONGITUDE NAME (Enter keeps the current one): ").split(maxsplit=2)
    if not ssid or "\t" in ssid + password:
        sys.exit("need a network name, without tabs")

    link = serial.Serial()
    link.port, link.baudrate, link.timeout = port, 115200, 0.2
    link.dtr, link.rts = True, False
    link.open()
    while link.readline():  # drop old output, so watch() sees only new replies
        pass
    link.write(b"\n")  # end any half-typed line on the board

    def send(*fields):
        link.write(("\t".join(fields) + "\n").encode())

    def watch():
        end = time.time() + 90
        while time.time() < end:
            line = link.readline().decode(errors="replace").rstrip()
            if line:
                print("  " + line)
            if line == "update: done":
                return
        print("no answer from the board")

    if place:
        send("location", *place)
        watch()
    send("wifi", ssid, password)
    watch()


if __name__ == "__main__":
    main()
