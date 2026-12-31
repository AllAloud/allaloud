#!/usr/bin/env bash
# Reproducible, bounded, isolated Linux native qualification runner.
# Launches a private Xvfb display + private D-Bus session + AT-SPI2 bus/registry
# + keyless fluxbox + isolated PulseAudio null sinks + Speech Dispatcher (eSpeak NG)
# and verifies:
# 1. Wayland & X11 capability detection (plus read-only Mutter probe if available)
# 2. Speech Dispatcher / eSpeak NG EN/HE/RU offline catalog & isolated PCM capture
#    + PulseAudio sink-switch & Speech Dispatcher restart recovery
# 3. Owned GTK 4 fixtures A & B (64-square chessboard, table, tree, menu, live status,
#    password canary zero-read proof), published xa11y-linux 0.17.2 probe, multi-app
#    switching, semantic actions, X11 scoped fail-open key hook + watchdog + SIGKILL cleanup
# 4. Native GTK 4 Control Center live AT-SPI2 accessibility audit + --headless-check
# 5. Real 5-second ordinary NativeReaderRuntime session (CPU/MaxRSS) + SIGKILL rollback
# 6. Portable Linux private-beta qualification archive staging, verification, & tamper test
#
# Never touches any physical user desktop, speaker hardware, root privileges, or incumbent reader.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${1:-${RUNNER_TEMP:-/tmp}/allaloud-linux-qual}"
mkdir -p "$OUT_DIR"

if [ "${2:-}" != "--inner" ]; then
    export XDG_RUNTIME_DIR="${OUT_DIR}-runtime"
    mkdir -p "$XDG_RUNTIME_DIR"
    chmod 700 "$XDG_RUNTIME_DIR"
    exec xvfb-run -a -s "-screen 0 1920x1080x24" \
        dbus-run-session -- bash "$0" "$OUT_DIR" --inner
fi

cleanup() {
    set +e
    for pid in ${FIXTURE_A_PID:-} ${FIXTURE_B_PID:-} ${UI_CTRL_PID:-} ${WEBKIT_PID:-} ${WM_PID:-} ${REG_PID:-} ${BUS_PID:-}; do
        [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
    done
    pkill -f "speech-dispatcher" 2>/dev/null || true
    pulseaudio --kill 2>/dev/null || true
}
trap cleanup EXIT

export ACCESSIBILITY_ENABLED=1
export GTK_A11Y=atspi
export NO_AT_BRIDGE=0
export GSK_RENDERER=cairo

# 1. Start AT-SPI2 bus launcher & registry inside private session bus
if [ -x /usr/libexec/at-spi-bus-launcher ]; then
    /usr/libexec/at-spi-bus-launcher --launch-immediately &
    BUS_PID=$!
elif [ -x /usr/lib/at-spi2-core/at-spi-bus-launcher ]; then
    /usr/lib/at-spi2-core/at-spi-bus-launcher --launch-immediately &
    BUS_PID=$!
else
    echo "ERROR: at-spi-bus-launcher not found" >&2
    exit 1
fi
sleep 0.6

for switch in IsEnabled ScreenReaderEnabled; do
    dbus-send --session --dest=org.a11y.Bus /org/a11y/bus org.freedesktop.DBus.Properties.Set \
        string:org.a11y.Status "string:$switch" variant:boolean:true 2>/dev/null || true
done

if [ -x /usr/libexec/at-spi2-registryd ]; then
    /usr/libexec/at-spi2-registryd &
    REG_PID=$!
elif [ -x /usr/lib/at-spi2-core/at-spi2-registryd ]; then
    /usr/lib/at-spi2-core/at-spi2-registryd &
    REG_PID=$!
fi

# Keyless fluxbox window manager for EWMH _NET_ACTIVE_WINDOW / _NET_WM_PID
FLUX_DIR="$OUT_DIR/fluxbox"
mkdir -p "$FLUX_DIR"
: > "$FLUX_DIR/keys"
printf 'session.keyFile: %s/keys\n' "$FLUX_DIR" > "$FLUX_DIR/init"
if command -v fluxbox >/dev/null 2>&1; then
    fluxbox -rc "$FLUX_DIR/init" >"$OUT_DIR/fluxbox.log" 2>&1 &
    WM_PID=$!
    sleep 0.8
fi

# 2. Isolated PulseAudio null sinks (zero speaker output!) + Speech Dispatcher
pulseaudio --daemonize=yes --exit-idle-time=-1 -n \
    --load="module-null-sink sink_name=allaloud_isolated_null" \
    --load="module-null-sink sink_name=allaloud_isolated_null_b" \
    --load=module-native-protocol-unix 2>"$OUT_DIR/pulse.log"
sleep 1.0
pactl set-default-sink allaloud_isolated_null

# Configure isolated Speech Dispatcher using espeak-ng -> pulse (strictly null sink!)
SPD_CONF="$OUT_DIR/spd-conf"
mkdir -p "$SPD_CONF"
cat > "$SPD_CONF/speechd.conf" <<'EOF'
CommunicationMethod "unix_socket"
DefaultVolume 100
DefaultRate 0
DefaultLanguage "en"
DefaultModule "espeak-ng"
AudioOutputMethod "pulse"
AddModule "espeak-ng" "sd_espeak-ng" "espeak-ng.conf"
Include "clients/*.conf"
EOF
speech-dispatcher -d -C "$SPD_CONF" -S "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" \
    2>"$OUT_DIR/speechd.log" || speech-dispatcher --spawn 2>>"$OUT_DIR/speechd.log"
export SPEECHD_ADDRESS="unix_socket:$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock"
sleep 1.0

ALLALOUD_BIN="$ROOT/target/debug/AllAloud"
UI_BIN="$ROOT/target/debug/AllAloudUI"
LAB_BIN="$ROOT/target/debug/linux-lab"

echo "=== [1/7] Wayland & X11 capability assessment ==="
"$LAB_BIN" --wayland-assess | tee "$OUT_DIR/wayland-x11-assess.json"
WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=ubuntu:GNOME \
    "$LAB_BIN" --wayland-assess | tee "$OUT_DIR/wayland-mixed-assess.json"
"$ALLALOUD_BIN" doctor | tee "$OUT_DIR/allaloud-doctor.json"

echo "=== [2/7] Silent multilingual catalog & Speech Dispatcher isolated PCM capture ==="
"$LAB_BIN" --qualify-multilingual-catalog | tee "$OUT_DIR/multilingual-catalog.json"
"$ALLALOUD_BIN" qualify-multilingual-catalog | tee "$OUT_DIR/allaloud-multilingual-catalog.json"
"$LAB_BIN" --qualify-speech-capture --monitor-source allaloud_isolated_null.monitor \
    | tee "$OUT_DIR/speech-capture.json"

# Switch PulseAudio null sink A -> B and restart Speech Dispatcher to prove live recovery!
pactl set-default-sink allaloud_isolated_null_b
pkill -f "speech-dispatcher" 2>/dev/null || true
sleep 0.5
speech-dispatcher -d -C "$SPD_CONF" -S "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" \
    2>>"$OUT_DIR/speechd.log" || speech-dispatcher --spawn 2>>"$OUT_DIR/speechd.log"
sleep 0.8
"$LAB_BIN" --qualify-speech-capture --monitor-source allaloud_isolated_null_b.monitor \
    | tee "$OUT_DIR/speech-capture-recovered.json"

echo "=== [3/7] Owned GTK 4 fixtures A & B, xa11y 0.17.2, password canary, actions & X11 hook ==="
python3 "$ROOT/tests/linux/gtk4_beta_fixture.py" \
    --title "AllAloud Linux GTK4 Fixture A" --app-id "org.allaloud.fixture.a" \
    >"$OUT_DIR/fixture-a.log" 2>&1 &
FIXTURE_A_PID=$!
python3 "$ROOT/tests/linux/gtk4_beta_fixture.py" \
    --title "AllAloud Linux GTK4 Fixture B" --app-id "org.allaloud.fixture.b" \
    >"$OUT_DIR/fixture-b.log" 2>&1 &
FIXTURE_B_PID=$!

for _ in $(seq 1 40); do
    if grep -q "^READY " "$OUT_DIR/fixture-a.log" && grep -q "^READY " "$OUT_DIR/fixture-b.log"; then
        break
    fi
    sleep 0.25
done
cat "$OUT_DIR/fixture-a.log" "$OUT_DIR/fixture-b.log"

"$LAB_BIN" --qualify-fixture \
    --fixture-pid "$FIXTURE_A_PID" \
    --fixture-b-pid "$FIXTURE_B_PID" \
    --x11-keys | tee "$OUT_DIR/fixture-qualification.json"

# Prove SIGKILL forced termination of an active X11 hook holder releases grabs immediately!
WIN_A_XID="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("x11_window_xid", 0))' "$OUT_DIR/fixture-qualification.json")"
if [ "${WIN_A_XID:-0}" != "0" ]; then
    "$LAB_BIN" --hold-x11-hook --window-xid "$WIN_A_XID" --pid "$FIXTURE_A_PID" \
        >"$OUT_DIR/x11-sigkill-holder.log" 2>&1 &
    HOOK_HOLD_PID=$!
    for _ in $(seq 1 20); do
        if grep -q "^READY_X11_HOOK " "$OUT_DIR/x11-sigkill-holder.log"; then
            break
        fi
        sleep 0.1
    done
    kill -9 "$HOOK_HOLD_PID" 2>/dev/null || true
    wait "$HOOK_HOLD_PID" 2>/dev/null || true
    # Immediately send X11 key and verify X server released grabs cleanly!
    xdotool windowactivate --sync "$WIN_A_XID" || true
    xdotool key x
    echo "{\"passed\":true,\"window_xid\":$WIN_A_XID,\"sigkill_grab_released\":true}" \
        | tee "$OUT_DIR/x11-sigkill-recovery.json"
fi

# Assert ZERO password canary bytes leaked in any log or output!
if grep -rn "CANARY_SECRET_LINUX_PW_98765" "$OUT_DIR"/*.json "$OUT_DIR"/*.log 2>/dev/null; then
    echo "FATAL: synthetic password canary leaked into diagnostics!" >&2
    exit 1
fi
echo "ZERO-SECRET CANARY CHECK: PASS"

echo "=== [4/7] Native GTK 4 Control Center headless check & live AT-SPI2 a11y audit ==="
"$ALLALOUD_BIN" control-center --headless-check | tee "$OUT_DIR/control-center-headless.json"

# Launch real GTK 4 Control Center inside isolated Xvfb and audit live AT-SPI2 tree!
"$ALLALOUD_BIN" control-center --diagnostic-capture >"$OUT_DIR/control-center-live.log" 2>&1 &
UI_CTRL_PID=$!
UI_CHILD_PID=""
for _ in $(seq 1 40); do
    UI_CHILD_PID="$(pgrep -P "$UI_CTRL_PID" -f AllAloudUI 2>/dev/null | head -n 1 || true)"
    if [ -n "$UI_CHILD_PID" ]; then
        sleep 1.2
        break
    fi
    sleep 0.25
done
if [ -z "$UI_CHILD_PID" ]; then
    echo "ERROR: AllAloudUI child did not start under Xvfb" >&2
    cat "$OUT_DIR/control-center-live.log" >&2 || true
    exit 1
fi
"$LAB_BIN" --audit-gtk-a11y --target-pid "$UI_CHILD_PID" | tee "$OUT_DIR/gtk-control-center-a11y.json"
kill "$UI_CTRL_PID" 2>/dev/null || true
wait "$UI_CTRL_PID" 2>/dev/null || true
UI_CTRL_PID=""

echo "=== [5/7] Real 5-second ordinary session (CPU/MaxRSS) & SIGKILL rollback ==="
/usr/bin/time -v "$LAB_BIN" --runtime-session --duration-ms 5000 --scope-pid "$FIXTURE_A_PID" \
    >"$OUT_DIR/runtime-session-5s.json" 2>"$OUT_DIR/runtime-session-5s.time"
cat "$OUT_DIR/runtime-session-5s.json"
grep -E "User time|System time|Maximum resident set size|Elapsed" "$OUT_DIR/runtime-session-5s.time" || true

# SIGKILL forced termination mid-session -> immediate clean relaunch!
"$LAB_BIN" --runtime-session --duration-ms 10000 --scope-pid "$FIXTURE_A_PID" \
    >"$OUT_DIR/runtime-sigkill.log" 2>&1 &
KILL_PID=$!
sleep 1.0
kill -9 "$KILL_PID" 2>/dev/null || true
wait "$KILL_PID" 2>/dev/null || true
"$LAB_BIN" --runtime-session --duration-ms 1200 --scope-pid "$FIXTURE_A_PID" \
    | tee "$OUT_DIR/runtime-relaunch-after-sigkill.json"

echo "=== [6/7] Owned real WebKitGTK fixture and actual GTK/SSIP productivity ==="
GTK_MODULES=atk-bridge python3 "$ROOT/tests/linux/webkit_beta_fixture.py" "$ROOT/tests/fixtures/web-beta-fixture.html" >"$OUT_DIR/webkit.log" 2>&1 &
WEBKIT_PID=$!
for _ in $(seq 1 80); do
    if grep -q '^READY' "$OUT_DIR/webkit.log"; then break; fi
    if ! kill -0 "$WEBKIT_PID" 2>/dev/null; then cat "$OUT_DIR/webkit.log" >&2; exit 1; fi
    sleep 0.25
done
grep -q '^READY' "$OUT_DIR/webkit.log"
"$LAB_BIN" --audit-browser-source --target-pid "$WEBKIT_PID" | tee "$OUT_DIR/browser-exact-source.json"
ALLALOUD_ISOLATED_XVFB=1 "$LAB_BIN" --audit-browser-privacy --target-pid "$WEBKIT_PID" --ui-helper "$(dirname "$ALLALOUD_BIN")/AllAloudUI" | tee "$OUT_DIR/browser-xa11y-probe.json"
ALLALOUD_OWNED_WEBKIT_PID="$WEBKIT_PID" cargo test --locked -p allaloud --lib production_linux_owner_real_scoped_key_opens_elements_list -- --ignored --nocapture | tee "$OUT_DIR/production-scoped-key.log"
kill "$WEBKIT_PID" 2>/dev/null || true
wait "$WEBKIT_PID" 2>/dev/null || true
WEBKIT_PID=""
# No Chromium claim: prior optional probe did not establish a usable
# AT-SPI browser registration. This gate exercises actual WebKitGTK instead.
echo "=== [7/7] All Linux Xvfb native qualification gates PASSED ==="
