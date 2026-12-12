#!/usr/bin/env bash
# Linux/macOS build of the sideloaded BaroWeather APK (same steps as build-native.ps1 +
# build-apk.ps1, no Gradle). Used by .github/workflows/android.yml.
#
# Needs: ANDROID_HOME (platform android-35, build-tools 35.x), ANDROID_NDK_HOME (r27+),
# a JDK 17 on PATH, rustup. Signing key: BW_KEYSTORE=path/to/debug.jks (alias
# androiddebugkey, passwords "android"). Without it, set BW_ALLOW_TEST_KEY=1 to sign with
# a throwaway key; that APK is named *-testkey.apk and cannot update an installed app.
set -euo pipefail

VERSION_CODE=12
VERSION_NAME=0.5.0

project="$(cd "$(dirname "$0")" && pwd)"
root="$(dirname "$project")"
: "${ANDROID_HOME:?set ANDROID_HOME}"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
build_tools="${ANDROID_BUILD_TOOLS:-$(ls -d "$ANDROID_HOME"/build-tools/35.* | sort -V | tail -1)}"
platform="${ANDROID_PLATFORM:-$ANDROID_HOME/platforms/android-35}"
android_jar="$platform/android.jar"
[ -f "$android_jar" ] || { echo "missing $android_jar" >&2; exit 1; }

host="$(uname -s | tr '[:upper:]' '[:lower:]')-x86_64"
ndk_bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin"
[ -d "$ndk_bin" ] || { echo "missing NDK toolchain $ndk_bin" >&2; exit 1; }

# ---- Rust core -> libbaroweather_core.so per ABI (16 KB page aligned) ----
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$root=/src"
abis=(arm64-v8a armeabi-v7a x86_64)
rust_targets=(aarch64-linux-android armv7-linux-androideabi x86_64-linux-android)
clangs=(aarch64-linux-android27-clang armv7a-linux-androideabi27-clang x86_64-linux-android27-clang)
for i in 0 1 2; do
  t="${rust_targets[$i]}"
  env_name="$(echo "$t" | tr 'a-z-' 'A-Z_')"
  export "CARGO_TARGET_${env_name}_AR=$ndk_bin/llvm-ar"
  export "CARGO_TARGET_${env_name}_LINKER=$ndk_bin/${clangs[$i]}"
  rustup target add "$t" >/dev/null
  echo "Building Rust core for $t"
  cargo build --release --manifest-path "$root/core/Cargo.toml" --target "$t"
  out="$project/jniLibs/${abis[$i]}"
  mkdir -p "$out"
  "$ndk_bin/${clangs[$i]}" -shared -fPIC \
    -Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384 \
    -ffile-prefix-map="$root"=/src \
    -o "$out/libbaroweather_core.so" "$project/jni/bw_jni.c" \
    "$root/core/target/$t/release/libbaroweather_core.a" -llog -lm -ldl
  if "$ndk_bin/llvm-readelf" -l -W "$out/libbaroweather_core.so" | grep -E '^\s*LOAD\s' | grep -vqE '0x4000\s*$'; then
    echo "native library is not 16 KB aligned: $out" >&2; exit 1
  fi
done

# ---- APK ----
build="$project/build"
rm -rf "$build"
mkdir -p "$build/gen" "$build/classes" "$build/native"
"$build_tools/aapt2" compile --dir "$project/res" -o "$build/compiled.flata"
"$build_tools/aapt2" link -o "$build/base.apk" -I "$android_jar" \
  -A "$project/assets" \
  --manifest "$project/AndroidManifest.xml" --java "$build/gen" \
  --min-sdk-version 21 --target-sdk-version 35 \
  --version-code "$VERSION_CODE" --version-name "$VERSION_NAME" "$build/compiled.flata"

find "$project/src" "$build/gen" -name '*.java' > "$build/sources.txt"
javac -encoding UTF-8 -source 8 -target 8 -Xlint:-options -bootclasspath "$android_jar" \
  -classpath "$android_jar" -d "$build/classes" @"$build/sources.txt"
(cd "$build/classes" && jar cf "$build/classes.jar" .)
"$build_tools/d8" --lib "$android_jar" --output "$build" --min-api 21 "$build/classes.jar"
(cd "$build" && jar uf base.apk classes*.dex)
for abi in "${abis[@]}"; do
  mkdir -p "$build/native/lib/$abi"
  cp "$project/jniLibs/$abi/libbaroweather_core.so" "$build/native/lib/$abi/"
  (cd "$build/native" && jar uf "$build/base.apk" "lib/$abi/libbaroweather_core.so")
done
"$build_tools/zipalign" -f -P 16 4 "$build/base.apk" "$build/aligned.apk"

keystore="${BW_KEYSTORE:-$project/debug.jks}"
suffix=""
if [ ! -f "$keystore" ]; then
  if [ "${BW_ALLOW_TEST_KEY:-}" != "1" ]; then
    echo "No signing key at $keystore (set BW_KEYSTORE, or BW_ALLOW_TEST_KEY=1)" >&2; exit 1
  fi
  keystore="$build/test.jks"
  keytool -genkeypair -keystore "$keystore" -alias androiddebugkey -keyalg RSA -keysize 2048 \
    -validity 10000 -storepass android -keypass android -dname 'CN=BaroWeather test key' >/dev/null 2>&1
  suffix="-testkey"
fi

mkdir -p "$root/dist/android"
apk="$root/dist/android/baroweather-$VERSION_NAME$suffix.apk"
"$build_tools/apksigner" sign --ks "$keystore" --ks-key-alias androiddebugkey \
  --ks-pass pass:android --key-pass pass:android \
  --v1-signing-enabled true --v2-signing-enabled true --v3-signing-enabled true \
  --out "$apk" "$build/aligned.apk"
"$build_tools/apksigner" verify --print-certs "$apk"
echo "APK: $apk ($(wc -c < "$apk") bytes)"
