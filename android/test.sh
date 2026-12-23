#!/bin/bash
# Проверка на эмуляторе. Снимки экрана печатаются в журнал в base64.
cd "$(dirname "$0")"
P=ru.pizzeria.expiry
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb logcat -c
adb shell am instrument -w $P.test/androidx.test.runner.AndroidJUnitRunner | tee result.txt
for f in $(adb shell run-as $P ls files/shots 2>/dev/null | tr -d '\r'); do
  echo "SHOT $f $(adb exec-out run-as $P cat files/shots/$f | base64 -w0)"
done
if ! grep -q '^OK (' result.txt; then
  adb logcat -d | grep -E "AndroidRuntime|TestRunner|$P" | tail -150
  exit 1
fi
