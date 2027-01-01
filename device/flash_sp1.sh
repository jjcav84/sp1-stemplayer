#!/bin/bash
# flash_sp1.sh — one-shot SP-1 custom firmware flash.
# usage: bash flash_sp1.sh [firmware.bin]
# run on the macbook (jacobcavazos@macbook-pro) — the device must be on USB.
# handles: bootloader trigger via REPL magic, port discovery, rome flash.
set -e
FW="${1:-/tmp/sp1core-firmware.bin}"
export PATH="$HOME/.cargo/bin:$PATH"

CPPORT=$(ls /dev/cu.usbmodem* 2>/dev/null | grep -v F63059 | head -1)
if [ -z "$CPPORT" ]; then
    # no application REPL — the device may already be sitting in the bootloader
    BLPORT=$(ls /dev/cu.usbmodemF63059* 2>/dev/null | head -1)
    if [ -n "$BLPORT" ]; then
        echo "already in bootloader on $BLPORT — flashing directly"
        rome flash "$FW" -p "$BLPORT"
        echo "flash complete — device restarting"
        exit 0
    fi
    echo "no CircuitPython device found — is the SP-1 on USB?"
    exit 1
fi
echo "device on $CPPORT — triggering bootloader"
python3 - "$CPPORT" <<'PYEOF'
import serial, time, sys
try:
    s = serial.Serial(sys.argv[1], 115200, timeout=1)
    time.sleep(0.4)
    s.write(b"\x03\x03")
    time.sleep(0.5)
    s.write(b"import microcontroller\r\n")
    time.sleep(0.4)
    s.write(b"microcontroller.on_next_reset(microcontroller.RunMode.BOOTLOADER)\r\n")
    time.sleep(0.4)
    s.write(b"microcontroller.reset()\r\n")
    time.sleep(0.8)
    s.close()
except Exception as ex:
    print("serial error:", type(ex).__name__, ex)
PYEOF
sleep 3
BLPORT=$(ls /dev/cu.usbmodemF63059* 2>/dev/null | head -1)
if [ -z "$BLPORT" ]; then
    echo "bootloader port did not appear"
    exit 1
fi
echo "flashing $FW via $BLPORT"
rome flash "$FW" -p "$BLPORT"
echo "flash complete — device restarting"
