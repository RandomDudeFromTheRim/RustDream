# Repeated HTTP world.Export

Compile `export_repeat.dme` with DreamMaker. Then run the fixture against a
RustDream executable (use absolute paths for the engine and DMB):

```sh
python check.py /path/to/export_repeat.dmb -- /path/to/byond-dmb
```

To compare with stock, use
`python check.py --stock /path/to/export_repeat.dmb -- /path/to/DreamDaemon`.
Everything the world requests is on loopback. The harness asserts that each
identical URL reaches the server again, that none of the calls becomes a
conditional cache revalidation, and that DM reads four distinct response bodies.
