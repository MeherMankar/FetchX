#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BUILDER_DIR="${ROOT_DIR}/.tmp/ffmpeg-android-maker"
BUILDER_REVISION="${FFMPEG_ANDROID_MAKER_REVISION:-dd72b161ae5c759fd25a5cab971a3ff710f0bdba}"
ANDROID_ABIS="${ANDROID_FFMPEG_ABIS:-arm64-v8a,x86_64}"

: "${ANDROID_SDK_HOME:?Set ANDROID_SDK_HOME to the Android SDK directory}"
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to the Android NDK directory}"

if [[ ! -d "${BUILDER_DIR}/.git" ]]; then
  mkdir -p "$(dirname "${BUILDER_DIR}")"
  git clone https://github.com/Javernaut/ffmpeg-android-maker.git "${BUILDER_DIR}"
fi

git -C "${BUILDER_DIR}" fetch --depth 1 origin "${BUILDER_REVISION}"
git -C "${BUILDER_DIR}" checkout --detach "${BUILDER_REVISION}"

export ANDROID_SDK_HOME
export ANDROID_NDK_HOME
cd "${BUILDER_DIR}"
./ffmpeg-android-maker.sh --target-abis="${ANDROID_ABIS}" --enable-libmp3lame --enable-libopus --enable-libvpx

copy_abi_artifacts() {
  local abi="$1"
  local destination="${ROOT_DIR}/apps/android/app/src/main/jniLibs/${abi}"
  local ffmpeg_path
  local ffprobe_path

  mkdir -p "${destination}"
  ffmpeg_path="$(find "${BUILDER_DIR}" -type f -path "*${abi}*" -name ffmpeg -perm -111 -print -quit)"
  ffprobe_path="$(find "${BUILDER_DIR}" -type f -path "*${abi}*" -name ffprobe -perm -111 -print -quit)"

  if [[ -z "${ffmpeg_path}" || -z "${ffprobe_path}" ]]; then
    echo "FFmpeg builder did not produce executable ffmpeg/ffprobe binaries" >&2
    exit 1
  fi

  cp "${ffmpeg_path}" "${destination}/libfetchx_ffmpeg.so"
  cp "${ffprobe_path}" "${destination}/libfetchx_ffprobe.so"

  find "${BUILDER_DIR}/output/lib/${abi}" -maxdepth 1 -type f -name '*.so' -exec cp {} "${destination}/" \;
}

IFS=',' read -ra ABIS <<< "${ANDROID_ABIS}"
for abi in "${ABIS[@]}"; do
  copy_abi_artifacts "${abi}"
done
