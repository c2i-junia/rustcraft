#!/bin/sh
# Packs lib<name>.so into a debug-signed NativeActivity APK: build-apk.sh <abi> <path/to/.so> <out.apk>
set -e
ABI=$1; SO=$2; OUT=$3
HERE=$(dirname "$0")
BT=$HOME/Android/Sdk/build-tools/37.0.0
JAR=$HOME/Android/Sdk/platforms/android-36/android.jar
WORK=$(mktemp -d)
"$BT/aapt2" link -o "$WORK/base.apk" --manifest "$HERE/AndroidManifest.xml" -I "$JAR"
mkdir -p "$WORK/lib/$ABI"
cp "$SO" "$WORK/lib/$ABI/librustcraft_android.so"
for extra in $EXTRA_LIBS; do cp "$extra" "$WORK/lib/$ABI/"; done
(cd "$WORK" && zip -q -r base.apk lib)
"$BT/zipalign" -f -P 16 4 "$WORK/base.apk" "$WORK/aligned.apk"
[ -f "$HERE/debug.keystore" ] || keytool -genkeypair -keystore "$HERE/debug.keystore" -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
"$BT/apksigner" sign --ks "$HERE/debug.keystore" --ks-pass pass:android --out "$OUT" "$WORK/aligned.apk"
rm -rf "$WORK"
ls -la "$OUT"
