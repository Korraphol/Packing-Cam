FFmpeg (LGPL-2.1+) runtime placeholder for Packing Cam Windows installer.
During CI builds (.github/workflows/build-windows.yml), pinned win64-lgpl-shared
binaries (ffmpeg.exe, *.dll, LICENSE.txt) are downloaded, SHA-256 verified,
and placed in this directory before bundling.
