# Copia opcional post-build de librandydesk.dll al directorio del ejecutable.
# Busca en la raíz del workspace Cargo (../../../target/release y debug) y en ../../target/release.
set(_CANDIDATES
  "${SOURCE_DIR}/../../../target/release/librandydesk.dll"
  "${SOURCE_DIR}/../../target/release/librandydesk.dll"
  "${SOURCE_DIR}/../../../target/debug/librandydesk.dll"
)

set(_FOUND_DLL "")
foreach(_CAND IN LISTS _CANDIDATES)
  if(EXISTS "${_CAND}")
    set(_FOUND_DLL "${_CAND}")
    break()
  endif()
endforeach()

if(_FOUND_DLL)
  message(STATUS "[RandyDesk] Copiando ${_FOUND_DLL} -> ${TARGET_DIR}/librandydesk.dll")
  execute_process(
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${_FOUND_DLL}" "${TARGET_DIR}/librandydesk.dll"
    RESULT_VARIABLE _COPY_RC
  )
  if(NOT _COPY_RC EQUAL 0)
    message(FATAL_ERROR "[RandyDesk] Error copiando librandydesk.dll (codigo ${_COPY_RC})")
  endif()
else()
  message(STATUS "[RandyDesk] librandydesk.dll no encontrada aun; se omitio la copia post-build.")
endif()
