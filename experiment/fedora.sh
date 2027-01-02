#!/bin/bash
# Usage: fedora.sh <extra packages...>
set -uo pipefail
. /etc/os-release; echo "== $PRETTY_NAME + $*"
[[ " $* " == *cisco* ]] && { dnf install -y fedora-repos 'dnf-command(config-manager)' > /dev/null 2>&1; dnf config-manager setopt fedora-cisco-openh264.enabled=1; dnf repolist; }
pk=$(echo " $* " | sed 's/ cisco / openh264 /')
dnf install -y --allowerasing webkit2gtk4.1 /usr/bin/WebKitWebDriver nodejs xorg-x11-server-Xvfb dbus-daemon gstreamer1 gstreamer1-plugins-base-tools $pk > /tmp/i 2>&1 || tail -20 /tmp/i
rpm -qa | grep -iE "openh264|gstreamer|webkit|ffmpeg|libav|libva|mesa-va" | sort | tr '\n' ' '; echo
for e in openh264dec avdec_h264 vp8dec vah264dec vavp8dec h264parse; do gst-inspect-1.0 --exists $e && echo "has $e rank $(gst-inspect-1.0 $e | grep -i rank | head -1)"; done
export HOME=/tmp/h WEBKIT_DISABLE_COMPOSITING_MODE=1 NO_AT_BRIDGE=1; mkdir -p $HOME
xvfb-run -a dbus-run-session -- timeout 280 node /x/diag.mjs 2>&1 | grep -vE "dbind|portal|dbus-daemon"
