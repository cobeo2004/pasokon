// The numbers and the store keys of the saved logins and keys, held so that a change is seen.

import { assert, test } from 'orca/testing'
import {
  CREDENTIAL_SECRET_PREFIX,
  DRAFT_SECRETS,
  DRAFT_STALE_MS,
  NO_ROOM_MESSAGE,
  VAULT_LIMITS
} from './protocol.ts'

test('the limits of a credential', () => {
  assert.deepEqual(VAULT_LIMITS, {
    nameChars: 64,
    notesChars: 1_000,
    origins: 20,
    hosts: 20,
    headerChars: 64,
    schemeChars: 32,
    settings: 50,
    settingNameChars: 128,
    credentials: 200,
    secretBytes: 32_768,
    targetChars: 8_192,
    agentLabelChars: 64,
    totpSecretMinChars: 16,
    totpSecretMaxChars: 128,
    hiddenValueMinChars: 6,
    usernameChars: 256,
    originChars: 300,
    hostChars: 300,
    storeBytes: 3_145_728
  })
})

test('the words for a full store', () => {
  assert.equal(NO_ROOM_MESSAGE, 'There is no room for this. Delete a credential first.')
})

test('the keys in orca.secrets, and when a draft is stale', () => {
  assert.equal(CREDENTIAL_SECRET_PREFIX, 'credential:')
  assert.deepEqual(DRAFT_SECRETS, ['draft:0', 'draft:1', 'draft:2', 'draft:3', 'draft:4', 'draft:5', 'draft:6', 'draft:7'])
  assert.equal(DRAFT_STALE_MS, 5 * 60_000)
})
