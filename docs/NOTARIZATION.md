# Developer ID signing and notarization

The application and separately downloaded runtime apps need Developer ID signing
and Apple's notarization acceptance before distribution trust can be claimed.
An Apple Development certificate is insufficient for this workflow.
See [Apple's notarization requirements](https://developer.apple.com/documentation/security/resolving-common-notarization-issues).

## Configure this Mac

In Xcode, sign in to the paid developer account, select the correct team in
Settings → Accounts, and create/install a **Developer ID Application** certificate
through Manage Certificates. The matching private key must remain in the local
Keychain. Do not put certificates with private keys or passwords in this repo.
[Apple's Developer ID instructions](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/)
describe the account permissions and certificate setup.

Run `tools/configure_notarization.command` locally to store the Apple ID,
Team ID and an app-specific password under the Keychain profile
`aetherflow-notary`. The password is entered at `notarytool`'s secure prompt;
it is not a script argument, source file or chat message. Existing App Store
Connect API-key setups can instead use an independently configured profile.
This follows [Apple's Keychain-based workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow).

## Credential errors

A `401 Invalid credentials` during `store-credentials` is an authentication
failure before any app is submitted. Generate a fresh app-specific password at
[Apple Account](https://account.apple.com/) → Sign-In and Security → App-Specific
Passwords, using the same Apple Account entered in the setup script. Use the
10-character Team ID from that account's paid Developer membership. The Team ID
is not the certificate's personal identifier or the developer account name.
Do not use the normal account password, a two-factor code, or the label assigned
to the app-specific password. Apple automatically revokes app-specific passwords
when the primary account password changes; see [Apple's instructions](https://support.apple.com/en-us/102654).

Retry `tools/configure_notarization.command` locally. Keep passwords and private
keys out of chat and diagnostic logs. Successful credential storage and the
Developer ID Application signing certificate are separate requirements.

## Sign a reviewed copy

First build/stage a model-free app from pinned source and record its inventory.
Then run:

```sh
python3 tools/notarize_release.py \
  --app /path/to/reviewed/AetherFlow.app \
  --output /path/to/fresh-signed-output/AetherFlow.app \
  --identity 'Developer ID Application: YOUR NAME (TEAMID)' \
  --keychain-profile aetherflow-notary
```

The command refuses existing output and signs a separate copy. It retains each
code object's existing sandbox entitlements, refuses development debugging
entitlements, enables hardened runtime and secure timestamps, and signs native
leaves and nested bundles inside-out. It never uses `codesign --deep` to rewrite
entitlements. Deep mode is used only for verification.

Roto helper worker hashes, runtime lineage, sealed host enrollment and provenance
are refreshed after signing. Existing helper source/build attestations must be
valid before any transformation. A root-app signature does not replace these
checks. After signing, rerun the real helper MPS probe, model execution and
cancellation acceptance against the Developer ID-signed copy.

The command submits a ZIP to Apple, requires `Accepted`, staples and validates
the ticket, and runs Gatekeeper assessment. It writes the Apple response and
final inventory outside the app. `--sign-only` deliberately stops before
notarization and must not be reported as notarized. Rejected submissions retain
the available Apple log for diagnosis.

Downloaded runtimes use their own model-free `.app` wrapper. Sign, notarize and
staple that wrapper **before** computing the runtime archive/inventory pins.
Any later signature or ticket change requires new distribution pins. Fetch
model weights from their pinned upstream sources, outside these code archives.

## Acceptance boundary

Successful commands establish signing/notarization state for those exact bytes.
They do not establish live menu behavior or clean-machine inference. Run the
fresh macOS install/download checks without development Python, model caches,
or mounted source folders. Record the actual guest GPU capability; do not inject
capability overrides or silently use CPU rendering to pass a GPU gate.
