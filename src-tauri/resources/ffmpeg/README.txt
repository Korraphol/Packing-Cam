FFmpeg runtime for Packing Cam (CCTV mode)
==========================================

Packing Cam starts the unmodified ffmpeg.exe in this folder as a separate process to
read CCTV streams (RTSP/HTTP). It is distributed under the GNU Lesser General Public
License, version 2.1 or later (LGPL-2.1-or-later); the full license text ships next to
this file as LICENSE.txt.

Build used by the Windows installer (see .github/workflows/build-windows.yml):
  - Package : ffmpeg-n8.1.3-1004-g8524289d26-win64-lgpl-shared-8.1.zip
  - Built by: BtbN FFmpeg-Builds, release autobuild-2026-11-29-12-41
              https://github.com/BtbN/FFmpeg-Builds
  - Source  : FFmpeg commit 8524289d26 (release/8.1 branch, after tag n8.1.3)
              https://git.ffmpeg.org/ffmpeg.git
              https://github.com/FFmpeg/FFmpeg
  - SHA-256 of the zip: f20d214787c8032f8f5427e88363e4dec0eb9d41307f34c016a1c76ac466a8fe

You may replace these FFmpeg files with your own LGPL-compatible build of the same
major version. During CI builds the pinned binaries (ffmpeg.exe, *.dll, LICENSE.txt)
are downloaded, SHA-256 verified, signed, and placed in this directory before bundling.
