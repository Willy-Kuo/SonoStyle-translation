#!/bin/bash

set -e

base_path="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cache_path="$base_path/.cache"
libs_path="$base_path/libs"
mkdir -p "$cache_path"
mkdir -p "$libs_path"

declare -A urls

CUDA_VERSION=$(nvidia-smi --version | grep "^CUDA UMD version" | awk '{print $NF}')

if [[ "$OSTYPE" == "linux-gnu" ]]; then
    if [[ "$CUDA_VERSION" == 12.* ]]; then
        urls["libcublas"]="https://developer.download.nvidia.com/compute/cublas/redist/libcublas/linux-x86_64/libcublas-linux-x86_64-12.9.2.7_cuda12-archive.tar.xz"
        urls["libcudart"]="https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/linux-x86_64/cuda_cudart-linux-x86_64-12.9.79-archive.tar.xz"
        urls["cudnn"]="https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/linux-x86_64/cudnn-linux-x86_64-9.23.1.3_cuda12-archive.tar.xz"
        urls["tensorrt"]="https://developer.nvidia.com/downloads/compute/machine-learning/tensorrt/10.16.1/tars/TensorRT-10.16.1.11.Linux.x86_64-gnu.cuda-12.9.tar.gz"
        urls["onnxruntime"]="https://github.com/microsoft/onnxruntime/releases/download/v1.27.1/onnxruntime-linux-x64-gpu_cuda12-1.27.1.tgz"
    elif [[ "$CUDA_VERSION" == 13.* ]]; then
        urls["libcublas"]="https://developer.download.nvidia.com/compute/cublas/redist/libcublas/linux-x86_64/libcublas-linux-x86_64-13.2.2.2_cuda13-archive.tar.xz"
        urls["libcudart"]="https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/linux-x86_64/cuda_cudart-linux-x86_64-13.2.86-archive.tar.xz"
        urls["cudnn"]="https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/linux-x86_64/cudnn-linux-x86_64-9.22.0.52_cuda13-archive.tar.xz"
        urls["tensorrt"]="https://developer.nvidia.com/downloads/compute/machine-learning/tensorrt/10.16.1/tars/TensorRT-10.16.1.11.Linux.x86_64-gnu.cuda-13.2.tar.gz"
        urls["onnxruntime"]="https://github.com/microsoft/onnxruntime/releases/download/v1.27.1/onnxruntime-linux-x64-gpu_cuda13-1.27.1.tgz"
    fi
elif [[ "$OSTYPE" == "cygwin" ]] || [[ "$OSTYPE" == "msys" ]]; then
    if [[ "$CUDA_VERSION" == 12.* ]]; then
        urls["libcublas"]="https://developer.download.nvidia.com/compute/cuda/redist/libcublas/windows-x86_64/libcublas-windows-x86_64-12.9.2.10-archive.zip"
        urls["libcudart"]="https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/windows-x86_64/cuda_cudart-windows-x86_64-12.9.79-archive.zip"
        urls["cudnn"]="https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/windows-x86_64/cudnn-windows-x86_64-9.21.1.3_cuda12-archive.zip"
        urls["tensorrt"]="https://developer.nvidia.com/downloads/compute/machine-learning/tensorrt/10.16.1/zip/TensorRT-10.16.1.11.Windows.amd64.cuda-12.9.zip"
        urls["onnxruntime"]="https://github.com/microsoft/onnxruntime/releases/download/v1.27.1/onnxruntime-win-x64-gpu_cuda12-1.27.1.zip"
    elif [[ "$CUDA_VERSION" == 13.* ]]; then
        urls["libcublas"]="https://developer.download.nvidia.com/compute/cuda/redist/libcublas/windows-x86_64/libcublas-windows-x86_64-13.2.2.2-archive.zip"
        urls["libcudart"]="https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/windows-x86_64/cuda_cudart-windows-x86_64-13.2.86-archive.zip"
        urls["cudnn"]="https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/windows-x86_64/cudnn-windows-x86_64-9.21.1.3_cuda13-archive.zip"
        urls["tensorrt"]="https://developer.nvidia.com/downloads/compute/machine-learning/tensorrt/10.16.1/zip/TensorRT-10.16.1.11.Windows.amd64.cuda-13.2.zip"
        urls["onnxruntime"]="https://github.com/microsoft/onnxruntime/releases/download/v1.27.1/onnxruntime-win-x64-gpu_cuda13-1.27.1.zip"
    fi
fi

function check() {
    local name=$1
    local url="${urls[$name]}"
    local filename=$(basename "$url")

    if [ -d "$libs_path/$name" ]; then
        return 2
    fi

    if [ -f "$cache_path/$filename" ]; then
        return 1
    fi

    return 0
}

function download() {
    local name=$1
    local url="${urls[$name]}"
    local filename=$(basename "$url")

    curl -L -C - -o "$cache_path/${filename}.part" "$url"
    mv "$cache_path/${filename}.part" "$cache_path/$filename"
}

function inStall() {
    local name=$1
    local url="${urls[$name]}"
    local filename=$(basename "$url")
    local target_dir="$libs_path/$name"

    mkdir -p "$target_dir"

    if [[ "$filename" == *.tar.* ]]||[[ "$filename" == *.tgz ]]; then
        tar -xf "$cache_path/$filename" --wildcards --no-anchored --transform='s/.*\///' -C "$target_dir" "*.so*"
    elif [[ "$filename" == *.whl ]]||[[ "$filename" == *.zip ]]; then
        unzip -j -q -o "$cache_path/$filename" "*.dll*" "*/*.dll*" "*/*/*.dll*" "*/*/*/*.dll*" -d "$target_dir" > /dev/null 2>&1 || true
    else
        exit 1
    fi
}

for lib_name in "${!urls[@]}"; do
    status=0
    check "$lib_name" || status=$?

    if [ $status -eq 0 ]; then
        download "$lib_name"
        inStall "$lib_name"
    elif [ $status -eq 1 ]; then
        inStall "$lib_name"
    elif [ $status -eq 2 ]; then
        echo "Already"
    fi
done

echo "Complete"
