#!/bin/bash
# Usage: fedora.sh <extra packages...>
set -uo pipefail
. /etc/os-release; echo "== $PRETTY_NAME + $*"
[[ " $* " == *cisco* ]] && { dnf install -y fedora-repos 'dnf-command(config-manager)' > /dev/null 2>&1; dnf config-manager setopt fedora-cisco-openh264.enabled=1; dnf repolist; }
pk=$(echo " $* " | sed 's/ cisco / openh264 /')
dnf install -y --allowerasing /builds/*.rpm webkit2gtk4.1 /usr/bin/WebKitWebDriver nodejs xorg-x11-server-Xvfb dbus-daemon gstreamer1 gstreamer1-plugins-base-tools $pk > /tmp/i 2>&1 || tail -20 /tmp/i
rpm -qa | grep -iE "openh264|gstreamer|webkit|ffmpeg|libav|libva|mesa-va" | sort | tr '\n' ' '; echo
for e in openh264dec avdec_h264 vp8dec vah264dec vavp8dec h264parse; do gst-inspect-1.0 --exists $e && echo "has $e rank $(gst-inspect-1.0 $e | grep -i rank | head -1)"; done
export HOME=/tmp/h NO_AT_BRIDGE=1 ANDROID_ADB_SERVER_PORT=5799; mkdir -p $HOME
run() { echo "---- $*"; env "$@" timeout -k 2 75 xvfb-run -a dbus-run-session -- node /x/diag.mjs > /tmp/o 2>&1; pkill -9 WebKit; pkill -9 droiddock; grep -vE "dbind|portal|dbus-daemon|^$" /tmp/o; }
/builds/fake-device 5799 /clips/high.h264 720x1600 30 > /dev/null 2>&1 & sleep 1
run WEBKIT_DISABLE_COMPOSITING_MODE=1
[[ " $* " == *cisco* ]] && run GST_DEBUG=2,openh264dec:6,webkit*:5 2>&1 | head -150
true
