# How CMake builds SDL for iOS. `scripts/package_ios.py` gives the two variables of the environment.
set(CMAKE_SYSTEM_NAME iOS)
set(CMAKE_OSX_SYSROOT $ENV{FORJA_IOS_SDK})
set(CMAKE_OSX_ARCHITECTURES arm64)
set(CMAKE_OSX_DEPLOYMENT_TARGET $ENV{IPHONEOS_DEPLOYMENT_TARGET})
