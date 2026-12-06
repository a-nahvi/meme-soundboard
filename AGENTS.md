# Meme Soundboard

Use the project's GitHub repository as the sole publication channel for every new version. Publish the source, Windows and Linux packages, and their update manifests using the release instructions in [README.md](README.md#publish-a-release).

Keep the licensed Iconly source local. Keep the generated atlas in the ignored `assets/iconly/` directory. Build the Windows installer with `-WithIconly` and the Linux package with `--with-iconly` to embed the same rendered icons.
