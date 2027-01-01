#!/bin/bash
# Проверка на эмуляторе. Снимки экрана печатаются в журнал в base64.
cd "$(dirname "$0")"
P=ru.pizzeria.expiry
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
# Зависшая программа самого эмулятора показывает окно об ошибке поверх экрана и закрывает нашу.
adb shell settings put global hide_error_dialogs 1
adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS > /dev/null
adb logcat -c
(cd rust && cargo test --locked --lib host_for_emulator -- --ignored --nocapture > ../host.txt 2>&1) &
for i in $(seq 90); do (exec 3<>/dev/tcp/127.0.0.1/47315) 2>/dev/null && break; sleep 1; done
adb shell am instrument -w $P.test/androidx.test.runner.AndroidJUnitRunner | tee result.txt
for f in $(adb shell run-as $P ls files/shots 2>/dev/null | tr -d '\r'); do
  echo "SHOT $f $(adb exec-out run-as $P cat files/shots/$f | base64 -w0)"
done
echo '--- журнал главного компьютера'; cat host.txt; pkill -f host_for_emulator
if ! grep -q '^OK (' result.txt; then
  adb logcat -d | grep -E "AndroidRuntime|TestRunner|$P" | tail -150
  exit 1
fi
