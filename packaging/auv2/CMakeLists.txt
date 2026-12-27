# eight-rs as an Audio Unit (v2, macOS only).
#
# Wraps the CLAP bundle via free-audio/clap-wrapper v0.18.0 (which properly handles
# AUv2 `gui_request_resize` for the corner resize grip and flushes parameter edits
# while the host transport is stopped).
#
# Build steps:
#   cargo xtask bundle eight-plugin --release
#   cmake -S packaging/auv2 -B target/auv2 -DCMAKE_BUILD_TYPE=Release
#   cmake --build target/auv2

cmake_minimum_required(VERSION 3.21)
set(CMAKE_OSX_DEPLOYMENT_TARGET "11.0" CACHE STRING "Minimum macOS version")

file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/../../Cargo.toml" EIGHT_VERSION
    REGEX "^version = " LIMIT_COUNT 1)
string(REGEX MATCH "[0-9]+\\.[0-9]+\\.[0-9]+" EIGHT_VERSION "${EIGHT_VERSION}")
if(NOT EIGHT_VERSION)
    set(EIGHT_VERSION "0.1.0")
endif()

project(eight-rs-auv2 VERSION ${EIGHT_VERSION} LANGUAGES C CXX OBJC OBJCXX)

set(EIGHT_CLAP "${CMAKE_CURRENT_SOURCE_DIR}/../../target/bundled/eight-rs.clap"
    CACHE PATH "The eight-rs.clap bundle to wrap")
if(NOT EXISTS "${EIGHT_CLAP}/Contents/MacOS")
    message(FATAL_ERROR "No CLAP bundle at ${EIGHT_CLAP}; run `cargo xtask bundle eight-plugin --release` first")
endif()

set(CMAKE_CXX_STANDARD 17)
add_compile_options(-Wno-deprecated-literal-operator -Wno-deprecated-declarations)
set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES ON CACHE BOOL "" FORCE)
set(CLAP_WRAPPER_BUILD_AUV2 ON CACHE BOOL "" FORCE)
set(CLAP_WRAPPER_DONT_ADD_TARGETS ON CACHE BOOL "" FORCE)

include(FetchContent)
FetchContent_Declare(clap-wrapper
    GIT_REPOSITORY https://github.com/free-audio/clap-wrapper.git
    # v0.18.0 handles AUv2 gui_request_resize (corner resize grip) and stopped-host edits.
    GIT_TAG v0.18.0
    GIT_SHALLOW TRUE)
FetchContent_MakeAvailable(clap-wrapper)

add_library(eight_rs_auv2 MODULE)
target_add_auv2_wrapper(
    TARGET eight_rs_auv2
    OUTPUT_NAME "eight-rs"
    BUNDLE_IDENTIFIER "audio.zerosize.eight-rs.auv2"
    BUNDLE_VERSION "${PROJECT_VERSION}"
    MANUFACTURER_NAME "Zerosize Audio"
    MANUFACTURER_CODE "ZszA"
    SUBTYPE_CODE "Fs1r"
    INSTRUMENT_TYPE "aumu"
    PREFER_CMAKE_AUV2_CONFIGURATION TRUE
    MACOS_EMBEDDED_CLAP_LOCATION "${EIGHT_CLAP}"
)

add_custom_command(TARGET eight_rs_auv2 POST_BUILD
    COMMAND codesign --force --deep --sign - "$<TARGET_BUNDLE_DIR:eight_rs_auv2>"
    VERBATIM)
