#!/bin/sh
# An FFmpeg whose NVIDIA card works, for hosts without one: the CPU makes
# small pictures in place of h264_nvenc, hevc_nvenc and the CUDA filters.
n=$#
while [ "$n" -gt 0 ]; do
  arg=$1; shift; n=$((n-1))
  case "$arg" in
    -hwaccel|-hwaccel_output_format) shift; n=$((n-1)); continue ;;
    h264_nvenc) arg=libx264 ;;
    hevc_nvenc) arg=libx265 ;;
    p4) arg=ultrafast ;;
    hq) arg=fastdecode ;;
    *scale_cuda*) arg=$(printf '%s' "$arg" |
      sed 's/hwupload_cuda,//; s/scale_cuda=[0-9:]*format=nv12/scale=320:180/g') ;;
  esac
  set -- "$@" "$arg"
done
exec ffmpeg "$@"
