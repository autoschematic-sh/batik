We need a big shiny download button, one that automatically selects platform etc. 
We need to build for macos intel/arm, linux, and windows. We only ship the Appimage, mac all-in-one thingy, or windows installer.
We will bundle autoschematic with batik, but connectors will be fetched a-la-carte from the catalogue.
We will have our own dedicated 
We can use getmac for the mac builds: see ~/prog/4limb-taiko for an ostensible setup.
Make sure that binaries are slim/with the right linker opts etc, do it sensibly!
We need to notarize on macos, ofc, that's non-negotiable: same as 4limb-taiko
Then connectors, and autoschematic, also need to be notarized, maybe? that's tough...
We will distribute connectors and autoschematic via github binaries as usual. The connector catalogue will still be autoschematic.sh/catalogue as usual.

Prepared 2026-11-30: size-conscious release builds, Linux and both Mac architecture build jobs, pinned/checksummed runtime fetching, universal Mac assembly, AppImage/DMG/Windows installer packaging, and mandatory macOS signing/notarization/stapling. Platform-aware download controls are integrated into the existing ../batik.sh site and build successfully. See ../../packaging/README.md for commands, ../../agent_todo/release_work.md for the remaining upstream/platform work, and open-questions.md for unresolved release decisions. Native Windows and connector binary downloads are still outstanding; no installers or releases were published.
