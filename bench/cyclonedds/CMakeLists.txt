cmake_minimum_required(VERSION 3.16)
project(rustorb_bench_cyclonedds C)
find_package(CycloneDDS REQUIRED)
idlc_generate(TARGET perf_type FILES ../idl/Perf.idl)
if(WIN32)
  # The type code idlc writes is Perf.c, and the file system of Windows
  # does not tell it from perf.c: both would be Perf.obj.
  configure_file(perf.c ${CMAKE_CURRENT_BINARY_DIR}/perf_main.c COPYONLY)
  add_executable(perf ${CMAKE_CURRENT_BINARY_DIR}/perf_main.c)
  target_include_directories(perf PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
else()
  add_executable(perf perf.c)
endif()
target_link_libraries(perf perf_type CycloneDDS::ddsc)
