# GPUI's Windows shaders, compiled

GPUI (crate `gpui_renderer_d3d11`) compiles its Direct3D 11 shaders with Microsoft's `fxc.exe`, which only runs on Windows.
The launcher's Windows exe is built on Linux, so the compiled shaders are here, and the build takes them through
`GPUI_SHADERS_DIR`.

`shaders.hlsl.sha256` is the hash of the source they were compiled from: the crate's `src/shaders.hlsl`. The build stops when
the crate's file is another one. To check the shaders, compile that file with `fxc.exe` from Windows SDK 10.0.26100, as the
crate's `build.rs` does, and compare; the workflow "Check the shaders" does just that.
