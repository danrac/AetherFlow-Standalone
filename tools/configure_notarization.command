#!/bin/zsh
set -eu
print 'Store Apple notarization credentials locally in Keychain.'
print 'Generate an app-specific password at https://account.apple.com/'
print 'Choose Sign-In and Security → App-Specific Passwords.'
print 'Your normal Apple Account password will be rejected by notarytool.'
print 'Use the generated password at the secure prompt below.'
print 'Do not paste passwords or private keys into chat.'
read -r 'notary_apple_id?Apple ID: '
read -r 'notary_team_id?Developer Team ID: '
exec /usr/bin/xcrun notarytool store-credentials aetherflow-notary \
  --apple-id "$notary_apple_id" --team-id "$notary_team_id"
