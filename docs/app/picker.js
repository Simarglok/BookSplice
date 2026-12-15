// iOS derives camera and photo actions from the accepted media types.
// Request a document instead. Some audiobooks (notably M4B) have no
// registered MIME type. The worker probes the contents after selection.
const ios =
  /iPhone|iPad|iPod/.test(navigator.userAgent) ||
  (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
if (ios) {
  document.getElementById("files").accept = "application/octet-stream";
}
