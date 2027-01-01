# Render project provenance

Render linking records a **locator**, not an embedded project. The existing
Preferences → Project option is on by default. Turn it off before publishing
an output that must not contain the saved project's absolute local path.

Version 2 RDF/XML (XMP-format) includes the saved absolute path, saved project
SHA-256, document ID and composition ID/name, app version, metadata creation
timestamp and actual exported inclusive frame range. A render may use unsaved
edits to an existing saved composition; this locator identifies its saved
source, not an exact reconstruction of unsaved work. New unsaved projects,
or temporary compositions absent from their saved project, have no honest
source link. Internal previews, technical diagnostics and scratch model
outputs are not artist exports and do not expose local paths.

The four original v1 JSON locator fields remain readable/written. XML is an
additional packet, encoded as PNG standard XMP iTXt, an EXR text attribute,
and QuickTime comment metadata on the existing native MP4/MOV encoder. Every
linked PNG/EXR sequence frame carries the same output range. The sequence
also has `RenderOrigin.xmp` for the movie encoder. If a codec strips the XML
comment, the exporter verifies the written movie and writes an adjacent
`filename.ext.aetherflow-origin.xmp` sidecar, explicitly reported rather
than claiming it was embedded. Managed video import retains a valid adjacent
sidecar; keep that sidecar with the movie when moving fallback exports.
Previously exported v1-only media remains readable.

## Source navigation

1. Import a rendered image/movie in the Project panel like ordinary media.
2. Right-click it, then **Open Source Composition…**, or **Relink Source
   Project and Open…** to select another local file if it has moved.
   File → **Open Project from Render…** provides the same workflow without
   importing the media first.
3. The existing dirty-project confirmation is honored. Project and composition
   identity are checked before opening the actual source composition, not
   just whichever tab happened to have been saved active.
4. New project IDs are unique, so the original can be recognized after a
   legitimate save. Older projects reused nonunique identifiers: their
   unchanged saved digest proves identity, but an edited older project
   cannot be identified automatically. Open it manually if verification
   cannot establish identity. Old v1-only render locators lack a fingerprint
   and require explicit selection of the original rather than blind opening.

AetherFlow never reads or opens the path merely because a media asset contains
metadata. The explicit artist action reads a bounded locator, then verifies
a local project file. XML external entities/DTD and unsupported fields are
not followed. A sidecar is untrusted like embedded metadata; source identity
is always verified where present. No project content, credentials or remote
access is encoded in the locator.

Cross-project editable composition import is a separate engineering feature:
the current source navigation opens the original project and its referenced
composition. It does not silently flatten, duplicate IDs, copy a partial
layer tree, or overwrite the current project.

## Review checklist

- Save a project with two distinct compositions. Render the non-active one
  from the queue as PNG8, PNG16, EXR, MP4 and MOV. Use the linked source
  command from imported output to open the exact composition, including
  after moving the source and selecting it explicitly.
- Compare decoded linked/unlinked pixels, test alpha and HDR, then verify
  movie XML presence or documented sidecar fallback after audio mix.
- Verify old v1-only render compatibility, XML Unicode and escaping, rejection
  of malformed metadata, conflicting locators, a different project with
  matching composition ID, and unsaved/export preference Off.
- Verify dirty current project Save/Discard/Cancel and no automatic navigation
  merely from importing the media. Keep source project bytes unchanged.
